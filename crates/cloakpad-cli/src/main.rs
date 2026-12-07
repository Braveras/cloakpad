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

/// Cloakpad and the CLI modify the controller state (HidHide / evdev): never at the same time. Returns the lock or
/// exits with code `exit::BUSY`.
fn exclusive() -> InstanceLock {
    InstanceLock::acquire().unwrap_or_else(|| {
        std::process::exit(out::fail("busy", "Cloakpad (the app or another CLI) is already running. Close it first.", exit::BUSY))
    })
}

/// Removes a global flag (`--json`, `--yes`) from the argument list and says whether it was present.
fn take_flag(args: &mut Vec<String>, names: &[&str]) -> bool {
    let before = args.len();
    args.retain(|a| !names.contains(&a.as_str()));
    args.len() != before
}

const USAGE: &str = "Usage: cloakpad-cli [--json] [--yes] <command>
  Queries (accept --json):  status | list | pad-info | diag | profiles list | profiles export <id> | library list | library search <text> [--verified] | library show <id>
                            schema <settings|profile|library-entry|control> | hh-status | install-check <hidhide|vigem>
                            update-check (asks GitHub for the newest release; changes nothing)
  Actions:                  profiles import <file|-> [--exe <name.exe>] [--replace] | hh-restore | run [secs] [xbox360|ds4] | daemon [--simulate] [--seconds N] | ctl <command> [json-args] | mcp
  Tools and tests:          read [secs] | imu [secs] | gyro-test [--auto] | gyro-analyze <data.csv> | selftest
  Exit codes: 0 ok | 1 error | 2 usage | 3 not found / no controller | 4 access denied | 5 busy | 6 no running instance
  --json prints one JSON line (ok:true with data, or ok:false with error); --yes (or no TTY) never prompts.";
fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Diagnostic probe process (copy of the exe launched from %TEMP%).
    if args.first().map(String::as_str) == Some("--probe-visible") {
        std::process::exit(diag::probe_main(args.get(1).map(String::as_str).unwrap_or("")));
    }
    out::set_json(take_flag(&mut args, &["--json"]));
    out::set_yes(take_flag(&mut args, &["--yes", "-y"]));
    let num: Option<u64> = args.get(1).and_then(|s| s.parse().ok());
    let kind = args.iter().find_map(|a| OutputKind::from_id(a)).unwrap_or(OutputKind::Xbox360);
    match args.first().map(String::as_str) {
        Some("install-check") => std::process::exit(install_check(args.get(1).map(String::as_str).unwrap_or(""))),
        Some("update-check") => std::process::exit(update_check()),
        Some("hh-status") => std::process::exit(hh_status()),
        Some("hh-restore") => { let _lock = exclusive(); std::process::exit(match cloak::restore() {
            Ok(()) => out::ok(json!({ "restored": true, "hider": platform::HIDER_NAME }), || format!("{} restored (or there was nothing to restore).", platform::HIDER_NAME)),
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
            // without a terminal (or with --yes / --json) nobody can press Enter: automatic mode is forced
            if !out::interactive() && !args.iter().any(|a| a == "--auto") { args.push("--auto".into()); }
            std::process::exit(gyro_wizard::run(&args[1..]))
        }
        Some("gyro-analyze") => std::process::exit(gyro_analyze::run(&args[1..])),
        Some("run") => run(num, kind),
        Some("selftest") => {
            let ok = selftest();
            println!("{}", if ok { "SELFTEST OK" } else { "SELFTEST FAIL" });
            std::process::exit(if ok { 0 } else { 1 })
        }
        Some("help") | Some("--help") | Some("-h") => { println!("{USAGE}"); }
        Some("read") | None => read_pad(num.unwrap_or(15)),
        Some(other) => std::process::exit(out::fail("usage", &format!("Unknown command: {other}\n{USAGE}"), exit::USAGE)),
    }
}

/// Test of "Install for me" WITHOUT running anything: downloads the official installer to a temporary folder,
/// checks signature and hash, shows the result and deletes it. (There is no way to run it from here.)
fn install_check(id: &str) -> i32 {
    let Some(c) = cloakpad_core::install::Component::from_id(id) else { return out::fail("usage", "Usage: cloakpad-cli install-check <hidhide|vigem>", exit::USAGE) };
    match cloakpad_core::install::install(c, true, &|s| if !out::json_mode() { eprintln!("[{s}]") }) {
        Ok(o) => out::ok(
            json!({ "dry_run": true, "component": c.id(), "repo": c.repo(), "tag": o.tag, "signer": o.signer, "sha256": o.sha256, "already_installed_and_ready": o.ready }),
            || format!("OK (dry run): {} {} signed by \"{}\", SHA-256 {}; already installed and ready: {}", c.repo(), o.tag, o.signer, o.sha256, o.ready)),
        Err(e) => out::fail(e.code(), &e.detail(), exit::ERROR),
    }
}

/// Explicit user command: asks GitHub for the newest release and compares it with this build. Same logic and limits as
/// the app's optional check (`cloakpad_core::update`), but it runs whatever the app's setting says and stores nothing.
/// It only reports: the installer download exists only behind the app's Update button.
fn update_check() -> i32 {
    match cloakpad_core::update::check_now() {
        Ok(r) => out::ok(
            json!({ "current": r.current, "latest": r.latest, "update_available": r.update_available, "prerelease": r.prerelease, "url": r.url }),
            || match (&r.latest, r.update_available) {
                (Some(l), true) => format!("Version {l} is available (you have {}): {}", r.current, r.url.as_deref().unwrap_or("")),
                (Some(l), false) => format!("You are up to date (you have {}, newest release {l}).", r.current),
                (None, _) => format!("No release found (you have {}).", r.current),
            }),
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
        if pads.is_empty() { return "No recognised controller.".to_string(); }
        pads.iter().map(|d| format!("{} ({:04X}:{:04X}, {}){}\n    id: {}", d.name, d.vid, d.pid, d.bus, if d.verified { "" } else { "  [experimental: not verified with hardware]" }, d.id)).collect::<Vec<_>>().join("\n")
    })
}

fn read_pad(secs: u64) {
    let api = HidApi::new().expect("could not start hidapi");
    let devs = devices::list(&api);
    let Some(info) = devs.first() else { std::process::exit(out::fail("not_found", "No recognised controller.", exit::NOT_FOUND)) };
    let pad = devices::Input::open(&api, info, true).unwrap_or_else(|e| { eprintln!("Error opening the controller: {e}"); std::process::exit(1) });
    println!("Reading {} for {secs}s...", info.name);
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

/// Reads the Switch Pro IMU for `secs` seconds (with the controller still on the table) and summarises: calibration used,
/// gyro bias, noise, |acceleration| (should be about 1 g) and gravity per axis (to validate axes and scale).
fn imu(secs: u64) {
    let api = HidApi::new().expect("could not start hidapi");
    let devs = devices::list(&api);
    let Some(info) = devs.iter().find(|d| d.model.has_motion()) else { std::process::exit(out::fail("not_found", "No controller with an IMU.", exit::NOT_FOUND)) };
    let devices::Input::Switch(mut pad) = devices::Input::open(&api, info, true).unwrap_or_else(|e| { eprintln!("Error opening the controller: {e}"); std::process::exit(1) }) else { std::process::exit(1) };
    let (cal, src) = pad.imu_cal();
    println!("IMU calibration ({src:?}): {cal:?}");
    println!("Gyro bias applied (deg/s): {:?}", pad.gyro_bias());
    println!("Measuring {secs} s: do not move the controller...");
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
    println!("{} reports ({:.0}/s)", a.len(), a.len() as f32 / secs as f32);
    println!("accel mean g: [{:.4}, {:.4}, {:.4}]  std: [{:.4}, {:.4}, {:.4}]", am[0], am[1], am[2], asd[0], asd[1], asd[2]);
    println!("|accel| = {:.4} g (std {:.4})", mm[0], msd[0]);
    println!("gyro (after bias) mean deg/s: [{:.3}, {:.3}, {:.3}]  std: [{:.3}, {:.3}, {:.3}]", gm[0], gm[1], gm[2], gsd[0], gsd[1], gsd[2]);
    let peak = g.iter().flat_map(|v| v.iter()).fold(0.0f32, |m, x| m.max(x.abs()));
    println!("gyro peak |deg/s| = {peak:.3}");
    match pad.calibrate_gyro() {
        cloakpad_core::switch::GyroCalOutcome::Done { bias, noise, samples } => println!("recalibration: bias {bias:.3?} noise {noise:.3?} ({samples} reports)"),
        o => println!("recalibration: {o:?}"),
    }
}

/// Hides + emulates with the core engine until Ctrl+C or `secs`, printing the state every second.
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
        println!("hider={} virtual={} input={} output={} hidden={} virtual={} slot={:?} {:.0} Hz",
            s.hidhide_ok, s.vigem_ok, s.input.as_ref().map_or("—", |d| d.name.as_str()), s.output.name(), s.hidden, s.virtual_connected, s.xinput_slot, s.hz);
    }
    println!("Exiting (the physical controller is restored)...");
    drop(engine);
}

/// Self-test without a physical controller: checks both outputs against the real system.
#[cfg(windows)]
fn selftest() -> bool {
    let a = selftest_xbox();
    let b = selftest_ds4();
    a && b
}

/// Xbox 360: states are injected and read back with XInput, the API games use.
#[cfg(windows)]
fn selftest_xbox() -> bool {
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut vpad = match VirtualPad::plug(OutputKind::Xbox360) { Ok(v) => v, Err(e) => { println!("[FAIL] Xbox 360: {e}"); return false } };
    let slot = vpad.xinput_slot().expect("slot");
    std::thread::sleep(Duration::from_millis(300));
    let cases: [(&str, PadState); 3] = [
        ("S + LB + left trigger", PadState { buttons: btn::SOUTH | btn::LB, lt: 255, ..Default::default() }),
        ("left stick fully X+, Y-", PadState { left: (32767, -32767), ..Default::default() }),
        ("d-pad up + START", PadState { buttons: btn::UP | btn::START, ..Default::default() }),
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
        println!("[{}] Xbox 360 · {name}: XInput -> buttons {:#06X}, LT {}, L=({}, {})", if good { "OK" } else { "FAIL" }, g.wButtons, g.bLeftTrigger, g.sThumbLX, g.sThumbLY);
        ok &= good;
    }
    vpad.unplug();
    ok
}

/// DualShock 4: the virtual one is created, a known state is sent and read back over HID,
/// with the same parser we use for real DualShocks. It also checks that the virtual
/// controller filter recognises it (otherwise the app would read itself in a loop).
#[cfg(windows)]
fn selftest_ds4() -> bool {
    let mut vpad = match VirtualPad::plug(OutputKind::DualShock4) { Ok(v) => v, Err(e) => { println!("[FAIL] DualShock 4: {e}"); return false } };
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
    let Some(path) = found else { println!("[FAIL] virtual DualShock 4: does not appear as an HID device"); vpad.unplug(); return false };
    let id = platform::instance_id_from_hid_path(&path.to_string_lossy()).unwrap_or_default();
    let virt = platform::is_virtual(&id);
    println!("[{}] virtual DualShock 4 detected as virtual: {virt} ({id})", if virt { "OK" } else { "FAIL" });
    ok &= virt;
    let listed = devices::list(&api).iter().any(|d| d.id == id);
    println!("[{}] and excluded from the physical controller list: {}", if !listed { "OK" } else { "FAIL" }, !listed);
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
                    // A DualShock sets digital L2/R2 when the analog trigger moves: that difference is ignored.
                    let digital = btn::LT | btn::RT;
                    let good = p.buttons & !digital == sent.buttons & !digital && p.lt == sent.lt && p.left.0 > 32000 && p.left.1 > 32000;
                    println!("[{}] HID round trip: sent {:?} lt={} -> read {:?} lt={} L=({}, {})", if good { "OK" } else { "FAIL" }, sent.pressed_names(), sent.lt, p.pressed_names(), p.lt, p.left.0, p.left.1);
                    ok &= good;
                }
                None => { println!("[FAIL] could not read any report from the virtual DualShock 4"); ok = false; }
            }
        }
        Err(e) => { println!("[FAIL] could not open the virtual DualShock 4: {e}"); ok = false; }
    }
    vpad.unplug();
    let _ = switch::VID;
    ok
}

/// Linux: creates each virtual controller with uinput, sends it known states, reads them back through its evdev
/// node and checks that the kernel sees exactly what `mapping::frame` dictates (and that the node exists).
#[cfg(target_os = "linux")]
fn selftest() -> bool {
    use cloakpad_core::platform::linux::{abi::{EV_ABS, EV_KEY}, mapping};
    let cases = [
        ("S + LB + left trigger", PadState { buttons: btn::SOUTH | btn::LB, lt: 255, ..Default::default() }),
        ("left stick fully X+, Y-", PadState { left: (32767, -32767), ..Default::default() }),
        ("d-pad up + START", PadState { buttons: btn::UP | btn::START, ..Default::default() }),
    ];
    let mut ok = true;
    for kind in [OutputKind::Xbox360, OutputKind::DualShock4] {
        for (name, p) in &cases {
            // A new controller per case: this way the first report contains all changes relative to rest.
            let frame = mapping::frame(kind, p);
            match platform::selftest_readback(kind, p) {
                Err(e) => { println!("[FAIL] {} · {name}: {e}", kind.name()); ok = false; }
                Ok((events, nodes)) => {
                    // final value of each (type, code) read from the kernel
                    let seen = |t: u16, c: u16| events.iter().rev().find(|e| e.0 == t && e.1 == c).map(|e| e.2);
                    let mut bad = Vec::new();
                    for &(code, v) in &frame.keys { if v == 1 && seen(EV_KEY, code) != Some(1) { bad.push(format!("key {code:#x}")); } }
                    for &(code, v) in &frame.abs { if let Some(got) = seen(EV_ABS, code) { if got != v { bad.push(format!("axis {code:#x}: {got} != {v}")); } } else if v != 0 { bad.push(format!("axis {code:#x} without event")); } }
                    let good = bad.is_empty();
                    println!("[{}] {} · {name}: {} events read from {:?}{}", if good { "OK" } else { "FAIL" }, kind.name(), events.len(), nodes.first(), if good { String::new() } else { format!(" — {}", bad.join(", ")) });
                    ok &= good;
                }
            }
        }
    }
    ok
}

#[cfg(not(any(windows, target_os = "linux")))]
fn selftest() -> bool {
    println!("[FAIL] {}", platform::virtual_check().err().unwrap_or_else(|| "unsupported system".into()));
    false
}
