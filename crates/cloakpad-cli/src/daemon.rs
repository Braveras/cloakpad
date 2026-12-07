//! `cloakpad-cli daemon`: the same `Engine` as the app, without a window, controlled over the local control pipe.
//!
//! * Takes the exclusive instance lock, like the app (they can not run together).
//! * Opens the control pipe by definition (the user started this on purpose).
//! * Stops on Ctrl+C / Ctrl+Break (or after `--seconds N`): the pipe closes first, then the engine shuts down,
//!   which turns Cloak off and restores HidHide. A hard kill is covered by the same crash recovery as the app
//!   (the HidHide backup is restored at the next start).
//! * `--simulate` serves a fake in-memory backend instead of the engine (no HidHide, no ViGEmBus, no controller):
//!   for testing integrations safely. `status.host` is then `"simulated"`.
use crate::out::{self, exit};
use cloakpad_core::{
    applog,
    control::{self, pipe::ControlServer, Backend, EngineBackend, SimBackend},
    engine::Engine,
    lock::InstanceLock,
};
use serde_json::json;
use std::{sync::{atomic::{AtomicBool, Ordering}, Arc}, time::{Duration, Instant}};

pub fn run(args: &[String]) -> i32 {
    let simulate = args.iter().any(|a| a == "--simulate");
    let secs: Option<u64> = args.iter().position(|a| a == "--seconds").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok());
    if args.iter().any(|a| a == "--seconds") && secs.is_none() { return out::fail("usage", "--seconds needs a number", exit::USAGE); }
    if let Some(bad) = args.iter().find(|a| a.starts_with("--") && !["--simulate", "--seconds"].contains(&a.as_str())) {
        return out::fail("usage", &format!("unknown option `{bad}`; usage: daemon [--simulate] [--seconds N]"), exit::USAGE);
    }

    let stop = Arc::new(AtomicBool::new(false));
    { let s = stop.clone(); let _ = ctrlc::set_handler(move || s.store(true, Ordering::SeqCst)); }

    // Without --simulate: exclusive access to HidHide/ViGEmBus, logging and the real engine.
    let (_lock, engine, backend): (Option<InstanceLock>, Option<Arc<Engine>>, Arc<dyn Backend>) = if simulate {
        (None, None, Arc::new(SimBackend::new()))
    } else {
        let Some(lock) = InstanceLock::acquire() else {
            return out::fail("busy", "Cloakpad (the app or another daemon) is already running; close it first", exit::BUSY);
        };
        applog::init();
        applog::install_panic_hook(env!("CARGO_PKG_VERSION"));
        applog::begin_session(env!("CARGO_PKG_VERSION"));
        applog::info(format!("Cloakpad daemon {} started · {}", env!("CARGO_PKG_VERSION"), cloakpad_core::report::os_description()));
        let engine = Arc::new(Engine::start());
        let backend: Arc<dyn Backend> = Arc::new(EngineBackend::new(engine.clone(), "daemon"));
        (Some(lock), Some(engine), backend)
    };

    let name = control::pipe_name();
    let mut server = match ControlServer::start(&name, backend) {
        Ok(s) => s,
        Err(e) => {
            if let Some(en) = &engine { en.shutdown(); applog::end_session(); }
            return out::fail("failed", &format!("cannot open the control pipe {name}: {e}"), exit::ERROR);
        }
    };
    out::ok(json!({ "event": "listening", "pipe": name, "simulated": simulate, "pid": std::process::id() }),
        || format!("Cloakpad daemon listening on {name}{}. Press Ctrl+C to stop (Cloak is turned off and the controller restored).", if simulate { " (SIMULATED backend)" } else { "" }));

    let start = Instant::now();
    while !stop.load(Ordering::SeqCst) && secs.is_none_or(|s| start.elapsed() < Duration::from_secs(s)) {
        std::thread::sleep(Duration::from_millis(100));
    }

    server.stop();
    if let Some(en) = &engine {
        en.shutdown(); // turns Cloak off and restores HidHide
        applog::end_session();
    }
    out::ok(json!({ "event": "stopped" }), || "Daemon stopped; the physical controller is restored.".into());
    exit::OK
}
