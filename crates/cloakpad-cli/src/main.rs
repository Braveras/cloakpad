use cloakpad_core::{cloak, engine::Engine, hidhide::HidHide, switch};
use hidapi::HidApi;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let cmd = args.next();
    let num: Option<u64> = args.next().and_then(|s| s.parse().ok());
    match cmd.as_deref() {
        Some("hh-status") => hh_status(),
        Some("hh-restore") => match cloak::restore() {
            Ok(()) => println!("HidHide restaurado (o no había nada que restaurar)."),
            Err(e) => { eprintln!("Error: {e}"); std::process::exit(1) }
        },
        Some("run") => run(num),
        Some("selftest") => {
            let ok = selftest();
            println!("{}", if ok { "SELFTEST OK" } else { "SELFTEST FALLO" });
            std::process::exit(if ok { 0 } else { 1 })
        }
        Some("read") | None => read_pad(num.unwrap_or(15)),
        Some(other) => { eprintln!("Comando desconocido: {other}\nUso: cloakpad-cli [read [s] | run [s] | selftest | hh-status | hh-restore]"); std::process::exit(2) }
    }
}

fn hh_status() {
    let hh = HidHide::open().unwrap_or_else(|e| { eprintln!("No se pudo abrir HidHide: {e}"); std::process::exit(1) });
    println!("Cloak activo:      {:?}", hh.is_active());
    println!("Whitelist inversa: {:?}", hh.is_whitelist_inverse());
    println!("Whitelist (apps con acceso): {:#?}", hh.whitelist());
    println!("Blacklist (dispositivos ocultos): {:#?}", hh.blacklist());
}

fn read_pad(secs: u64) {
    let api = HidApi::new().expect("no se pudo iniciar hidapi");
    let pad = switch::ProController::open(&api).unwrap_or_else(|e| { eprintln!("Error abriendo el Pro Controller: {e}"); std::process::exit(1) });
    println!("Leyendo {secs}s...");
    let end = Instant::now() + Duration::from_secs(secs);
    let mut last = None;
    while Instant::now() < end {
        if let Ok(Some(s)) = pad.poll() {
            if last != Some(s) { println!("{}", switch::describe(&s)); last = Some(s); }
        }
    }
}

/// Oculta + emula con el motor del núcleo hasta Ctrl+C o `secs`, imprimiendo el estado cada segundo.
fn run(secs: Option<u64>) {
    let stop = Arc::new(AtomicBool::new(false));
    { let s = stop.clone(); ctrlc::set_handler(move || s.store(true, Ordering::SeqCst)).unwrap(); }
    let engine = Engine::start();
    engine.set_enabled(true);
    let start = Instant::now();
    let mut last_msg = String::new();
    while !stop.load(Ordering::SeqCst) && secs.map_or(true, |s| start.elapsed() < Duration::from_secs(s)) {
        std::thread::sleep(Duration::from_secs(1));
        let s = engine.snapshot();
        if s.message != last_msg { println!("» {}", s.message); last_msg = s.message.clone(); }
        println!("HidHide={} ViGEm={} mando={} oculto={} virtual={} slot={:?} {:.0} Hz", s.hidhide_ok, s.vigem_ok, s.pad_connected, s.hidden, s.virtual_connected, s.xinput_slot, s.hz);
    }
    println!("Saliendo (se restaura HidHide)...");
    drop(engine);
}

/// Autotest sin manos: inyecta estados conocidos en un mando virtual y los lee con XInput.
fn selftest() -> bool {
    use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut vpad = Xbox360Wired::new(Client::connect().expect("ViGEmBus no disponible"), TargetId::XBOX360_WIRED);
    vpad.plugin().expect("plugin");
    vpad.wait_ready().expect("wait_ready");
    let slot = vpad.get_user_index().expect("slot");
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
