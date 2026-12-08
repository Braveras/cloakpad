#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod control;
mod feedback;

use cloakpad_core::{
    applog, autostart,
    diag::{self, Check},
    engine::{DeviceView, Engine},
    lock::{self, InstanceLock},
    install, launch,
    output::OutputKind,
    procs,
    settings::{normalize_exe, Profile, Settings, Tuning},
};
mod library;
mod update;

use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, RunEvent, State, WindowEvent,
};

#[derive(Serialize)]
struct Device {
    id: String,
    name: String,
    family: &'static str,
    verified: bool,
    has_motion: bool,
    /// "usb" | "bluetooth" | "unknown"
    bus: &'static str,
}

impl From<&DeviceView> for Device {
    fn from(d: &DeviceView) -> Self {
        Self { id: d.id.clone(), name: d.name.clone(), family: d.family, verified: d.verified, has_motion: d.has_motion, bus: d.bus }
    }
}

#[derive(Serialize)]
struct Output {
    id: &'static str,
    name: &'static str,
    family: &'static str,
}

#[derive(Serialize)]
struct CalibDto {
    id: u32,
    state: &'static str,
    text: String,
}

#[derive(Serialize)]
struct RecoveryDto {
    ok: bool,
    text: String,
}

#[derive(Serialize)]
struct Status {
    hidhide_ok: bool,
    vigem_ok: bool,
    pad_connected: bool,
    /// Cloak is active right now (button or profile).
    enabled: bool,
    /// What the user asked for with the button.
    manual: bool,
    /// Active because of a game profile.
    auto: bool,
    profile: Option<String>,
    /// "Use the controller directly" profile that is pausing Cloak right now.
    paused_by: Option<String>,
    hidden: bool,
    virtual_connected: bool,
    xinput_slot: Option<u32>,
    hz: f32,
    message: String,
    crashed: bool,
    /// Canonical buttons pressed (by position): S, E, W, N, LB, RB, LT, RT, UP…
    pressed: Vec<&'static str>,
    left: [f32; 2],
    right: [f32; 2],
    /// Sticks and buttons of the physical controller, before the user's settings (to see drift).
    raw_left: [f32; 2],
    raw_right: [f32; 2],
    raw_pressed: Vec<&'static str>,
    /// Shift layer active (Shift button pressed).
    shift_active: bool,
    /// The controller in use supports rumble.
    rumble_supported: bool,
    calib: Option<CalibDto>,
    /// Gyroscope calibration (same format as `calib`).
    gyro_calib: Option<CalibDto>,
    /// Gyroscope (°/s, bias removed) and accelerometer (g) of the physical controller; zeros if there is no motion.
    gyro: [f32; 3],
    accel: [f32; 3],
    /// Gyroscope preview: resulting output, gate, ratchet and flick stick.
    gyro_out: GyroOutDto,
    /// The platform can move the mouse (gyroscope → mouse).
    mouse_supported: bool,
    /// Battery of the physical controller; absent if the model does not report it.
    battery: Option<cloakpad_core::pad::Battery>,
    /// Persistent unexpected-exit notice (dismissed with `dismiss_recovery`).
    recovery: Option<RecoveryDto>,
    input: Option<Device>,
    devices: Vec<Device>,
    output: Output,
    settings: Settings,
}

/// Gyroscope preview for the interface (`gyro::GyroInfo` with the stick normalized to -1..1).
#[derive(Serialize)]
struct GyroOutDto {
    active: bool,
    gate_open: bool,
    ratchet: bool,
    /// Contribution of the gyro (and flick stick) to the right stick, -1..1 (positive Y = up).
    stick: [f32; 2],
    /// Resulting mouse speed in pixels/s (x right, y down).
    mouse_rate: [f32; 2],
    flick_down: bool,
    flick_active: bool,
    /// Last flick stick angle detected (°, 0 = forward, + = right).
    flick_angle: Option<f32>,
}

impl From<cloakpad_core::gyro::GyroInfo> for GyroOutDto {
    fn from(i: cloakpad_core::gyro::GyroInfo) -> Self {
        Self {
            active: i.active, gate_open: i.gate_open, ratchet: i.ratchet, stick: norm(i.stick), mouse_rate: [i.mouse_rate.0, i.mouse_rate.1],
            flick_down: i.flick_down, flick_active: i.flick_active, flick_angle: i.flick_angle,
        }
    }
}

fn norm(v: (i16, i16)) -> [f32; 2] {
    [v.0 as f32 / 32768.0, v.1 as f32 / 32768.0]
}

#[tauri::command]
fn get_status(engine: State<Engine>) -> Status {
    let s = engine.snapshot();
    let (mut pressed, mut left, mut right) = (Vec::new(), [0.0, 0.0], [0.0, 0.0]);
    if let Some(st) = s.state {
        pressed = st.pressed_names();
        left = norm(st.left);
        right = norm(st.right);
    }
    let (mut raw_pressed, mut raw_left, mut raw_right) = (Vec::new(), [0.0, 0.0], [0.0, 0.0]);
    if let Some(st) = s.raw {
        raw_pressed = st.pressed_names();
        raw_left = norm(st.left);
        raw_right = norm(st.right);
    }
    Status {
        hidhide_ok: s.hidhide_ok,
        vigem_ok: s.vigem_ok,
        pad_connected: s.pad_connected,
        enabled: s.enabled,
        manual: s.manual,
        auto: s.auto,
        profile: s.profile,
        paused_by: s.paused_by,
        hidden: s.hidden,
        virtual_connected: s.virtual_connected,
        xinput_slot: s.xinput_slot,
        hz: s.hz,
        message: s.message,
        crashed: s.crashed,
        pressed,
        left,
        right,
        raw_left,
        raw_right,
        raw_pressed,
        shift_active: s.shift_active,
        rumble_supported: s.rumble_supported,
        calib: s.calib.map(|c| CalibDto { id: c.id, state: c.state, text: c.text }),
        gyro_calib: s.gyro_calib.map(|c| CalibDto { id: c.id, state: c.state, text: c.text }),
        gyro: s.motion.map_or([0.0; 3], |m| m.gyro),
        accel: s.motion.map_or([0.0; 3], |m| m.accel),
        gyro_out: GyroOutDto::from(s.gyro_info),
        mouse_supported: s.mouse_supported,
        battery: s.battery,
        recovery: s.recovery.map(|r| RecoveryDto { ok: r.ok, text: r.text }),
        input: s.input.as_ref().map(Device::from),
        devices: s.devices.iter().map(Device::from).collect(),
        output: Output { id: s.output.id(), name: s.output.name(), family: s.output.family().id() },
        settings: s.settings,
    }
}

#[tauri::command]
fn set_enabled(on: bool, engine: State<Engine>) {
    engine.set_manual(on);
}

#[tauri::command]
fn set_output(id: String, engine: State<Engine>) {
    if let Some(kind) = OutputKind::from_id(&id) {
        engine.update(move |s| s.output = kind.id().into());
    }
}

#[tauri::command]
fn select_device(id: Option<String>, engine: State<Engine>) {
    engine.select_device(id);
}

#[tauri::command]
fn recalibrate(engine: State<Engine>) {
    engine.recalibrate();
}

/// "Calibrate gyroscope": measures the bias at rest (the result arrives in `gyro_calib`).
#[tauri::command]
fn calibrate_gyro(engine: State<Engine>) {
    engine.calibrate_gyro();
}

/// Button and stick settings: the global ones, or a profile's own if its id is given.
#[tauri::command]
fn set_tuning(tuning: Tuning, profile_id: Option<String>, engine: State<Engine>) {
    engine.update(move |s| match profile_id {
        None => s.tuning = tuning,
        Some(id) => if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.tuning = Some(tuning) },
    });
}

/// The profile goes back to using the global settings.
#[tauri::command]
fn clear_profile_tuning(id: String, engine: State<Engine>) {
    engine.update(move |s| if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.tuning = None });
}

/// What is shared between computers: button settings, profiles and output (not the system preferences).
#[derive(Serialize, serde::Deserialize, Default)]
struct Shareable {
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    tuning: Option<Tuning>,
    #[serde(default)]
    profiles: Option<Vec<Profile>>,
}

#[tauri::command]
fn export_settings(engine: State<Engine>) -> Result<String, String> {
    let s = engine.snapshot().settings;
    serde_json::to_string_pretty(&Shareable { output: Some(s.output), tuning: Some(s.tuning), profiles: Some(s.profiles) }).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_settings(json: String, engine: State<Engine>) -> Result<usize, String> {
    let bom = char::from_u32(0xFEFF).unwrap_or(' ');
    let sh: Shareable = serde_json::from_str(json.trim().trim_start_matches(bom)).map_err(|e| format!("Invalid JSON: {e}"))?;
    if sh.output.is_none() && sh.tuning.is_none() && sh.profiles.is_none() {
        return Err("The text doesn’t look like a Cloakpad configuration (output, tuning and profiles are missing).".into());
    }
    // Count after sanitizing, same as it will be saved.
    let n = sh.profiles.as_ref().map_or(0, |p| {
        cloakpad_core::settings::Settings { profiles: p.clone(), ..Default::default() }.sanitized().profiles.len()
    });
    engine.update(move |s| apply_import(s, sh));
    Ok(n)
}

/// Applies an import. It only touches output, tuning and profiles: `control` and `updates` (network and local
/// control switches) can never be changed by pasted text.
fn apply_import(s: &mut cloakpad_core::settings::Settings, sh: Shareable) {
    if let Some(o) = sh.output { if !o.is_empty() { s.output = o; } }
    if let Some(t) = sh.tuning { s.tuning = t; }
    if let Some(p) = sh.profiles { s.profiles = p; } // `sanitized` fixes ids, executables and outputs
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloakpad_core::settings::Settings;

    #[test]
    fn import_cannot_turn_on_network_or_control() {
        let mut s = Settings::default();
        let json = r#"{"output":"ds4","updates":{"check_enabled":true},"control":{"enabled":true},"check_enabled":true}"#;
        let sh: Shareable = serde_json::from_str(json).unwrap();
        apply_import(&mut s, sh);
        assert_eq!(s.output, "ds4");
        assert!(!s.updates.check_enabled && !s.control.enabled);
        assert_eq!(s.updates, Default::default());
    }
}

/// Simple yes/no options.
#[tauri::command]
fn set_option(key: String, on: bool, engine: State<Engine>) {
    engine.update(move |s| match key.as_str() {
        "auto_enable_on_launch" => s.auto_enable_on_launch = on,
        "keep_in_tray_when_active" => s.keep_in_tray_when_active = on,
        "auto_center" => s.auto_center = on,
        "rumble_enabled" => s.rumble_enabled = on,
        _ => {}
    });
}

/// Strength of the rumble sent back to the physical controller (0–100 %; the engine clamps it).
#[tauri::command]
fn set_rumble_strength(value: u8, engine: State<Engine>) {
    engine.update(move |s| s.rumble_strength = value);
}

/// "Test rumble": vibrates the physical controller for 0.4 s. Returns the reason if it cannot.
#[tauri::command]
async fn test_rumble(engine: State<'_, Engine>) -> Result<(), String> {
    engine.test_rumble()
}

#[tauri::command]
fn add_profile(exe: String, name: Option<String>, engine: State<Engine>) {
    let Some(exe) = normalize_exe(&exe) else { return };
    engine.update(move |s| {
        if s.profiles.iter().any(|p| p.exe == exe) { return; }
        let n = s.profiles.iter().filter_map(|p| p.id.strip_prefix('p').and_then(|n| n.parse::<u32>().ok())).max().unwrap_or(0) + 1;
        let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
        s.profiles.push(Profile { id: format!("p{n}"), name, exe, ..Default::default() });
    });
}

#[tauri::command]
fn remove_profile(id: String, engine: State<Engine>) {
    engine.update(move |s| s.profiles.retain(|p| p.id != id));
}

#[tauri::command]
fn set_profile_enabled(id: String, on: bool, engine: State<Engine>) {
    engine.update(move |s| if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.enabled = on });
}

/// `output` = None → uses the global output.
#[tauri::command]
fn set_profile_output(id: String, output: Option<String>, engine: State<Engine>) {
    engine.update(move |s| if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.output = output });
}

/// "Use the controller directly (do not emulate)" for a profile.
#[tauri::command]
fn set_profile_passthrough(id: String, on: bool, engine: State<Engine>) {
    engine.update(move |s| if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.passthrough = on });
}

#[derive(Serialize)]
struct AppEntry {
    exe: String,
    title: String,
}

#[tauri::command]
fn list_apps(engine: State<Engine>) -> Vec<AppEntry> {
    let used: Vec<String> = engine.snapshot().settings.profiles.into_iter().map(|p| p.exe).collect();
    procs::visible_apps().into_iter().filter(|a| !used.contains(&a.exe)).map(|a| AppEntry { exe: a.exe, title: a.title }).collect()
}

#[tauri::command]
async fn diagnose(engine: State<'_, Engine>) -> Result<Vec<Check>, ()> {
    Ok(engine.diagnose())
}

#[tauri::command]
fn fix(what: String, engine: State<Engine>) {
    engine.fix(&what);
}

/// "Restore my controller": turns Cloak off and forces the HidHide restore. Returns the reason if it fails.
#[tauri::command]
async fn restore_now(engine: State<'_, Engine>) -> Result<String, String> {
    engine.restore_now()
}

#[tauri::command]
fn dismiss_recovery(engine: State<Engine>) {
    engine.dismiss_recovery();
}

/// Opens a download page from the closed list in `launch::ALLOWED_URLS`.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    launch::open_url(&url)
}

/// Result of "Install for me" for the interface (which translates `code`; `detail` is diagnostic only).
#[derive(Serialize)]
struct InstallReply {
    ok: bool,
    /// `ok` | `reboot` | `dry_run` | error code (`network`, `bad_signature`, `uac_cancelled`…)
    code: String,
    detail: String,
    ready: bool,
}

/// "Install for me": downloads the official HidHide/ViGEmBus installer, checks its signature and runs it with UAC.
/// The app's only network connection; only the wizard button starts it. With `CLOAKPAD_INSTALL_DRYRUN=1` in the
/// environment it does everything except run the installer (tests).
#[tauri::command]
async fn install_component(id: String, app: AppHandle) -> InstallReply {
    use tauri::Emitter;
    let Some(c) = install::Component::from_id(&id) else {
        return InstallReply { ok: false, code: "failed".into(), detail: "unknown component".into(), ready: false };
    };
    let dry = std::env::var("CLOAKPAD_INSTALL_DRYRUN").is_ok_and(|v| v == "1");
    let r = tauri::async_runtime::spawn_blocking(move || {
        install::install(c, dry, &|stage| { let _ = app.emit("install-progress", (c.id(), stage)); })
    }).await;
    match r {
        Ok(Ok(o)) => InstallReply { ok: true, code: o.status.into(), detail: o.tag, ready: o.ready },
        Ok(Err(e)) => InstallReply { ok: false, code: e.code().into(), detail: e.detail(), ready: false },
        Err(e) => InstallReply { ok: false, code: "failed".into(), detail: e.to_string(), ready: false },
    }
}

/// The NSIS installer leaves a marker next to the exe after a fresh interactive install; reading it consumes it.
/// The interface then runs the same "Install for me" flow for whatever is missing (nothing is downloaded before
/// the interface starts it, and Windows still asks for permission for each component).
#[tauri::command]
fn take_setup_flag() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(dir) = exe.parent() else { return false };
    std::fs::remove_file(dir.join(".install-missing")).is_ok()
}

/// Opens Windows "Game Controllers" to see the virtual controller without opening a game.
#[tauri::command]
fn open_game_controllers() -> Result<(), String> {
    launch::open_game_controllers()
}

/// The first-run wizard was finished or closed.
#[tauri::command]
fn set_onboarded(engine: State<Engine>) {
    engine.update(|s| s.onboarded = true);
}

#[tauri::command]
fn get_autostart() -> bool {
    autostart::is_enabled()
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<bool, String> {
    autostart::set_enabled(on)?;
    Ok(autostart::is_enabled())
}

/// With Cloak active, closing the window sends it to the tray instead of shutting down the virtual controller.
fn keep_in_tray(app: &AppHandle) -> bool {
    let s = app.state::<Engine>().snapshot();
    s.enabled && s.settings.keep_in_tray_when_active && !s.crashed
}

/// X button of the custom title bar (the system close goes through `on_window_event`).
#[tauri::command]
fn close_window(window: tauri::WebviewWindow, app: AppHandle) {
    if keep_in_tray(&app) { let _ = window.hide(); } else { app.exit(0); }
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// "On" for the user: active, or paused by a "direct controller" profile (still requested).
fn cloak_on(s: &cloakpad_core::engine::Snapshot) -> bool { s.enabled || s.paused_by.is_some() }

fn toggle_cloak(app: &AppHandle) {
    let engine = app.state::<Engine>();
    engine.set_manual(!cloak_on(&engine.snapshot()));
}

/// Tray entry "Restore my controller": on a thread, because it waits for the engine.
/// The result stays in the status message and the window is shown so it can be seen.
fn restore_from_tray(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = app.state::<Engine>().restore_now();
        show_window(&app);
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Cloakpad", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Turn Cloak on", true, None::<&str>)?;
    let restore = MenuItem::with_id(app, "restore", "Restore my controller", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &toggle, &restore, &PredefinedMenuItem::separator(app)?, &quit])?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("Cloakpad")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show_window(app),
            "toggle" => toggle_cloak(app),
            "restore" => restore_from_tray(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() { b = b.icon(icon.clone()); }
    b.build(app)?;

    // The menu text and tooltip follow the real state and the language chosen in the interface.
    app.manage(TrayItems { open, toggle, restore, quit });
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let s = app.state::<Engine>().snapshot();
            if last != Some(cloak_on(&s)) {
                last = Some(cloak_on(&s));
                refresh_tray(&app);
            }
        }
    });
    Ok(())
}

// ── tray localization ──
// The language is decided by the interface (Settings selector, stored in localStorage) and sent with
// `set_language` at startup and on change. Until then (and for any unknown language), English.
struct TrayItems {
    open: MenuItem<tauri::Wry>,
    toggle: MenuItem<tauri::Wry>,
    restore: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

static TRAY_LANG: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// (open, turn on, turn off, restore, quit, tooltip with Cloak active). Adding a language = one row here.
fn tray_labels(lang: &str) -> [&'static str; 6] {
    match lang {
        "es" => ["Abrir Cloakpad", "Activar Cloak", "Desactivar Cloak", "Restaurar mi mando", "Salir", "Cloakpad — Cloak activo"],
        "pt" => ["Abrir o Cloakpad", "Ativar o Cloak", "Desativar o Cloak", "Restaurar meu controle", "Sair", "Cloakpad — Cloak ativo"],
        "fr" => ["Ouvrir Cloakpad", "Activer Cloak", "Désactiver Cloak", "Restaurer ma manette", "Quitter", "Cloakpad — Cloak actif"],
        "de" => ["Cloakpad öffnen", "Cloak aktivieren", "Cloak deaktivieren", "Meinen Controller wiederherstellen", "Beenden", "Cloakpad — Cloak aktiv"],
        "it" => ["Apri Cloakpad", "Attiva Cloak", "Disattiva Cloak", "Ripristina il mio controller", "Esci", "Cloakpad — Cloak attivo"],
        "ja" => ["Cloakpad を開く", "Cloak をオンにする", "Cloak をオフにする", "コントローラーを元に戻す", "終了", "Cloakpad — Cloak オン"],
        "zh-Hans" => ["打开 Cloakpad", "开启 Cloak", "关闭 Cloak", "还原我的手柄", "退出", "Cloakpad — Cloak 已开启"],
        _ => ["Open Cloakpad", "Turn Cloak on", "Turn Cloak off", "Restore my controller", "Quit", "Cloakpad — Cloak on"],
    }
}

fn refresh_tray(app: &AppHandle) {
    let Some(items) = app.try_state::<TrayItems>() else { return };
    let lang = TRAY_LANG.lock().map(|l| l.clone()).unwrap_or_default();
    let l = tray_labels(&lang);
    let on = cloak_on(&app.state::<Engine>().snapshot());
    let _ = items.open.set_text(l[0]);
    let _ = items.toggle.set_text(if on { l[2] } else { l[1] });
    let _ = items.restore.set_text(l[3]);
    let _ = items.quit.set_text(l[4]);
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_tooltip(Some(if on { l[5] } else { "Cloakpad" }));
    }
}

/// The interface reports its language (at startup and on change) to translate the tray menu.
#[tauri::command]
fn set_language(lang: String, app: AppHandle) {
    if let Ok(mut l) = TRAY_LANG.lock() { *l = lang; }
    refresh_tray(&app);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Diagnostic probe process (copy of this exe launched from %TEMP%): opens no window.
    if args.first().map(String::as_str) == Some("--probe-visible") {
        std::process::exit(diag::probe_main(args.get(1).map(String::as_str).unwrap_or("")));
    }
    let minimized = args.iter().any(|a| a == "--minimized");

    // Single instance: the second one only brings the first to the front. Checked BEFORE creating the
    // engine, which restores/modifies HidHide.
    let Some(_lock) = InstanceLock::acquire() else {
        // An automatic start (--minimized) must not bring up the window of the instance in the tray.
        if !minimized { lock::focus_primary(); }
        return;
    };

    // Local log (no network) and unexpected-exit report: see docs/FEEDBACK-AND-PRIVACY.md.
    applog::init();
    applog::install_panic_hook(env!("CARGO_PKG_VERSION"));
    applog::begin_session(env!("CARGO_PKG_VERSION"));
    applog::info(format!(
        "Cloakpad {} started · {} · {}{}",
        env!("CARGO_PKG_VERSION"), cloakpad_core::report::os_description(), if cfg!(debug_assertions) { "debug build" } else { "release build" },
        if minimized { " · --minimized" } else { "" }
    ));

    tauri::Builder::default()
        .manage(Engine::start())
        .manage(control::ControlHost::default())
        .invoke_handler(tauri::generate_handler![
            get_status, set_enabled, set_output, select_device, recalibrate, calibrate_gyro, set_tuning, clear_profile_tuning, export_settings,
            import_settings, set_option, set_rumble_strength, test_rumble,
            add_profile, remove_profile, set_profile_enabled, set_profile_output, set_profile_passthrough, list_apps, diagnose, fix,
            get_autostart, set_autostart, close_window, restore_now, dismiss_recovery, open_url, install_component, take_setup_flag, open_game_controllers, set_onboarded,
            set_language, feedback::feedback_state, feedback::feedback_prepare, feedback::open_logs_folder,
            library::library_list, library::library_import, library::library_suggest, library::library_pref, library::share_profile, library::share_preview, library::share_import,
            control::control_info, control::set_control_enabled,
            update::update_info, update::set_update_check, update::update_check_now, update::dismiss_update, update::update_install
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if keep_in_tray(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            // On Linux, tray-icon loads libayatana-appindicator at runtime and panics if it is missing:
            // it is caught so we carry on without a tray (never happens on Windows).
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| setup_tray(app.handle()))) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => eprintln!("Could not create the tray icon: {e}"),
                Err(_) => eprintln!("Could not create the tray icon (on Linux install libayatana-appindicator3)."),
            }
            // Without a tray we cannot start hidden: nobody could open the window.
            let has_tray = app.handle().tray_by_id("main").is_some();
            if !(minimized && has_tray) { show_window(app.handle()); }
            // Local control (CLI/MCP) only if the user switched it on in an earlier session.
            control::start_if_enabled(app.handle());
            // Optional update check (off by default; at most once per 24 h).
            update::startup(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // On exit: close the local control channel and stop the engine, which restores the HidHide lists.
                app.state::<control::ControlHost>().stop();
                app.state::<Engine>().shutdown();
                lock::clear_pid_file();
                applog::end_session();
            }
        });
}
