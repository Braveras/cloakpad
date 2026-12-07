//! Backend Windows: HidHide (ocultar), ViGEmBus (mando virtual), Toolhelp/EnumWindows (procesos),
//! registro (autoarranque), mutex nombrado (instancia única), rundll32/joy.cpl (lanzar).
mod autostart;
pub mod cloak;
pub mod hidhide;
mod ids;
mod launch;
mod mouse;
mod lock;
mod probe;
mod procs;
mod virtual_pad;

pub use autostart::{autostart_is_enabled, autostart_set_enabled};
pub use cloak::{has_pending_backup, restore, restore_forced, HideGuard};
pub use ids::{device_key, instance_id_from_hid_path, is_virtual};
pub use launch::{open_game_controllers, open_url_unchecked};
pub use mouse::{mouse_move, mouse_supported};
pub use lock::{focus_primary, InstanceLock};
pub use probe::{backend_checks, status_report, visibility_checks};
pub use procs::{running_exes, visible_apps};
pub use virtual_pad::{virtual_check, VirtualPad};

/// Nombre del mecanismo que oculta el mando (para los mensajes).
pub const HIDER_NAME: &str = "HidHide";
/// Nombre del mecanismo que crea el mando virtual (para los mensajes).
pub const VIRTUAL_NAME: &str = "ViGEmBus";

/// ¿Se puede usar HidHide ahora? (Abrir su dispositivo.)
pub fn hider_ready() -> bool { hidhide::HidHide::open().is_ok() }
/// ¿Responde ViGEmBus?
pub fn virtual_ready() -> bool { virtual_check().is_ok() }

/// Carpeta de ajustes: `%APPDATA%\cloakpad`.
pub fn config_dir() -> std::path::PathBuf {
    crate::platform::paths::config_dir_appdata(std::env::var("APPDATA").ok().as_deref())
}
