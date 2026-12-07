//! Persistent settings (JSON in `settings.json` inside the platform's settings folder).
//! Atomic writes; if the file is corrupt it is set aside and the defaults are used.
use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}};

/// Button and stick settings applied before the virtual pad is emitted.
/// Response curve of a stick after the deadzone.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    /// 1:1.
    #[default]
    Linear,
    /// Less sensitive near the center (finer precision).
    Soft,
    /// More sensitive near the center (reacts sooner).
    Sharp,
}

/// Valid output names for remapping (plus "NONE" = disable the button).
pub fn valid_button(name: &str) -> bool {
    name == "NONE" || crate::pad::btn::NAMES.iter().any(|(n, _)| *n == name)
}

/// Turbo mode.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TurboMode {
    /// Presses and releases while the button is held.
    #[default]
    Hold,
    /// One tap leaves the button in turbo until the next tap.
    Toggle,
}

/// What the gyroscope does.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroMode {
    /// Does nothing.
    #[default]
    Off,
    /// Added to the right stick (aiming in shooters).
    Stick,
    /// Moves the mouse (only where the platform supports it; see `platform::mouse_supported`).
    Mouse,
}

/// How the controller is held: which rotations count as "looking sideways".
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroAxes {
    /// Turn the controller flat (yaw) + raise/lower the nose (pitch).
    #[default]
    Turn,
    /// Tilt the controller left/right (roll) + raise/lower the nose (pitch).
    Tilt,
}

/// How the gyro activation button is used.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroGate {
    /// The gyro acts only while the button is held.
    #[default]
    Hold,
    /// The gyro always acts, except while the button is held.
    Disable,
}

/// The units in which the gyroscope sensitivity is expressed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroUnits {
    /// Legacy (from earlier versions): `sensitivity` is a multiplier with no physical reference
    /// (stick: 1.0 = 100 °/s at full tilt; mouse: 4 px/degree). Assigned to files that carry no `units`.
    Legacy,
    /// "One full game turn = `turn_deg` degrees of wrist rotation" (default for new profiles).
    #[default]
    Turn,
    /// Classic "real world" calibration: game degrees = real degrees × `real_world` × `sensitivity`.
    Real,
}

fn legacy_units() -> GyroUnits { GyroUnits::Legacy }

pub const GYRO_TURN_DEG_DEFAULT: f32 = 180.0;
pub const GYRO_TURN_DEG_MIN: f32 = 20.0;
pub const GYRO_TURN_DEG_MAX: f32 = 1440.0;
pub const GYRO_REAL_DEFAULT: f32 = 1.0;
pub const GYRO_REAL_MIN: f32 = 0.1;
pub const GYRO_REAL_MAX: f32 = 10.0;
pub const GYRO_STICK_DPS_DEFAULT: f32 = 180.0;
pub const GYRO_STICK_DPS_MIN: f32 = 20.0;
pub const GYRO_STICK_DPS_MAX: f32 = 2000.0;
pub const GYRO_PX360_DEFAULT: f32 = 8000.0;
pub const GYRO_PX360_MIN: f32 = 200.0;
pub const GYRO_PX360_MAX: f32 = 200_000.0;
pub const GYRO_WINDOW_MAX: u8 = 100;
pub const GYRO_SMOOTH_THR_DEFAULT: f32 = 30.0;
pub const GYRO_SMOOTH_THR_MAX: f32 = 300.0;
pub const GYRO_ACCEL_MAX: f32 = 4.0;
pub const GYRO_ACCEL_SPEED_DEFAULT: f32 = 150.0;
pub const GYRO_ACCEL_SPEED_MIN: f32 = 20.0;
pub const GYRO_ACCEL_SPEED_MAX: f32 = 600.0;
pub const GYRO_FLICK_THR_DEFAULT: u8 = 90;
pub const GYRO_FLICK_THR_MIN: u8 = 50;
pub const GYRO_FLICK_TIME_DEFAULT: u16 = 100;
pub const GYRO_FLICK_TIME_MIN: u16 = 20;
pub const GYRO_FLICK_TIME_MAX: u16 = 500;
pub const GYRO_FLICK_SMOOTH_MAX: u16 = 300;

pub const GYRO_SENS_DEFAULT: f32 = 1.0;
pub const GYRO_SENS_MIN: f32 = 0.1;
pub const GYRO_SENS_MAX: f32 = 10.0;
pub const GYRO_DZ_DEFAULT: f32 = 2.0;
pub const GYRO_DZ_MAX: f32 = 20.0;
pub const GYRO_LIMIT_MIN: u8 = 10;

/// Gyroscope settings (inside `Tuning`, so also per profile). See `gyro.rs`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GyroTuning {
    pub mode: GyroMode,
    pub axes: GyroAxes,
    /// Sensitivity (0.1–10). Stick: 1.0 = a turn rate of 100 °/s takes the stick to full tilt.
    /// Mouse: 1.0 = 4 px per degree turned.
    pub sensitivity: f32,
    /// Anti-jitter threshold in °/s (0–20): below it there is no movement; above it the output is rescaled without a jump.
    pub deadzone: f32,
    /// Smoothing in % (0–100): 0 = no filter; 100 = 150 ms time constant.
    pub smoothing: u8,
    /// Inverts horizontal turning (left/right).
    pub invert_x: bool,
    /// Inverts vertical turning (up/down).
    pub invert_y: bool,
    /// Cap on what the gyro can add to the stick, in % of travel (10–100).
    pub limit: u8,
    /// Canonical activation button (`None` = the gyro always acts).
    pub button: Option<String>,
    pub gate: GyroGate,

    // ── advanced gyro (everything has a default: old files load without these fields) ──
    /// Sensitivity units. An old file without this field is interpreted as `Legacy`.
    #[serde(default = "legacy_units")]
    pub units: GyroUnits,
    /// `Turn`: degrees of wrist rotation for a full (360°) game turn.
    pub turn_deg: f32,
    /// `Real`: real calibration factor (1.0 = the controller turns the view 1:1). Multiplied by `sensitivity`.
    pub real_world: f32,
    /// Stick output (`Turn`/`Real`): in-game camera turn rate with the stick at full tilt (°/s).
    pub stick_turn_dps: f32,
    /// Mouse output (`Turn`/`Real`): mouse pixels that make a full turn in the game.
    pub mouse_px_360: f32,
    /// "Ratchet" button: while held, the gyro is paused (like lifting the mouse).
    pub ratchet_button: Option<String>,
    /// Short-window smoothing (ms, 0 = off): average of the latest samples.
    pub smooth_window_ms: u8,
    /// Above this speed (°/s) window smoothing is disabled (no latency on fast turns); 0 = always.
    pub smooth_threshold: f32,
    /// Speed-based acceleration: maximum extra gain (0 = no acceleration; 1 = up to double).
    pub accel: f32,
    /// Speed (controller °/s) at which the full extra gain is reached.
    pub accel_speed: f32,
    /// Flick stick: the physical right stick sets a direction and the view snaps to it.
    pub flick: bool,
    /// Flick stick: stick threshold (% of travel) above which the direction is detected.
    pub flick_threshold: u8,
    /// Flick stick: duration of the initial turn (ms).
    pub flick_time_ms: u16,
    /// Flick stick: smoothing (ms) of the turn when moving the stick while held.
    pub flick_smooth_ms: u16,
}

impl Default for GyroTuning {
    fn default() -> Self {
        Self {
            mode: GyroMode::Off, axes: GyroAxes::Turn, sensitivity: GYRO_SENS_DEFAULT, deadzone: GYRO_DZ_DEFAULT,
            smoothing: 0, invert_x: false, invert_y: false, limit: 100, button: None, gate: GyroGate::Hold,
            units: GyroUnits::Turn, turn_deg: GYRO_TURN_DEG_DEFAULT, real_world: GYRO_REAL_DEFAULT,
            stick_turn_dps: GYRO_STICK_DPS_DEFAULT, mouse_px_360: GYRO_PX360_DEFAULT, ratchet_button: None,
            smooth_window_ms: 0, smooth_threshold: GYRO_SMOOTH_THR_DEFAULT, accel: 0.0, accel_speed: GYRO_ACCEL_SPEED_DEFAULT,
            flick: false, flick_threshold: GYRO_FLICK_THR_DEFAULT, flick_time_ms: GYRO_FLICK_TIME_DEFAULT, flick_smooth_ms: 0,
        }
    }
}

impl GyroTuning {
    pub fn sanitized(mut self) -> Self {
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        self.sensitivity = fin(self.sensitivity, GYRO_SENS_DEFAULT).clamp(GYRO_SENS_MIN, GYRO_SENS_MAX);
        self.deadzone = fin(self.deadzone, GYRO_DZ_DEFAULT).clamp(0.0, GYRO_DZ_MAX);
        self.smoothing = self.smoothing.min(100);
        self.limit = self.limit.clamp(GYRO_LIMIT_MIN, 100);
        if self.button.as_deref().is_some_and(|b| !real_button(b)) { self.button = None; }
        if self.ratchet_button.as_deref().is_some_and(|b| !real_button(b)) { self.ratchet_button = None; }
        self.turn_deg = fin(self.turn_deg, GYRO_TURN_DEG_DEFAULT).clamp(GYRO_TURN_DEG_MIN, GYRO_TURN_DEG_MAX);
        self.real_world = fin(self.real_world, GYRO_REAL_DEFAULT).clamp(GYRO_REAL_MIN, GYRO_REAL_MAX);
        self.stick_turn_dps = fin(self.stick_turn_dps, GYRO_STICK_DPS_DEFAULT).clamp(GYRO_STICK_DPS_MIN, GYRO_STICK_DPS_MAX);
        self.mouse_px_360 = fin(self.mouse_px_360, GYRO_PX360_DEFAULT).clamp(GYRO_PX360_MIN, GYRO_PX360_MAX);
        self.smooth_window_ms = self.smooth_window_ms.min(GYRO_WINDOW_MAX);
        self.smooth_threshold = fin(self.smooth_threshold, GYRO_SMOOTH_THR_DEFAULT).clamp(0.0, GYRO_SMOOTH_THR_MAX);
        self.accel = fin(self.accel, 0.0).clamp(0.0, GYRO_ACCEL_MAX);
        self.accel_speed = fin(self.accel_speed, GYRO_ACCEL_SPEED_DEFAULT).clamp(GYRO_ACCEL_SPEED_MIN, GYRO_ACCEL_SPEED_MAX);
        self.flick_threshold = self.flick_threshold.clamp(GYRO_FLICK_THR_MIN, 100);
        self.flick_time_ms = self.flick_time_ms.clamp(GYRO_FLICK_TIME_MIN, GYRO_FLICK_TIME_MAX);
        self.flick_smooth_ms = self.flick_smooth_ms.min(GYRO_FLICK_SMOOTH_MAX);
        self
    }
}

pub const TURBO_HZ_DEFAULT: u8 = 10;
pub const TURBO_HZ_MIN: u8 = 1;
pub const TURBO_HZ_MAX: u8 = 30;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Tuning {
    /// Swaps South↔East (A↔B).
    pub swap_ab: bool,
    /// Swaps West↔North (X↔Y).
    pub swap_xy: bool,
    /// Swaps left and right sticks (and their clicks).
    pub swap_sticks: bool,
    /// Swaps triggers (LT/RT) and bumpers (LB/RB).
    pub swap_triggers_bumpers: bool,
    /// Radial deadzone in percent (0–30).
    pub deadzone_left: u8,
    pub deadzone_right: u8,
    /// Outer deadzone in percent (0–20): the stick reaches maximum before reaching the physical limit.
    pub outer_left: u8,
    pub outer_right: u8,
    pub curve_left: Curve,
    pub curve_right: Curve,
    pub invert_lx: bool,
    pub invert_ly: bool,
    pub invert_rx: bool,
    pub invert_ry: bool,
    /// Remap input button → output button (canonical names from `pad::btn::NAMES`;
    /// "NONE" disables the button). Anything not listed passes through unchanged.
    pub remap: std::collections::BTreeMap<String, String>,
    /// Modifier button (canonical name; `None` = no Shift layer). While held it is not sent
    /// to games and the remap becomes `shift_remap`.
    pub shift_button: Option<String>,
    /// Second remap map, active while the Shift button is held (same rules as `remap`).
    pub shift_remap: std::collections::BTreeMap<String, String>,
    /// Buttons (OUTPUT, after remapping) with turbo.
    pub turbo_buttons: std::collections::BTreeSet<String>,
    /// Turbo presses per second (1–30).
    pub turbo_hz: u8,
    pub turbo_mode: TurboMode,
    /// Gyroscope (controllers with an IMU).
    pub gyro: GyroTuning,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            swap_ab: false, swap_xy: false, swap_sticks: false, swap_triggers_bumpers: false,
            deadzone_left: 0, deadzone_right: 0, outer_left: 0, outer_right: 0,
            curve_left: Curve::Linear, curve_right: Curve::Linear,
            invert_lx: false, invert_ly: false, invert_rx: false, invert_ry: false,
            remap: Default::default(), shift_button: None, shift_remap: Default::default(),
            turbo_buttons: Default::default(), turbo_hz: TURBO_HZ_DEFAULT, turbo_mode: TurboMode::Hold,
            gyro: GyroTuning::default(),
        }
    }
}

/// Real canonical button name (not "NONE").
pub fn real_button(name: &str) -> bool { name != "NONE" && valid_button(name) }

fn clean_map(m: &mut std::collections::BTreeMap<String, String>) {
    m.retain(|k, v| valid_button(k) && k != "NONE" && valid_button(v) && k != v);
}

impl Tuning {
    pub fn sanitized(mut self) -> Self {
        self.deadzone_left = self.deadzone_left.min(30);
        self.deadzone_right = self.deadzone_right.min(30);
        self.outer_left = self.outer_left.min(20);
        self.outer_right = self.outer_right.min(20);
        clean_map(&mut self.remap);
        clean_map(&mut self.shift_remap);
        if self.shift_button.as_deref().is_some_and(|b| !real_button(b)) { self.shift_button = None; }
        self.turbo_buttons.retain(|b| real_button(b));
        self.turbo_hz = self.turbo_hz.clamp(TURBO_HZ_MIN, TURBO_HZ_MAX);
        self.gyro = self.gyro.sanitized();
        self
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Executable name in lowercase, e.g. "eldenring.exe".
    pub exe: String,
    pub enabled: bool,
    /// "xbox360" | "ds4"; `None` = use the global output.
    pub output: Option<String>,
    /// `None` = use the global settings.
    pub tuning: Option<Tuning>,
    /// "Use the controller directly": while the game runs, Cloak neither hides nor emulates anything (the game
    /// talks to the physical controller: native gyro and HD rumble). See `policy.rs`.
    pub passthrough: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self { id: String::new(), name: String::new(), exe: String::new(), enabled: true, output: None, tuning: None, passthrough: false }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// Global output: "xbox360" | "ds4".
    pub output: String,
    /// Model of the last chosen controller (preferred on reconnect even if the USB port changes).
    pub device_model: Option<String>,
    /// Enable Cloak automatically when Cloakpad opens.
    pub auto_enable_on_launch: bool,
    /// If Cloak is active, closing the window leaves it in the tray instead of quitting.
    pub keep_in_tray_when_active: bool,
    /// Measure the stick centers when the controller opens (compensates resting drift). If
    /// disabled, the theoretical center is used and the drift shows (and is fixed with the deadzone).
    pub auto_center: bool,
    /// The first-run wizard has already been shown (or closed). Settings saved before
    /// this field existed count as "already saw the wizard" (see `load_from`).
    pub onboarded: bool,
    /// Forward the game's rumble to the physical controller (if the model supports it).
    pub rumble_enabled: bool,
    /// Strength of that rumble, 0..=100 %.
    pub rumble_strength: u8,
    /// Warn (with the window visible) when a game from the profile library is detected that has no profile of its own.
    pub library_suggestions: bool,
    /// Library ids for which the user chose "Don't ask again".
    pub library_ignored: Vec<String>,
    pub tuning: Tuning,
    pub profiles: Vec<Profile>,
    /// Local control channel (named pipe) used by the CLI and MCP server. Off by default; see `crate::control`.
    pub control: ControlSettings,
    /// Optional "new version available" check; off by default. See `crate::update`.
    pub updates: UpdateSettings,
}

/// Settings of the local control channel (`crate::control`). Deliberately NOT part of the shareable export
/// (`export_settings` / `import_settings`), so a pasted configuration can never switch it on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ControlSettings {
    /// Let other programs running as the same Windows user (CLI, MCP server, AI agents) control Cloakpad
    /// through the named pipe `cloakpad-control-<user>`. Default: `false`.
    pub enabled: bool,
}

/// Settings of the optional update check (`crate::update`). Like `control`, deliberately NOT part of the shareable
/// export, so a pasted configuration can never switch it on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct UpdateSettings {
    /// Ask GitHub, at most once per 24 h at startup, whether a newer release exists. Default: `false`.
    pub check_enabled: bool,
    /// Unix time (seconds) of the last attempt, successful or not. 0 = never.
    pub last_check: u64,
    /// Newest release found by the last successful check (`X.Y.Z`), or empty.
    pub latest: String,
    /// The newest release is flagged as a pre-release on GitHub.
    pub latest_prerelease: bool,
    /// Version (`X.Y.Z`) whose notice the user dismissed.
    pub dismissed: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            output: "xbox360".into(),
            device_model: None,
            auto_enable_on_launch: false,
            keep_in_tray_when_active: true,
            auto_center: true,
            onboarded: false,
            rumble_enabled: true,
            rumble_strength: 100,
            library_suggestions: true,
            library_ignored: vec![],
            tuning: Tuning::default(),
            profiles: vec![],
            control: ControlSettings::default(),
            updates: UpdateSettings::default(),
        }
    }
}

/// Normalizes an executable name for comparison: file name only, lowercase,
/// with ".exe". Returns `None` if it ends up empty or is not a valid name.
pub fn normalize_exe(input: &str) -> Option<String> {
    let name = input.trim().trim_matches('"').rsplit(['/', '\u{5c}']).next()?.trim().to_lowercase();
    if name.is_empty() || name == ".exe" { return None; }
    if name.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c)) { return None; }
    Some(if name.ends_with(".exe") { name } else { format!("{name}.exe") })
}

/// Settings folder: `%APPDATA%\cloakpad` on Windows, `~/.config/cloakpad` (XDG) on Linux.
pub fn dir() -> PathBuf { crate::platform::config_dir() }

impl Settings {
    pub fn path() -> PathBuf { dir().join("settings.json") }

    /// Validates and fixes whatever is needed (out-of-range values, unknown outputs, duplicates).
    pub fn sanitized(mut self) -> Self {
        if crate::output::OutputKind::from_id(&self.output).is_none() { self.output = "xbox360".into(); }
        self.tuning = self.tuning.sanitized();
        self.rumble_strength = self.rumble_strength.min(100);
        self.library_ignored.retain(|i| !i.is_empty() && i.len() <= 64);
        self.library_ignored.sort();
        self.library_ignored.dedup();
        self.library_ignored.truncate(500);
        for v in [&mut self.updates.latest, &mut self.updates.dismissed] {
            if crate::update::parse_version(v).is_none() { v.clear(); }
        }
        let mut seen = std::collections::HashSet::new();
        self.profiles.retain_mut(|p| {
            let Some(exe) = normalize_exe(&p.exe) else { return false };
            p.exe = exe;
            if p.output.as_deref().is_some_and(|o| crate::output::OutputKind::from_id(o).is_none()) { p.output = None; }
            p.tuning = p.tuning.take().map(Tuning::sanitized);
            if p.passthrough { p.output = None; p.tuning = None; } // without emulation there is no output or settings
            if p.name.trim().is_empty() { p.name = p.exe.trim_end_matches(".exe").to_string(); }
            // empty or duplicate id: regenerate it instead of discarding the profile
            if p.id.is_empty() || seen.contains(&p.id) {
                let mut n = seen.len() + 1;
                while seen.contains(&format!("p{n}")) { n += 1; }
                p.id = format!("p{n}");
            }
            seen.insert(p.id.clone());
            true
        });
        // an executable can only be in one profile
        let mut exes = std::collections::HashSet::new();
        self.profiles.retain(|p| exes.insert(p.exe.clone()));
        self
    }

    pub fn load() -> (Self, Option<String>) { Self::load_from(&Self::path()) }

    /// Reads the settings file WITHOUT side effects (unlike [`Settings::load`], a corrupt file is not moved
    /// aside). A missing file gives the defaults. Used by the read-only CLI commands.
    pub fn read_only() -> Result<Self, String> {
        let text = match fs::read_to_string(Self::path()) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("cannot read settings: {e}")),
        };
        serde_json::from_str::<Settings>(text.trim_start_matches('\u{feff}')).map(Settings::sanitized).map_err(|e| format!("settings file is not valid: {e}"))
    }

    pub fn load_from(path: &Path) -> (Self, Option<String>) {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), None),
            // the file exists: this is a user who already used Cloakpad, so the wizard is not needed
            Err(e) => return (Self { onboarded: true, ..Self::default() }, Some(format!("Couldn’t read settings: {e}"))),
        };
        // Windows editors (Notepad, PowerShell 5) may add a BOM mark at the start.
        let text = text.trim_start_matches('\u{feff}');
        match serde_json::from_str::<Settings>(text) {
            Ok(mut s) => {
                // File predates this field → existing user: do not show the wizard.
                let has_field = serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| v.get("onboarded").is_some());
                if !has_field { s.onboarded = true; }
                (s.sanitized(), None)
            }
            Err(e) => {
                // Set the bad file aside so it is neither lost nor fails again.
                let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let bad = path.with_extension(format!("bad-{ts}.json"));
                let _ = fs::rename(path, &bad);
                (Self { onboarded: true, ..Self::default() }, Some(format!("Settings were corrupted ({e}); a backup was saved and defaults are being used.")))
            }
        }
    }

    pub fn save(&self) -> io::Result<()> { self.save_to(&Self::path()) }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(d) = path.parent() { fs::create_dir_all(d)?; }
        let tmp = path.with_extension("json.tmp");
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp)?;
            f.write_all(serde_json::to_string_pretty(self).map_err(io::Error::other)?.as_bytes())?;
            f.sync_all()?; // without this a power cut could leave an empty file after the rename
        }
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gyro_defaults_and_sanitizing() {
        // an old JSON without "gyro" loads with the gyro disabled
        let t: Tuning = serde_json::from_str("{}").unwrap();
        assert_eq!(t.gyro, GyroTuning::default());
        assert_eq!(t.gyro.mode, GyroMode::Off);
        let bad = GyroTuning { sensitivity: f32::NAN, deadzone: 99.0, smoothing: 250, limit: 0, button: Some("XX".into()), ..Default::default() };
        let c = Tuning { gyro: bad, ..Default::default() }.sanitized().gyro;
        assert_eq!((c.sensitivity, c.deadzone, c.smoothing, c.limit, c.button), (GYRO_SENS_DEFAULT, GYRO_DZ_MAX, 100, GYRO_LIMIT_MIN, None));
        let far = GyroTuning { sensitivity: 1e9, button: Some("LB".into()), ..Default::default() }.sanitized();
        assert_eq!((far.sensitivity, far.button.as_deref()), (GYRO_SENS_MAX, Some("LB")));
        // JSON round trip
        let g = GyroTuning { mode: GyroMode::Mouse, axes: GyroAxes::Tilt, gate: GyroGate::Disable, ..Default::default() };
        let back: GyroTuning = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cloakpad-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn duplicate_ids_are_regenerated_without_losing_profiles() {
        let p = |id: &str, exe: &str| Profile { id: id.into(), exe: exe.into(), ..Default::default() };
        let s = Settings { profiles: vec![p("", "a.exe"), p("p1", "b.exe"), p("p1", "c.exe")], ..Default::default() }.sanitized();
        assert_eq!(s.profiles.len(), 3);
        let ids: std::collections::HashSet<_> = s.profiles.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn exe_normalized() {
        assert_eq!(normalize_exe("EldenRing.exe").as_deref(), Some("eldenring.exe"));
        assert_eq!(normalize_exe("  eldenring ").as_deref(), Some("eldenring.exe"));
        assert_eq!(normalize_exe("\"C:/Games/My Game/Game.EXE\"").as_deref(), Some("game.exe"));
        assert_eq!(normalize_exe(&format!("C:{b}Games{b}x.exe", b = '\u{5c}')).as_deref(), Some("x.exe"));
        assert_eq!(normalize_exe(""), None);
        assert_eq!(normalize_exe("   "), None);
        assert_eq!(normalize_exe(".exe"), None);
        assert_eq!(normalize_exe("a|b"), None);
    }

    #[test]
    fn round_trip() {
        let d = tmpdir("rt");
        let p = d.join("s.json");
        let mut s = Settings::default();
        s.output = "ds4".into();
        s.tuning.swap_ab = true;
        s.tuning.deadzone_left = 12;
        s.profiles.push(Profile { id: "a".into(), name: "Game".into(), exe: "game.exe".into(), ..Default::default() });
        s.save_to(&p).unwrap();
        let (l, warn) = Settings::load_from(&p);
        assert!(warn.is_none());
        assert_eq!(l, s);
        assert!(!d.join("s.json.tmp").exists(), "the temp file must not remain");
    }

    #[test]
    fn missing_file_gives_defaults_without_warning() {
        let d = tmpdir("nf");
        let (s, warn) = Settings::load_from(&d.join("missing.json"));
        assert_eq!(s, Settings::default());
        assert!(warn.is_none());
    }

    #[test]
    fn wizard_only_for_fresh_installs() {
        let d = tmpdir("onb");
        // no file: fresh install → wizard
        assert!(!Settings::load_from(&d.join("none.json")).0.onboarded);
        // earlier file without the field: existing user → no wizard
        let p = d.join("old.json");
        fs::write(&p, r#"{"output":"ds4"}"#).unwrap();
        assert!(Settings::load_from(&p).0.onboarded);
        // the explicit field is respected
        let p2 = d.join("new.json");
        fs::write(&p2, r#"{"onboarded":false}"#).unwrap();
        assert!(!Settings::load_from(&p2).0.onboarded);
        // saved and reloaded: preserved
        let mut s = Settings::default();
        s.onboarded = true;
        s.save_to(&p2).unwrap();
        assert!(Settings::load_from(&p2).0.onboarded);
    }

    #[test]
    fn corrupt_file_is_set_aside() {
        let d = tmpdir("bad");
        let p = d.join("s.json");
        fs::write(&p, "{ this is not json").unwrap();
        let (s, warn) = Settings::load_from(&p);
        assert_eq!(s, Settings { onboarded: true, ..Settings::default() });
        assert!(warn.is_some());
        assert!(fs::read_dir(&d).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("s.bad-")));
        assert!(!p.exists());
    }

    #[test]
    fn tolerates_utf8_bom() {
        let d = tmpdir("bom");
        let p = d.join("s.json");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(br#"{"output":"ds4"}"#);
        fs::write(&p, bytes).unwrap();
        let (s, warn) = Settings::load_from(&p);
        assert!(warn.is_none());
        assert_eq!(s.output, "ds4");
    }

    #[test]
    fn unknown_and_missing_fields_do_not_break() {
        let d = tmpdir("fwd");
        let p = d.join("s.json");
        fs::write(&p, r#"{"output":"ds4","future":123,"profiles":[{"exe":"Game"}]}"#).unwrap();
        let (s, warn) = Settings::load_from(&p);
        assert!(warn.is_none());
        assert_eq!(s.output, "ds4");
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profiles[0].exe, "game.exe");
        assert!(s.profiles[0].enabled);
        assert!(s.keep_in_tray_when_active); // default
    }

    #[test]
    fn rumble_default_and_sanitized() {
        let d = Settings::default();
        assert!(d.rumble_enabled);
        assert_eq!(d.rumble_strength, 100);
        // an old file without the fields gets the defaults (enabled, 100 %)
        let (l, _) = Settings::load_from(&{
            let p = tmpdir("rumble").join("s.json");
            fs::write(&p, r#"{"output":"ds4"}"#).unwrap();
            p
        });
        assert!(l.rumble_enabled && l.rumble_strength == 100);
        let s = Settings { rumble_strength: 250, rumble_enabled: false, ..Default::default() }.sanitized();
        assert_eq!((s.rumble_enabled, s.rumble_strength), (false, 100));
    }

    #[test]
    fn turbo_and_shift_sanitized() {
        let mut t = Tuning::default();
        assert_eq!((t.turbo_hz, t.turbo_mode, t.shift_button.clone()), (10, TurboMode::Hold, None));
        t.turbo_hz = 0;
        t.turbo_buttons = ["S", "ZZ", "NONE", "RT"].iter().map(|s| s.to_string()).collect();
        t.shift_button = Some("NONE".into());
        t.shift_remap = [("S", "N"), ("W", "ZZ"), ("E", "E")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let t = t.sanitized();
        assert_eq!(t.turbo_hz, 1);
        assert_eq!(t.turbo_buttons.iter().map(String::as_str).collect::<Vec<_>>(), vec!["RT", "S"]);
        assert_eq!(t.shift_button, None);
        assert_eq!(t.shift_remap.get("S").map(String::as_str), Some("N"));
        assert_eq!(t.shift_remap.len(), 1);
        let mut u = Tuning::default();
        u.turbo_hz = 99;
        u.shift_button = Some("LT".into());
        let u = u.sanitized();
        assert_eq!((u.turbo_hz, u.shift_button.as_deref()), (30, Some("LT")));
    }

    #[test]
    fn old_tuning_without_turbo_or_shift_reads() {
        let t: Tuning = serde_json::from_str(r#"{"swap_ab":true,"remap":{"S":"N"}}"#).unwrap();
        assert!(t.swap_ab && t.turbo_hz == 10 && t.shift_button.is_none() && t.turbo_buttons.is_empty());
        // round trip with turbo and shift
        let mut t = t;
        t.turbo_mode = TurboMode::Toggle;
        t.shift_button = Some("BACK".into());
        t.turbo_buttons.insert("S".into());
        let back: Tuning = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn sanitizing_fixes_odd_values() {
        let mut s = Settings::default();
        s.output = "marciano".into();
        s.tuning.deadzone_left = 200;
        s.profiles = vec![
            Profile { id: "1".into(), exe: "a.exe".into(), output: Some("raro".into()), ..Default::default() },
            Profile { id: "1".into(), exe: "b.exe".into(), ..Default::default() }, // repeated id
            Profile { id: "3".into(), exe: "A.EXE".into(), ..Default::default() }, // repeated exe
            Profile { id: "4".into(), exe: "".into(), ..Default::default() },       // invalid
        ];
        let s = s.sanitized();
        assert_eq!(s.output, "xbox360");
        assert_eq!(s.tuning.deadzone_left, 30);
        assert_eq!(s.profiles.len(), 2); // a and b; the repeated and empty exes are discarded
        assert_eq!(s.profiles[0].output, None);
        assert_eq!(s.profiles[0].name, "a");
        assert_ne!(s.profiles[0].id, s.profiles[1].id); // the repeated id is regenerated
    }

    #[test]
    fn passthrough_profile_default_sanitized_and_round_trip() {
        assert!(!Profile::default().passthrough);
        // old settings without the field
        let p: Profile = serde_json::from_str(r#"{"exe":"dolphin.exe"}"#).unwrap();
        assert!(!p.passthrough);
        // sanitizing: passthrough discards its own output and settings
        let raw = Profile { id: "1".into(), exe: "Dolphin.exe".into(), passthrough: true, output: Some("ds4".into()), tuning: Some(Tuning::default()), ..Default::default() };
        let s = Settings { profiles: vec![raw], ..Default::default() }.sanitized();
        assert!(s.profiles[0].passthrough && s.profiles[0].output.is_none() && s.profiles[0].tuning.is_none());
        // JSON round trip (also what export/import uses)
        let back: Vec<Profile> = serde_json::from_str(&serde_json::to_string(&s.profiles).unwrap()).unwrap();
        assert_eq!(back, s.profiles);
        // importing an old file with profiles lacking the field
        let (l, w) = {
            let p = tmpdir("pt").join("s.json");
            fs::write(&p, r#"{"profiles":[{"id":"a","exe":"x.exe","output":"ds4"},{"id":"b","exe":"y.exe","passthrough":true}]}"#).unwrap();
            Settings::load_from(&p)
        };
        assert!(w.is_none());
        assert!(!l.profiles[0].passthrough && l.profiles[0].output.as_deref() == Some("ds4"));
        assert!(l.profiles[1].passthrough);
    }

    #[test]
    fn update_check_is_off_by_default_and_sanitized() {
        assert_eq!(Settings::default().updates, UpdateSettings::default());
        assert!(!Settings::default().updates.check_enabled);
        // old settings files (without the section) load with it off
        let p = tmpdir("upd").join("s.json");
        fs::write(&p, r#"{"output":"ds4","control":{"enabled":false}}"#).unwrap();
        let (l, w) = Settings::load_from(&p);
        assert!(w.is_none() && !l.updates.check_enabled && l.updates.last_check == 0);
        // junk versions are dropped on load
        let s = Settings { updates: UpdateSettings { latest: "v<script>".into(), dismissed: "0.2.0".into(), ..Default::default() }, ..Default::default() }.sanitized();
        assert_eq!((s.updates.latest.as_str(), s.updates.dismissed.as_str()), ("", "0.2.0"));
    }

    // ── advanced gyro: migration, sanitizing and export ──

    fn advanced_gyro() -> GyroTuning {
        GyroTuning {
            mode: GyroMode::Mouse, units: GyroUnits::Real, turn_deg: 270.0, real_world: 1.7, sensitivity: 2.5, stick_turn_dps: 240.0, mouse_px_360: 9000.0,
            ratchet_button: Some("LB".into()), smooth_window_ms: 25, smooth_threshold: 45.0, accel: 1.5, accel_speed: 200.0,
            flick: true, flick_threshold: 85, flick_time_ms: 140, flick_smooth_ms: 40, button: Some("LT".into()), gate: GyroGate::Hold, ..Default::default()
        }
    }

    #[test]
    fn old_gyro_settings_migrate_to_legacy_units_unchanged() {
        // the previous version's JSON (with none of the new fields)
        let old = r#"{"gyro":{"mode":"stick","axes":"tilt","sensitivity":2.5,"deadzone":3.0,"smoothing":20,"invert_x":true,"invert_y":false,"limit":80,"button":"LB","gate":"disable"}}"#;
        let t: Tuning = serde_json::from_str(old).unwrap();
        let g = t.gyro.clone();
        assert_eq!(g.units, GyroUnits::Legacy);
        assert_eq!((g.mode, g.axes, g.sensitivity, g.deadzone, g.smoothing, g.invert_x, g.limit, g.button.as_deref(), g.gate), (GyroMode::Stick, GyroAxes::Tilt, 2.5, 3.0, 20, true, 80, Some("LB"), GyroGate::Disable));
        // the new things are off or neutral
        assert!(!g.flick && g.ratchet_button.is_none() && g.accel == 0.0 && g.smooth_window_ms == 0);
        assert_eq!(t.clone().sanitized().gyro, g);
        // and it behaves as before: 25 °/s with sensitivity 2.5 (100 °/s = full tilt at 1.0) = 62.5 % of travel
        let m = crate::pad::Motion { gyro: [25.0, 0.0, 0.0], accel: [0.0, 0.0, 1.0] };
        let g = GyroTuning { smoothing: 0, deadzone: 0.0, ..g };
        let o = crate::gyro::process(Some(&m), &g, true, true, 10, &mut crate::gyro::GyroState::default());
        assert!((o.stick.1 as i32 - (0.625f32 * 32767.0) as i32).abs() <= 1, "{o:?}");
        // and the mouse: 4 px per degree with sensitivity 1.0
        let gm = GyroTuning { mode: GyroMode::Mouse, sensitivity: 1.0, ..g };
        let mut st = crate::gyro::GyroState::default();
        // (Inclinar + invertir horizontal: h = -gy)
        let m = crate::pad::Motion { gyro: [0.0, -50.0, 0.0], accel: [0.0, 0.0, 1.0] };
        crate::gyro::process(Some(&m), &gm, true, true, 0, &mut st);
        assert_eq!(crate::gyro::process(Some(&m), &gm, true, true, 10, &mut st).mouse.0, 2);
    }

    #[test]
    fn old_profile_with_gyro_on_keeps_its_feel_and_new_ones_use_real_units() {
        // a profile saved earlier with the gyro enabled
        let s: Settings = serde_json::from_str(r#"{"profiles":[{"id":"a","name":"A","exe":"a.exe","enabled":true,"tuning":{"gyro":{"mode":"mouse","sensitivity":3.0}}}]}"#).unwrap();
        let g = s.sanitized().profiles[0].tuning.clone().unwrap().gyro;
        assert_eq!((g.mode, g.units, g.sensitivity), (GyroMode::Mouse, GyroUnits::Legacy, 3.0));
        // a new profile (from code) starts from real units with sensible values
        let d = GyroTuning::default();
        assert_eq!((d.units, d.turn_deg, d.mode, d.flick, d.accel), (GyroUnits::Turn, 180.0, GyroMode::Off, false, 0.0));
        assert_eq!(d.clone().sanitized(), d);
        // settings without any gyro key: gyro off
        let t: Tuning = serde_json::from_str("{}").unwrap();
        assert_eq!(t.gyro.mode, GyroMode::Off);
    }

    #[test]
    fn advanced_gyro_is_sanitized_and_json_round_trips() {
        let g = advanced_gyro();
        assert_eq!(g.clone().sanitized(), g);
        let back: GyroTuning = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
        let bad = GyroTuning {
            turn_deg: f32::NAN, real_world: 1e9, stick_turn_dps: -5.0, mouse_px_360: f32::INFINITY, ratchet_button: Some("XX".into()),
            smooth_window_ms: 255, smooth_threshold: 1e9, accel: -3.0, accel_speed: 0.0, flick_threshold: 3, flick_time_ms: 9000, flick_smooth_ms: 60000, ..Default::default()
        }.sanitized();
        assert_eq!((bad.turn_deg, bad.real_world, bad.stick_turn_dps, bad.mouse_px_360), (GYRO_TURN_DEG_DEFAULT, GYRO_REAL_MAX, GYRO_STICK_DPS_MIN, GYRO_PX360_DEFAULT));
        assert_eq!((bad.ratchet_button, bad.smooth_window_ms, bad.smooth_threshold, bad.accel, bad.accel_speed), (None, GYRO_WINDOW_MAX, GYRO_SMOOTH_THR_MAX, 0.0, GYRO_ACCEL_SPEED_MIN));
        assert_eq!((bad.flick_threshold, bad.flick_time_ms, bad.flick_smooth_ms), (GYRO_FLICK_THR_MIN, GYRO_FLICK_TIME_MAX, GYRO_FLICK_SMOOTH_MAX));
        // odd enum values fall into a JSON error (they are not accepted silently)
        assert!(serde_json::from_str::<GyroTuning>(r#"{"units":"furlongs"}"#).is_err());
    }

    #[test]
    fn advanced_gyro_per_profile_and_exportable() {
        // each profile with its own settings (the global one is untouched) and everything survives exporting/importing the JSON
        let global = Tuning { gyro: GyroTuning { mode: GyroMode::Stick, ..Default::default() }, ..Default::default() };
        let prof = Profile { id: "p".into(), name: "P".into(), exe: "p.exe".into(), tuning: Some(Tuning { gyro: advanced_gyro(), ..Default::default() }), ..Default::default() };
        let s = Settings { tuning: global.clone(), profiles: vec![prof.clone()], ..Default::default() };
        let text = serde_json::to_string_pretty(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        let back = back.sanitized();
        assert_eq!(back.tuning, global);
        assert_eq!(back.profiles[0].tuning.as_ref().unwrap().gyro, advanced_gyro());
        for k in ["flick", "ratchet_button", "turn_deg", "units", "smooth_window_ms", "accel_speed"] { assert!(text.contains(k), "{k}"); }
        // and the library entry generated by "Share" carries the same settings
        let e = crate::library::entry_from_profile(&prof).unwrap();
        let j = serde_json::to_string(&e).unwrap();
        let e2: crate::library::Entry = serde_json::from_str(&j).unwrap();
        assert_eq!(e2.tuning.unwrap().gyro, advanced_gyro());
    }
}
