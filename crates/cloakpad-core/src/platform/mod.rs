//! Platform layer. EVERYTHING that depends on the operating system lives here; the engine
//! (`engine`) and the pure logic (`policy`, `tuning`, `settings`, `pad`, controller parsers)
//! only talk to this module.
//!
//! There is one backend per system, chosen at compile time:
//!
//! | Backend       | cfg                          | Hide controller       | Virtual pad    |
//! |---------------|------------------------------|-----------------------|---------------|
//! | `windows`     | `windows`                    | HidHide (IOCTL)       | ViGEmBus      |
//! | `linux`       | `target_os = "linux"`        | evdev `EVIOCGRAB`     | uinput        |
//! | `unsupported` | any other (e.g. macOS)     | clear errors         | clear errors  |
//!
//! Contract each backend fulfills (same signatures; checked by the compiler):
//!
//! * [`Hider`] / [`HideGuard`]: hide the physical controller from other processes; dropping the guard restores it.
//! * [`VirtualGamepad`] / [`VirtualPad`]: create and update the virtual controller (Xbox 360 / DualShock 4);
//!   optionally `vibration()` delivers the rumble that games request.
//! * [`hider_ready`], [`virtual_check`]/[`virtual_ready`]: are the two pieces above available?
//! * [`has_pending_backup`], [`restore`], [`restore_forced`]: recover what an abrupt exit left unrestored.
//! * [`running_exes`], [`visible_apps`]: processes for per-game profiles.
//! * [`autostart_is_enabled`], [`autostart_set_enabled`]: start with the session (`crate::autostart` wraps them).
//! * [`InstanceLock`], [`focus_primary`]: single instance.
//! * [`open_url_unchecked`], [`open_game_controllers`]: open the website / the controller test tool.
//! * [`mouse_supported`], [`mouse_move`]: relative mouse for the gyro (Windows only for now).
//! * [`config_dir`]: settings folder.
//! * [`backend_checks`], [`visibility_checks`]: diagnostic texts and checks.
//! * [`instance_id_from_hid_path`], [`device_key`], [`is_virtual`]: identity of HID devices.
//! * [`status_report`]: state dump for the CLI (`hh-status`).
//!
//! The `linux::*` code that only uses the standard library (evdev mapping, /proc reading,
//! udev rules, paths…) is compiled on ALL systems so it can also be tested on Windows;
//! only what calls `libc` is under `#[cfg(target_os = "linux")]`.
use crate::{pad::PadState, output::OutputKind};
use std::io;

pub mod paths;
pub mod linux;
#[cfg(any(not(any(windows, target_os = "linux")), cloakpad_force_unsupported))]
mod unsupported;
#[cfg(all(windows, not(cloakpad_force_unsupported)))]
pub mod windows;

#[cfg(all(windows, not(cloakpad_force_unsupported)))]
use windows as backend;
#[cfg(all(target_os = "linux", not(cloakpad_force_unsupported)))]
use linux::backend;
#[cfg(any(not(any(windows, target_os = "linux")), cloakpad_force_unsupported))]
use unsupported as backend;

pub use backend::*;

/// Hides the physical controller while the guard exists (`Drop` restores).
pub trait Hider: Sized {
    /// `instance_id` is the controller's `DeviceInfo::id` (each platform's own format).
    fn hide(instance_id: &str) -> io::Result<Self>;
    /// Hides all HID collections of the same controller (`DeviceInfo::all_ids`; Bluetooth controllers usually expose several).
    /// By default it only hides the first one: the Windows backend hides them all.
    fn hide_all(instance_ids: &[String]) -> io::Result<Self> {
        Self::hide(instance_ids.first().map_or("", String::as_str))
    }
}

/// Virtual controller that games see.
pub trait VirtualGamepad: Sized {
    fn plug(kind: OutputKind) -> Result<Self, String>;
    fn update(&mut self, state: &PadState);
    /// XInput slot (Windows + Xbox 360 only).
    fn xinput_slot(&mut self) -> Option<u32>;
    fn unplug(&mut self);
    /// Channel through which the rumble that games request of the virtual controller arrives (big and small motors).
    /// Requested once after `plug`; the channel closes when the controller disconnects. `None` = this backend or
    /// this output does not report rumble (Windows only with the Xbox 360 output: `vigem-client` 0.1.4 does not expose
    /// DualShock 4 notifications; Linux and the unsupported backend, not yet).
    fn vibration(&mut self) -> Option<std::sync::mpsc::Receiver<crate::rumble::Vibration>> { None }
}

// Compile-time check that the active backend fulfills the contract.
const _: fn() = || {
    fn needs_hider<T: Hider>() {}
    fn needs_virtual<T: VirtualGamepad>() {}
    needs_hider::<HideGuard>();
    needs_virtual::<VirtualPad>();
};
