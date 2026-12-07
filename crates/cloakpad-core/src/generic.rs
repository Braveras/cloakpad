//! Generic HID reader driven by the report descriptor: works for any controller that
//! announces itself as a Joystick (0x01/0x04) or Game Pad (0x01/0x05) and has no reader of its own.
//! WARNING: EXPERIMENTAL: no real controller; tested only with synthetic descriptors and reports.
//!
//! Mapping convention (the most common one in DirectInput):
//! - Left stick = X, Y.
//! - Right stick = Rx, Ry if both exist; otherwise Z, Rz (typical of PS3/Xbox over Bluetooth/Logitech).
//! - Analog triggers: Z, Rz if still free (right stick on Rx/Ry); otherwise
//!   Brake (Simulation 0xC5) / Accelerator (0xC4); otherwise Slider / Dial. First available option, per side.
//! - Hat switch (0x39) -> d-pad (8 positions, or 4 positions in 90° steps); also
//!   the "D-pad" usages 0x90..0x93 if the controller announces them as buttons.
//! - Buttons (page 0x09) in DirectInput order: 1=S(A) 2=E(B) 3=W(X) 4=N(Y) 5=LB 6=RB
//!   7=BACK 8=START 9=L3 10=R3 11=GUIDE. From 12 onward they are ignored. There is no way to know
//!   whether 7/8 are BACK/START or digital L2/R2: BACK/START is assumed.
//! - Axes normalized by their logical minimum/maximum to i16; Y is inverted (HID grows downward).
//! - Reports with a Report ID: the ID with the most mappable fields is used; the others are ignored.
use crate::pad::{btn, hat_to_dpad, PadState};
use hidapi::{HidDevice, HidError, HidResult};
use std::collections::HashMap;

const PAGE_GENERIC: u32 = 0x01;
const PAGE_SIM: u32 = 0x02;
const PAGE_BUTTON: u32 = 0x09;

const fn usage(page: u32, id: u32) -> u32 { (page << 16) | id }
const U_X: u32 = usage(PAGE_GENERIC, 0x30);
const U_Y: u32 = usage(PAGE_GENERIC, 0x31);
const U_Z: u32 = usage(PAGE_GENERIC, 0x32);
const U_RX: u32 = usage(PAGE_GENERIC, 0x33);
const U_RY: u32 = usage(PAGE_GENERIC, 0x34);
const U_RZ: u32 = usage(PAGE_GENERIC, 0x35);
const U_SLIDER: u32 = usage(PAGE_GENERIC, 0x36);
const U_DIAL: u32 = usage(PAGE_GENERIC, 0x37);
const U_HAT: u32 = usage(PAGE_GENERIC, 0x39);
const U_ACCEL: u32 = usage(PAGE_SIM, 0xC4);
const U_BRAKE: u32 = usage(PAGE_SIM, 0xC5);

/// An input field (a single usage unit) of the descriptor.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Field {
    id: u8,
    usage: u32,
    /// Offset in bits from the start of the data (without the Report ID byte).
    off: usize,
    size: usize,
    min: i32,
    max: i32,
}

#[derive(Clone, Copy)]
struct Globals { page: u32, min: i32, max: i32, size: usize, count: usize, id: u8 }

/// Walks the descriptor and returns the variable (non-constant) input fields with their usage.
fn parse_fields(d: &[u8]) -> Vec<Field> {
    let mut out = Vec::new();
    let mut g = Globals { page: 0, min: 0, max: 0, size: 0, count: 0, id: 0 };
    let mut stack: Vec<Globals> = Vec::new();
    let mut offsets: HashMap<u8, usize> = HashMap::new();
    let mut usages: Vec<u32> = Vec::new();
    let (mut umin, mut umax): (Option<u32>, Option<u32>) = (None, None);
    let mut i = 0;
    while i < d.len() {
        let b = d[i];
        if b == 0xFE { // long item: skipped
            let n = d.get(i + 1).copied().unwrap_or(0) as usize;
            i += 3 + n;
            continue;
        }
        let n = match b & 3 { 3 => 4, k => k as usize };
        let Some(data) = d.get(i + 1..i + 1 + n) else { break };
        i += 1 + n;
        let raw = data.iter().enumerate().fold(0u32, |a, (k, &x)| a | (x as u32) << (8 * k));
        let signed = match n { 1 => raw as u8 as i8 as i32, 2 => raw as u16 as i16 as i32, _ => raw as i32 };
        let (ty, tag) = ((b >> 2) & 3, b >> 4);
        let full = |raw: u32, page: u32| if n == 4 { raw } else { (page << 16) | raw };
        match (ty, tag) {
            (1, 0) => g.page = raw,
            (1, 1) => g.min = signed,
            // Misdeclared "signed" maximum (e.g. 0x25 0xFF with minimum 0): read as unsigned.
            (1, 2) => g.max = if g.min >= 0 && signed < g.min { raw as i32 } else { signed },
            (1, 7) => g.size = raw as usize,
            (1, 8) => g.id = raw as u8,
            (1, 9) => g.count = raw as usize,
            (1, 10) => stack.push(g),
            (1, 11) => if let Some(s) = stack.pop() { g = s },
            (2, 0) => usages.push(full(raw, g.page)),
            (2, 1) => umin = Some(full(raw, g.page)),
            (2, 2) => umax = Some(full(raw, g.page)),
            (0, 8) => { // Input
                let off = offsets.entry(g.id).or_insert(0);
                let start = *off;
                *off += g.size * g.count;
                let variable_data = raw & 0x01 == 0 && raw & 0x02 != 0;
                if variable_data && g.size > 0 && g.size <= 32 {
                    let mut list = usages.clone();
                    if let (Some(a), Some(z)) = (umin, umax) {
                        list.extend((a..=z.max(a)).take(256));
                    }
                    for k in 0..g.count {
                        let Some(&u) = list.get(k).or(list.last()) else { break };
                        out.push(Field { id: g.id, usage: u, off: start + k * g.size, size: g.size, min: g.min, max: g.max });
                    }
                }
                usages.clear(); umin = None; umax = None;
            }
            (0, 9) | (0, 10) | (0, 11) | (0, 12) => { usages.clear(); umin = None; umax = None; }
            _ => {}
        }
    }
    out
}

/// Reads `size` bits (≤32) little-endian from bit `off`. `None` if it runs past the report.
fn get_bits(data: &[u8], off: usize, size: usize) -> Option<u32> {
    if size == 0 || size > 32 || (off + size).div_ceil(8) > data.len() { return None; }
    let mut v: u64 = 0;
    for k in 0..size {
        let bit = off + k;
        if data[bit / 8] >> (bit % 8) & 1 != 0 { v |= 1 << k; }
    }
    Some(v as u32)
}

impl Field {
    /// Logical value (signed if the minimum is negative).
    fn value(&self, data: &[u8]) -> Option<i64> {
        let raw = get_bits(data, self.off, self.size)? as i64;
        if self.min < 0 && self.size < 32 && raw & (1 << (self.size - 1)) != 0 { Some(raw - (1 << self.size)) } else { Some(raw) }
    }
    /// Axis → i16 (-32768..32767), optionally inverted.
    fn axis(&self, data: &[u8], invert: bool) -> i16 {
        let Some(v) = self.value(data) else { return 0 };
        let (min, max) = (self.min as i64, self.max as i64);
        if max <= min { return 0; }
        let range = max - min;
        let mut t = v.clamp(min, max) - min;
        if invert { t = range - t; }
        (t * 65535 / range - 32768).clamp(-32768, 32767) as i16
    }
    /// Trigger → 0..255.
    fn trigger(&self, data: &[u8]) -> u8 {
        let Some(v) = self.value(data) else { return 0 };
        let (min, max) = (self.min as i64, self.max as i64);
        if max <= min { return 0; }
        ((v.clamp(min, max) - min) * 255 / (max - min)) as u8
    }
    fn hat(&self, data: &[u8]) -> u32 {
        let Some(v) = self.value(data) else { return 0 };
        let (min, max) = (self.min as i64, self.max as i64);
        if v < min || v > max { return 0; } // out of range = neutral state (null state)
        let idx = (v - min) as u8;
        match max - min + 1 { 8 => hat_to_dpad(idx), 4 => hat_to_dpad(idx * 2), _ => 0 }
    }
}

/// Layout of a controller report, derived from its descriptor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Do the reports carry a Report ID byte at the start?
    numbered: bool,
    report_id: u8,
    left: (Option<Field>, Option<Field>),
    right: (Option<Field>, Option<Field>),
    lt: Option<Field>,
    rt: Option<Field>,
    hat: Option<Field>,
    /// Buttons (and D-pad usages) with the canonical mask they activate.
    buttons: Vec<(Field, u32)>,
}

/// Canonical mask of DirectInput button n (1-based), or of the D-pad usage 0x90..0x93.
fn button_mask(u: u32) -> Option<u32> {
    let (page, id) = (u >> 16, u & 0xFFFF);
    match (page, id) {
        (PAGE_BUTTON, 1) => Some(btn::SOUTH), (PAGE_BUTTON, 2) => Some(btn::EAST),
        (PAGE_BUTTON, 3) => Some(btn::WEST), (PAGE_BUTTON, 4) => Some(btn::NORTH),
        (PAGE_BUTTON, 5) => Some(btn::LB), (PAGE_BUTTON, 6) => Some(btn::RB),
        (PAGE_BUTTON, 7) => Some(btn::BACK), (PAGE_BUTTON, 8) => Some(btn::START),
        (PAGE_BUTTON, 9) => Some(btn::LSTICK), (PAGE_BUTTON, 10) => Some(btn::RSTICK),
        (PAGE_BUTTON, 11) => Some(btn::GUIDE),
        (PAGE_GENERIC, 0x90) => Some(btn::UP), (PAGE_GENERIC, 0x91) => Some(btn::DOWN),
        (PAGE_GENERIC, 0x92) => Some(btn::LEFT), (PAGE_GENERIC, 0x93) => Some(btn::RIGHT),
        _ => None,
    }
}

impl Layout {
    /// Builds the layout from the descriptor; `None` if there is nothing usable.
    pub fn from_descriptor(desc: &[u8]) -> Option<Layout> {
        let fields = parse_fields(desc);
        let numbered = fields.iter().any(|f| f.id != 0);
        let mappable = |f: &Field| {
            matches!(f.usage, U_X | U_Y | U_Z | U_RX | U_RY | U_RZ | U_SLIDER | U_DIAL | U_HAT | U_ACCEL | U_BRAKE) || button_mask(f.usage).is_some()
        };
        // Main Report ID = the one with the most mappable fields.
        let mut counts: HashMap<u8, usize> = HashMap::new();
        for f in fields.iter().filter(|f| mappable(f)) { *counts.entry(f.id).or_default() += 1; }
        let report_id = counts.iter().max_by_key(|(id, c)| (**c, std::cmp::Reverse(**id))).map(|(id, _)| *id)?;
        let fs: Vec<Field> = fields.into_iter().filter(|f| f.id == report_id).collect();
        let find = |u: u32| fs.iter().find(|f| f.usage == u).copied();
        let (x, y, z, rz) = (find(U_X), find(U_Y), find(U_Z), find(U_RZ));
        let (rx, ry) = (find(U_RX), find(U_RY));
        let right = if rx.is_some() && ry.is_some() { (rx, ry) } else if z.is_some() && rz.is_some() { (z, rz) } else { (None, None) };
        let zrz_free = z.is_some() && rz.is_some() && right.0 != z;
        let lt = if zrz_free { z } else { find(U_BRAKE).or(find(U_SLIDER)) };
        let rt = if zrz_free { rz } else { find(U_ACCEL).or(find(U_DIAL)) };
        let buttons: Vec<(Field, u32)> = fs.iter().filter_map(|f| button_mask(f.usage).map(|m| (*f, m))).collect();
        let hat = find(U_HAT);
        if x.is_none() && y.is_none() && hat.is_none() && buttons.is_empty() { return None; }
        Some(Layout { numbered, report_id, left: (x, y), right, lt, rt, hat, buttons })
    }

    /// Converts a raw report (as delivered by hidapi) to `PadState`.
    pub fn parse(&self, report: &[u8]) -> Option<PadState> {
        let data = if self.numbered {
            if report.first() != Some(&self.report_id) { return None; }
            &report[1..]
        } else { report };
        let ax = |f: &Option<Field>, inv: bool| f.map_or(0, |f| f.axis(data, inv));
        let mut buttons = self.hat.map_or(0, |h| h.hat(data));
        for (f, mask) in &self.buttons {
            let pressed = if f.size == 1 { f.value(data) == Some(1) } else { f.value(data).is_some_and(|v| v != 0) };
            if pressed { buttons |= mask; }
        }
        Some(PadState {
            buttons,
            lt: self.lt.map_or(0, |f| f.trigger(data)),
            rt: self.rt.map_or(0, |f| f.trigger(data)),
            left: (ax(&self.left.0, false), ax(&self.left.1, true)),
            right: (ax(&self.right.0, false), ax(&self.right.1, true)),
        })
    }
}

/// Generic controller opened over HID.
pub struct GenericPad {
    dev: HidDevice,
    layout: Layout,
}

impl GenericPad {
    pub fn new(dev: HidDevice) -> HidResult<Self> {
        let mut buf = vec![0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let n = dev.get_report_descriptor(&mut buf)?;
        let layout = Layout::from_descriptor(&buf[..n]).ok_or_else(|| HidError::HidApiError {
            message: "the controller descriptor has no recognizable axes or buttons".into(),
        })?;
        Ok(Self { dev, layout })
    }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        let mut r = [0u8; 256];
        let n = self.dev.read_timeout(&mut r, 100)?;
        if n == 0 { return Ok(None); }
        Ok(self.layout.parse(&r[..n]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `val` into `size` bits starting at bit `off` (little-endian).
    fn put(buf: &mut [u8], off: usize, size: usize, val: u32) {
        for k in 0..size {
            if val >> k & 1 != 0 { buf[(off + k) / 8] |= 1 << ((off + k) % 8); }
        }
    }

    /// Classic: 8-bit X,Y,Rx,Ry + hat (4 bits, 0..7) + 10 buttons. No Report ID.
    const DESC_CLASSIC: &[u8] = &[
        0x05, 0x01, 0x09, 0x05, 0xA1, 0x01,
        0x09, 0x01, 0xA1, 0x00, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02, 0xC0,
        0x09, 0x01, 0xA1, 0x00, 0x09, 0x33, 0x09, 0x34, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02, 0xC0,
        0x09, 0x39, 0x15, 0x00, 0x25, 0x07, 0x35, 0x00, 0x46, 0x3B, 0x01, 0x65, 0x14, 0x75, 0x04, 0x95, 0x01, 0x81, 0x42,
        0x65, 0x00, 0x75, 0x04, 0x95, 0x01, 0x81, 0x03,
        0x05, 0x09, 0x19, 0x01, 0x29, 0x0A, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x0A, 0x81, 0x02,
        0x75, 0x01, 0x95, 0x06, 0x81, 0x03,
        0xC0,
    ];

    /// Signed 16-bit sticks (X,Y,Rx,Ry) + triggers on Z/Rz (8 bits) + 8 buttons.
    const DESC_ZRZ_TRIGGERS: &[u8] = &[
        0x05, 0x01, 0x09, 0x05, 0xA1, 0x01,
        0x09, 0x30, 0x09, 0x31, 0x09, 0x33, 0x09, 0x34, 0x16, 0x00, 0x80, 0x26, 0xFF, 0x7F, 0x75, 0x10, 0x95, 0x04, 0x81, 0x02,
        0x09, 0x32, 0x09, 0x35, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02,
        0x05, 0x09, 0x19, 0x01, 0x29, 0x08, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02,
        0xC0,
    ];

    /// Xbox style over Bluetooth: Report ID 1; 16-bit X,Y,Z,Rz; 10-bit brake/accelerator;
    /// hat 1..8; 15 buttons.
    const DESC_XBOX_BT: &[u8] = &[
        0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0x85, 0x01,
        0x09, 0x30, 0x09, 0x31, 0x09, 0x32, 0x09, 0x35, 0x15, 0x00, 0x27, 0xFF, 0xFF, 0x00, 0x00, 0x75, 0x10, 0x95, 0x04, 0x81, 0x02,
        0x05, 0x02, 0x09, 0xC5, 0x09, 0xC4, 0x15, 0x00, 0x26, 0xFF, 0x03, 0x75, 0x0A, 0x95, 0x02, 0x81, 0x02,
        0x75, 0x0C, 0x95, 0x01, 0x81, 0x03,
        0x05, 0x01, 0x09, 0x39, 0x15, 0x01, 0x25, 0x08, 0x35, 0x00, 0x46, 0x3B, 0x01, 0x66, 0x14, 0x00, 0x75, 0x04, 0x95, 0x01, 0x81, 0x42,
        0x05, 0x09, 0x19, 0x01, 0x29, 0x0F, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x0F, 0x81, 0x02,
        0x75, 0x01, 0x95, 0x01, 0x81, 0x03,
        0xC0,
    ];

    #[test]
    fn classic_parses_fields() {
        let fs = parse_fields(DESC_CLASSIC);
        assert_eq!(fs.len(), 4 + 1 + 10);
        assert_eq!((fs[0].usage, fs[0].off, fs[0].size, fs[0].max), (U_X, 0, 8, 255));
        assert_eq!((fs[3].usage, fs[3].off), (U_RY, 24));
        assert_eq!((fs[4].usage, fs[4].off, fs[4].size, fs[4].max), (U_HAT, 32, 4, 7));
        assert_eq!((fs[5].usage, fs[5].off), (usage(PAGE_BUTTON, 1), 40));
        assert_eq!((fs[14].usage, fs[14].off), (usage(PAGE_BUTTON, 10), 49));
    }

    #[test]
    fn classic_report() {
        let l = Layout::from_descriptor(DESC_CLASSIC).unwrap();
        assert!(!l.numbered);
        // X center, Y fully up (0), Rx max, Ry center; hat=2 (right); buttons 1, 3 and 10.
        let r = [0x80, 0x00, 0xFF, 0x80, 0x02, 0b0000_0101, 0b0000_0010];
        let s = l.parse(&r).unwrap();
        assert!(s.left.0.abs() < 300);
        assert_eq!(s.left.1, 32767); // HID Y 0 = up → positive
        assert_eq!(s.right.0, 32767);
        assert!(s.right.1.abs() < 300);
        assert_eq!(s.buttons, btn::SOUTH | btn::WEST | btn::RSTICK | btn::RIGHT);
        assert_eq!((s.lt, s.rt), (0, 0));
        // Hat out of range (8) = nothing pressed.
        let r = [0x80, 0x80, 0x80, 0x80, 0x08, 0, 0];
        assert_eq!(l.parse(&r).unwrap().buttons, 0);
    }

    #[test]
    fn triggers_on_z_rz_and_signed_axes() {
        let l = Layout::from_descriptor(DESC_ZRZ_TRIGGERS).unwrap();
        assert!(l.lt.is_some() && l.rt.is_some());
        let mut r = [0u8; 11];
        put(&mut r, 0, 16, 1000u32);
        put(&mut r, 16, 16, (-2000i32) as u32 & 0xFFFF);
        put(&mut r, 32, 16, 0x8000); // Rx = -32768
        put(&mut r, 48, 16, 0x7FFF); // Ry = 32767 (down) → -32768
        put(&mut r, 64, 8, 255);
        put(&mut r, 72, 8, 0x80);
        put(&mut r, 80, 8, 0b1000_0011);
        let s = l.parse(&r).unwrap();
        assert!((s.left.0 - 1000).abs() <= 1);
        assert!((s.left.1 - 2000).abs() <= 1); // -2000 (up in HID) → +2000
        assert_eq!(s.right, (-32768, -32768));
        assert_eq!((s.lt, s.rt), (255, 128));
        assert_eq!(s.buttons, btn::SOUTH | btn::EAST | btn::START);
    }

    #[test]
    fn report_id_right_stick_on_z_rz_and_brake_accelerator() {
        let l = Layout::from_descriptor(DESC_XBOX_BT).unwrap();
        assert!(l.numbered);
        assert_eq!(l.report_id, 1);
        let mut r = [0u8; 17];
        r[0] = 1;
        {
            let d = &mut r[1..];
            put(d, 0, 16, 0x8000); // X center
            put(d, 16, 16, 0); // Y up
            put(d, 32, 16, 0xFFFF); // Z = right X at maximum
            put(d, 48, 16, 0x8000); // Rz = right Y center
            put(d, 64, 10, 1023); // brake = LT
            put(d, 74, 10, 0); // accelerator = RT
            put(d, 96, 4, 3); // hat 3 (range 1..8) → index 2 = right
            put(d, 100 + 4, 1, 1); // button 5 = LB
            put(d, 100 + 10, 1, 1); // button 11 = GUIDE
        }
        let s = l.parse(&r).unwrap();
        assert!(s.left.0.abs() <= 1);
        assert_eq!(s.left.1, 32767);
        assert_eq!(s.right.0, 32767);
        assert!(s.right.1.abs() <= 1);
        assert_eq!((s.lt, s.rt), (255, 0));
        assert_eq!(s.buttons, btn::RIGHT | btn::LB | btn::GUIDE);
        // Another Report ID is ignored.
        r[0] = 2;
        assert!(l.parse(&r).is_none());
    }

    #[test]
    fn empty_descriptor_is_not_a_pad() {
        assert!(Layout::from_descriptor(&[]).is_none());
    }

    #[test]
    fn truncated_descriptor_does_not_panic() {
        for n in 0..DESC_XBOX_BT.len() { let _ = Layout::from_descriptor(&DESC_XBOX_BT[..n]); }
        let l = Layout::from_descriptor(DESC_CLASSIC).unwrap();
        assert!(l.parse(&[0x80]).is_some()); // short report: out-of-range fields → 0
    }
}
