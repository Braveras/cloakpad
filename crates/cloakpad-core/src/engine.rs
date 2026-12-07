//! Motor: un hilo que detecta mandos, lee el elegido y, si está activado, lo oculta con
//! HidHide y emite el mando virtual de salida elegido. Publica un `Snapshot` para la UI.
use crate::{
    cloak::{self, HideGuard},
    devices::{self, DeviceInfo, Input},
    hidhide::HidHide,
    output::{OutputKind, VirtualPad},
    pad::PadState,
};
use hidapi::HidApi;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vigem_client::Client;

/// Descripción de un mando físico para la interfaz.
#[derive(Clone, Debug)]
pub struct DeviceView {
    pub id: String,
    pub name: &'static str,
    pub family: &'static str,
    pub verified: bool,
}

impl From<&DeviceInfo> for DeviceView {
    fn from(d: &DeviceInfo) -> Self {
        Self { id: d.id.clone(), name: d.model.name(), family: d.model.family().id(), verified: d.model.verified() }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub hidhide_ok: bool,
    pub vigem_ok: bool,
    pub pad_connected: bool,
    pub enabled: bool,
    pub hidden: bool,
    pub virtual_connected: bool,
    pub xinput_slot: Option<u32>,
    pub state: Option<PadState>,
    pub hz: f32,
    pub message: String,
    /// Mando de entrada en uso.
    pub input: Option<DeviceView>,
    /// Todos los mandos detectados (para elegir).
    pub devices: Vec<DeviceView>,
    pub output: OutputKind,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            hidhide_ok: false, vigem_ok: false, pad_connected: false, enabled: false, hidden: false,
            virtual_connected: false, xinput_slot: None, state: None, hz: 0.0, message: String::new(),
            input: None, devices: vec![], output: OutputKind::Xbox360,
        }
    }
}

struct Shared {
    snap: Mutex<Snapshot>,
    enabled: AtomicBool,
    quit: AtomicBool,
    output: Mutex<OutputKind>,
    selected: Mutex<Option<String>>,
}

pub struct Engine {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    pub fn start() -> Self {
        // Si una sesión anterior murió sin restaurar HidHide, lo arreglamos antes de nada.
        let mut msg = String::new();
        if cloak::has_pending_backup() {
            msg = match cloak::restore() {
                Ok(()) => "Se restauró la configuración de HidHide de una sesión anterior.".into(),
                Err(e) => format!("No se pudo restaurar HidHide de una sesión anterior: {e}"),
            };
        }
        let shared = Arc::new(Shared {
            snap: Mutex::new(Snapshot { message: msg, ..Default::default() }),
            enabled: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            output: Mutex::new(OutputKind::Xbox360),
            selected: Mutex::new(None),
        });
        let s = shared.clone();
        let thread = std::thread::spawn(move || worker(s));
        Self { shared, thread: Mutex::new(Some(thread)) }
    }

    pub fn snapshot(&self) -> Snapshot { self.shared.snap.lock().unwrap().clone() }
    pub fn set_enabled(&self, on: bool) { self.shared.enabled.store(on, Ordering::SeqCst); }
    pub fn set_output(&self, kind: OutputKind) { *self.shared.output.lock().unwrap() = kind; }
    /// Elige el mando de entrada por su id; `None` = el primero detectado.
    pub fn select_device(&self, id: Option<String>) { *self.shared.selected.lock().unwrap() = id; }

    /// Detiene el hilo y espera a que restaure HidHide. Idempotente.
    pub fn shutdown(&self) {
        self.shared.quit.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.lock().unwrap().take() { let _ = t.join(); }
    }
}

impl Drop for Engine {
    fn drop(&mut self) { self.shutdown(); }
}

/// Todo lo que existe solo mientras hay emulación. Al soltarlo: se desconecta el mando virtual
/// y, por el orden de campos, después se restauran las listas de HidHide.
struct Emulation {
    vpad: VirtualPad,
    kind: OutputKind,
    slot: Option<u32>,
    _guard: HideGuard,
}

impl Drop for Emulation {
    fn drop(&mut self) { self.vpad.unplug(); }
}

fn start_emulation(dev: &DeviceInfo, kind: OutputKind) -> Result<Emulation, String> {
    let guard = HideGuard::hide(&dev.id).map_err(|e| format!("No se pudo ocultar el mando con HidHide: {e}"))?;
    let mut vpad = VirtualPad::plug(kind)?;
    let slot = vpad.xinput_slot();
    Ok(Emulation { vpad, kind, slot, _guard: guard })
}

fn worker(sh: Arc<Shared>) {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => { sh.snap.lock().unwrap().message = format!("No se pudo iniciar HID: {e}"); return; }
    };
    let mut pad: Option<Input> = None;
    let mut cur: Option<DeviceInfo> = None;
    let mut emu: Option<Emulation> = None;
    let mut devices: Vec<DeviceInfo> = Vec::new();
    let mut last_scan = Instant::now() - Duration::from_secs(10);
    let (mut win_start, mut win_count) = (Instant::now(), 0u32);
    let (mut want_prev, mut out_prev, mut failed) = (false, OutputKind::Xbox360, false);
    let mut last_sel: Option<String> = None;

    while !sh.quit.load(Ordering::SeqCst) {
        let want = sh.enabled.load(Ordering::SeqCst);
        let out_kind = *sh.output.lock().unwrap();
        let sel = sh.selected.lock().unwrap().clone();
        if want != want_prev || out_kind != out_prev { failed = false; }
        want_prev = want;
        out_prev = out_kind;

        // Cambió el mando elegido → cerrar el actual para reabrir el nuevo.
        if sel != last_sel {
            last_sel = sel.clone();
            emu = None;
            pad = None;
            cur = None;
            last_scan = Instant::now() - Duration::from_secs(10);
        }

        // Escaneo: cada segundo sin mando abierto; cada 2 s (solo refrescar la lista) sin emulación.
        let period = if pad.is_none() { Duration::from_secs(1) } else { Duration::from_secs(2) };
        if emu.is_none() && last_scan.elapsed() > period {
            last_scan = Instant::now();
            let _ = api.refresh_devices();
            devices = devices::list(&api);
            if pad.is_none() {
                let pick = sel.as_ref().and_then(|id| devices.iter().find(|d| &d.id == id)).or_else(|| devices.first()).cloned();
                if let Some(d) = pick {
                    match Input::open(&api, &d) {
                        Ok(p) => { pad = Some(p); cur = Some(d); }
                        Err(e) => sh.snap.lock().unwrap().message = format!("No se pudo abrir {}: {e}", d.model.name()),
                    }
                }
            }
            let mut s = sh.snap.lock().unwrap();
            s.hidhide_ok = HidHide::open().is_ok();
            s.vigem_ok = Client::connect().is_ok();
        }

        // Activar / desactivar / cambiar de salida.
        if let Some(c) = cur.clone().filter(|_| pad.is_some()) {
            if emu.as_ref().is_some_and(|e| e.kind != out_kind) {
                emu = None; // se reconstruye abajo con la nueva salida
            }
            if want && emu.is_none() && !failed {
                match start_emulation(&c, out_kind) {
                    Ok(e) => { emu = Some(e); sh.snap.lock().unwrap().message = format!("Emulando {} desde {}.", out_kind.name(), c.model.name()); }
                    Err(m) => { failed = true; sh.snap.lock().unwrap().message = m; }
                }
            } else if !want && emu.is_some() {
                emu = None;
                sh.snap.lock().unwrap().message = "Emulación detenida; mando físico visible de nuevo.".into();
            }
        }

        // Leer una muestra y reenviarla.
        let (mut lost, mut sample) = (false, None);
        if let Some(p) = &pad {
            match p.poll() {
                Ok(Some(st)) => {
                    sample = Some(st);
                    win_count += 1;
                    if let Some(e) = emu.as_mut() { e.vpad.update(&st); }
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
            cur = None;
            sh.snap.lock().unwrap().message = "Mando desconectado.".into();
        }

        let elapsed = win_start.elapsed();
        let mut s = sh.snap.lock().unwrap();
        s.enabled = want;
        s.output = out_kind;
        s.pad_connected = pad.is_some();
        s.hidden = emu.is_some();
        s.virtual_connected = emu.is_some();
        s.xinput_slot = emu.as_ref().and_then(|e| e.slot);
        s.input = cur.as_ref().map(DeviceView::from);
        s.devices = devices.iter().map(DeviceView::from).collect();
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
