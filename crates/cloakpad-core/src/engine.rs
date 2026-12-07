//! Engine: one thread that detects controllers, reads the chosen one and, according to the policy (user button +
//! per-game profiles), hides it with HidHide and emits the virtual controller. Publishes a `Snapshot`.
//!
//! Everything that touches the hider (HidHide on Windows, which only allows one open handle) lives in this
//! thread, and the UI talks to it over a channel, so there are no locks that can be poisoned.
use crate::{
    applog, cloak,
    devices::{self, DeviceInfo, Input},
    diag::{self, Check},
    output::OutputKind,
    pad::{Battery, Motion, PadState},
    platform::{self, HideGuard, Hider, VirtualGamepad, VirtualPad, HIDER_NAME},
    policy::Policy,
    procs,
    rumble::{self, RumbleDriver, Vibration},
    settings::Settings,
    tuning::{self, TuningState},
};
use hidapi::HidApi;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Description of a physical controller for the UI.
#[derive(Clone, Debug)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub family: &'static str,
    pub verified: bool,
    /// The controller provides motion (gyroscope + accelerometer).
    pub has_motion: bool,
    /// Connection: "usb" | "bluetooth" | "unknown".
    pub bus: &'static str,
}

impl From<&DeviceInfo> for DeviceView {
    fn from(d: &DeviceInfo) -> Self {
        Self { id: d.id.clone(), name: d.name.clone(), vid: d.vid, pid: d.pid, family: d.model.family().id(), verified: d.model.verified(), has_motion: d.model.has_motion(), bus: d.bus.id() }
    }
}

/// State of the last recalibration, so the UI can give feedback.
#[derive(Clone, Debug)]
pub struct Calib {
    /// Counter: changes on every recalibration (the UI uses it to show a new notice).
    pub id: u32,
    /// "running" | "done" | "warn" | "na" | "error"
    pub state: &'static str,
    pub text: String,
}

/// Persistent notice: the previous session ended without restoring HidHide (unexpected close).
/// It stays until the user dismisses it.
#[derive(Clone, Debug)]
pub struct Recovery {
    /// `true` = the controller has been restored; `false` = it failed and retrying continues.
    pub ok: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    /// The mechanism that hides the controller is available (HidHide on Windows, evdev on Linux).
    /// The field name is kept for compatibility with the UI.
    pub hidhide_ok: bool,
    /// The mechanism that creates the virtual controller is available (ViGEmBus on Windows, uinput on Linux).
    pub vigem_ok: bool,
    pub pad_connected: bool,
    /// Cloak is active now (through the button or a profile).
    pub enabled: bool,
    /// What the user asked for with the button (may differ from `enabled` because of profiles).
    pub manual: bool,
    /// Active thanks to a profile, not the button.
    pub auto: bool,
    pub profile: Option<String>,
    /// "Use the controller directly" profile that has Cloak paused (see `policy::Decision::paused_by`).
    pub paused_by: Option<String>,
    pub hidden: bool,
    pub virtual_connected: bool,
    pub xinput_slot: Option<u32>,
    /// What games see (after remapping and tuning).
    pub state: Option<PadState>,
    /// What the physical controller delivers (already normalised, without user tuning).
    pub raw: Option<PadState>,
    pub calib: Option<Calib>,
    /// Battery of the physical controller (if the model reports it and it has been read).
    pub battery: Option<Battery>,
    /// Latest motion of the physical controller (gyroscope in °/s without bias, accelerometer in g), if the model has it.
    pub motion: Option<Motion>,
    /// State of the last gyroscope calibration (same format as `calib`).
    pub gyro_calib: Option<Calib>,
    /// Live gyroscope preview: resulting output, gate, ratchet and flick stick (`gyro::GyroInfo`).
    pub gyro_info: crate::gyro::GyroInfo,
    /// The platform can move the mouse (gyroscope → mouse).
    pub mouse_supported: bool,
    /// Restoration after an unexpected close, waiting for the user to dismiss it.
    pub recovery: Option<Recovery>,
    pub hz: f32,
    pub message: String,
    /// The engine thread died from an internal error: the application must be restarted.
    pub crashed: bool,
    /// The Shift layer is active (the configured Shift button is pressed).
    pub shift_active: bool,
    /// The input controller in use supports rumble (and the game's rumble can be sent back to it).
    pub rumble_supported: bool,
    /// Input controller in use.
    pub input: Option<DeviceView>,
    /// All detected controllers (to choose from).
    pub devices: Vec<DeviceView>,
    pub output: OutputKind,
    pub settings: Settings,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            hidhide_ok: false, vigem_ok: false, pad_connected: false, enabled: false, manual: false, auto: false,
            profile: None, paused_by: None, hidden: false, virtual_connected: false, xinput_slot: None, state: None, raw: None, calib: None, battery: None, motion: None, gyro_calib: None, gyro_info: Default::default(), mouse_supported: platform::mouse_supported(), recovery: None, hz: 0.0,
            shift_active: false, rumble_supported: false,
            message: String::new(), crashed: false, input: None, devices: vec![], output: OutputKind::Xbox360,
            settings: Settings::default(),
        }
    }
}

type Update = Box<dyn FnOnce(&mut Settings) + Send>;

enum Cmd {
    Manual(bool),
    Update(Update),
    Select(Option<String>),
    Recalibrate,
    /// Measures the gyroscope bias with the controller at rest.
    CalibrateGyro,
    Diagnose(mpsc::Sender<Vec<Check>>),
    Fix(String),
    /// Turns Cloak off and forces the restoration of HidHide from the backup.
    RestoreNow(mpsc::Sender<Result<String, String>>),
    DismissRecovery,
    /// Rumbles the physical controller for 0.4 s (verifies that the report is sent) and replies with the result.
    TestRumble(mpsc::Sender<Result<(), String>>),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

struct Shared {
    snap: Mutex<Snapshot>,
    quit: std::sync::atomic::AtomicBool,
}

pub struct Engine {
    shared: Arc<Shared>,
    tx: Mutex<mpsc::Sender<Cmd>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    /// Starts the engine. The caller must have acquired the `InstanceLock` first: this engine
    /// restores/modifies HidHide and two engines at once would step on each other.
    pub fn start() -> Self {
        let (mut settings, warn) = Settings::load();
        settings = settings.sanitized();
        let mut msg = warn.unwrap_or_default();
        if !msg.is_empty() { applog::warn(format!("Settings: {msg}")); }
        applog::info(format!(
            "Settings loaded: output {}, {} profile(s), rumble {}, gyroscope {:?}",
            settings.output, settings.profiles.len(), settings.rumble_enabled, settings.tuning.gyro.mode
        ));
        let mut recovery = None;
        // If a previous session died without restoring HidHide, fix that before anything else.
        if cloak::has_pending_backup() {
            let (r, ok) = match cloak::restore() {
                Ok(()) => ("HidHide settings from a previous session were restored.".to_string(), true),
                Err(e) => (format!("Couldn’t restore HidHide from a previous session: {e}"), false),
            };
            if ok { applog::warn(format!("Restore at startup: {r}")); } else { applog::error(format!("Restore at startup: {r}")); }
            recovery = Some(Recovery {
                ok,
                text: if ok { "Cloakpad closed unexpectedly last time; your controller has been restored.".into() }
                      else { "Cloakpad closed unexpectedly last time and your controller couldn’t be restored yet; it will retry automatically.".into() },
            });
            msg = if msg.is_empty() { r } else { format!("{msg} {r}") };
        }
        let shared = Arc::new(Shared {
            snap: Mutex::new(Snapshot { message: msg, recovery, settings: settings.clone(), output: output_of(&settings.output), ..Default::default() }),
            quit: Default::default(),
        });
        let (tx, rx) = mpsc::channel();
        let s = shared.clone();
        let thread = std::thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| worker(&s, rx, settings)));
            if r.is_err() {
                applog::error("The engine thread ended with an internal error (panic); the notice is shown in the UI.");
                // Unwinding dropped the emulation and the guard: HidHide is already restored.
                let mut sn = lock(&s.snap);
                sn.crashed = true;
                sn.enabled = false;
                sn.hidden = false;
                sn.virtual_connected = false;
                sn.pad_connected = false;
                sn.message = "Internal error: the engine stopped (your physical controller is visible again). Restart Cloakpad.".into();
            }
        });
        Self { shared, tx: Mutex::new(tx), thread: Mutex::new(Some(thread)) }
    }

    fn send(&self, c: Cmd) { let _ = lock(&self.tx).send(c); }

    pub fn snapshot(&self) -> Snapshot { lock(&self.shared.snap).clone() }
    /// The user's main button.
    pub fn set_manual(&self, on: bool) { self.send(Cmd::Manual(on)); }
    /// Changes settings atomically inside the engine (they are sanitised and saved).
    pub fn update(&self, f: impl FnOnce(&mut Settings) + Send + 'static) { self.send(Cmd::Update(Box::new(f))); }
    /// Chooses the input controller by its id; `None` = automatic.
    pub fn select_device(&self, id: Option<String>) { self.send(Cmd::Select(id)); }
    pub fn recalibrate(&self) { self.send(Cmd::Recalibrate); }
    /// "Calibrate gyroscope": the state goes to `Snapshot::gyro_calib`. Blocks the engine for ~0.8 s.
    pub fn calibrate_gyro(&self) { self.send(Cmd::CalibrateGyro); }
    pub fn fix(&self, what: &str) { self.send(Cmd::Fix(what.to_string())); }
    /// The user dismisses the "unexpected close" notice.
    pub fn dismiss_recovery(&self) { self.send(Cmd::DismissRecovery); }

    /// "Test rumble": rumbles the physical controller for 0.4 s and stops by itself. Returns the reason if it cannot.
    pub fn test_rumble(&self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.send(Cmd::TestRumble(tx));
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| Err("The engine didn’t respond in time.".into()))
    }

    /// "Restore my controller": turns Cloak off (drops the virtual controller) and forces the restoration of the
    /// HidHide lists from the backup. Runs in the engine thread (the only owner of HidHide).
    pub fn restore_now(&self) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        self.send(Cmd::RestoreNow(tx));
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| Err("The engine didn’t respond in time.".into()))
    }

    /// Runs the diagnostics in the engine thread. Blocks for up to 15 s.
    pub fn diagnose(&self) -> Vec<Check> {
        let (tx, rx) = mpsc::channel();
        self.send(Cmd::Diagnose(tx));
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| {
            vec![Check { level: diag::Level::Error, title: "Diagnostics".into(), detail: "The engine didn’t respond in time.".into(), fix: None }]
        })
    }

    /// Stops the thread and waits for it to restore HidHide. Idempotent.
    pub fn shutdown(&self) {
        self.shared.quit.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(t) = lock(&self.thread).take() {
            let _ = t.join();
            applog::info("Engine stopped (HidHide restored).");
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) { self.shutdown(); }
}

/// "DualSense 054C:0CE6 (usb)": model, VID:PID and connection (without machine identifiers).
fn describe_device(d: &DeviceInfo) -> String {
    format!("{} {:04X}:{:04X} ({}, model {})", d.name, d.vid, d.pid, d.bus.id(), d.model.id())
}

/// Logs the controllers that appear or disappear compared with last time.
fn log_device_changes(devices: &[DeviceInfo], logged: &mut Vec<String>) {
    let now: Vec<String> = devices.iter().map(describe_device).collect();
    for d in &now { if !logged.contains(d) { applog::info(format!("Controller detected: {d}")); } }
    for d in logged.iter() { if !now.contains(d) { applog::info(format!("Controller no longer detected: {d}")); } }
    *logged = now;
}

fn output_of(id: &str) -> OutputKind { OutputKind::from_id(id).unwrap_or(OutputKind::Xbox360) }

/// Which controller to use: the one chosen by id; if absent, one of the same model as the preferred; otherwise the first.
pub fn pick_device<'a>(devices: &'a [DeviceInfo], sel: Option<&str>, pref_model: Option<&str>) -> Option<&'a DeviceInfo> {
    sel.and_then(|id| devices.iter().find(|d| d.id == id))
        .or_else(|| pref_model.and_then(|m| devices.iter().find(|d| d.model.id() == m)))
        .or_else(|| devices.first())
}

/// Everything that exists only while emulating. When dropped: the virtual controller is unplugged and,
/// because of field order, the HidHide lists are restored afterwards.
struct Emulation {
    vpad: VirtualPad,
    kind: OutputKind,
    slot: Option<u32>,
    /// Rumble the games request from the virtual controller (if the backend/output reports it).
    vib_rx: Option<std::sync::mpsc::Receiver<Vibration>>,
    _guard: HideGuard,
}

impl Drop for Emulation {
    fn drop(&mut self) { self.vpad.unplug(); }
}

fn start_emulation(dev: &DeviceInfo, kind: OutputKind) -> Result<Emulation, String> {
    // Before hiding anything: if the virtual controller is not available (ViGEmBus / uinput), hiding the
    // physical one would just leave the user without a controller.
    platform::virtual_check()?;
    let guard = HideGuard::hide_all(&dev.all_ids).map_err(|e| format!("Couldn’t hide the controller with {HIDER_NAME}: {e}"))?;
    let mut vpad = VirtualPad::plug(kind)?;
    let slot = vpad.xinput_slot();
    let vib_rx = vpad.vibration();
    Ok(Emulation { vpad, kind, slot, vib_rx, _guard: guard })
}

/// PlayStation rumble (DualShock 4 / DualSense): not verified on hardware, disabled.
const EXPERIMENTAL_PS_RUMBLE: bool = false;
/// Duration and strength (before applying the setting) of "Test rumble".
const TEST_RUMBLE_MS: u64 = 400;
const TEST_RUMBLE: Vibration = Vibration { large: 255, small: 200 };

/// Turns off the physical controller's rumble (always, even if it was already recorded as off). Errors are ignored:
/// if the controller is gone, there is nothing to turn off.
fn silence(pad: &Option<Input>, drv: &mut Option<RumbleDriver>, now_ms: u64) {
    if let (Some(p), Some(d)) = (pad, drv) { let _ = p.send_report(&d.off(now_ms)); }
}

fn test_rumble(pad: &Option<Input>, drv: &mut Option<RumbleDriver>, s: &Settings, now_ms: u64) -> Result<(), String> {
    let Some(p) = pad else { return Err("No controller is connected.".into()) };
    let Some(d) = drv else { return Err("This controller doesn’t support vibration yet.".into()) };
    if !s.rumble_enabled { return Err("Vibration is turned off in the settings.".into()); }
    if s.rumble_strength == 0 { return Err("Vibration strength is at 0 %.".into()); }
    let rep = d.force(now_ms, rumble::scale(TEST_RUMBLE, s.rumble_strength));
    p.send_report(&rep).map_err(|e| format!("Couldn’t send the vibration to the controller: {e}"))
}

const SCAN_FAST: Duration = Duration::from_secs(1);
const SCAN_SLOW: Duration = Duration::from_secs(2);
const RETRY_AFTER_FAIL: Duration = Duration::from_secs(10);
const POLICY_EVERY: Duration = Duration::from_millis(500);

fn worker(sh: &Shared, rx: mpsc::Receiver<Cmd>, mut settings: Settings) {
    use std::sync::atomic::Ordering;
    let say = |m: String| lock(&sh.snap).message = m;
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            applog::error(format!("Couldn’t start controller (HID) access: {e}"));
            let mut sn = lock(&sh.snap);
            sn.crashed = true;
            sn.message = format!("Couldn’t start controller (HID) access: {e}. Restart Cloakpad.");
            return;
        }
    };
    let t0 = Instant::now();
    let mut policy = Policy::new(settings.auto_enable_on_launch);
    let mut decision = policy.tick(0, &Default::default(), &settings);
    let mut last_policy: Option<Instant> = None;
    let mut pad: Option<Input> = None;
    let mut cur: Option<DeviceInfo> = None;
    let mut emu: Option<Emulation> = None;
    // When Cloak turns off, other programs may renumber the visible pad (extra LEDs): put "player 1" back a bit later.
    let mut led_fix: Vec<Instant> = Vec::new();
    let mut devices: Vec<DeviceInfo> = Vec::new();
    let mut last_scan: Option<Instant> = None; // None = scan now
    let (mut win_start, mut win_count) = (Instant::now(), 0u32);
    let mut failed_at: Option<Instant> = None;
    let mut restore_at: Option<Instant> = None;
    let mut calib_id = 0u32;
    let mut gyro_calib_id = 0u32;
    let mut motion_sample: Option<Motion> = None;
    let mut gyro_view = crate::gyro::GyroInfo::default();
    let mut raw_sample: Option<PadState> = None;
    let mut sel: Option<String> = None;
    let (mut want_prev, mut out_prev) = (false, decision.output.clone());
    let mut running_cache = std::collections::HashSet::new();
    let (mut hidhide_ok, mut vigem_ok) = (false, false);
    let mut rdrv: Option<RumbleDriver> = None;
    let mut game_vib = Vibration::OFF;
    let mut test_until: Option<u64> = None;
    let mut tstate = TuningState::default();
    let (mut emu_prev, mut shift_now, mut rumble_failed) = (false, false, false);
    // State already logged (only changes are written, never one line per cycle).
    let mut logged_devs: Vec<String> = Vec::new();
    let mut logged_drivers: Option<(bool, bool)> = None;
    let mut logged_emu: Option<(OutputKind, String)> = None;
    let mut last_start_err = String::new();

    while !sh.quit.load(Ordering::SeqCst) {
        // 1. Commands from the UI.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Manual(on) => { policy.set_manual(on); last_policy = None; } // reflect it now, not in 500 ms
                Cmd::Update(f) => {
                    let device_model = settings.device_model.clone();
                    let auto_before = settings.auto_center;
                    f(&mut settings);
                    settings.device_model = device_model; // managed by the engine
                    settings = settings.sanitized();
                    if let Err(e) = settings.save() {
                        applog::error(format!("Could not save the settings: {e}"));
                        say(format!("Couldn’t save settings: {e}"));
                    }
                    if settings.auto_center != auto_before {
                        // measuring the centre takes 0.5 s: don't let the virtual controller keep the last frame
                        if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); }
                        if let Some(p) = pad.as_mut() { p.set_auto_center(settings.auto_center); }
                    }
                    last_policy = None; // re-evaluate now
                }
                Cmd::Select(id) => {
                    settings.device_model = id.as_ref().and_then(|i| devices.iter().find(|d| &d.id == i)).map(|d| d.model.id().to_string());
                    let _ = settings.save();
                    sel = id;
                    silence(&pad, &mut rdrv, t0.elapsed().as_millis() as u64);
                    emu = None;
                    pad = None;
                    rdrv = None;
                    cur = None;
                    last_scan = None;
                }
                Cmd::TestRumble(tx) => {
                    let now = t0.elapsed().as_millis() as u64;
                    let r = test_rumble(&pad, &mut rdrv, &settings, now);
                    if r.is_ok() { test_until = Some(now + TEST_RUMBLE_MS); }
                    let _ = tx.send(r);
                }
                Cmd::Recalibrate => {
                    calib_id += 1;
                    let set = |state: &'static str, text: String| lock(&sh.snap).calib = Some(Calib { id: calib_id, state, text });
                    match pad.as_mut() {
                        None => set("error", "No controller is connected.".into()),
                        Some(p) => {
                            set("running", "Calibrating… don’t touch the sticks (0.5 s).".into());
                            if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); }
                            match p.recalibrate() {
                                Some(r) if r.left_ok && r.right_ok => set("done", r.describe()),
                                Some(r) => { applog::warn(format!("Doubtful stick calibration: {}", r.describe())); set("warn", r.describe()) }
                                None => set("na", "This controller doesn’t need calibration.".into()),
                            }
                        }
                    }
                }
                Cmd::CalibrateGyro => {
                    use crate::switch::GyroCalOutcome as O;
                    gyro_calib_id += 1;
                    let set = |state: &'static str, text: String| lock(&sh.snap).gyro_calib = Some(Calib { id: gyro_calib_id, state, text });
                    match pad.as_mut() {
                        None => set("error", "No controller is connected.".into()),
                        Some(p) => {
                            set("running", "Calibrating gyroscope… keep the controller still on a table (0.8 s).".into());
                            if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); }
                            match p.calibrate_gyro() {
                                Some(O::Done { bias, noise, .. }) => {
                                    let n = noise.iter().cloned().fold(0.0f32, f32::max);
                                    set("done", format!("Gyroscope calibrated: bias ({:.2}, {:.2}, {:.2}) °/s, noise {:.2} °/s.", bias[0], bias[1], bias[2], n));
                                }
                                Some(O::NoData { .. }) => { applog::error("Gyroscope calibration failed: no motion readings arrived."); set("error", "No motion readings arrived from the controller.".into()) }
                                Some(O::Moved { .. }) => {
                                    applog::warn("Gyroscope calibration failed: the controller moved; the previous bias is kept.");
                                    set("warn", "The controller moved during gyroscope calibration; the previous bias is kept. Keep it still on a table and try again.".into())
                                }
                                None => set("na", "This controller has no compatible gyroscope.".into()),
                            }
                        }
                    }
                }
                Cmd::Diagnose(tx) => {
                    if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); } // no stuck buttons during the test
                    let facts = diag::Facts {
                        hider_ok: if emu.is_some() { None } else { Some(platform::hider_ready()) },
                        virtual_ok: platform::virtual_ready(),
                        pending_backup: cloak::has_pending_backup(),
                        emulating: emu.as_ref().and_then(|_| cur.as_ref().map(|c| (c.vid, c.pid))),
                        pad_connected: pad.is_some(),
                        running: procs::running_exes(),
                    };
                    let _ = tx.send(diag::run(&facts));
                }
                Cmd::RestoreNow(tx) => {
                    // First Cloak is turned off (also against a profile that keeps it active) and the
                    // emulation is dropped, which already restores on its own; then whatever remains is forced.
                    policy.set_manual(false);
                    decision = policy.tick(t0.elapsed().as_millis() as u64, &running_cache, &settings);
                    last_policy = None;
                    let had_emu = emu.take().is_some();
                    let r = match cloak::restore_forced(3, Duration::from_millis(400)) {
                        Ok(true) | Ok(false) if had_emu && !cloak::has_pending_backup() =>
                            Ok(format!("Done: Cloak was turned off, {HIDER_NAME} was restored and your physical controller is visible again.")),
                        Ok(true) => Ok(format!("Done: {HIDER_NAME} settings were restored and your physical controller is visible again.")),
                        Ok(false) => Ok(format!("Done: Cloak is off and nothing was pending in {HIDER_NAME}; your physical controller is visible.")),
                        Err(e) => Err(format!("Couldn’t restore {HIDER_NAME}: {e}. Check that {HIDER_NAME} is installed and restart your PC if you just installed it.")),
                    };
                    match &r {
                        Ok(m) => applog::info(format!("Restore my controller: {m}")),
                        Err(m) => applog::error(format!("Restore my controller: {m}")),
                    }
                    if r.is_ok() {
                        if let Some(rc) = lock(&sh.snap).recovery.as_mut() { rc.ok = true; }
                    }
                    say(match &r { Ok(m) | Err(m) => m.clone() });
                    let _ = tx.send(r);
                }
                Cmd::DismissRecovery => lock(&sh.snap).recovery = None,
                Cmd::Fix(what) => {
                    if what == "restore" && emu.is_none() {
                        say(match cloak::restore() {
                            Ok(()) => { applog::info("Diagnostics → Fix: HidHide configuration restored."); "HidHide settings restored.".into() }
                            Err(e) => { applog::error(format!("Diagnostics → Fix: could not restore HidHide: {e}")); format!("Couldn’t restore HidHide: {e}") }
                        });
                    }
                }
            }
        }

        // 2. Policy: should Cloak be active, with which output and settings?
        if last_policy.is_none_or(|t| t.elapsed() >= POLICY_EVERY) {
            last_policy = Some(Instant::now());
            if !settings.profiles.is_empty() { running_cache = procs::running_exes(); } else { running_cache.clear(); }
            decision = policy.tick(t0.elapsed().as_millis() as u64, &running_cache, &settings);
        }
        let want = decision.active;
        let out_kind = output_of(&decision.output);
        if want != want_prev || decision.output != out_prev { failed_at = None; }
        want_prev = want;
        out_prev = decision.output.clone();

        // 3. Scan: every second with no controller open; every 2 s (only refreshing the list) with a controller and no emulation.
        let period = if pad.is_none() { SCAN_FAST } else { SCAN_SLOW };
        if emu.is_none() && last_scan.is_none_or(|t| t.elapsed() > period) {
            last_scan = Some(Instant::now());
            let _ = api.refresh_devices();
            devices = devices::list(&api);
            log_device_changes(&devices, &mut logged_devs);
            if pad.is_none() {
                let pick = pick_device(&devices, sel.as_deref(), settings.device_model.as_deref()).cloned();
                if let Some(d) = pick {
                    match Input::open(&api, &d, settings.auto_center) {
                        Ok(p) => {
                            applog::info(format!("Controller opened for reading: {}", describe_device(&d)));
                            rdrv = RumbleDriver::new(d.model, EXPERIMENTAL_PS_RUMBLE); pad = Some(p); cur = Some(d);
                        }
                        Err(e) => {
                            applog::error(format!("Could not open {}: {e}", describe_device(&d)));
                            say(format!("Couldn’t open {}: {e}", d.model.name()))
                        }
                    }
                }
            }
            hidhide_ok = platform::hider_ready();
            vigem_ok = platform::virtual_ready();
            if logged_drivers != Some((hidhide_ok, vigem_ok)) {
                logged_drivers = Some((hidhide_ok, vigem_ok));
                let st = |b: bool| if b { "available" } else { "NOT available" };
                let line = format!("Components: {} {}, virtual controller {}", HIDER_NAME, st(hidhide_ok), st(vigem_ok));
                if hidhide_ok && vigem_ok { applog::info(line); } else { applog::warn(line); }
            }
        }

        // 4. Enable / disable / change output.
        if let Some(c) = cur.clone().filter(|_| pad.is_some()) {
            if emu.as_ref().is_some_and(|e| e.kind != out_kind) { emu = None; }
            let retry_ok = failed_at.is_none_or(|t| t.elapsed() >= RETRY_AFTER_FAIL);
            if want && emu.is_none() && retry_ok {
                match start_emulation(&c, out_kind) {
                    Ok(e) => {
                        failed_at = None;
                        last_start_err.clear();
                        emu = Some(e);
                        say(match &decision.profile {
                            Some(p) => format!("Profile “{p}”: emulating {} from {}.", out_kind.name(), c.name),
                            None => format!("Emulating {} from {}.", out_kind.name(), c.name),
                        });
                    }
                    Err(m) => {
                        failed_at = Some(Instant::now());
                        if m != last_start_err { applog::error(format!("Could not enable Cloak: {m}")); last_start_err = m.clone(); }
                        say(m);
                    }
                }
            } else if !want && emu.is_some() {
                emu = None;
                led_fix = vec![Instant::now() + Duration::from_millis(1500), Instant::now() + Duration::from_secs(5)];
                say("Emulation stopped; physical controller visible again.".into());
            }
        } else if emu.is_some() {
            emu = None; // without an input controller there is nothing to emulate
        }

        // 4b. If a HidHide restore failed when dropping the emulation, the backup is still on disk:
        // retry until it succeeds (otherwise the physical controller would stay hidden forever).
        if emu.is_none() && cloak::has_pending_backup() && restore_at.is_none_or(|t| t.elapsed() >= RETRY_AFTER_FAIL) {
            restore_at = Some(Instant::now());
            match cloak::restore() {
                Ok(()) => {
                    applog::info("HidHide restore retry: succeeded.");
                    if let Some(rc) = lock(&sh.snap).recovery.as_mut() {
                        rc.ok = true;
                        rc.text = "Cloakpad closed unexpectedly last time; your controller has been restored.".into();
                    }
                    say("HidHide restored: your physical controller is visible again.".into())
                }
                Err(e) => { applog::error(format!("Could not restore HidHide (will retry): {e}")); say(format!("Couldn’t restore HidHide (will retry): {e}")) }
            }
        }

        // The turbo state (toggles, phases) starts clean every time the emulation is enabled or disabled.
        if emu.is_some() != emu_prev { emu_prev = emu.is_some(); tstate = TuningState::default(); }

        if let Some(due) = led_fix.first().copied() {
            if Instant::now() >= due {
                led_fix.remove(0);
                if emu.is_none() { if let Some(p) = pad.as_ref() { p.reassert_player_light(); } }
            }
        }

        // 5. Read a sample, apply the button settings and forward it.
        let (mut lost, mut sample) = (false, None);
        if let Some(p) = &pad {
            match p.poll() {
                Ok(Some(st)) => {
                    // the "raw" the UI sees uses logical positions (after swapping sticks),
                    // so it matches the per-stick settings (deadzone, inversion)
                    let mut raw = st;
                    if decision.tuning.swap_sticks { std::mem::swap(&mut raw.left, &mut raw.right); }
                    raw_sample = Some(raw);
                    // motion from the report (if the controller has an IMU): to the gyroscope module and the UI
                    let motion = p.take_motion();
                    if motion.is_some() { motion_sample = motion; }
                    let ap = tuning::apply_motion(st, &decision.tuning, t0.elapsed().as_millis() as u64, &mut tstate, motion.as_ref(), emu.is_some() && platform::mouse_supported());
                    // gyroscope → mouse: only with Cloak active (without it the settings are not applied to anything)
                    if emu.is_some() && ap.mouse != (0, 0) { platform::mouse_move(ap.mouse.0, ap.mouse.1); }
                    gyro_view = ap.gyro;
                    let st = ap.state;
                    shift_now = ap.shift;
                    sample = Some(st);
                    win_count += 1;
                    if let Some(e) = emu.as_mut() { e.vpad.update(&st); }
                }
                Ok(None) => {}
                Err(e) => { applog::warn(format!("Controller read error: {e}")); lost = true }
            }
        } else {
            std::thread::sleep(Duration::from_millis(50));
        }
        // 5b. Rumble: the game's (or the test's) towards the physical controller, ≤ 60 reports/s, and always off
        // when it should not be on (the game stops, Cloak is disabled, the controller is lost or the app closes).
        let now = t0.elapsed().as_millis() as u64;
        match emu.as_ref() {
            None => game_vib = Vibration::OFF,
            Some(e) => if let Some(rx) = &e.vib_rx { while let Ok(v) = rx.try_recv() { game_vib = v; } },
        }
        if test_until.is_some_and(|u| now >= u) { test_until = None; }
        if !lost {
            let want_vib = rumble::target(emu.is_some(), settings.rumble_enabled, settings.rumble_strength, game_vib, test_until.map(|_| TEST_RUMBLE));
            if let (Some(p), Some(d)) = (&pad, &mut rdrv) {
                if let Some(rep) = d.step(now, want_vib) {
                    match p.send_report(&rep) {
                        Ok(()) => rumble_failed = false,
                        // warn once per streak of failures, not on every report
                        Err(e) if !rumble_failed => { rumble_failed = true; applog::warn(format!("Error writing rumble to the controller: {e}")); say(format!("Couldn’t send the vibration to the controller: {e}")); }
                        Err(_) => {}
                    }
                }
            }
        }
        if lost {
            silence(&pad, &mut rdrv, now);
            emu = None;
            pad = None;
            rdrv = None;
            shift_now = false;
            if let Some(c) = cur.take() { applog::info(format!("Controller disconnected or unreadable: {}", describe_device(&c))); }
            last_scan = None;
            say("Controller disconnected.".into());
        }

        // 5c. Log of Cloak enabled / disabled (transitions only).
        let emu_now = emu.as_ref().map(|e| (e.kind, cur.as_ref().map(describe_device).unwrap_or_default()));
        if emu_now != logged_emu {
            match (&emu_now, &logged_emu) {
                (Some((k, d)), _) => applog::info(format!(
                    "Cloak enabled: emulating {} from {}{}", k.name(), d,
                    decision.profile.as_deref().map(|p| format!(" · profile {}", applog::proc_tag(p))).unwrap_or_default()
                )),
                (None, Some(_)) => applog::info("Cloak disabled: physical controller visible again."),
                (None, None) => {}
            }
            logged_emu = emu_now;
        }

        // 6. Publish.
        let elapsed = win_start.elapsed();
        let mut s = lock(&sh.snap);
        s.enabled = want;
        s.manual = policy.manual();
        s.auto = decision.auto;
        s.profile = decision.profile.clone();
        s.paused_by = decision.paused_by.clone();
        s.output = out_kind;
        s.pad_connected = pad.is_some();
        s.battery = pad.as_ref().and_then(|p| p.battery());
        s.motion = if pad.is_some() { motion_sample } else { None };
        s.gyro_info = if pad.is_some() { gyro_view } else { Default::default() };
        s.hidden = emu.is_some();
        s.virtual_connected = emu.is_some();
        s.xinput_slot = emu.as_ref().and_then(|e| e.slot);
        s.shift_active = pad.is_some() && shift_now;
        s.rumble_supported = rdrv.is_some();
        s.input = cur.as_ref().map(DeviceView::from);
        s.devices = devices.iter().map(DeviceView::from).collect();
        s.settings = settings.clone();
        if emu.is_some() { s.hidhide_ok = true; s.vigem_ok = true; } else { s.hidhide_ok = hidhide_ok; s.vigem_ok = vigem_ok; }
        if let Some(st) = sample { s.state = Some(st); s.raw = raw_sample; }
        if pad.is_none() { s.state = None; s.raw = None; s.hz = 0.0; motion_sample = None; }
        if elapsed >= Duration::from_secs(1) {
            s.hz = win_count as f32 / elapsed.as_secs_f32();
            win_start = Instant::now();
            win_count = 0;
        }
    }
    silence(&pad, &mut rdrv, t0.elapsed().as_millis() as u64); // the controller must not keep rumbling on close
    drop(emu); // restores HidHide on exit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::PadModel;
    use std::ffi::CString;

    fn dev(id: &str, model: PadModel) -> DeviceInfo {
        DeviceInfo { id: id.into(), model, name: model.name().into(), vid: 0, pid: 0, path: CString::new("x").unwrap(), bus: crate::pad::Bus::Usb, all_ids: vec![id.into()] }
    }

    #[test]
    fn controller_choice() {
        let ds = vec![dev("A", PadModel::DualShock4), dev("B", PadModel::SwitchPro), dev("C", PadModel::SwitchPro)];
        // by id
        assert_eq!(pick_device(&ds, Some("C"), None).unwrap().id, "C");
        // id that no longer exists → same model as the preferred
        assert_eq!(pick_device(&ds, Some("Z"), Some("switchpro")).unwrap().id, "B");
        // no preferences → the first
        assert_eq!(pick_device(&ds, None, None).unwrap().id, "A");
        // preferred model absent → the first
        assert_eq!(pick_device(&ds, None, Some("dualsense")).unwrap().id, "A");
        assert!(pick_device(&[], Some("A"), Some("ds4")).is_none());
    }
}
