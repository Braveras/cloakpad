//! Motor: un hilo que detecta el Pro Controller, lee sus entradas y, si está activado,
//! lo oculta con HidHide y emite un mando Xbox 360 virtual. Publica un `Snapshot` para la UI.
use crate::{cloak::{self, HideGuard}, hidhide::{self, HidHide}, mapping::{self, StickCal}, switch};
use hidapi::HidApi;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vigem_client::{Client, TargetId, Xbox360Wired};

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub hidhide_ok: bool,
    pub vigem_ok: bool,
    pub pad_connected: bool,
    pub enabled: bool,
    pub hidden: bool,
    pub virtual_connected: bool,
    pub xinput_slot: Option<u32>,
    pub state: Option<switch::State>,
    pub hz: f32,
    pub message: String,
}

pub struct Engine {
    shared: Arc<Mutex<Snapshot>>,
    enabled: Arc<AtomicBool>,
    quit: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    pub fn start() -> Self {
        // Si una sesión anterior murió sin restaurar HidHide, lo arreglamos antes de nada.
        let mut msg = String::new();
        if cloak::has_pending_backup() {
            match cloak::restore() {
                Ok(()) => msg = "Se restauró la configuración de HidHide de una sesión anterior.".into(),
                Err(e) => msg = format!("No se pudo restaurar HidHide de una sesión anterior: {e}"),
            }
        }
        let shared = Arc::new(Mutex::new(Snapshot { message: msg, ..Default::default() }));
        let enabled = Arc::new(AtomicBool::new(false));
        let quit = Arc::new(AtomicBool::new(false));
        let (s, e, q) = (shared.clone(), enabled.clone(), quit.clone());
        let thread = std::thread::spawn(move || worker(s, e, q));
        Self { shared, enabled, quit, thread: Mutex::new(Some(thread)) }
    }

    pub fn snapshot(&self) -> Snapshot { self.shared.lock().unwrap().clone() }
    pub fn set_enabled(&self, on: bool) { self.enabled.store(on, Ordering::SeqCst); }
}

impl Engine {
    /// Detiene el hilo y espera a que restaure HidHide. Idempotente.
    pub fn shutdown(&self) {
        self.quit.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.lock().unwrap().take() { let _ = t.join(); }
    }
}

impl Drop for Engine {
    fn drop(&mut self) { self.shutdown(); }
}

/// Todo lo que existe solo mientras hay emulación activa. Al soltarlo: se desconecta el
/// mando virtual y (por el orden de campos) se restauran después las listas de HidHide.
struct Emulation {
    vpad: Xbox360Wired<Client>,
    left: StickCal,
    right: StickCal,
    slot: Option<u32>,
    _guard: HideGuard,
}

impl Drop for Emulation {
    fn drop(&mut self) { let _ = self.vpad.unplug(); }
}

fn pad_instance_id(api: &HidApi) -> Option<String> {
    let info = api.device_list().find(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID)?;
    hidhide::instance_id_from_hid_path(&info.path().to_string_lossy())
}

fn calibrate_center(pad: &switch::ProController) -> (StickCal, StickCal) {
    let (mut n, mut l, mut r) = (0f32, (0f32, 0f32), (0f32, 0f32));
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        if let Ok(Some(s)) = pad.poll() {
            n += 1.0;
            l = (l.0 + s.left.0 as f32, l.1 + s.left.1 as f32);
            r = (r.0 + s.right.0 as f32, r.1 + s.right.1 as f32);
        }
    }
    if n == 0.0 { return (StickCal::centered(2048.0, 2048.0), StickCal::centered(2048.0, 2048.0)); }
    (StickCal::centered(l.0 / n, l.1 / n), StickCal::centered(r.0 / n, r.1 / n))
}

fn start_emulation(id: &str, pad: &switch::ProController) -> Result<Emulation, String> {
    let guard = HideGuard::hide(id).map_err(|e| format!("No se pudo ocultar el mando con HidHide: {e}"))?;
    let (left, right) = calibrate_center(pad);
    let client = Client::connect().map_err(|e| format!("No se pudo conectar con ViGEmBus: {e:?}"))?;
    let mut vpad = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
    vpad.plugin().map_err(|e| format!("No se pudo crear el mando virtual: {e:?}"))?;
    vpad.wait_ready().map_err(|e| format!("El mando virtual no llegó a estar listo: {e:?}"))?;
    let slot = vpad.get_user_index().ok();
    Ok(Emulation { vpad, left, right, slot, _guard: guard })
}

fn worker(shared: Arc<Mutex<Snapshot>>, enabled: Arc<AtomicBool>, quit: Arc<AtomicBool>) {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => { shared.lock().unwrap().message = format!("No se pudo iniciar HID: {e}"); return; }
    };
    let mut pad: Option<switch::ProController> = None;
    let mut emu: Option<Emulation> = None;
    let mut last_scan = Instant::now() - Duration::from_secs(10);
    let (mut win_start, mut win_count) = (Instant::now(), 0u32);
    let mut want_prev = false;
    let mut failed_for_want = false;

    while !quit.load(Ordering::SeqCst) {
        let want = enabled.load(Ordering::SeqCst);
        if want != want_prev { failed_for_want = false; want_prev = want; }

        // Estado de drivers (barato) y detección del mando cada 1 s si no hay uno abierto.
        if pad.is_none() && last_scan.elapsed() > Duration::from_secs(1) {
            last_scan = Instant::now();
            let _ = api.refresh_devices();
            if api.device_list().any(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID) {
                match switch::ProController::open(&api) {
                    Ok(p) => pad = Some(p),
                    Err(e) => shared.lock().unwrap().message = format!("No se pudo abrir el Pro Controller: {e}"),
                }
            }
            let mut s = shared.lock().unwrap();
            s.hidhide_ok = HidHide::open().is_ok();
            s.vigem_ok = Client::connect().is_ok();
        }

        // Activar / desactivar la emulación.
        if pad.is_some() {
            if want && emu.is_none() && !failed_for_want {
                let id = pad_instance_id(&api);
                match id.ok_or_else(|| "No se encontró la ruta del mando".to_string()).and_then(|id| start_emulation(&id, pad.as_ref().unwrap())) {
                    Ok(e) => { emu = Some(e); shared.lock().unwrap().message = "Emulación activa.".into(); }
                    Err(m) => { failed_for_want = true; shared.lock().unwrap().message = m; }
                }
            } else if !want && emu.is_some() {
                emu = None; // restaura HidHide
                shared.lock().unwrap().message = "Emulación detenida; mando físico visible de nuevo.".into();
            }
        }

        // Leer una muestra y reenviarla.
        let mut lost = false;
        let mut sample = None;
        if let Some(p) = &pad {
            match p.poll() {
                Ok(Some(st)) => {
                    sample = Some(st);
                    win_count += 1;
                    if let Some(e) = emu.as_mut() {
                        let _ = e.vpad.update(&mapping::to_xbox(&st, &e.left, &e.right));
                    }
                }
                Ok(None) => {}
                Err(_) => lost = true,
            }
        } else {
            std::thread::sleep(Duration::from_millis(50));
        }
        if lost {
            emu = None;
            pad = None;
            shared.lock().unwrap().message = "Mando desconectado.".into();
        }

        let elapsed = win_start.elapsed();
        let mut s = shared.lock().unwrap();
        s.enabled = want;
        s.pad_connected = pad.is_some();
        s.hidden = emu.is_some();
        s.virtual_connected = emu.is_some();
        s.xinput_slot = emu.as_ref().and_then(|e| e.slot);
        if let Some(st) = sample { s.state = Some(st); }
        if pad.is_none() { s.state = None; s.hz = 0.0; }
        if elapsed >= Duration::from_secs(1) {
            s.hz = win_count as f32 / elapsed.as_secs_f32();
            win_start = Instant::now();
            win_count = 0;
        }
    }
    drop(emu); // restaura HidHide al salir
}
