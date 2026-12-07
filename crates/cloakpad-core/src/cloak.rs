//! Hiding the physical controller. The implementation is per platform (`crate::platform`):
//! HidHide on Windows (with a backup of its lists), `EVIOCGRAB` on Linux (no persistent
//! state to restore). Only the common API is re-exported here.
pub use crate::platform::{has_pending_backup, restore, restore_forced, HideGuard};
