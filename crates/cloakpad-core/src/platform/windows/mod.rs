//! Windows backend: HidHide (hiding), ViGEmBus (virtual controller), Toolhelp/EnumWindows (processes),
//! registry (autostart), named mutex (single instance), rundll32/joy.cpl (launching).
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

/// Name of the mechanism that hides the controller (for messages).
pub const HIDER_NAME: &str = "HidHide";
/// Name of the mechanism that creates the virtual controller (for messages).
pub const VIRTUAL_NAME: &str = "ViGEmBus";

/// Can HidHide be used now? (Open its device.)
pub fn hider_ready() -> bool { hidhide::HidHide::open().is_ok() }
/// Does ViGEmBus respond?
pub fn virtual_ready() -> bool { virtual_check().is_ok() }

/// Settings folder: `%APPDATA%\cloakpad`.
pub fn config_dir() -> std::path::PathBuf {
    crate::platform::paths::config_dir_appdata(std::env::var("APPDATA").ok().as_deref())
}
