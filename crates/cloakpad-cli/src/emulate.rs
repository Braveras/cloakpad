//! Emulación: Pro Controller (oculto con HidHide) → mando Xbox 360 virtual (ViGEmBus).
use crate::{hidhide::{self, HidHide}, hidtest, mapping::{self, StickCal}, switch};
use hidapi::HidApi;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use std::time::{Duration, Instant};
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

fn plug_virtual() -> Xbox360Wired<Client> {
    let client = Client::connect().expect("no se pudo conectar con ViGEmBus (¿driver instalado?)");
    let mut pad = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
    pad.plugin().expect("plugin");
    pad.wait_ready().expect("wait_ready");
    pad
}

/// Mide el centro de los sticks en reposo con las primeras muestras.
fn calibrate_center(pad: &switch::ProController) -> (StickCal, StickCal) {
    let (mut n, mut l, mut r) = (0f32, (0f32, 0f32), (0f32, 0f32));
    let end = Instant::now() + Duration::from_millis(600);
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

/// Oculta el mando físico (con backup/restauración) y emite el virtual hasta Ctrl+C o `secs`.
pub fn run(secs: Option<u64>) {
    let mut api = HidApi::new().unwrap();
    let info = api.device_list().find(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID).expect("Pro Controller no encontrado (¿USB?)");
    let id = hidhide::instance_id_from_hid_path(&info.path().to_string_lossy()).expect("ruta HID inesperada");

    // Abrir el mando ANTES de ocultarlo; el handle sigue válido y además estamos en la whitelist.
    let pad = switch::ProController::open(&api).expect("abrir Pro Controller");
    let guard = hidtest::HideGuard::hide(&id).expect("ocultar con HidHide");
    let _ = &guard;
    println!("Mando físico oculto. Calibrando centro (no toques los sticks)...");
    let (lc, rc) = calibrate_center(&pad);
    println!("Centro L=({:.0},{:.0}) R=({:.0},{:.0})", lc.cx, lc.cy, rc.cx, rc.cy);

    let mut vpad = plug_virtual();
    println!("Mando Xbox 360 virtual conectado (XInput slot {:?}). Ctrl+C para salir.", vpad.get_user_index().ok());

    let stop = Arc::new(AtomicBool::new(false));
    { let s = stop.clone(); ctrlc::set_handler(move || s.store(true, Ordering::SeqCst)).unwrap(); }

    let start = Instant::now();
    let (mut count, mut last_in, mut max_gap, mut proc_total) = (0u64, Instant::now(), Duration::ZERO, Duration::ZERO);
    while !stop.load(Ordering::SeqCst) && secs.map_or(true, |s| start.elapsed() < Duration::from_secs(s)) {
        match pad.poll() {
            Ok(Some(s)) => {
                let t0 = Instant::now();
                let _ = vpad.update(&mapping::to_xbox(&s, &lc, &rc));
                proc_total += t0.elapsed();
                max_gap = max_gap.max(t0.duration_since(last_in));
                last_in = t0;
                count += 1;
            }
            Ok(None) => {}
            Err(e) => { eprintln!("Error de lectura: {e}"); break; }
        }
    }
    let el = start.elapsed().as_secs_f64();
    println!("\n{count} reportes en {el:.1}s = {:.1} Hz; mayor hueco {:?}; update() medio {:?}",
        count as f64 / el, max_gap, proc_total / count.max(1) as u32);
    let _ = vpad.unplug();
    // `guard` restaura las listas de HidHide al salir del ámbito.
}

/// Autotest sin manos: inyecta estados conocidos en el mando virtual y los lee con XInput.
pub fn selftest() -> bool {
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut vpad = plug_virtual();
    let slot = vpad.get_user_index().expect("slot") ;
    std::thread::sleep(Duration::from_millis(300));
    let cases: [(&str, XGamepad); 3] = [
        ("A + LB + gatillo izq", XGamepad { buttons: XButtons { raw: XButtons::A | XButtons::LB }, left_trigger: 255, ..Default::default() }),
        ("stick izq a tope X+, Y-", XGamepad { thumb_lx: 32767, thumb_ly: -32767, ..Default::default() }),
        ("cruceta arriba + START", XGamepad { buttons: XButtons { raw: XButtons::UP | XButtons::START }, ..Default::default() }),
    ];
    let mut ok = true;
    for (name, g) in cases {
        vpad.update(&g).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
        let r = unsafe { XInputGetState(slot, &mut st) };
        let gp = st.Gamepad;
        let good = r == 0 && gp.wButtons == g.buttons.raw && gp.bLeftTrigger == g.left_trigger && gp.sThumbLX == g.thumb_lx && gp.sThumbLY == g.thumb_ly;
        println!("[{}] {name}: XInput -> botones {:#06X}, LT {}, L=({}, {})", if good { "OK" } else { "FALLO" }, gp.wButtons, gp.bLeftTrigger, gp.sThumbLX, gp.sThumbLY);
        ok &= good;
    }
    let _ = vpad.unplug();
    ok
}
