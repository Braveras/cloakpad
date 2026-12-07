//! Linux permissions: the udev rule Cloakpad needs and the diagnostic messages (in English,
//! with the concrete action the user must take). The messages are built from the I/O error
//! kind, so they are tested without touching `/dev`.
use std::io::ErrorKind;

/// Contents of `packaging/linux/99-cloakpad.rules` (the same rule documented in docs/PLATFORMS.md).
pub const UDEV_RULES: &str = include_str!("../../../../../packaging/linux/99-cloakpad.rules");

pub const RULES_HOWTO: &str = "Install the Cloakpad udev rule: sudo cp packaging/linux/99-cloakpad.rules /etc/udev/rules.d/ \
    && sudo udevadm control --reload-rules && sudo udevadm trigger; then reconnect the controller.";

/// What to do when `/dev/uinput` cannot be opened.
pub fn uinput_advice(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::NotFound => "/dev/uinput does not exist: the kernel module is not loaded. \
            Load it with `sudo modprobe uinput` and to load it always: `echo uinput | sudo tee /etc/modules-load.d/uinput.conf`.".into(),
        ErrorKind::PermissionDenied => format!("No permission to write to /dev/uinput, needed to create the virtual controller. {RULES_HOWTO}"),
        other => format!("Cannot open /dev/uinput ({other}). Check that the uinput module is loaded and that your user has permission; {RULES_HOWTO}"),
    }
}

/// What to do when an evdev node cannot be opened (to grab it).
pub fn evdev_advice(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::PermissionDenied => format!("No permission to read the controller in /dev/input. {RULES_HOWTO}"),
        other => format!("Cannot open the controller in /dev/input ({other}). {RULES_HOWTO}"),
    }
}

/// What to do when a `hidraw` cannot be opened.
pub fn hidraw_advice(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::PermissionDenied => format!("No permission to read the controller through hidraw (/dev/hidraw*). {RULES_HOWTO}"),
        other => format!("Cannot open /dev/hidraw* ({other}). {RULES_HOWTO}"),
    }
}

/// The exclusive grab failed because another program already holds it.
pub const GRAB_BUSY: &str = "another program already holds the controller exclusively (Steam Input, antimicrox, another Cloakpad…). Close it and try again";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_regla_cubre_uinput_evdev_y_hidraw_con_uaccess() {
        for needle in ["KERNEL==\"uinput\"", "SUBSYSTEM==\"input\", KERNEL==\"event*\"", "KERNEL==\"hidraw*\"", "TAG+=\"uaccess\"", "057e", "054c"] {
            assert!(UDEV_RULES.contains(needle), "missing {needle}");
        }
        // each active rule ends by assigning uaccess
        for l in UDEV_RULES.lines().filter(|l| !l.trim_start().starts_with('#') && !l.trim().is_empty()) {
            assert!(l.contains("TAG+=\"uaccess\""), "{l}");
        }
    }

    #[test]
    fn mensajes_accionables_en_espanol() {
        assert!(uinput_advice(ErrorKind::NotFound).contains("modprobe uinput"));
        let p = uinput_advice(ErrorKind::PermissionDenied);
        assert!(p.contains("99-cloakpad.rules") && p.contains("udevadm"));
        assert!(evdev_advice(ErrorKind::PermissionDenied).contains("99-cloakpad.rules"));
        assert!(hidraw_advice(ErrorKind::PermissionDenied).contains("hidraw"));
        assert!(uinput_advice(ErrorKind::Other).contains("uinput"));
    }
}
