//! Optional "new version available" notice (Settings > General). Off by default. The network logic and its
//! limits live in `cloakpad_core::update`; this file only wires it to the settings and the interface.
//! Nothing is downloaded or run: the banner button opens the release page in the browser.
use cloakpad_core::{
    selfupdate,
    settings::UpdateSettings,
    applog,
    engine::Engine,
    update::{self, Report},
};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// Failure left by the helper of a previous "Update" (read once at startup, shown in the banner until dismissed).
static FAILED: Mutex<Option<String>> = Mutex::new(None);

/// What the interface needs: the switch, the pending notice (if any) and the outcome of the last manual check.
#[derive(Serialize, Clone)]
pub struct UpdateInfo {
    enabled: bool,
    current: String,
    /// Pending notice: newer than this version and not dismissed.
    version: Option<String>,
    prerelease: bool,
    url: Option<String>,
    last_check: u64,
    /// This copy can update itself (installed with the installer). Portable, Scoop and dev copies open the release page.
    can_self_update: bool,
    /// Releases must be code-signed (otherwise the banner says they are not signed yet).
    require_signature: bool,
    /// Exit detail of an "Update" that failed in the helper at the last restart.
    failed: Option<String>,
}

fn info_from(u: &UpdateSettings) -> UpdateInfo {
    let cur = env!("CARGO_PKG_VERSION");
    let n = update::notice(u, cur);
    UpdateInfo {
        enabled: u.check_enabled, current: cur.to_string(), last_check: u.last_check,
        prerelease: n.as_ref().is_some_and(|n| n.prerelease),
        version: n.as_ref().map(|n| n.version.clone()), url: n.map(|n| n.url),
        can_self_update: selfupdate::can_self_update(), require_signature: selfupdate::REQUIRE_SIGNATURE,
        failed: FAILED.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    }
}

fn info(engine: &Engine) -> UpdateInfo { info_from(&engine.snapshot().settings.updates) }

/// Changes the update settings and returns the new values. The engine applies changes on its own thread and
/// publishes its snapshot a moment later, so the reply is computed from a local copy instead of re-reading it.
fn apply(engine: &Engine, f: impl Fn(&mut UpdateSettings) + Send + 'static) -> UpdateSettings {
    let mut u = engine.snapshot().settings.updates;
    f(&mut u);
    engine.update(move |s| f(&mut s.updates));
    u
}

/// Runs one check (blocking) and stores the outcome. Failures are silent: they only reach the log.
fn run_check(engine: &Engine) -> (Result<Report, update::UpdateError>, UpdateSettings) {
    let r = update::check_now();
    match &r {
        Ok(rep) => applog::info(format!("Update check: latest {}, update available: {}.", rep.latest.as_deref().unwrap_or("none"), rep.update_available)),
        Err(e) => applog::info(format!("Update check did not complete ({}).", e.code())),
    }
    let (now, stored) = (update::now_secs(), r.clone());
    let u = apply(engine, move |u| if u.check_enabled { update::record(u, now, &stored) });
    (r, u)
}

/// At startup: if the user turned the check on and the last attempt is over 24 h old, check on a background thread.
pub fn startup(app: &AppHandle) {
    if let Some(code) = selfupdate::take_marker() {
        applog::info(format!("The last update did not complete ({code})."));
        *FAILED.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
    }
    if !update::due(&app.state::<Engine>().snapshot().settings.updates, update::now_secs()) { return; }
    let app = app.clone();
    std::thread::spawn(move || {
        let (_, u) = run_check(&app.state::<Engine>());
        let _ = app.emit("update-changed", info_from(&u));
    });
}

#[tauri::command]
pub fn update_info(engine: State<Engine>) -> UpdateInfo { info(&engine) }

/// The Settings switch. Turning it on does not check by itself: the next startup (or "Check now") does.
#[tauri::command]
pub fn set_update_check(on: bool, engine: State<Engine>) -> UpdateInfo {
    applog::info(format!("Update check {} by the user.", if on { "turned ON" } else { "turned OFF" }));
    info_from(&apply(&engine, move |u| u.check_enabled = on))
}

/// Result of "Check now" for the interface (it translates `code`; `detail` is diagnostic only).
#[derive(Serialize)]
pub struct CheckReply {
    ok: bool,
    code: String,
    latest: Option<String>,
    update_available: bool,
    info: UpdateInfo,
}

/// "Check now": explicit user action, ignores the 24 h limit but still needs the switch to be on.
#[tauri::command]
pub async fn update_check_now(app: AppHandle) -> CheckReply {
    let a = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        let e = a.state::<Engine>();
        if !e.snapshot().settings.updates.check_enabled { return None; }
        Some(run_check(&e))
    }).await.ok().flatten();
    match r {
        Some((Ok(rep), u)) => CheckReply { ok: true, code: "ok".into(), latest: rep.latest, update_available: rep.update_available, info: info_from(&u) },
        Some((Err(e), u)) => CheckReply { ok: false, code: e.code().into(), latest: None, update_available: false, info: info_from(&u) },
        None => CheckReply { ok: false, code: "off".into(), latest: None, update_available: false, info: info(&app.state::<Engine>()) },
    }
}

/// "Not now" on the banner: remembers the dismissed version (a newer one shows the banner again).
#[tauri::command]
pub fn dismiss_update(engine: State<Engine>) -> UpdateInfo {
    *FAILED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    info_from(&apply(&engine, |u| u.dismissed = u.latest.clone()))
}

/// Result of "Update" for the interface (it translates `code`): `manual` | `off` | `busy` | `network` | `timeout` | `bad_hash`
/// | `bad_signature` | `failed`. On success the app exits by itself and nobody reads the reply.
#[derive(Serialize)]
pub struct InstallReply {
    ok: bool,
    code: String,
}

static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The banner's "Update" button. Only an explicit click reaches this (no CLI, MCP or control-channel equivalent, no
/// automatic call). Downloads and verifies the installer of the version the check found (never a version sent by the
/// interface), then quits the app through its normal exit path (Cloak off, HidHide restored) while a detached helper runs
/// the installer silently and starts the new version. Any failure leaves the current version running.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> InstallReply {
    let r = tauri::async_runtime::spawn_blocking(move || install_blocking(&app)).await.unwrap_or_else(|_| "failed".into());
    InstallReply { ok: false, code: r }
}

fn install_blocking(app: &AppHandle) -> String {
    use std::sync::atomic::Ordering;
    let engine = app.state::<Engine>();
    let u = engine.snapshot().settings.updates;
    let Some(n) = update::notice(&u, env!("CARGO_PKG_VERSION")) else { return "off".into() };
    let Some(v) = update::parse_version(&n.version) else { return "off".into() };
    if !selfupdate::can_self_update() { return "manual".into(); }
    if BUSY.swap(true, Ordering::SeqCst) { return "busy".into(); }
    let stage = |s: &'static str| { let _ = app.emit("update-progress", s); };
    let run = || -> Result<(), selfupdate::SelfError> {
        let dir = selfupdate::temp_dir().map_err(|e| selfupdate::SelfError::Io(e.to_string()))?;
        let prepared = selfupdate::prepare(v, &selfupdate::System, &dir, &stage);
        let p = match prepared { Ok(p) => p, Err(e) => { let _ = std::fs::remove_dir_all(&dir); return Err(e); } };
        stage("install");
        let exe = std::env::current_exe().map_err(|e| selfupdate::SelfError::Io(e.to_string()))?;
        let plan = selfupdate::helper_plan(std::process::id(), &p.installer, &p.sha256, &exe, &selfupdate::marker_path());
        if let Err(e) = selfupdate::spawn_helper(&plan) { let _ = std::fs::remove_dir_all(&dir); return Err(e); }
        Ok(())
    };
    match run() {
        Ok(()) => {
            applog::info(format!("Update to {v} confirmed by the user: the app quits so the installer can run."));
            stage("restart");
            app.exit(0); // normal exit path: Cloak off, HidHide restored; the helper waits for this process
            "restart".into()
        }
        Err(e) => {
            applog::info(format!("Update to {v} did not start ({}).", e.code()));
            BUSY.store(false, Ordering::SeqCst);
            e.code().into()
        }
    }
}
