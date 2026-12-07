//! Hiding the physical controller on Linux: ALL its evdev nodes are opened and grabbed exclusively with
//! `EVIOCGRAB`. While the grab lasts, the kernel delivers events only to Cloakpad: other
//! processes reading `/dev/input/eventN` receive nothing from the physical controller.
//!
//! * Cloakpad keeps reading the controller through hidraw (hidapi), which the evdev grab does not affect.
//! * Restore: release the grab. There is no persistent state to restore: if Cloakpad dies
//!   (even with `kill -9`), the kernel closes its descriptors and releases the grab on its own. This is an advantage
//!   over HidHide, whose configuration stays modified after an abrupt exit.
//! * LIMITS (documented in docs/PLATFORMS.md): the grab does not remove the device from the list nor
//!   block `/dev/hidraw*`; programs that read the controller through hidraw (SDL with HIDAPI, Steam Input)
//!   may still see it.
use super::abi::EVIOCGRAB;
use super::{ids, sys, udev};
use crate::platform::Hider;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

/// While it exists, the controller is grabbed. Dropping it releases the grab.
pub struct HideGuard {
    grabs: Vec<(PathBuf, File)>,
}

impl Hider for HideGuard {
    fn hide(instance_id: &str) -> io::Result<Self> {
        let nodes = ids::event_nodes_of_hid(instance_id);
        if nodes.is_empty() {
            return Err(io::Error::other(
                "no /dev/input/event* node found for this controller (is the hid-sony / hid-playstation / hid-nintendo kernel driver missing?)",
            ));
        }
        let pads = ids::gamepad_event_nodes();
        let mut guard = HideGuard { grabs: Vec::new() };
        let mut fatal: Option<io::Error> = None;
        for node in nodes {
            // The controller's own node is essential; sensor or touchpad nodes are optional
            // (they usually lack the `uaccess` permission and it does not matter if they stay ungrabbed).
            let essential = pads.contains(&node);
            let r = sys::open(&node, true, false).and_then(|f| {
                sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 1).map(|_| f)
            });
            match r {
                Ok(f) => guard.grabs.push((node, f)),
                Err(e) if essential && fatal.is_none() => {
                    let why = if sys::is_busy(&e) { udev::GRAB_BUSY.to_string() } else { udev::evdev_advice(e.kind()) };
                    fatal = Some(io::Error::new(e.kind(), format!("{}: {why}", node.display())));
                }
                Err(_) => {}
            }
        }
        if let Some(e) = fatal { return Err(e); }
        if guard.grabs.is_empty() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, udev::evdev_advice(io::ErrorKind::PermissionDenied)));
        }
        Ok(guard)
    }
}

impl Drop for HideGuard {
    fn drop(&mut self) {
        for (_, f) in &self.grabs {
            let _ = sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 0); // explicit; closing the fd also releases it
        }
    }
}

/// Can this user grab controllers? `true` if no controller is connected (nothing to
/// check yet) or if at least one controller evdev node can be opened.
pub fn hider_ready() -> bool {
    let pads = ids::gamepad_event_nodes();
    pads.is_empty() || pads.iter().any(|n| sys::open(n, true, false).is_ok())
}

/// For diagnostics: of the connected controllers, how many nodes can be opened and the first error.
pub fn evdev_access() -> (usize, usize, Option<io::ErrorKind>) {
    let pads = ids::gamepad_event_nodes();
    let mut ok = 0;
    let mut err = None;
    for n in &pads {
        match sys::open(n, true, false) { Ok(_) => ok += 1, Err(e) => { err.get_or_insert(e.kind()); } }
    }
    (pads.len(), ok, err)
}

/// Grab state of the physical nodes with this VID:PID: `Some(true)` if all are grabbed
/// (by Cloakpad), `Some(false)` if any could be grabbed (= nobody had it), `None` if it could not be checked.
/// It is tested by trying to grab it: `EBUSY` means another descriptor already holds it.
pub fn grab_state(vid: u16, pid: u16) -> Option<bool> {
    let nodes = ids::event_nodes_by_usb_id(vid, pid);
    if nodes.is_empty() { return None; }
    let mut all_grabbed = true;
    let mut checked = 0;
    for n in nodes {
        let Ok(f) = sys::open(&n, true, false) else { continue };
        checked += 1;
        match sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 1) {
            Ok(()) => { let _ = sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 0); all_grabbed = false; }
            Err(e) if sys::is_busy(&e) => {}
            Err(_) => return None,
        }
    }
    (checked > 0).then_some(all_grabbed)
}
