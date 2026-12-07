//! Backend para sistemas sin soporte (macOS, BSD…): permite que el crate COMPILE, pero todo lo
//! que habría que hacer del sistema devuelve un error claro en español. macOS no tiene una forma
//! estándar de crear un mando virtual sin un driver firmado (DriverKit/dext con entitlement de Apple).
use crate::diag::{Check, Facts, Level};
use crate::output::OutputKind;
use crate::pad::PadState;
use crate::procs::App;
use crate::platform::{Hider, VirtualGamepad};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

pub const UNSUPPORTED: &str = "macOS aún no está soportado: no hay una forma estándar de crear un mando virtual sin un driver firmado.";

pub const HIDER_NAME: &str = "el ocultador de mandos";
pub const VIRTUAL_NAME: &str = "el mando virtual";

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

/// Sin bloqueo real: nadie puede ocultar mandos en este sistema, así que no hay nada que proteger.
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
    vec![Check { level: Level::Error, title: "Sistema no soportado".into(), detail: UNSUPPORTED.into(), fix: None }]
}
pub fn visibility_checks(_: u16, _: u16) -> Vec<Check> { Vec::new() }
pub fn status_report() -> Result<String, String> { Err(UNSUPPORTED.into()) }

/// Sin identidad de dispositivos HID en este sistema: no se listan mandos.
pub fn instance_id_from_hid_path(_: &str) -> Option<String> { None }
pub fn device_key(id: &str) -> &str { id }
pub fn is_virtual(_: &str) -> bool { false }

/// Sin ratón del giroscopio en este sistema.
pub fn mouse_supported() -> bool { false }
pub fn mouse_move(_dx: i32, _dy: i32) {}
