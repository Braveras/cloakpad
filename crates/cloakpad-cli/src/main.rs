mod switch;
use hidapi::HidApi;
use std::time::{Duration, Instant};

fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(15);
    let api = HidApi::new().expect("no se pudo iniciar hidapi");
    println!("Abriendo Pro Controller {:04X}:{:04X}...", switch::VID, switch::PID);
    let mut pad = match switch::ProController::open(&api) {
        Ok(p) => p,
        Err(e) => { eprintln!("Error: {e}"); std::process::exit(1); }
    };
    println!("Leyendo {secs}s. Pulsa botones y mueve los sticks.\n");
    let end = Instant::now() + Duration::from_secs(secs);
    let mut last = None;
    let mut reports = 0u32;
    while Instant::now() < end {
        match pad.poll() {
            Ok(Some(s)) => {
                reports += 1;
                if last != Some(s) { println!("{}", switch::describe(&s)); last = Some(s); }
            }
            Ok(None) => {}
            Err(e) => { eprintln!("Error de lectura: {e}"); break; }
        }
    }
    println!("\nReportes 0x30 recibidos: {reports}");
    let _ = &mut pad;
}
