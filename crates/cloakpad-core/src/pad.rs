//! Canonical controller state. Every input controller is translated to `PadState` and every output is
//! generated from it, so any input works with any output.
//! Buttons are identified by physical POSITION (south/east/west/north), not by their letter.

/// Canonical button mask.
pub mod btn {
    pub const SOUTH: u32 = 1 << 0; // Xbox A · PS ✕ · Nintendo B
    pub const EAST: u32 = 1 << 1; // Xbox B · PS ○ · Nintendo A
    pub const WEST: u32 = 1 << 2; // Xbox X · PS □ · Nintendo Y
    pub const NORTH: u32 = 1 << 3; // Xbox Y · PS △ · Nintendo X
    pub const LB: u32 = 1 << 4; // L1 · LB · L
    pub const RB: u32 = 1 << 5;
    pub const LSTICK: u32 = 1 << 6;
    pub const RSTICK: u32 = 1 << 7;
    pub const BACK: u32 = 1 << 8; // Select · Share/Create · Minus
    pub const START: u32 = 1 << 9; // Start · Options · Plus
    pub const GUIDE: u32 = 1 << 10; // Guide · PS · Home
    pub const UP: u32 = 1 << 11;
    pub const DOWN: u32 = 1 << 12;
    pub const LEFT: u32 = 1 << 13;
    pub const RIGHT: u32 = 1 << 14;
    pub const MISC: u32 = 1 << 15; // Capture (Switch) · Mute (DualSense)
    pub const TOUCH: u32 = 1 << 16; // touchpad click
    /// L2/R2 as a digital button (the analog values go separately in lt/rt)
    pub const LT: u32 = 1 << 17;
    pub const RT: u32 = 1 << 18;

    pub const NAMES: [(&str, u32); 19] = [
        ("S", SOUTH), ("E", EAST), ("W", WEST), ("N", NORTH), ("LB", LB), ("RB", RB),
        ("L3", LSTICK), ("R3", RSTICK), ("BACK", BACK), ("START", START), ("GUIDE", GUIDE),
        ("UP", UP), ("DOWN", DOWN), ("LEFT", LEFT), ("RIGHT", RIGHT), ("MISC", MISC),
        ("TOUCH", TOUCH), ("LT", LT), ("RT", RT),
    ];
}

/// Connection type of the physical controller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bus {
    Usb,
    Bluetooth,
    #[default]
    Unknown,
}

impl Bus {
    /// Stable identifier (the one the UI sees).
    pub fn id(self) -> &'static str {
        match self { Bus::Usb => "usb", Bus::Bluetooth => "bluetooth", Bus::Unknown => "unknown" }
    }

    /// Infers the bus from the HID path or the Instance ID when hidapi does not report it.
    /// Windows: a classic Bluetooth controller hangs off `BTHENUM` and its HID carries the HID profile UUID
    /// (`{00001124-0000-1000-8000-00805f9b34fb}`; BLE uses `BTHLEDEVICE` / `{00001812-...}`), and a USB one
    /// is `HID\VID_xxxx&PID_xxxx`. Linux: the Instance ID is `<parent>/<BUS>:<VID>:<PID>.<n>` with BUS 0005 = Bluetooth
    /// and 0003 = USB (`/dev/hidraw*` alone says nothing).
    pub fn deduce(path_or_id: &str) -> Bus {
        let u = path_or_id.to_uppercase();
        let has = |s: &str| u.contains(s);
        if has("BTHENUM") || has("BTHLEDEVICE") || has("00001124-0000-1000-8000-00805F9B34FB") || has("00001812-0000-1000-8000-00805F9B34FB") || has("/0005:") {
            Bus::Bluetooth
        } else if has("HID#VID_") || has("HID\\VID_") || has("/0003:") || has("USB#") {
            Bus::Usb
        } else {
            Bus::Unknown
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub buttons: u32,
    pub lt: u8,
    pub rt: u8,
    /// Normalized sticks: -32768..32767, positive Y = up.
    pub left: (i16, i16),
    pub right: (i16, i16),
}

impl PadState {
    pub fn pressed_names(&self) -> Vec<&'static str> {
        btn::NAMES.iter().filter(|(_, m)| self.buttons & m != 0).map(|(n, _)| *n).collect()
    }
}

/// Battery of the physical controller (not part of `PadState`, which is `Copy` and goes to the virtual pad).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// Motion of the physical controller (gyroscope + accelerometer), already in physical units and with the gyro
/// rest bias subtracted. It travels on a separate channel (like the battery) because `PadState` is `Copy`, goes to
/// the virtual pad and is compared by many tests: only the `gyro` module uses motion.
///
/// Controller axes (Switch Pro, see `switch::imu_axes`): x = to the right, y = forward (away from the
/// player), z = up with the controller flat and the sticks facing up. Rotation follows the right-hand rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Motion {
    /// Angular velocity in degrees per second.
    pub gyro: [f32; 3],
    /// Acceleration in g (at rest, gravity: |accel| ≈ 1).
    pub accel: [f32; 3],
}

/// Button-name family (for labeling in the UI).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Nintendo,
    Xbox,
    PlayStation,
}

impl Family {
    pub fn id(self) -> &'static str {
        match self { Family::Nintendo => "nintendo", Family::Xbox => "xbox", Family::PlayStation => "playstation" }
    }
}

/// Recognized physical controller models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadModel {
    SwitchPro,
    DualShock4,
    DualSense,
    /// Any other HID Joystick/Game Pad, read according to its descriptor (experimental).
    Generic,
}

impl PadModel {
    pub fn id(self) -> &'static str {
        match self { PadModel::SwitchPro => "switchpro", PadModel::DualShock4 => "ds4", PadModel::DualSense => "dualsense", PadModel::Generic => "generic" }
    }
    pub fn name(self) -> &'static str {
        match self { PadModel::SwitchPro => "Switch Pro Controller", PadModel::DualShock4 => "DualShock 4", PadModel::DualSense => "DualSense", PadModel::Generic => "Generic controller" }
    }
    pub fn family(self) -> Family {
        match self { PadModel::SwitchPro => Family::Nintendo, PadModel::Generic => Family::Xbox, _ => Family::PlayStation }
    }
    /// Does it deliver motion (gyroscope + accelerometer) that Cloakpad can read?
    /// Today only the Switch Pro. To add DualShock 4 / DualSense: input report 0x01 (USB) carries the
    /// gyroscope and accelerometer as i16 (DS4: bytes 13..25; DualSense: 16..28), with their calibration in the
    /// feature report (0x02 DS4 / 0x05 DualSense). They would have to be parsed in `dualshock.rs`,
    /// returned as `Motion`, and `true` set here for that model.
    pub fn has_motion(self) -> bool {
        matches!(self, PadModel::SwitchPro)
    }
    /// Tested with real hardware by the author?
    pub fn verified(self) -> bool {
        matches!(self, PadModel::SwitchPro)
    }
}

/// Converts an unsigned 8-bit axis (0..255, center 128) to i16 with the given sign.
pub fn axis_u8(v: u8, invert: bool) -> i16 {
    let c = (v as i32 - 128) * 257; // 0→-32896, 255→32639 (≈ full range)
    let c = c.clamp(-32768, 32767) as i16;
    if invert { c.saturating_neg() } else { c }
}

/// Decodes a 4-bit hat (0=N, 1=NE, … 7=NW, 8+=none) to d-pad buttons.
pub fn hat_to_dpad(h: u8) -> u32 {
    use btn::*;
    match h & 0x0F {
        0 => UP, 1 => UP | RIGHT, 2 => RIGHT, 3 => DOWN | RIGHT,
        4 => DOWN, 5 => DOWN | LEFT, 6 => LEFT, 7 => UP | LEFT,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u8_axes() {
        assert_eq!(axis_u8(128, false), 0);
        assert!(axis_u8(255, false) > 32000);
        assert!(axis_u8(0, false) < -32000);
        assert!(axis_u8(0, true) > 32000); // inverted: PlayStation y (down+) → up+
    }

    #[test]
    fn hat() {
        assert_eq!(hat_to_dpad(0), btn::UP);
        assert_eq!(hat_to_dpad(3), btn::DOWN | btn::RIGHT);
        assert_eq!(hat_to_dpad(8), 0);
        assert_eq!(hat_to_dpad(15), 0);
    }

    #[test]
    fn pressed_names() {
        let s = PadState { buttons: btn::SOUTH | btn::START, ..Default::default() };
        assert_eq!(s.pressed_names(), vec!["S", "START"]);
    }
}
