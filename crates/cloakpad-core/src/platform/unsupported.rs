//! Backend for unsupported systems (macOS, BSD…): lets the crate COMPILE, but everything
//! that would need the system returns a clear error in English. macOS has no standard way
//! to create a virtual controller without a signed driver (DriverKit/dext with an Apple entitlement).
use crate::diag::{Check, Facts, Level};
use crate::output::OutputKind;
use crate::pad::PadState;
use crate::procs::App;
use crate::platform::{Hider, VirtualGamepad};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

pub const UNSUPPORTED: &str = "macOS is not supported yet: there is no standard way to create a virtual controller without a signed driver.";

pub const HIDER_NAME: &str = "the controller hider";
pub const VIRTUAL_NAME: &str = "the virtual controller";

pub struct HideGuard;

impl Hider for HideGuard {
    fn hide(_: &str) -> io::Result<Self> { Err(io::Error::new(io::ErrorKind::Unsupported, UNSUPPORTED)) }
}

pub struct VirtualPad;

impl VirtualGamepad for VirtualPad {
    fn plug(_: OutputKind) -> Result<Self, String> { Err(UNSUPPORTED.into()) }
    fn update(&mut self, _: &PadState) {}
    fn xinput_slot(&mut self) -> Option<u32> { None }
    fn unplug(&mut self) {}
}

pub fn hider_ready() -> bool { false }
pub fn virtual_ready() -> bool { false }
pub fn virtual_check() -> Result<(), String> { Err(UNSUPPORTED.into()) }

pub fn has_pending_backup() -> bool { false }
pub fn restore() -> io::Result<()> { Ok(()) }
pub fn restore_forced(_attempts: u32, _pause: Duration) -> io::Result<bool> { Ok(false) }

pub fn running_exes() -> HashSet<String> { HashSet::new() }
pub fn visible_apps() -> Vec<App> { Vec::new() }

pub fn autostart_is_enabled() -> bool { false }
pub fn autostart_set_enabled(_: bool) -> Result<(), String> { Err(UNSUPPORTED.into()) }

/// No real lock: nobody can hide controllers on this system, so there is nothing to protect.
pub struct InstanceLock;
impl InstanceLock {
    pub fn acquire() -> Option<Self> { Some(Self) }
}
pub fn focus_primary() -> bool { false }

pub fn open_url_unchecked(_: &str) -> Result<(), String> { Err(UNSUPPORTED.into()) }
pub fn open_game_controllers() -> Result<(), String> { Err(UNSUPPORTED.into()) }

pub fn config_dir() -> PathBuf {
    crate::platform::paths::config_dir_xdg(std::env::var("XDG_CONFIG_HOME").ok().as_deref(), std::env::var("HOME").ok().as_deref())
}

pub fn backend_checks(_: &Facts) -> Vec<Check> {
    vec![Check { level: Level::Error, title: "Unsupported system".into(), detail: UNSUPPORTED.into(), fix: None }]
}
pub fn visibility_checks(_: u16, _: u16) -> Vec<Check> { Vec::new() }
pub fn status_report() -> Result<String, String> { Err(UNSUPPORTED.into()) }

/// No HID device identity on this system: no controllers are listed.
pub fn instance_id_from_hid_path(_: &str) -> Option<String> { None }
pub fn device_key(id: &str) -> &str { id }
pub fn is_virtual(_: &str) -> bool { false }

/// No gyro mouse on this system.
pub fn mouse_supported() -> bool { false }
pub fn mouse_move(_dx: i32, _dy: i32) {}
