//! Linux backend surface (same signatures as the Windows one; see `platform/mod.rs`).
use std::io;
use std::time::Duration;

pub use super::hide::{hider_ready, HideGuard};
pub use super::ids::{instance_id_from_hid_path, is_virtual};
pub use super::system::{
    autostart_is_enabled, autostart_set_enabled, backend_checks, config_dir, focus_primary, open_game_controllers, open_url_unchecked,
    running_exes, status_report, visibility_checks, visible_apps, InstanceLock,
};
pub use super::virtual_pad::{selftest_readback, virtual_check, VirtualPad};

/// Name of the mechanism that hides the controller (for messages).
pub const HIDER_NAME: &str = "evdev";
/// Name of the mechanism that creates the virtual controller (for messages).
pub const VIRTUAL_NAME: &str = "uinput";

/// Does virtual controller creation (`/dev/uinput`) work?
pub fn virtual_ready() -> bool { virtual_check().is_ok() }

/// Key that groups the interfaces of the same controller.
pub fn device_key(id: &str) -> &str { super::ids::device_key(id) }

// On Linux there is no persistent state to restore: the exclusive grab is released on its own when the
// `HideGuard` is dropped or the process dies.
pub fn has_pending_backup() -> bool { false }
pub fn restore() -> io::Result<()> { Ok(()) }
pub fn restore_forced(_attempts: u32, _pause: Duration) -> io::Result<bool> { Ok(false) }

/// Gyro mouse: not implemented on Linux yet (it would need a relative uinput device).
pub fn mouse_supported() -> bool { false }
pub fn mouse_move(_dx: i32, _dy: i32) {}
