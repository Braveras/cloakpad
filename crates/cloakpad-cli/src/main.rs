mod emulate;
mod hidhide;
mod hidtest;
mod mapping;
mod switch;
use hidapi::HidApi;
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("hh-status") => hh_status(),
        Some("hide-test") => hidtest::run(args.next().and_then(|s| s.parse().ok()).unwrap_or(30)),
        Some("run") => emulate::run(args.next().and_then(|s| s.parse().ok())),
        Some("selftest") => { let ok = emulate::selftest(); println!("{}", if ok { "SELFTEST OK" } else { "SELFTEST FALLO" }); std::process::exit(if ok { 0 } else { 1 }) }
        Some("hh-restore") => { if let Err(e) = hidtest::restore() { eprintln!("Error: {e}"); std::process::exit(1) } }
        Some("visible") => { let mut api = HidApi::new().unwrap(); println!("{}", hidtest::pad_visible(&mut api)); }
        other => read_pad(other.and_then(|s| s.parse().ok()).unwrap_or(15)),
    }
}

fn hh_status() {
    let hh = hidhide::HidHide::open().unwrap_or_else(|e| { eprintln!("No se pudo abrir HidHide: {e}"); std::process::exit(1) });
    println!("Cloak activo:      {:?}", hh.is_active());
    println!("Whitelist inversa: {:?}", hh.is_whitelist_inverse());
    println!("Whitelist (apps con acceso): {:#?}", hh.whitelist());
    println!("Blacklist (dispositivos ocultos): {:#?}", hh.blacklist());
}

/// Oculta el Pro Controller con la blacklist de sesión durante N segundos.
fn hide_test(secs: u64) {
    let api = HidApi::new().unwrap();
    let info = api.device_list().find(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID).expect("Pro Controller no encontrado");
    let id = hidhide::instance_id_from_hid_path(&info.path().to_string_lossy()).expect("ruta HID inesperada");
    println!("Instancia a ocultar: {id}");
    let hh = hidhide::HidHide::open().expect("no se pudo abrir HidHide");
    println!("Cloak activo antes: {:?}", hh.is_active());
    hh.add_session_blacklist(&[id]).expect("add_session_blacklist");
    let visible = |api: &mut HidApi| { let _ = api.refresh_devices(); api.device_list().any(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID) };
    let mut api = api;
    println!("Visible para Cloakpad tras ocultar: {}", visible(&mut api));
    println!("Oculto durante {secs}s (se libera solo al terminar el proceso). Comprueba joy.cpl.");
    std::thread::sleep(Duration::from_secs(secs));
    hh.clear_session_blacklist().ok();
    println!("Liberado.");
}

fn read_pad(secs: u64) {
    let api = HidApi::new().expect("no se pudo iniciar hidapi");
    println!("Abriendo Pro Controller {:04X}:{:04X}...", switch::VID, switch::PID);
    let pad = match switch::ProController::open(&api) {
        Ok(p) => p,
        Err(e) => { eprintln!("Error: {e}"); std::process::exit(1); }
    };
    println!("Leyendo {secs}s.\n");
    let end = Instant::now() + Duration::from_secs(secs);
    let mut last = None;
    while Instant::now() < end {
        if let Ok(Some(s)) = pad.poll() {
            if last != Some(s) { println!("{}", switch::describe(&s)); last = Some(s); }
        }
    }
}
