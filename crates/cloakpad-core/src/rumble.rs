//! Rumble back to the physical controller: what the game sends to the virtual controller (large and
//! small motors) is translated into the real controller's output report. Everything here is pure logic (no I/O or
//! clock of its own: time comes in as a parameter) so that it can be tested without hardware.
//!
//! ## Switch Pro Controller (format verified; the feel only with the controller in hand)
//!
//! Output report `0x10` ("rumble only"), per dekuNukem/Nintendo_Switch_Reverse_Engineering,
//! `bluetooth_hid_notes.md` («OUTPUT 0x10», «Rumble data») and `rumble_data_table.md`:
//!
//! ```text
//! byte 0      0x10
//! byte 1      packet counter, 0x0..0xF, +1 per packet sent (wraps around)
//! bytes 2..5  rumble data of the left actuator (4 bytes)
//! bytes 6..9  rumble data of the right actuator  (4 bytes)
//! ```
//!
//! Each actuator is 4 bytes: high band (2 bytes) and low band (2 bytes):
//!
//! ```text
//! byte 0  = hf & 0xFF                      hf: high frequency, 0x0004..0x01FC in steps of 4
//! byte 1  = hf_amp + (hf >> 8)             hf_amp = amplitude_index * 2 (0x00..0xC8 safe)
//! byte 2  = lf + (lf_amp >> 8)             lf: low frequency, 0x01..0x7F
//! byte 3  = lf_amp & 0xFF                  lf_amp = amplitude_index / 2 + 0x40 (| 0x8000 if the index is odd)
//! ```
//!
//! Encoded frequency: `enc = round(log2(freq / 10) * 32)`; `hf = (enc - 0x60) * 4`; `lf = enc - 0x40`.
//! Amplitude (0.0..1.0) to index: `round(log2(amp * 8.7) * 32)` if amp > 0.23, `round(log2(amp * 17) * 16)`
//! if amp > 0.12, and 0 (off) below that. The source's table marks amplitude 1.0 as the "safe maximum"
//! (index 100: HA `C8`, LA `00 72`); higher ones "are not safe for linear resonant actuators",
//! so here the index is ALWAYS clamped to 100. The neutral (off) value is `00 01 40 40` (320 Hz, 0.0; 160 Hz, 0.0).
//!
//! Conversion used: LARGE motor → low band at ~160 Hz; SMALL motor → high band at ~320 Hz; the same pair of
//! data on both actuators. It is a simple approximation (Xbox/PlayStation motors are rotating masses,
//! the Switch's are linear actuators), but it is safe and noticeable.
//!
//! ## DualShock 4 / DualSense (EXPERIMENTAL, disabled)
//!
//! Formats of the USB output reports according to Linux's `hid-playstation` driver. They could not be checked
//! against a real controller or first-hand documentation in this environment, so they are only generated if
//! `experimental = true` is explicitly requested (in the engine it is a constant set to `false`); the tests only pin the format.

/// Rumble requested by a game: intensity of each motor (0..=255).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vibration {
    /// Large motor (low frequencies).
    pub large: u8,
    /// Small motor (high frequencies).
    pub small: u8,
}

impl Vibration {
    pub const OFF: Vibration = Vibration { large: 0, small: 0 };
    pub fn is_off(self) -> bool { self == Self::OFF }
}

/// Applies the global strength (0..=100 %) to both motors.
pub fn scale(v: Vibration, strength_pct: u8) -> Vibration {
    let p = strength_pct.min(100) as u32;
    let f = |m: u8| ((m as u32 * p + 50) / 100) as u8;
    Vibration { large: f(v.large), small: f(v.small) }
}

/// What rumble the controller should carry now: the game's (if there is emulation and it is enabled) or the
/// test's (if one is running); off in any other case. Already scaled by the strength.
pub fn target(emulating: bool, enabled: bool, strength: u8, game: Vibration, test: Option<Vibration>) -> Vibration {
    if let Some(t) = test { return scale(t, strength); }
    if emulating && enabled { scale(game, strength) } else { Vibration::OFF }
}

// ───────────────────────── Switch Pro: HD rumble data ─────────────────────────

/// Frequency of the low band (Hz) and of the high band (Hz) used.
pub const LOW_HZ: f32 = 160.0;
pub const HIGH_HZ: f32 = 320.0;
/// Maximum allowed amplitude index (amplitude 1.0 = the source's "safe maximum").
pub const MAX_AMP_IDX: u8 = 100;

fn freq_code(hz: f32) -> u8 { ((hz.clamp(0.0, 1252.0) / 10.0).log2() * 32.0).round() as u8 }

/// Amplitude index (0 = off) of an amplitude 0.0..=1.0, limited to [`MAX_AMP_IDX`].
pub fn amp_index(amp: f32) -> u8 {
    let amp = amp.clamp(0.0, 1.0);
    let idx = if amp > 0.23 { ((amp * 8.7).log2() * 32.0).round() }
        else if amp > 0.12 { ((amp * 17.0).log2() * 16.0).round() }
        else { 0.0 };
    (idx as u8).min(MAX_AMP_IDX)
}

/// Four rumble bytes of a Pro Controller actuator.
pub fn switch_rumble_bytes(low_amp: f32, high_amp: f32) -> [u8; 4] {
    let hf: u16 = (freq_code(HIGH_HZ) as u16 - 0x60) * 4;
    let lf: u8 = freq_code(LOW_HZ) - 0x40;
    let hi = amp_index(high_amp);
    let lo = amp_index(low_amp);
    let hf_amp = hi * 2;
    let lf_amp: u16 = (lo / 2) as u16 + 0x40 + if lo % 2 == 1 { 0x8000 } else { 0 };
    [
        (hf & 0xFF) as u8,
        hf_amp + ((hf >> 8) & 0xFF) as u8,
        lf + ((lf_amp >> 8) & 0xFF) as u8,
        (lf_amp & 0xFF) as u8,
    ]
}

/// Complete output report 0x10 (10 bytes; hidapi pads up to the report size).
pub fn switch_report(counter: u8, v: Vibration) -> Vec<u8> {
    let d = switch_rumble_bytes(v.large as f32 / 255.0, v.small as f32 / 255.0);
    let mut r = vec![0x10, counter & 0x0F];
    r.extend_from_slice(&d);
    r.extend_from_slice(&d);
    r
}

// ───────────────────────── PlayStation (experimental) ─────────────────────────

/// DualShock 4 over USB: 32-byte report 0x05. `hid-playstation` flags: valid_flag0 bit 0 = update
/// motors. motor_right (small) in byte 4 and motor_left (large) in 5. Does not touch the light bar.
pub fn ds4_report(v: Vibration) -> Vec<u8> {
    let mut r = vec![0u8; 32];
    r[0] = 0x05;
    r[1] = 0x01;
    r[4] = v.small;
    r[5] = v.large;
    r
}

/// DualSense over USB: 63-byte report 0x02. valid_flag0 bits 0 (compatible vibration) and 1 (haptics
/// selection); valid_flag2 bit 2 (compatible vibration, new firmware). motor_right (small) in byte 3 and
/// motor_left (large) in 4.
pub fn dualsense_report(v: Vibration) -> Vec<u8> {
    let mut r = vec![0u8; 63];
    r[0] = 0x02;
    r[1] = 0x01 | 0x02;
    r[3] = v.small;
    r[4] = v.large;
    r[40] = 0x04;
    r
}

// ───────────────────────── Driver: cadence, counter and shutoff ─────────────────────────

/// Minimum spacing between reports (≤ 60 Hz).
pub const MIN_INTERVAL_MS: u64 = 17;
/// With rumble running and unchanged, it is refreshed at this rate (the controller does not hold it by itself).
pub const KEEPALIVE_MS: u64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Switch, Ds4, DualSense }

/// Decides WHICH report to send and WHEN for a controller model. Does no I/O: returns the bytes.
#[derive(Debug)]
pub struct RumbleDriver {
    kind: Kind,
    counter: u8,
    cur: Vibration,
    last_ms: Option<u64>,
}

impl RumbleDriver {
    /// `None` if the model does not support rumble (or it is PlayStation and `experimental` was not enabled).
    pub fn new(model: crate::pad::PadModel, experimental: bool) -> Option<Self> {
        use crate::pad::PadModel::*;
        let kind = match model {
            SwitchPro => Kind::Switch,
            DualShock4 if experimental => Kind::Ds4,
            DualSense if experimental => Kind::DualSense,
            _ => return None,
        };
        Some(Self { kind, counter: 0, cur: Vibration::OFF, last_ms: None })
    }

    fn build(&mut self, v: Vibration) -> Vec<u8> {
        self.cur = v;
        match self.kind {
            Kind::Switch => {
                let r = switch_report(self.counter, v);
                self.counter = (self.counter + 1) & 0x0F;
                r
            }
            Kind::Ds4 => ds4_report(v),
            Kind::DualSense => dualsense_report(v),
        }
    }

    /// One step of the loop: report to send now (if due) to reach `target`.
    pub fn step(&mut self, now_ms: u64, target: Vibration) -> Option<Vec<u8>> {
        if target.is_off() && self.cur.is_off() { return None; }
        let wait = if target != self.cur { MIN_INTERVAL_MS } else { KEEPALIVE_MS };
        if self.last_ms.is_some_and(|l| now_ms.wrapping_sub(l) < wait) { return None; }
        self.last_ms = Some(now_ms);
        Some(self.build(target))
    }

    /// "Rumble off" report, without waiting for the cadence and even if it was already recorded as off
    /// (on stop, disabling Cloak, losing the controller or closing: better to repeat than leave it rumbling).
    pub fn off(&mut self, now_ms: u64) -> Vec<u8> {
        self.last_ms = Some(now_ms);
        self.build(Vibration::OFF)
    }

    /// Report for `v` without waiting for the cadence (rumble test: the result of the send is wanted).
    pub fn force(&mut self, now_ms: u64, v: Vibration) -> Vec<u8> {
        self.last_ms = Some(now_ms);
        self.build(v)
    }

    /// Is rumble on according to the last thing sent?
    pub fn is_on(&self) -> bool { !self.cur.is_off() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::PadModel;

    #[test]
    fn off_is_the_sources_neutral() {
        assert_eq!(switch_rumble_bytes(0.0, 0.0), [0x00, 0x01, 0x40, 0x40]);
        let r = switch_report(0, Vibration::OFF);
        assert_eq!(r, vec![0x10, 0, 0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
    }

    #[test]
    fn amplitude_indices_from_the_table() {
        assert_eq!(amp_index(0.0), 0);
        assert_eq!(amp_index(0.1), 0);
        assert_eq!(amp_index(1.0), 100); // HA c8 / LA 00 72
        assert_eq!(amp_index(0.5), 68); // 0.501 = HA 88 / LA 00 62
        assert_eq!(amp_index(0.25), 36);
        assert_eq!(amp_index(0.28), 41);
        assert_eq!(amp_index(5.0), 100); // never above the safe maximum
        assert_eq!(amp_index(f32::NAN), 0);
    }

    #[test]
    fn bytes_at_full_amplitude() {
        // alta: hf=0x0100 → [0x00, 0xC8+0x01]; baja: lf=0x40, lf_amp=0x0072 → [0x40, 0x72]
        assert_eq!(switch_rumble_bytes(1.0, 1.0), [0x00, 0xC9, 0x40, 0x72]);
        // low band only
        assert_eq!(switch_rumble_bytes(1.0, 0.0), [0x00, 0x01, 0x40, 0x72]);
        // high band only
        assert_eq!(switch_rumble_bytes(0.0, 1.0), [0x00, 0xC9, 0x40, 0x40]);
        // odd index → bit 0x8000 of lf_amp in byte 2
        let b = switch_rumble_bytes(0.28, 0.0); // idx 41 → lf_amp 0x8054
        assert_eq!((b[2], b[3]), (0x40 + 0x80, 0x54));
    }

    #[test]
    fn never_exceeds_the_safe_maximum() {
        for i in 0..=255u8 {
            for j in [0u8, 77, 255] {
                let r = switch_report(0, Vibration { large: i, small: j });
                let (hf_amp, lf_amp_lo) = (r[3] & 0xFE, r[5]);
                assert!(hf_amp <= 0xC8, "{r:02X?}");
                assert!(lf_amp_lo <= 0x72, "{r:02X?}");
                assert_eq!(r[2..6], r[6..10]); // same data on both actuators
            }
        }
    }

    #[test]
    fn strength_scaling() {
        let v = Vibration { large: 200, small: 100 };
        assert_eq!(scale(v, 100), v);
        assert_eq!(scale(v, 50), Vibration { large: 100, small: 50 });
        assert_eq!(scale(v, 0), Vibration::OFF);
        assert_eq!(scale(v, 250), v); // clamped to 100
        assert_eq!(scale(Vibration { large: 255, small: 255 }, 50), Vibration { large: 128, small: 128 });
    }

    #[test]
    fn target_by_state() {
        let g = Vibration { large: 255, small: 10 };
        let test = Some(Vibration { large: 200, small: 200 });
        assert_eq!(target(true, true, 100, g, None), g);
        assert_eq!(target(false, true, 100, g, None), Vibration::OFF); // without Cloak
        assert_eq!(target(true, false, 100, g, None), Vibration::OFF); // disabled
        assert_eq!(target(true, true, 0, g, None), Vibration::OFF);
        assert_eq!(target(false, false, 50, g, test), Vibration { large: 100, small: 100 }); // the test takes precedence
    }

    #[test]
    fn counter_increments_0_to_15() {
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        let mut seen = vec![];
        let mut t = 0u64;
        for i in 0..20u8 {
            t += 20;
            let r = d.step(t, Vibration { large: i + 1, small: 0 }).unwrap();
            seen.push(r[1]);
        }
        let want: Vec<u8> = (0..20u8).map(|i| i % 16).collect();
        assert_eq!(seen, want);
    }

    #[test]
    fn max_cadence_60_hz_and_refresh() {
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        let v = Vibration { large: 255, small: 0 };
        assert!(d.step(0, v).is_some());
        assert!(d.step(5, Vibration { large: 100, small: 0 }).is_none()); // too early
        assert!(d.step(16, Vibration { large: 100, small: 0 }).is_none());
        assert!(d.step(17, Vibration { large: 100, small: 0 }).is_some());
        // unchanged: refresh every 50 ms
        assert!(d.step(40, Vibration { large: 100, small: 0 }).is_none());
        assert!(d.step(67, Vibration { large: 100, small: 0 }).is_some());
        // 1 s of continuous changes never exceeds 60 reports
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        let n = (0..1000u64).filter(|t| d.step(*t, Vibration { large: (*t % 200 + 1) as u8, small: 0 }).is_some()).count();
        assert!(n <= 60, "{n}");
    }

    #[test]
    fn off_on_stop_and_forced() {
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        assert!(d.step(0, Vibration::OFF).is_none()); // already off: nothing to send
        d.step(0, Vibration { large: 255, small: 255 }).unwrap();
        assert!(d.is_on());
        let off = d.step(20, Vibration::OFF).unwrap(); // the game stops
        assert_eq!(off[2..6], [0x00, 0x01, 0x40, 0x40]);
        assert!(!d.is_on());
        assert!(d.step(100, Vibration::OFF).is_none());
        // off() always returns the report, even if already off and without waiting for the cadence
        let again = d.off(101);
        assert_eq!(again[0], 0x10);
        assert_eq!(again[2..6], [0x00, 0x01, 0x40, 0x40]);
        d.step(200, Vibration { large: 9, small: 9 }).unwrap();
        let o = d.off(201); // 1 ms later: ignores the cadence
        assert_eq!(o[3], 0x01);
        assert!(!d.is_on());
    }

    #[test]
    fn unsupported_or_experimental_models() {
        assert!(RumbleDriver::new(PadModel::SwitchPro, false).is_some());
        assert!(RumbleDriver::new(PadModel::Generic, true).is_none());
        // PlayStation: disabled unless experimental
        assert!(RumbleDriver::new(PadModel::DualShock4, false).is_none());
        assert!(RumbleDriver::new(PadModel::DualSense, false).is_none());
        let mut d = RumbleDriver::new(PadModel::DualShock4, true).unwrap();
        assert_eq!(d.step(0, Vibration { large: 9, small: 3 }).unwrap(), ds4_report(Vibration { large: 9, small: 3 }));
        let mut d = RumbleDriver::new(PadModel::DualSense, true).unwrap();
        assert_eq!(d.off(0), dualsense_report(Vibration::OFF));
    }

    #[test]
    fn playstation_report_format() {
        let v = Vibration { large: 0xAA, small: 0x55 };
        let r = ds4_report(v);
        assert_eq!((r.len(), r[0], r[1], r[4], r[5]), (32, 0x05, 0x01, 0x55, 0xAA));
        assert!(r[6..9].iter().all(|b| *b == 0)); // does not touch the light bar
        let r = dualsense_report(v);
        assert_eq!((r.len(), r[0], r[1], r[3], r[4], r[40]), (63, 0x02, 0x03, 0x55, 0xAA, 0x04));
    }
}
