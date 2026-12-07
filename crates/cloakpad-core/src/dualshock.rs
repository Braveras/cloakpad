//! DualShock 4 and DualSense over USB (input report 0x01) and over Bluetooth (0x11 / 0x31).
//! WARNING: written from the public documentation of the format; tested with synthetic reports
//! but WITHOUT a real controller: considered experimental until verified with hardware.
//!
//! Bluetooth (sources: `hid-sony.c` and `hid-playstation.c` from the Linux kernel):
//! * On connecting, the controller sends the simple report 0x01 (10 bytes, buttons and axes only). To make it switch to the
//!   full one a feature report must be READ: DualShock 4 the 0x05 (calibration, 41 bytes; the 37-byte 0x02 is the USB one and
//!   also works) and DualSense the 0x05 (calibration, 41 bytes).
//! * DualShock 4: 78-byte input report 0x11: `[0x11, flags, 0x00, <same fields as the USB 0x01 from
//!   byte 1>…, CRC32]`, i.e. all USB report offsets shifted +2. Battery status at 32 (USB: 30).
//! * DualSense: 78-byte report 0x31: `[0x31, tag, <fields of the USB 0x01 from byte 1>…, CRC32]`: offsets
//!   shifted +1. Battery status at 54 (USB: 53).
//! * The last 4 bytes of the 78-byte reports are a CRC32 (standard IEEE polynomial, reflected, init 0xFFFFFFFF,
//!   xorout 0xFFFFFFFF) in little-endian computed over a seed byte followed by the previous 74: 0xA1 for
//!   INPUT reports, 0xA2 for OUTPUT ones (and 0xA3 for feature reports). `hid-playstation` discards reports with a bad
//!   CRC; so do we.
use crate::pad::{axis_u8, btn, hat_to_dpad, Battery, Bus, PadModel, PadState};
use hidapi::{HidDevice, HidResult};

/// Size of the long Bluetooth reports (DualShock 4 0x11, DualSense 0x31), CRC included.
pub const BT_REPORT_LEN: usize = 78;
const SEED_INPUT: u8 = 0xA1;
const SEED_OUTPUT: u8 = 0xA2;

/// CRC32 (IEEE 802.3, the zlib one) of `seed` followed by `data`.
pub fn ps_crc32(seed: u8, data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in std::iter::once(&seed).chain(data) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Does the 78-byte Bluetooth input report carry a valid CRC (seed 0xA1)?
pub fn bt_input_crc_ok(r: &[u8]) -> bool {
    r.len() == BT_REPORT_LEN && r[BT_REPORT_LEN - 4..] == ps_crc32(SEED_INPUT, &r[..BT_REPORT_LEN - 4]).to_le_bytes()
}

/// Fills the last 4 bytes of a Bluetooth OUTPUT report with its CRC32 (seed 0xA2).
pub fn seal_bt_output(r: &mut [u8]) {
    let n = r.len();
    if n < 5 { return; }
    let c = ps_crc32(SEED_OUTPUT, &r[..n - 4]).to_le_bytes();
    r[n - 4..].copy_from_slice(&c);
}

/// DualShock 4 over Bluetooth, report 0x11: same fields as the USB 0x01 with offsets +2.
pub fn parse_ds4_bt(r: &[u8]) -> Option<PadState> {
    if r.len() != BT_REPORT_LEN || r[0] != 0x11 || !bt_input_crc_ok(r) { return None; }
    let mut usb = [0u8; 10];
    usb[0] = 0x01;
    usb[1..].copy_from_slice(&r[3..12]);
    parse_ds4(&usb)
}

/// DualSense over Bluetooth, report 0x31: same fields as the USB 0x01 with offsets +1.
pub fn parse_dualsense_bt(r: &[u8]) -> Option<PadState> {
    if r.len() != BT_REPORT_LEN || r[0] != 0x31 || !bt_input_crc_ok(r) { return None; }
    let mut usb = [0u8; 11];
    usb[0] = 0x01;
    usb[1..].copy_from_slice(&r[2..12]);
    parse_dualsense(&usb)
}

/// Any DualShock 4 input report (USB 0x01 / simple Bluetooth 0x01 / Bluetooth 0x11).
pub fn parse_ds4_any(r: &[u8]) -> Option<PadState> {
    match r.first()? { 0x11 => parse_ds4_bt(r), _ => parse_ds4(r) }
}

/// Any DualSense input report (USB 0x01 / Bluetooth 0x31). The short Bluetooth 0x01 (10 bytes, DualShock format)
/// is not interpreted: the controller sends 0x31 as soon as its calibration is read.
pub fn parse_dualsense_any(r: &[u8]) -> Option<PadState> {
    match r.first()? { 0x31 => parse_dualsense_bt(r), _ => parse_dualsense(r) }
}

/// Buttons common to the two bit rows: face + hat (byte A) and shoulders/menu (byte B).
fn face_and_hat(a: u8) -> u32 {
    let mut b = hat_to_dpad(a);
    if a & 0x10 != 0 { b |= btn::WEST; } // □
    if a & 0x20 != 0 { b |= btn::SOUTH; } // ✕
    if a & 0x40 != 0 { b |= btn::EAST; } // ○
    if a & 0x80 != 0 { b |= btn::NORTH; } // △
    b
}

fn shoulders_and_menu(b: u8) -> u32 {
    let mut o = 0;
    if b & 0x01 != 0 { o |= btn::LB; }
    if b & 0x02 != 0 { o |= btn::RB; }
    if b & 0x04 != 0 { o |= btn::LT; }
    if b & 0x08 != 0 { o |= btn::RT; }
    if b & 0x10 != 0 { o |= btn::BACK; } // Share / Create
    if b & 0x20 != 0 { o |= btn::START; } // Options
    if b & 0x40 != 0 { o |= btn::LSTICK; }
    if b & 0x80 != 0 { o |= btn::RSTICK; }
    o
}

/// DualShock 4 report 0x01 (USB, or Bluetooth in simple mode): ≥ 10 bytes.
pub fn parse_ds4(r: &[u8]) -> Option<PadState> {
    if r.len() < 10 || r[0] != 0x01 { return None; }
    let mut buttons = face_and_hat(r[5]) | shoulders_and_menu(r[6]);
    if r[7] & 0x01 != 0 { buttons |= btn::GUIDE; }
    if r[7] & 0x02 != 0 { buttons |= btn::TOUCH; }
    Some(PadState {
        buttons,
        lt: r[8],
        rt: r[9],
        left: (axis_u8(r[1], false), axis_u8(r[2], true)),
        right: (axis_u8(r[3], false), axis_u8(r[4], true)),
    })
}

/// DualSense report 0x01 over USB: 64 bytes.
pub fn parse_dualsense(r: &[u8]) -> Option<PadState> {
    if r.len() < 11 || r[0] != 0x01 { return None; }
    let mut buttons = face_and_hat(r[8]) | shoulders_and_menu(r[9]);
    if r[10] & 0x01 != 0 { buttons |= btn::GUIDE; }
    if r[10] & 0x02 != 0 { buttons |= btn::TOUCH; }
    if r[10] & 0x04 != 0 { buttons |= btn::MISC; } // mute button
    Some(PadState {
        buttons,
        lt: r[5],
        rt: r[6],
        left: (axis_u8(r[1], false), axis_u8(r[2], true)),
        right: (axis_u8(r[3], false), axis_u8(r[4], true)),
    })
}

/// DualShock 4 battery. Source: Linux hid-playstation driver (`dualshock4_parse_report`):
/// `status[0]` = low nibble level (0..10, in steps of 10 %; midpoint `n*10+5`), bit 4 = cable
/// connected; with cable, 10 = 100 % charging and 11 = full; 14/15 = error. `status[0]` is at
/// index 30 of the USB 0x01 report (64 bytes) and at 32 of the Bluetooth 0x11 (78 bytes).
/// Reports of another size (e.g. the short Bluetooth 0x01, 10 bytes) carry no battery.
pub fn ds4_battery(r: &[u8]) -> Option<Battery> {
    let status = match (r.first()?, r.len()) {
        (0x01, 64) => r[30],
        (0x11, 78) => r[32],
        _ => return None,
    };
    let level = status & 0x0F;
    if status & 0x10 != 0 {
        match level {
            0..=9 => Some(Battery { percent: level * 10 + 5, charging: true }),
            10 => Some(Battery { percent: 100, charging: true }),
            11 => Some(Battery { percent: 100, charging: false }), // full, still on cable
            _ => None,
        }
    } else {
        Some(Battery { percent: (level * 10 + 5).min(100), charging: false })
    }
}

/// DualSense battery. Source: hid-playstation (`dualsense_parse_report`): `status[0]` =
/// low nibble level (0..10, `n*10+5`, max. 100) and high nibble charge state (0 discharging,
/// 1 charging, 2 full; 0xA/0xB/0xF = voltage/temperature/charge error). It is at index 53
/// of the USB 0x01 report (64 bytes) and at 54 of the Bluetooth 0x31 (78 bytes).
pub fn dualsense_battery(r: &[u8]) -> Option<Battery> {
    let status = match (r.first()?, r.len()) {
        (0x01, 64) => r[53],
        (0x31, 78) => r[54],
        _ => return None,
    };
    let level = status & 0x0F;
    let p = (level * 10 + 5).min(100);
    match status >> 4 {
        0x0 => Some(Battery { percent: p, charging: false }),
        0x1 => Some(Battery { percent: p, charging: true }),
        0x2 => Some(Battery { percent: 100, charging: false }),
        _ => None,
    }
}

/// PlayStation controller opened over HID.
pub struct HidPad {
    dev: HidDevice,
    pub model: PadModel,
    pub bus: Bus,
    battery: std::cell::Cell<Option<Battery>>,
}

impl HidPad {
    /// Over Bluetooth it also reads the calibration feature report, which is what makes the controller switch from the
    /// simple 0x01 reports to the full 0x11 / 0x31 ones (if it fails, carry on: they may already have been active).
    pub fn new(dev: HidDevice, model: PadModel, bus: Bus) -> Self {
        let me = Self { dev, model, bus, battery: Default::default() };
        if bus == Bus::Bluetooth { me.activate_bt(); }
        me
    }

    fn activate_bt(&self) {
        let reports: &[(u8, usize)] = match self.model {
            PadModel::DualShock4 => &[(0x05, 41), (0x02, 37)],
            PadModel::DualSense => &[(0x05, 41)],
            _ => &[],
        };
        for &(id, len) in reports {
            let mut buf = vec![0u8; len];
            buf[0] = id;
            if self.dev.get_feature_report(&mut buf).is_ok() { break; }
        }
    }

    /// Reads a report as it arrives (diagnostics: `cloakpad-cli pad-info --probe`).
    pub fn read_raw(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> { self.dev.read_timeout(buf, timeout_ms) }

    /// Last battery read (None until the first report that carries it).
    pub fn battery(&self) -> Option<Battery> { self.battery.get() }

    /// Output report (experimental rumble, see `rumble`).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> { self.dev.write(data).map(|_| ()) }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        let mut r = [0u8; 96];
        let n = self.dev.read_timeout(&mut r, 100)?;
        if n == 0 { return Ok(None); }
        let b = match self.model {
            PadModel::DualShock4 => ds4_battery(&r[..n]),
            PadModel::DualSense => dualsense_battery(&r[..n]),
            _ => None,
        };
        if b.is_some() { self.battery.set(b); } // reports without battery do not clear it
        Ok(match self.model {
            PadModel::DualShock4 => parse_ds4_any(&r[..n]),
            PadModel::DualSense => parse_dualsense_any(&r[..n]),
            PadModel::SwitchPro | PadModel::Generic => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds4(a: u8, b: u8, c: u8) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0x01; r[1] = 128; r[2] = 128; r[3] = 128; r[4] = 128;
        r[5] = a; r[6] = b; r[7] = c; r[8] = 0; r[9] = 0;
        r
    }

    #[test]
    fn ds4_rest() {
        let s = parse_ds4(&ds4(0x08, 0, 0)).unwrap(); // hat 8 = no d-pad
        assert_eq!((s.buttons, s.lt, s.rt, s.left, s.right), (0, 0, 0, (0, 0), (0, 0)));
    }

    #[test]
    fn ds4_positional_faces() {
        // ✕ = south, ○ = east, □ = west, △ = north
        assert_eq!(parse_ds4(&ds4(0x28, 0, 0)).unwrap().buttons, btn::SOUTH);
        assert_eq!(parse_ds4(&ds4(0x48, 0, 0)).unwrap().buttons, btn::EAST);
        assert_eq!(parse_ds4(&ds4(0x18, 0, 0)).unwrap().buttons, btn::WEST);
        assert_eq!(parse_ds4(&ds4(0x88, 0, 0)).unwrap().buttons, btn::NORTH);
    }

    #[test]
    fn ds4_hat_shoulders_menu() {
        assert_eq!(parse_ds4(&ds4(0x02, 0, 0)).unwrap().buttons, btn::RIGHT);
        let s = parse_ds4(&ds4(0x08, 0x01 | 0x02 | 0x10 | 0x20 | 0x40 | 0x80, 0x03)).unwrap();
        for b in [btn::LB, btn::RB, btn::BACK, btn::START, btn::LSTICK, btn::RSTICK, btn::GUIDE, btn::TOUCH] {
            assert!(s.buttons & b != 0, "missing {b:#x}");
        }
    }

    #[test]
    fn ds4_triggers_and_sticks() {
        let mut r = ds4(0x08, 0, 0);
        r[8] = 200; r[9] = 90; r[1] = 255; r[2] = 0; // left stick: right and UP (PS: y=0 is up)
        let s = parse_ds4(&r).unwrap();
        assert_eq!((s.lt, s.rt), (200, 90));
        assert!(s.left.0 > 32000 && s.left.1 > 32000);
    }

    #[test]
    fn ds4_rejects_garbage() {
        assert!(parse_ds4(&[0x01, 0, 0]).is_none());
        assert!(parse_ds4(&[0x11; 64]).is_none());
    }

    fn bat(p: u8, c: bool) -> Option<Battery> { Some(Battery { percent: p, charging: c }) }

    #[test]
    fn ds4_battery_usb_and_bt() {
        let mut r = ds4(0x08, 0, 0);
        r[30] = 0x08; // no cable, level 8 → 85 %
        assert_eq!(ds4_battery(&r), bat(85, false));
        r[30] = 0x10 | 0x03; // cable, level 3 → 35 % charging
        assert_eq!(ds4_battery(&r), bat(35, true));
        r[30] = 0x10 | 0x0A; // cable, 10 → 100 % charging
        assert_eq!(ds4_battery(&r), bat(100, true));
        r[30] = 0x10 | 0x0B; // full
        assert_eq!(ds4_battery(&r), bat(100, false));
        r[30] = 0x10 | 0x0E; // voltage/temperature error
        assert_eq!(ds4_battery(&r), None);
        r[30] = 0x0A; // no cable, 10 → 100 %
        assert_eq!(ds4_battery(&r), bat(100, false));
        // Bluetooth 0x11 (78 bytes): status[0] at index 32
        let mut b = [0u8; 78];
        b[0] = 0x11; b[32] = 0x04;
        assert_eq!(ds4_battery(&b), bat(45, false));
        // reports without battery: the short BT 0x01, garbage, empty
        assert_eq!(ds4_battery(&[0x01; 10]), None);
        assert_eq!(ds4_battery(&[0x30; 64]), None);
        assert_eq!(ds4_battery(&[]), None);
    }

    #[test]
    fn dualsense_battery_usb_and_bt() {
        let mut r = [0u8; 64];
        r[0] = 0x01;
        r[53] = 0x07; // discharging, level 7 → 75 %
        assert_eq!(dualsense_battery(&r), bat(75, false));
        r[53] = 0x19; // charging, level 9 → 95 %
        assert_eq!(dualsense_battery(&r), bat(95, true));
        r[53] = 0x1A; // charging, level 10 → capped at 100 %
        assert_eq!(dualsense_battery(&r), bat(100, true));
        r[53] = 0x2A; // full
        assert_eq!(dualsense_battery(&r), bat(100, false));
        r[53] = 0xAA; // voltage/temperature error
        assert_eq!(dualsense_battery(&r), None);
        r[53] = 0xF0; // charge error
        assert_eq!(dualsense_battery(&r), None);
        let mut b = [0u8; 78];
        b[0] = 0x31; b[54] = 0x02;
        assert_eq!(dualsense_battery(&b), bat(25, false));
        assert_eq!(dualsense_battery(&[0x01; 10]), None); // short BT report
        assert_eq!(dualsense_battery(&[]), None);
    }

    #[test]
    fn dualsense_fields() {
        let mut r = [0u8; 64];
        r[0] = 0x01; r[1] = 128; r[2] = 128; r[3] = 128; r[4] = 128;
        r[5] = 255; r[6] = 10; // analog triggers
        r[8] = 0x28; // ✕ without d-pad (hat 8)
        r[9] = 0x10; // Create
        r[10] = 0x05; // PS + mute
        let s = parse_dualsense(&r).unwrap();
        assert_eq!((s.lt, s.rt), (255, 10));
        assert_eq!(s.buttons, btn::SOUTH | btn::BACK | btn::GUIDE | btn::MISC);
    }
    // ── Bluetooth ──

    /// Seals a 78-byte input report with its CRC (seed 0xA1), as the controller would send it.
    fn seal_input(r: &mut [u8; 78]) {
        let c = ps_crc32(0xA1, &r[..74]).to_le_bytes();
        r[74..].copy_from_slice(&c);
    }

    #[test]
    fn crc32_with_known_vectors() {
        // «123456789» without a useful seed: CRC-32/ISO-HDLC = 0xCBF43926; with a seed it is computed over [seed] + data.
        // Vectors computed with Python's zlib.crc32 (independent of this implementation).
        assert_eq!(ps_crc32(0xA1, b"123456789"), 0x88ED_2411);
        let mut r = [0u8; 78];
        r[0] = 0x11; r[1] = 0xC0; // DualShock 4, all zero
        assert_eq!(ps_crc32(0xA1, &r[..74]), 0xE586_6583);
        for (i, b) in r.iter_mut().enumerate().take(74).skip(1) { *b = i as u8; }
        r[1] = 1;
        assert_eq!(ps_crc32(0xA1, &r[..74]), 0xA0DC_02D2); // input
        assert_eq!(ps_crc32(0xA2, &r[..74]), 0x7F4E_4C34); // output
    }

    #[test]
    fn output_crc_is_sealed_in_the_last_four_bytes() {
        let mut r = [0u8; 78];
        r[0] = 0x11;
        for (i, b) in r.iter_mut().enumerate().take(74).skip(1) { *b = i as u8; }
        seal_bt_output(&mut r);
        assert_eq!(&r[74..], &0x7F4E_4C34u32.to_le_bytes());
        // and it is not the input CRC: the same report, validated as input, fails
        assert!(!bt_input_crc_ok(&r));
    }

    fn ds4_bt(a: u8, b: u8, c: u8) -> [u8; 78] {
        let mut r = [0u8; 78];
        r[0] = 0x11; r[1] = 0xC0;
        r[3] = 128; r[4] = 128; r[5] = 128; r[6] = 128; // sticks (USB 1..4 → +2)
        r[7] = a; r[8] = b; r[9] = c; // buttons (USB 5..7)
        r[32] = 0x15; // battery: cable, level 5
        seal_input(&mut r);
        r
    }

    #[test]
    fn ds4_bluetooth_buttons_sticks_triggers_battery() {
        let s = parse_ds4_any(&ds4_bt(0x08, 0, 0)).unwrap();
        assert_eq!((s.buttons, s.lt, s.rt, s.left, s.right), (0, 0, 0, (0, 0), (0, 0)));
        let mut r = ds4_bt(0x20 | 0x01, 0x01 | 0x20, 0x01); // ✕ + d-pad up-right (1) ; L1 + Options ; PS
        r[10] = 200; r[11] = 90; r[3] = 255; r[4] = 0; // triggers (USB 8, 9) and left stick right/up
        seal_input(&mut r);
        let s = parse_ds4_any(&r).unwrap();
        assert!(s.buttons & btn::SOUTH != 0 && s.buttons & btn::UP != 0 && s.buttons & btn::RIGHT != 0);
        assert!(s.buttons & btn::LB != 0 && s.buttons & btn::START != 0 && s.buttons & btn::GUIDE != 0);
        assert_eq!((s.lt, s.rt), (200, 90));
        assert!(s.left.0 > 32000 && s.left.1 > 32000);
        assert_eq!(ds4_battery(&r), bat(55, true));
    }

    #[test]
    fn ds4_bluetooth_rejects_bad_crc_and_odd_sizes() {
        let mut r = ds4_bt(0x08, 0, 0);
        r[8] ^= 0x01; // one bit flipped
        assert!(parse_ds4_any(&r).is_none());
        let ok = ds4_bt(0x08, 0, 0);
        assert!(parse_ds4_any(&ok[..77]).is_none());
        // the simple Bluetooth 0x01 report (10 bytes) is still understood until the 0x11 arrives
        let mut simple = [0u8; 10];
        simple[0] = 0x01; simple[1..5].copy_from_slice(&[128; 4]); simple[5] = 0x48;
        assert_eq!(parse_ds4_any(&simple).unwrap().buttons, btn::EAST);
    }

    fn ds_bt(x: u8, hat_face: u8, shoulders: u8, misc: u8) -> [u8; 78] {
        let mut r = [0u8; 78];
        r[0] = 0x31; r[1] = 0x10;
        r[2] = x; r[3] = 128; r[4] = 128; r[5] = 128; // sticks (USB 1..4 → +1)
        r[6] = 255; r[7] = 10; // triggers (USB 5, 6)
        r[9] = hat_face; r[10] = shoulders; r[11] = misc; // buttons (USB 8..10)
        r[54] = 0x19; // charging, level 9
        seal_input(&mut r);
        r
    }

    #[test]
    fn dualsense_bluetooth_fields_and_battery() {
        let r = ds_bt(255, 0x28, 0x10, 0x05);
        let s = parse_dualsense_any(&r).unwrap();
        assert_eq!((s.lt, s.rt), (255, 10));
        assert_eq!(s.buttons, btn::SOUTH | btn::BACK | btn::GUIDE | btn::MISC);
        assert!(s.left.0 > 32000);
        assert_eq!(dualsense_battery(&r), bat(95, true));
    }

    #[test]
    fn dualsense_bluetooth_rejects_bad_crc_and_other_reports() {
        let mut r = ds_bt(128, 0x08, 0, 0);
        r[77] ^= 0xFF;
        assert!(parse_dualsense_any(&r).is_none());
        let mut ds4_like = ds_bt(128, 0x08, 0, 0);
        ds4_like[0] = 0x11; // a 0x11 is not a DualSense report
        assert!(parse_dualsense_any(&ds4_like).is_none());
        assert!(parse_dualsense_any(&[]).is_none());
        // and over USB everything stays the same
        let mut u = [0u8; 64];
        u[0] = 0x01; u[8] = 0x28;
        assert_eq!(parse_dualsense_any(&u).unwrap().buttons, btn::SOUTH);
    }
}
