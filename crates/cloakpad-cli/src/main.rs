use cloakpad_core::{
    cloak, devices, diag,
    control::backend::device_json,
    engine::Engine,
    lock::InstanceLock,
    output::OutputKind,
    pad::PadState,
    platform,
};
#[cfg(any(windows, target_os = "linux"))]
use cloakpad_core::pad::btn;
#[cfg(windows)]
use cloakpad_core::{dualshock, output::{self, VirtualPad}, platform::VirtualGamepad, switch};
use hidapi::HidApi;
mod client;
mod cmds;
mod daemon;
mod gyro_analyze;
mod gyro_log;
mod gyro_wizard;
mod local;
mod mcp;
mod out;
mod pad_info;
use out::exit;
use serde_json::json;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use std::time::{Duration, Instant};

/// Cloakpad y la CLI modifican el estado del mando (HidHide / evdev): nunca a la vez. Devuelve el candado o sale
/// con el codigo `exit::BUSY`.
fn exclusive() -> InstanceLock {
    InstanceLock::acquire().unwrap_or_else(|| {
        std::process::exit(out::fail("busy", "Cloakpad (la aplicación u otra CLI) ya está en ejecución. Ciérrala primero.", exit::BUSY))
    })
}

/// Quita un indicador global (`--json`, `--yes`) de la lista de argumentos y dice si estaba.
fn take_flag(args: &mut Vec<String>, names: &[&str]) -> bool {
    let before = args.len();
    args.retain(|a| !names.contains(&a.as_str()));
    args.len() != before
}

const USAGE: &str = "Usage: cloakpad-cli [--json] [--yes] <command>
  Queries (accept --json):  status | list | pad-info | diag | profiles list | library list | library search <text> [--verified] | library show <id>
                            schema <settings|profile|library-entry|control> | hh-status | install-check <hidhide|vigem>
  Actions:                  hh-restore | run [secs] [xbox360|ds4] | daemon [--simulate] [--seconds N] | ctl <command> [json-args] | mcp
  Tools and tests:          read [secs] | imu [secs] | gyro-test [--auto] | gyro-analyze <data.csv> | selftest
  Exit codes: 0 ok | 1 error | 2 usage | 3 not found / no controller | 4 access denied | 5 busy | 6 no running instance
  --json prints one JSON line (ok:true with data, or ok:false with error); --yes (or no TTY) never prompts.";
fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Proceso de prueba del diagnóstico (copia del exe lanzada desde %TEMP%).
    if args.first().map(String::as_str) == Some("--probe-visible") {
        std::process::exit(diag::probe_main(args.get(1).map(String::as_str).unwrap_or("")));
    }
    out::set_json(take_flag(&mut args, &["--json"]));
    out::set_yes(take_flag(&mut args, &["--yes", "-y"]));
    let num: Option<u64> = args.get(1).and_then(|s| s.parse().ok());
    let kind = args.iter().find_map(|a| OutputKind::from_id(a)).unwrap_or(OutputKind::Xbox360);
    match args.first().map(String::as_str) {
        Some("install-check") => std::process::exit(install_check(args.get(1).map(String::as_str).unwrap_or(""))),
        Some("hh-status") => std::process::exit(hh_status()),
        Some("hh-restore") => { let _lock = exclusive(); std::process::exit(match cloak::restore() {
            Ok(()) => out::ok(json!({ "restored": true, "hider": platform::HIDER_NAME }), || format!("{} restaurado (o no había nada que restaurar).", platform::HIDER_NAME)),
            Err(e) => out::fail("failed", &e.to_string(), exit::ERROR),
        }) }
        Some("list") => std::process::exit(list()),
        Some("status") => std::process::exit(cmds::status()),
        Some("diag") | Some("diagnose") => std::process::exit(cmds::diag()),
        Some("profiles") => std::process::exit(cmds::profiles(&args[1..])),
        Some("library") => std::process::exit(cmds::library(&args[1..])),
        Some("schema") => std::process::exit(cmds::schema(&args[1..])),
        Some("ctl") => std::process::exit(cmds::ctl(&args[1..])),
        Some("daemon") => std::process::exit(daemon::run(&args[1..])),
        Some("mcp") => std::process::exit(mcp::main()),
        Some("pad-info") => std::process::exit(pad_info::run(&args[1..])),
        Some("imu") => imu(num.unwrap_or(5)),
        Some("gyro-test") => {
            let _lock = exclusive();
            // sin terminal (o con --yes / --json) nadie puede pulsar Intro: se fuerza el modo automático
            if !out::interactive() && !args.iter().any(|a| a == "--auto") { args.push("--auto".into()); }
            std::process::exit(gyro_wizard::run(&args[1..]))
        }
        Some("gyro-analyze") => std::process::exit(gyro_analyze::run(&args[1..])),
        Some("run") => run(num, kind),
        Some("selftest") => {
            let ok = selftest();
            println!("{}", if ok { "SELFTEST OK" } else { "SELFTEST FALLO" });
            std::process::exit(if ok { 0 } else { 1 })
        }
        Some("help") | Some("--help") | Some("-h") => { println!("{USAGE}"); }
        Some("read") | None => read_pad(num.unwrap_or(15)),
        Some(other) => std::process::exit(out::fail("usage", &format!("Unknown command: {other}\n{USAGE}"), exit::USAGE)),
    }
}

/// Prueba de «Instalar por mí» SIN ejecutar nada: descarga el instalador oficial a una carpeta temporal,
/// comprueba firma y hash, muestra el resultado y lo borra. (No existe forma de ejecutarlo desde aquí.)
fn install_check(id: &str) -> i32 {
    let Some(c) = cloakpad_core::install::Component::from_id(id) else { return out::fail("usage", "Usage: cloakpad-cli install-check <hidhide|vigem>", exit::USAGE) };
    match cloakpad_core::install::install(c, true, &|s| if !out::json_mode() { eprintln!("[{s}]") }) {
        Ok(o) => out::ok(
            json!({ "dry_run": true, "component": c.id(), "repo": c.repo(), "tag": o.tag, "signer": o.signer, "sha256": o.sha256, "already_installed_and_ready": o.ready }),
            || format!("OK (simulación): {} {} firmado por «{}», SHA-256 {}; ya instalado y listo: {}", c.repo(), o.tag, o.signer, o.sha256, o.ready)),
        Err(e) => out::fail(e.code(), &e.detail(), exit::ERROR),
    }
}

fn hh_status() -> i32 {
    match platform::status_report() {
        Ok(t) => out::ok(json!({ "report": t }), || t.clone()),
        Err(e) => out::fail("failed", &e, exit::ERROR),
    }
}

fn list() -> i32 {
    let pads = match local::controllers() { Ok(p) => p, Err(e) => return out::fail("failed", &e, exit::ERROR) };
    out::ok(json!({ "count": pads.len(), "controllers": pads.iter().map(device_json).collect::<Vec<_>>() }), || {
        if pads.is_empty() { return "Ningún mando reconocido.".to_string(); }
        pads.iter().map(|d| format!("{} ({:04X}:{:04X}, {}){}\n    id: {}", d.name, d.vid, d.pid, d.bus, if d.verified { "" } else { "  [experimental: sin verificar con hardware]" }, d.id)).collect::<Vec<_>>().join("\n")
    })
}

fn read_pad(secs: u64) {
    let api = HidApi::new().expect("no se pudo iniciar hidapi");
    let devs = devices::list(&api);
    let Some(info) = devs.first() else { std::process::exit(out::fail("not_found", "Ningún mando reconocido.", exit::NOT_FOUND)) };
    let pad = devices::Input::open(&api, info, true).unwrap_or_else(|e| { eprintln!("Error abriendo el mando: {e}"); std::process::exit(1) });
    println!("Leyendo {} durante {secs}s...", info.name);
    let end = Instant::now() + Duration::from_secs(secs);
    let mut last: Option<PadState> = None;
    while Instant::now() < end {
        if let Ok(Some(s)) = pad.poll() {
            if last != Some(s) {
                println!("L=({:6},{:6}) R=({:6},{:6}) LT={:3} RT={:3} {:?}", s.left.0, s.left.1, s.right.0, s.right.1, s.lt, s.rt, s.pressed_names());
                last = Some(s);
            }
        }
    }
}

/// Lee el IMU del Switch Pro `secs` segundos (con el mando quieto sobre la mesa) y resume: calibración usada,
/// sesgo del giro, ruido, |aceleración| (debe salir ≈ 1 g) y la gravedad por eje (para validar ejes y escala).
fn imu(secs: u64) {
    let api = HidApi::new().expect("no se pudo iniciar hidapi");
    let devs = devices::list(&api);
    let Some(info) = devs.iter().find(|d| d.model.has_motion()) else { std::process::exit(out::fail("not_found", "Ningún mando con IMU.", exit::NOT_FOUND)) };
    let devices::Input::Switch(mut pad) = devices::Input::open(&api, info, true).unwrap_or_else(|e| { eprintln!("Error abriendo el mando: {e}"); std::process::exit(1) }) else { std::process::exit(1) };
    let (cal, src) = pad.imu_cal();
    println!("Calibración IMU ({src:?}): {cal:?}");
    println!("Sesgo del giro aplicado (°/s): {:?}", pad.gyro_bias());
    println!("Midiendo {secs} s: no muevas el mando...");
    let (mut a, mut g) = (Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Ok(Some(_)) = pad.poll() {
            if let Some(m) = pad.take_motion() { a.push(m.accel); g.push(m.gyro); }
        }
    }
    let (am, asd) = cloakpad_core::switch::mean_std(&a);
    let (gm, gsd) = cloakpad_core::switch::mean_std(&g);
    let mag: Vec<[f32; 3]> = a.iter().map(|v| [(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(), 0.0, 0.0]).collect();
    let (mm, msd) = cloakpad_core::switch::mean_std(&mag);
    println!("{} informes ({:.0}/s)", a.len(), a.len() as f32 / secs as f32);
    println!("acel media g: [{:.4}, {:.4}, {:.4}]  desv: [{:.4}, {:.4}, {:.4}]", am[0], am[1], am[2], asd[0], asd[1], asd[2]);
    println!("|acel| = {:.4} g (desv {:.4})", mm[0], msd[0]);
    println!("giro (tras sesgo) media °/s: [{:.3}, {:.3}, {:.3}]  desv: [{:.3}, {:.3}, {:.3}]", gm[0], gm[1], gm[2], gsd[0], gsd[1], gsd[2]);
    let peak = g.iter().flat_map(|v| v.iter()).fold(0.0f32, |m, x| m.max(x.abs()));
    println!("giro pico |°/s| = {peak:.3}");
    match pad.calibrate_gyro() {
        cloakpad_core::switch::GyroCalOutcome::Done { bias, noise, samples } => println!("recalibración: sesgo {bias:.3?} ruido {noise:.3?} ({samples} informes)"),
        o => println!("recalibración: {o:?}"),
    }
}

/// Oculta + emula con el motor del núcleo hasta Ctrl+C o `secs`, imprimiendo el estado cada segundo.
fn run(secs: Option<u64>, kind: OutputKind) {
    let _lock = exclusive();
    let stop = Arc::new(AtomicBool::new(false));
    { let s = stop.clone(); ctrlc::set_handler(move || s.store(true, Ordering::SeqCst)).unwrap(); }
    let engine = Engine::start();
    engine.update(move |s| s.output = kind.id().into());
    engine.set_manual(true);
    let start = Instant::now();
    let mut last_msg = String::new();
    while !stop.load(Ordering::SeqCst) && secs.map_or(true, |s| start.elapsed() < Duration::from_secs(s)) {
        std::thread::sleep(Duration::from_secs(1));
        let s = engine.snapshot();
        if s.message != last_msg { println!("» {}", s.message); last_msg = s.message.clone(); }
        println!("ocultador={} virtual={} entrada={} salida={} oculto={} virtual={} slot={:?} {:.0} Hz",
            s.hidhide_ok, s.vigem_ok, s.input.as_ref().map_or("—", |d| d.name.as_str()), s.output.name(), s.hidden, s.virtual_connected, s.xinput_slot, s.hz);
    }
    println!("Saliendo (se restaura el mando físico)...");
    drop(engine);
}

/// Autotest sin mando físico: comprueba las dos salidas contra el sistema real.
#[cfg(windows)]
fn selftest() -> bool {
    let a = selftest_xbox();
    let b = selftest_ds4();
    a && b
}

/// Xbox 360: se inyectan estados y se leen con XInput, la API que usan los juegos.
#[cfg(windows)]
fn selftest_xbox() -> bool {
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut vpad = match VirtualPad::plug(OutputKind::Xbox360) { Ok(v) => v, Err(e) => { println!("[FALLO] Xbox 360: {e}"); return false } };
    let slot = vpad.xinput_slot().expect("slot");
    std::thread::sleep(Duration::from_millis(300));
    let cases: [(&str, PadState); 3] = [
        ("S + LB + gatillo izq", PadState { buttons: btn::SOUTH | btn::LB, lt: 255, ..Default::default() }),
        ("stick izq a tope X+, Y-", PadState { left: (32767, -32767), ..Default::default() }),
        ("cruceta arriba + START", PadState { buttons: btn::UP | btn::START, ..Default::default() }),
    ];
    let mut ok = true;
    for (name, p) in cases {
        let want = output::to_xbox(&p);
        vpad.update(&p);
        std::thread::sleep(Duration::from_millis(100));
        let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
        let r = unsafe { XInputGetState(slot, &mut st) };
        let g = st.Gamepad;
        let good = r == 0 && g.wButtons == want.buttons && g.bLeftTrigger == want.left_trigger && g.sThumbLX == want.thumb_lx && g.sThumbLY == want.thumb_ly;
        println!("[{}] Xbox 360 · {name}: XInput → botones {:#06X}, LT {}, L=({}, {})", if good { "OK" } else { "FALLO" }, g.wButtons, g.bLeftTrigger, g.sThumbLX, g.sThumbLY);
        ok &= good;
    }
    vpad.unplug();
    ok
}

/// DualShock 4: se crea el virtual, se envía un estado conocido y se lee de vuelta por HID,
/// con el mismo parser que usamos para DualShock reales. También comprueba que el filtro de
/// mandos virtuales lo reconoce (si no, la app se leería a sí misma en bucle).
#[cfg(windows)]
fn selftest_ds4() -> bool {
    let mut vpad = match VirtualPad::plug(OutputKind::DualShock4) { Ok(v) => v, Err(e) => { println!("[FALLO] DualShock 4: {e}"); return false } };
    let sent = PadState { buttons: btn::SOUTH | btn::LB | btn::UP | btn::START, lt: 200, left: (32767, 32767), ..Default::default() };
    let mut ok = true;
    let mut api = HidApi::new().unwrap();
    let mut found = None;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(200));
        vpad.update(&sent);
        let _ = api.refresh_devices();
        found = api.device_list().find(|d| d.vendor_id() == 0x054C && d.product_id() == 0x05C4).map(|d| d.path().to_owned());
        if found.is_some() { break; }
    }
    let Some(path) = found else { println!("[FALLO] DualShock 4 virtual: no aparece como dispositivo HID"); vpad.unplug(); return false };
    let id = platform::instance_id_from_hid_path(&path.to_string_lossy()).unwrap_or_default();
    let virt = platform::is_virtual(&id);
    println!("[{}] DualShock 4 virtual detectado como virtual: {virt} ({id})", if virt { "OK" } else { "FALLO" });
    ok &= virt;
    let listed = devices::list(&api).iter().any(|d| d.id == id);
    println!("[{}] y excluido de la lista de mandos físicos: {}", if !listed { "OK" } else { "FALLO" }, !listed);
    ok &= !listed;

    match api.open_path(&path) {
        Ok(dev) => {
            let mut got = None;
            let end = Instant::now() + Duration::from_secs(3);
            while Instant::now() < end {
                vpad.update(&sent);
                let mut r = [0u8; 96];
                if let Ok(n) = dev.read_timeout(&mut r, 200) {
                    if let Some(p) = dualshock::parse_ds4(&r[..n]) { got = Some(p); if p.buttons != 0 { break; } }
                }
            }
            match got {
                Some(p) => {
                    // Un DualShock marca L2/R2 digital cuando el gatillo analógico se mueve: se ignora esa diferencia.
                    let digital = btn::LT | btn::RT;
                    let good = p.buttons & !digital == sent.buttons & !digital && p.lt == sent.lt && p.left.0 > 32000 && p.left.1 > 32000;
                    println!("[{}] ida y vuelta por HID: enviado {:?} lt={} → leído {:?} lt={} L=({}, {})", if good { "OK" } else { "FALLO" }, sent.pressed_names(), sent.lt, p.pressed_names(), p.lt, p.left.0, p.left.1);
                    ok &= good;
                }
                None => { println!("[FALLO] no se pudo leer ningún reporte del DualShock 4 virtual"); ok = false; }
            }
        }
        Err(e) => { println!("[FALLO] no se pudo abrir el DualShock 4 virtual: {e}"); ok = false; }
    }
    vpad.unplug();
    let _ = switch::VID;
    ok
}

/// Linux: crea cada mando virtual con uinput, le envía estados conocidos, los lee de vuelta por su nodo
/// evdev y comprueba que el kernel ve exactamente lo que dicta `mapping::frame` (y que el nodo existe).
#[cfg(target_os = "linux")]
fn selftest() -> bool {
    use cloakpad_core::platform::linux::{abi::{EV_ABS, EV_KEY}, mapping};
    let cases = [
        ("S + LB + gatillo izq", PadState { buttons: btn::SOUTH | btn::LB, lt: 255, ..Default::default() }),
        ("stick izq a tope X+, Y-", PadState { left: (32767, -32767), ..Default::default() }),
        ("cruceta arriba + START", PadState { buttons: btn::UP | btn::START, ..Default::default() }),
    ];
    let mut ok = true;
    for kind in [OutputKind::Xbox360, OutputKind::DualShock4] {
        for (name, p) in &cases {
            // Un mando nuevo por caso: así el primer informe contiene todos los cambios respecto al reposo.
            let frame = mapping::frame(kind, p);
            match platform::selftest_readback(kind, p) {
                Err(e) => { println!("[FALLO] {} · {name}: {e}", kind.name()); ok = false; }
                Ok((events, nodes)) => {
                    // valor final de cada (tipo, código) leído del kernel
                    let seen = |t: u16, c: u16| events.iter().rev().find(|e| e.0 == t && e.1 == c).map(|e| e.2);
                    let mut bad = Vec::new();
                    for &(code, v) in &frame.keys { if v == 1 && seen(EV_KEY, code) != Some(1) { bad.push(format!("tecla {code:#x}")); } }
                    for &(code, v) in &frame.abs { if let Some(got) = seen(EV_ABS, code) { if got != v { bad.push(format!("eje {code:#x}: {got} != {v}")); } } else if v != 0 { bad.push(format!("eje {code:#x} sin evento")); } }
                    let good = bad.is_empty();
                    println!("[{}] {} · {name}: {} eventos leídos de {:?}{}", if good { "OK" } else { "FALLO" }, kind.name(), events.len(), nodes.first(), if good { String::new() } else { format!(" — {}", bad.join(", ")) });
                    ok &= good;
                }
            }
        }
    }
    ok
}

#[cfg(not(any(windows, target_os = "linux")))]
fn selftest() -> bool {
    println!("[FALLO] {}", platform::virtual_check().err().unwrap_or_else(|| "sistema no soportado".into()));
    false
}
