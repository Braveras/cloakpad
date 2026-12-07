//! Superficie del backend Linux (mismas firmas que el de Windows; ver `platform/mod.rs`).
use std::io;
use std::time::Duration;

pub use super::hide::{hider_ready, HideGuard};
pub use super::ids::{instance_id_from_hid_path, is_virtual};
pub use super::system::{
    autostart_is_enabled, autostart_set_enabled, backend_checks, config_dir, focus_primary, open_game_controllers, open_url_unchecked,
    running_exes, status_report, visibility_checks, visible_apps, InstanceLock,
};
pub use super::virtual_pad::{selftest_readback, virtual_check, VirtualPad};

/// Nombre del mecanismo que oculta el mando (para los mensajes).
pub const HIDER_NAME: &str = "evdev";
/// Nombre del mecanismo que crea el mando virtual (para los mensajes).
pub const VIRTUAL_NAME: &str = "uinput";

/// ¿Funciona la creación de mandos virtuales (`/dev/uinput`)?
pub fn virtual_ready() -> bool { virtual_check().is_ok() }

/// Clave que agrupa las interfaces de un mismo mando.
pub fn device_key(id: &str) -> &str { super::ids::device_key(id) }

// En Linux no hay estado persistente que restaurar: el agarre exclusivo se libera solo al soltar el
// `HideGuard` o al morir el proceso.
pub fn has_pending_backup() -> bool { false }
pub fn restore() -> io::Result<()> { Ok(()) }
pub fn restore_forced(_attempts: u32, _pause: Duration) -> io::Result<bool> { Ok(false) }

/// Ratón del giroscopio: sin implementar en Linux todavía (haría falta un dispositivo uinput relativo).
pub fn mouse_supported() -> bool { false }
pub fn mouse_move(_dx: i32, _dy: i32) {}
