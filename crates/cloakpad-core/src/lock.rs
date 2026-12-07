//! Single instance. Two copies of Cloakpad at once would be dangerous: on Windows the second would see
//! the first one's HidHide backup as "pending" and restore it, leaving the
//! controller visible in the middle of a game; on Linux they would fight over the same controller's `EVIOCGRAB`.
//! The mechanism is per platform (named mutex on Windows, `flock` on Linux).
use std::path::PathBuf;

pub use crate::platform::{focus_primary, InstanceLock};

/// File with the primary instance's PID (to locate its window).
pub fn pid_file() -> PathBuf {
    crate::platform::config_dir().join("instance.pid")
}

/// Deletes the PID file (the app ends with `process::exit`, which does not run Drops).
pub fn clear_pid_file() {
    let _ = std::fs::remove_file(pid_file());
}
