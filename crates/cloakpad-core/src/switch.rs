//! Nintendo Switch Pro Controller over USB and Bluetooth (protocol according to
//! dekuNukem/Nintendo_Switch_Reverse_Engineering, `bluetooth_hid_notes.md`, `imu_sensor_notes.md`, `spi_flash_notes.md`).
//!
//! Over USB the controller is activated with the `0x80` commands («USB» section of the notes). Over Bluetooth there are NO
//! `0x80` commands: the controller starts by sending simple `0x3F` reports and must be asked for standard mode with subcommand
//! `0x03` (argument `0x30`) inside an `0x01` output report (counter, 8 bytes of neutral rumble,
//! subcommand, arguments). From then on the `0x30` report, the `0x21` reply to subcommands (IMU `0x40`, SPI `0x10`,
//! player light `0x30`, rumble `0x48`) and HD rumble (`0x10` output report) have exactly the same
//! offsets as over USB, so parsing is shared. The practical difference on Windows is the size: the `0x01`
//! output report over Bluetooth is 49 bytes (id + 48), not 64, and a `write` of any other size is rejected by the HID stack.
//!
//! WARNING: the Bluetooth path is implemented from the documentation and tested with synthetic reports, but still to be
//! verified with a real controller paired over Bluetooth.
use crate::pad::Bus;
use hidapi::{HidDevice, HidResult};

pub const VID: u16 = 0x057E;
pub const PID: u16 = 0x2009;

pub struct ProController {
    dev: HidDevice,
    counter: std::cell::Cell<u8>,
    /// Consecutive reports with the IMU at zero (see `poll`: another program may have turned it off) and when the command was resent.
    imu_zero_run: std::cell::Cell<u32>,
    imu_kick: std::cell::Cell<Option<Instant>>,
    /// IMU calibration read from the controller's SPI (or the theoretical one if it did not answer).
    imu: ImuCal,
    /// Where `imu` came from (for diagnostics).
    imu_cal_source: ImuCalSource,
    bus: Bus,
    /// Bluetooth: consecutive simple 0x3F reports (the controller is not in standard mode) and when the command was resent.
    simple_run: std::cell::Cell<u32>,
    mode_kick: std::cell::Cell<Option<Instant>>,
}

/// Player-light bitfield for subcommand 0x30: only the first LED lit ("player 1").
pub const PLAYER_1_LIGHT: u8 = 0x01;

/// Size of the 0x01 output report (subcommands): USB 64 bytes, Bluetooth 49 (id + 48).
pub const OUT_LEN_USB: usize = 64;
pub const OUT_LEN_BT: usize = 49;
/// Neutral rumble (HD rumble "stopped") of the 0x01 and 0x10 reports.
pub const RUMBLE_NEUTRAL: [u8; 8] = [0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40];

/// 0x01 output report with a subcommand: `[0x01, counter, 8 bytes of neutral rumble, subcommand, args…]`
/// padded with zeros up to `len`.
pub fn subcommand_report(counter: u8, sub: u8, args: &[u8], len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len.max(11 + args.len())];
    buf[0] = 0x01;
    buf[1] = counter & 0x0F;
    buf[2..10].copy_from_slice(&RUMBLE_NEUTRAL);
    buf[10] = sub;
    buf[11..11 + args.len()].copy_from_slice(args);
    buf
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    pub buttons: u32, // bits: see BUTTON_NAMES
    pub left: (u16, u16),
    pub right: (u16, u16),
    pub battery: u8,
    /// The 3 IMU samples of the 0x30 report (each: accelerometer xyz + gyroscope xyz, raw i16).
    pub imu: Option<[[i16; 6]; 3]>,
}

pub const BUTTON_NAMES: [&str; 22] = [
    "Y", "X", "B", "A", "SR_R", "SL_R", "R", "ZR", // byte 3
    "-", "+", "R3", "L3", "Home", "Cap", "?", "?", // byte 4
    "Down", "Up", "Right", "Left", "SR_L", "SL_L", // byte 5 (L and ZL below)
];

impl ProController {
    /// Opens THAT specific device (by path), to avoid confusing two identical controllers.
    pub fn open_path(api: &hidapi::HidApi, path: &std::ffi::CStr, bus: Bus) -> HidResult<Self> {
        let dev = api.open_path(path)?;
        let mut c = Self {
            dev, counter: Default::default(), imu_zero_run: Default::default(), imu_kick: Default::default(),
            imu: ImuCal::THEORETICAL, imu_cal_source: ImuCalSource::Theoretical,
            bus, simple_run: Default::default(), mode_kick: Default::default(),
        };
        c.handshake()?;
        Ok(c)
    }

    pub fn bus(&self) -> Bus { self.bus }

    /// Reads a report as it arrives (diagnostics: `cloakpad-cli pad-info --probe`).
    pub fn read_raw(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        self.dev.read_timeout(buf, timeout_ms)
    }

    pub fn imu_cal(&self) -> &ImuCal { &self.imu }

    /// Sends an output report as is (the first byte is the report id; hidapi pads up to the size).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> {
        self.dev.write(data).map(|_| ())
    }

    fn send_usb(&self, cmd: u8) -> HidResult<Vec<u8>> {
        let mut buf = [0u8; 64];
        buf[0] = 0x80;
        buf[1] = cmd;
        self.dev.write(&buf)?;
        let mut resp = [0u8; 64];
        let n = self.dev.read_timeout(&mut resp, 500)?;
        Ok(resp[..n].to_vec())
    }

    fn handshake(&mut self) -> HidResult<()> {
        if self.bus == Bus::Bluetooth {
            // No 0x80 commands (they only exist over USB). The controller is in simple mode (0x3F): standard 0x30 is requested,
            // waiting for the 0x21 ack; if the first command is lost (freshly woken controller) it is repeated once.
            if self.subcommand_reply(0x03, &[0x30], IMU_REPLY_TIMEOUT)?.is_none() {
                let _ = self.subcommand_reply(0x03, &[0x30], IMU_REPLY_TIMEOUT)?;
            }
            // HD rumble enabled (0x48) and player 1 light (0x30): with it the controller stops blinking "unassigned".
            let _ = self.subcommand_reply(0x48, &[0x01], IMU_REPLY_TIMEOUT);
            let _ = self.subcommand_reply(0x30, &[PLAYER_1_LIGHT], IMU_REPLY_TIMEOUT);
        } else {
            // 0x01 status/MAC, 0x02 UART handshake, 0x04 force USB-only (no timeout to Bluetooth)
            for cmd in [0x01u8, 0x02, 0x04] {
                self.send_usb(cmd)?;
            }
            // Full report mode 0x30
            self.subcommand(0x03, &[0x30])?;
        }
        // IMU: subcommand 0x40 (enable IMU) and SPI calibration. All of this is optional: if the controller does not
        // answer, we carry on with the theoretical calibration and the connection is unaffected.
        let _ = self.subcommand_reply(0x40, &[0x01], IMU_REPLY_TIMEOUT);
        let (cal, src) = self.read_imu_cal();
        self.imu = cal;
        self.imu_cal_source = src;
        Ok(())
    }

    /// Sends a subcommand and waits for its reply (0x21 report with the same subcommand id at byte 14),
    /// discarding input reports that arrive in the meantime. `Ok(None)` = no reply in time.
    fn subcommand_reply(&self, sub: u8, args: &[u8], timeout: Duration) -> HidResult<Option<[u8; 64]>> {
        self.subcommand(sub, args)?;
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            let mut r = [0u8; 64];
            let n = self.dev.read_timeout(&mut r, 50)?;
            if n >= 15 && r[0] == 0x21 && r[14] == sub { return Ok(Some(r)); }
        }
        Ok(None)
    }

    /// Reads `len` (≤ 29) bytes from the controller's SPI flash (subcommand 0x10). None if it does not answer or the reply
    /// does not match that address.
    fn spi_read(&self, addr: u32, len: u8) -> Option<Vec<u8>> {
        let a = addr.to_le_bytes();
        for _ in 0..2 {
            let r = self.subcommand_reply(0x10, &[a[0], a[1], a[2], a[3], len], IMU_REPLY_TIMEOUT).ok().flatten()?;
            if let Some(d) = parse_spi_reply(&r, addr, len) { return Some(d); }
        }
        None
    }

    /// IMU calibration: first the user one (0x8026, valid if it starts with the B2 A1 mark), then the
    /// factory one (0x6020). Source: dekuNukem/Nintendo_Switch_Reverse_Engineering, spi_flash_notes.md
    /// («Factory configuration and calibration» / «User calibration»).
    fn read_imu_cal(&self) -> (ImuCal, ImuCalSource) {
        if let Some(m) = self.spi_read(0x8026, 26) {
            if m.len() == 26 && m[0] == 0xB2 && m[1] == 0xA1 {
                if let Some(c) = ImuCal::parse(&m[2..26]) { return (c, ImuCalSource::User); }
            }
        }
        if let Some(f) = self.spi_read(0x6020, 24) {
            if let Some(c) = ImuCal::parse(&f) { return (c, ImuCalSource::Factory); }
        }
        (ImuCal::THEORETICAL, ImuCalSource::Theoretical)
    }

    pub fn subcommand(&self, sub: u8, args: &[u8]) -> HidResult<()> {
        let len = if self.bus == Bus::Bluetooth { OUT_LEN_BT } else { OUT_LEN_USB };
        let buf = subcommand_report(self.counter.get(), sub, args, len);
        self.counter.set((self.counter.get() + 1) & 0x0F);
        self.dev.write(&buf)?;
        Ok(())
    }

    /// Reads a 0x30 report; None if it is another type or on timeout.
    pub fn poll(&self) -> HidResult<Option<State>> {
        let mut r = [0u8; 64];
        let n = self.dev.read_timeout(&mut r, 100)?;
        if n > 0 && std::env::var("CLOAKPAD_DEBUG").is_ok() {
            println!("raw id={:02X} len={n} {:02X?}", r[0], &r[..n.min(16)]);
        }
        // Bluetooth: if the controller wakes from sleep or reconnects in simple mode (0x3F), the standard-mode command is repeated.
        if self.bus == Bus::Bluetooth && n > 0 {
            if r[0] == 0x3F {
                let run = self.simple_run.get() + 1;
                self.simple_run.set(run);
                if run >= SIMPLE_REPORTS_BEFORE_KICK && self.mode_kick.get().is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                    self.mode_kick.set(Some(Instant::now()));
                    let _ = self.subcommand(0x03, &[0x30]);
                }
            } else if r[0] == 0x30 {
                self.simple_run.set(0);
            }
        }
        let Some(s) = parse_standard(&r[..n]) else { return Ok(None) };
        let imu = s.imu;
        // Another program (e.g. Steam when the controller reappears after hiding it) can turn the IMU off: the report keeps
        // arriving but with zeroed samples. A live accelerometer never gives an exact 0 on all three axes for
        // 0.4 s, so "enable IMU" is resent (at most once per second).
        if let Some(raw) = &imu {
            if raw.iter().all(|s| s[..3] == [0, 0, 0]) {
                let run = self.imu_zero_run.get() + 1;
                self.imu_zero_run.set(run);
                if run >= IMU_DEAD_REPORTS && self.imu_kick.get().is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                    self.imu_kick.set(Some(Instant::now()));
                    let _ = self.subcommand(0x40, &[0x01]);
                }
            } else {
                self.imu_zero_run.set(0);
            }
        }
        Ok(Some(s))
    }
}

/// Consecutive simple 0x3F reports (Bluetooth) after which "standard mode" is resent.
const SIMPLE_REPORTS_BEFORE_KICK: u32 = 20;

/// Standard 0x30 report (USB 64 bytes, Bluetooth 49 with the id included) → raw state. `None` if it is another report or
/// it is truncated. Same layout on both buses: buttons 3..6, left stick 6..9, right 9..12, battery in the high nibble
/// of byte 2 and IMU (3 samples) at 13..49.
pub fn parse_standard(r: &[u8]) -> Option<State> {
    if r.len() < 12 || r[0] != 0x30 { return None; }
    let mut buttons = r[3] as u32 | (r[4] as u32) << 8 | (r[5] as u32) << 16;
    // L and ZL are in the high bits of byte 5: we leave them at 0x40/0x80 → bits 22/23
    buttons &= 0x00FF_FFFF;
    let stick = |b: &[u8]| -> (u16, u16) {
        (b[0] as u16 | ((b[1] as u16 & 0x0F) << 8), (b[1] as u16 >> 4) | ((b[2] as u16) << 4))
    };
    let imu = (r.len() >= 49).then(|| parse_imu(&r[13..49]));
    Some(State { buttons, left: stick(&r[6..9]), right: stick(&r[9..12]), battery: r[2] >> 4, imu })
}

// ───────────────────────── IMU (gyroscope + accelerometer) ─────────────────────────
//
// Sources: dekuNukem/Nintendo_Switch_Reverse_Engineering, `imu_sensor_notes.md` and `spi_flash_notes.md`.
// * Subcommand 0x40 with argument 0x01 = enable the IMU.
// * The 0x30 report carries 3 IMU samples of 12 bytes (bytes 13..49), one every 5 ms: accelerometer
//   x, y, z and gyroscope x, y, z, all i16 little-endian.
// * Nominal scale with the default configuration (accelerometer ±8 G, gyroscope ±2000 °/s):
//   0.000244 g/LSB (= 1/4096) and 0.06103 °/s/LSB (= 2000/32768).
// * Calibration (factory SPI 0x6020; user 0x8026, after the B2 A1 mark): 24 bytes = accelerometer
//   origin (3×i16), accelerometer "sensitivity coefficient" (3×i16), gyro origin (3×i16) and
//   gyro coefficient (3×i16).
//
// Conversion used, checked against this project's real controller (see docs/FEATURES.md):
// * Accelerometer:  g = raw · 4 / coef   (coef = 16384 → 1/4096 g/LSB). The "origin" is NOT subtracted: with this controller,
//   subtracting it gave |a| = 0.89 g at rest (11 % error) and without subtracting 1.02 g.
// * Gyroscope:  °/s = (raw − origin) · 936 / (coef − origin). The controller delivers coef = 15335 and
//   936/15343 = 0.06100 °/s/LSB, which matches the nominal ±2000 °/s scale over 16 bits (2000/32768 = 0.06103);
//   hence the theoretical gyro calibration is origin 0 and coef 15335 (dekuNukem's figure, 13371, with 936
//   would give 0.070 °/s/LSB, the sensor datasheet's sensitivity at ±2000 °/s, and with 816 would give 0.0610).
//   The physical sense (0.061 or 0.053 or 0.070?) is verified by turning the controller a known angle ("accumulated
//   angle" viewer in the Gyroscope tab).

/// Maximum wait time for the reply to an IMU / SPI subcommand.
const IMU_REPLY_TIMEOUT: Duration = Duration::from_millis(400);
/// Consecutive reports with the accelerometer at zero after which the IMU is considered off and is reactivated.
const IMU_DEAD_REPORTS: u32 = 30;

const ACC_FULL_G: f32 = 4.0;
/// Gyroscope full scale (°/s) that corresponds to `coef - origin` of the calibration (also used by `gyrotest`).
pub const GYRO_FULL_DPS: f32 = 936.0;

/// IMU calibration in the sensor's own axis frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImuCal {
    pub acc_origin: [f32; 3],
    pub acc_coef: [f32; 3],
    pub gyro_origin: [f32; 3],
    pub gyro_coef: [f32; 3],
}

/// Where the IMU calibration in use comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImuCalSource { User, Factory, Theoretical }

impl ImuCal {
    /// Theoretical values (used if the controller does not deliver its own): nominal scales ±8 G and ±2000 °/s.
    pub const THEORETICAL: ImuCal = ImuCal {
        acc_origin: [0.0; 3], acc_coef: [16384.0; 3], gyro_origin: [0.0; 3], gyro_coef: [15335.0; 3],
    };

    /// Interprets the 24 calibration bytes. None if absurd values come out (uncalibrated or corrupt SPI):
    /// origins must be near 0 and coefficients near the nominal ones.
    pub fn parse(b: &[u8]) -> Option<ImuCal> {
        if b.len() < 24 { return None; }
        let v = |i: usize| i16::from_le_bytes([b[2 * i], b[2 * i + 1]]) as f32;
        let arr = |o: usize| [v(o), v(o + 1), v(o + 2)];
        let c = ImuCal { acc_origin: arr(0), acc_coef: arr(3), gyro_origin: arr(6), gyro_coef: arr(9) };
        let ok = |orig: &[f32; 3], coef: &[f32; 3], nominal: f32| {
            (0..3).all(|i| orig[i].abs() <= 4000.0 && (coef[i] - orig[i] - nominal).abs() <= nominal * 0.35)
        };
        (ok(&c.acc_origin, &c.acc_coef, 16384.0) && ok(&c.gyro_origin, &c.gyro_coef, 15335.0)).then_some(c)
    }

    /// A raw sample (accelerometer xyz, gyroscope xyz) → (g, °/s) in the sensor's axes.
    pub fn convert(&self, raw: &[i16; 6]) -> ([f32; 3], [f32; 3]) {
        let mut a = [0.0; 3];
        let mut g = [0.0; 3];
        for i in 0..3 {
            a[i] = raw[i] as f32 * ACC_FULL_G / self.acc_coef[i];
            g[i] = (raw[3 + i] as f32 - self.gyro_origin[i]) * GYRO_FULL_DPS / (self.gyro_coef[i] - self.gyro_origin[i]);
        }
        (a, g)
    }
}

/// 36 bytes (3 samples of 12) → 3 × [acc xyz, gyro xyz] raw.
pub fn parse_imu(b: &[u8]) -> [[i16; 6]; 3] {
    let mut out = [[0i16; 6]; 3];
    for (k, s) in out.iter_mut().enumerate() {
        for (i, v) in s.iter_mut().enumerate() {
            let o = k * 12 + i * 2;
            *v = i16::from_le_bytes([b[o], b[o + 1]]);
        }
    }
    out
}

/// Reply to an SPI read (0x21 report): ack at byte 13 (bit 7), subcommand 0x10 at 14, the address
/// repeated at 15..19, the length at 19 and the data from 20. None if it is not the requested reply.
pub fn parse_spi_reply(r: &[u8], addr: u32, len: u8) -> Option<Vec<u8>> {
    let end = 20 + len as usize;
    if r.len() < end || r[0] != 0x21 || r[13] & 0x80 == 0 || r[14] != 0x10 { return None; }
    if r[15..19] != addr.to_le_bytes() || r[19] != len { return None; }
    Some(r[20..end].to_vec())
}

/// Change from sensor axes to canonical controller axes (`pad::Motion`: x right, y forward, z up).
/// Determined with the real controller and the accelerometer (test of 2026-12-07, logs of `gyro-test.bat`): flat,
/// gravity falls on +z; standing on its nose, on the sensor's +x; on its edge with the right side up, on the
/// sensor's −y. Therefore nose = sensor x, right = sensor −y, up = z. The gyroscope shares the
/// frame with the accelerometer (verified: the measured gravity rotates as the integrated gyro predicts), so
/// it is applied the same way to both.
pub fn imu_axes(v: [f32; 3]) -> [f32; 3] { [-v[1], v[0], v[2]] }

/// Mean of the 3 samples of a report, converted and in canonical axes (the gyro bias is NOT subtracted).
pub fn motion_from_raw(cal: &ImuCal, raw: &[[i16; 6]; 3]) -> crate::pad::Motion {
    let (mut a, mut g) = ([0.0f32; 3], [0.0f32; 3]);
    for s in raw {
        let (sa, sg) = cal.convert(s);
        for i in 0..3 { a[i] += sa[i] / 3.0; g[i] += sg[i] / 3.0; }
    }
    crate::pad::Motion { gyro: imu_axes(g), accel: imu_axes(a) }
}

/// Mean and standard deviation per axis of a series of vectors.
pub fn mean_std(v: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let n = v.len().max(1) as f32;
    let mut m = [0.0; 3];
    for x in v { for i in 0..3 { m[i] += x[i] / n; } }
    let mut s = [0.0; 3];
    for x in v { for i in 0..3 { s[i] += (x[i] - m[i]).powi(2) / n; } }
    (m, [s[0].sqrt(), s[1].sqrt(), s[2].sqrt()])
}

/// Maximum standard deviation (°/s) to consider the controller "still" when calibrating the gyro, and maximum credible bias.
pub const GYRO_REST_STD_MAX: f32 = 1.5;
pub const GYRO_BIAS_MAX: f32 = 30.0;
/// Duration of the gyro calibration and minimum number of valid reports.
pub const GYRO_CAL_MS: u64 = 800;
pub const GYRO_CAL_MIN_SAMPLES: usize = 20;

/// Result of calibrating the gyroscope bias at rest.
#[derive(Clone, Debug, PartialEq)]
pub enum GyroCalOutcome {
    /// Accepted bias (°/s per axis) and noise (standard deviation, °/s).
    Done { bias: [f32; 3], noise: [f32; 3], samples: usize },
    /// Motion readings were missing.
    NoData { samples: usize },
    /// The controller moved (or the bias is absurd): the previous bias is kept.
    Moved { noise: [f32; 3], samples: usize },
}

/// Decides whether a series of gyro readings (°/s, controller at rest) is good enough to calibrate.
pub fn judge_gyro_rest(g: &[[f32; 3]]) -> GyroCalOutcome {
    if g.len() < GYRO_CAL_MIN_SAMPLES { return GyroCalOutcome::NoData { samples: g.len() }; }
    let (bias, noise) = mean_std(g);
    let still = noise.iter().all(|s| *s <= GYRO_REST_STD_MAX) && bias.iter().all(|b| b.abs() <= GYRO_BIAS_MAX);
    if still { GyroCalOutcome::Done { bias, noise, samples: g.len() } } else { GyroCalOutcome::Moved { noise, samples: g.len() } }
}

/// Pro Controller battery from the high nibble of byte 2 of the 0x30 report
/// (`State.battery`). Fuente: dekuNukem/Nintendo_Switch_Reverse_Engineering,
/// bluetooth_hid_notes.md, «Standard input report format»: bits 3..1 = level
/// (8 full, 6 medium, 4 low, 2 critical, 0 empty) and bit 0 = charging. The controller only gives
/// 4 steps, so the percentage is an approximation (the midpoint of each band).
pub fn battery_from_nibble(n: u8) -> Option<crate::pad::Battery> {
    let percent = match n & 0x0E {
        0x8 => 100,
        0x6 => 75,
        0x4 => 50,
        0x2 => 25,
        0x0 => 5,
        _ => return None,
    };
    Some(crate::pad::Battery { percent, charging: n & 1 == 1 })
}

pub fn describe(s: &State) -> String {
    let mut names: Vec<&str> = BUTTON_NAMES
        .iter()
        .enumerate()
        .filter(|(i, n)| s.buttons >> i & 1 == 1 && **n != "?")
        .map(|(_, n)| *n)
        .collect();
    if s.buttons >> 22 & 1 == 1 { names.push("L"); }
    if s.buttons >> 23 & 1 == 1 { names.push("ZL"); }
    format!("L=({:4},{:4}) R=({:4},{:4}) bat={} [{}]", s.left.0, s.left.1, s.right.0, s.right.1, s.battery, names.join(" "))
}

// ───────────────────────── Translation to PadState ─────────────────────────
use crate::pad::{btn, PadModel, PadState};
use std::time::{Duration, Instant};

// Bits of State.buttons (see BUTTON_NAMES; L and ZL at 22/23)
const S_Y: u32 = 1 << 0;
const S_X: u32 = 1 << 1;
const S_B: u32 = 1 << 2;
const S_A: u32 = 1 << 3;
const S_R: u32 = 1 << 6;
const S_ZR: u32 = 1 << 7;
const S_MINUS: u32 = 1 << 8;
const S_PLUS: u32 = 1 << 9;
const S_R3: u32 = 1 << 10;
const S_L3: u32 = 1 << 11;
const S_HOME: u32 = 1 << 12;
const S_CAP: u32 = 1 << 13;
const S_DOWN: u32 = 1 << 16;
const S_UP: u32 = 1 << 17;
const S_RIGHT: u32 = 1 << 18;
const S_LEFT: u32 = 1 << 19;
const S_L: u32 = 1 << 22;
const S_ZL: u32 = 1 << 23;

/// Simple calibration of a stick: center measured at rest and usable radius.
#[derive(Clone, Copy, Debug)]
pub struct StickCal {
    pub cx: f32,
    pub cy: f32,
    pub range: f32,
}

impl StickCal {
    pub const DEFAULT_RANGE: f32 = 1500.0;
    pub fn centered(cx: f32, cy: f32) -> Self { Self { cx, cy, range: Self::DEFAULT_RANGE } }
    fn axis(v: u16, c: f32, range: f32) -> i16 { (((v as f32 - c) / range).clamp(-1.0, 1.0) * 32767.0) as i16 }
    pub fn apply(&self, raw: (u16, u16)) -> (i16, i16) {
        (Self::axis(raw.0, self.cx, self.range), Self::axis(raw.1, self.cy, self.range))
    }
}

/// Pure (testable) translation of the Pro Controller's raw state to the canonical state.
pub fn switch_to_pad(s: &State, left: &StickCal, right: &StickCal) -> PadState {
    const MAP: [(u32, u32); 17] = [
        (S_B, btn::SOUTH), (S_A, btn::EAST), (S_Y, btn::WEST), (S_X, btn::NORTH),
        (S_L, btn::LB), (S_R, btn::RB), (S_MINUS, btn::BACK), (S_PLUS, btn::START),
        (S_HOME, btn::GUIDE), (S_CAP, btn::MISC), (S_L3, btn::LSTICK), (S_R3, btn::RSTICK),
        (S_UP, btn::UP), (S_DOWN, btn::DOWN), (S_LEFT, btn::LEFT), (S_RIGHT, btn::RIGHT),
        (S_ZL, btn::LT),
    ];
    let mut buttons = MAP.iter().filter(|(sw, _)| s.buttons & sw != 0).fold(0, |a, (_, c)| a | c);
    if s.buttons & S_ZR != 0 { buttons |= btn::RT; }
    PadState {
        buttons,
        lt: if s.buttons & S_ZL != 0 { 255 } else { 0 },
        rt: if s.buttons & S_ZR != 0 { 255 } else { 0 },
        left: left.apply(s.left),
        right: right.apply(s.right),
    }
}

/// Result of a calibration: measured centers (raw 12-bit values) and whether they were accepted.
#[derive(Clone, Debug)]
pub struct CalibReport {
    pub samples: u32,
    pub left: (f32, f32),
    pub right: (f32, f32),
    pub left_ok: bool,
    pub right_ok: bool,
}

impl CalibReport {
    pub fn describe(&self) -> String {
        if self.samples < 3 {
            return "No controller readings arrived: using the theoretical center.".into();
        }
        let f = |name: &str, c: (f32, f32), ok: bool| {
            if ok { format!("{name} ({:.0}, {:.0})", c.0, c.1) } else { format!("{name} ({:.0}, {:.0}) out of range → theoretical center", c.0, c.1) }
        };
        format!("Measured centers: {} · {}. Release the sticks when recalibrating.", f("L", self.left, self.left_ok), f("R", self.right, self.right_ok))
    }
}

/// Is it plausible that (cx, cy) is a stick's center at rest? The theoretical one is 2048.
pub fn sane_center(cx: f32, cy: f32) -> bool {
    (cx - 2048.0).abs() <= 700.0 && (cy - 2048.0).abs() <= 700.0
}

/// Pro Controller ready to use: handshake done and stick centers calibrated at rest.
pub struct SwitchPad {
    pad: ProController,
    battery: std::cell::Cell<Option<crate::pad::Battery>>,
    /// Last motion sample not yet collected (`take_motion`).
    motion: std::cell::Cell<Option<crate::pad::Motion>>,
    /// Gyro bias at rest (°/s, canonical axes), subtracted from every sample.
    gyro_bias: [f32; 3],
    left: StickCal,
    right: StickCal,
}

impl SwitchPad {
    pub const MODEL: PadModel = PadModel::SwitchPro;

    pub fn open(api: &hidapi::HidApi, path: &std::ffi::CStr, bus: Bus, auto_center: bool) -> HidResult<Self> {
        let pad = ProController::open_path(api, path, bus)?;
        let mut me = Self { pad, battery: Default::default(), motion: Default::default(), gyro_bias: [0.0; 3], left: StickCal::centered(2048.0, 2048.0), right: StickCal::centered(2048.0, 2048.0) };
        if auto_center { me.recalibrate(); }
        // Gyro bias at rest on connecting; if the controller is moving it stays at 0 (the
        // "Calibrate gyroscope" button repeats it whenever wanted).
        let _ = me.calibrate_gyro();
        Ok(me)
    }

    /// Uses the theoretical center (2048) without measuring: the rest drift stays visible.
    pub fn use_theoretical_center(&mut self) {
        self.left = StickCal::centered(2048.0, 2048.0);
        self.right = StickCal::centered(2048.0, 2048.0);
    }

    /// Measures the stick centers at rest (0.5 s). If the result is absurd (stick touched
    /// during measurement, no readings) the theoretical center 2048 is used instead of a bad center.
    pub fn recalibrate(&mut self) -> CalibReport {
        let (mut n, mut l, mut r) = (0f32, (0f32, 0f32), (0f32, 0f32));
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            if let Ok(Some(s)) = self.pad.poll() {
                n += 1.0;
                l = (l.0 + s.left.0 as f32, l.1 + s.left.1 as f32);
                r = (r.0 + s.right.0 as f32, r.1 + s.right.1 as f32);
            }
        }
        if n < 3.0 {
            self.use_theoretical_center();
            return CalibReport { samples: n as u32, left: (2048.0, 2048.0), right: (2048.0, 2048.0), left_ok: false, right_ok: false };
        }
        let pick = |sum: (f32, f32)| {
            let (cx, cy) = (sum.0 / n, sum.1 / n);
            if sane_center(cx, cy) { (StickCal::centered(cx, cy), (cx, cy), true) } else { (StickCal::centered(2048.0, 2048.0), (cx, cy), false) }
        };
        let (lc, lraw, lok) = pick(l);
        let (rc, rraw, rok) = pick(r);
        self.left = lc;
        self.right = rc;
        CalibReport { samples: n as u32, left: lraw, right: rraw, left_ok: lok, right_ok: rok }
    }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        Ok(self.pad.poll()?.map(|s| {
            if let Some(b) = battery_from_nibble(s.battery) { self.battery.set(Some(b)); }
            if let Some(raw) = &s.imu {
                let mut m = motion_from_raw(self.pad.imu_cal(), raw);
                for i in 0..3 { m.gyro[i] -= self.gyro_bias[i]; }
                self.motion.set(Some(m));
            }
            switch_to_pad(&s, &self.left, &self.right)
        }))
    }

    /// Motion from the last report (once only: returns None until the next report).
    pub fn take_motion(&self) -> Option<crate::pad::Motion> { self.motion.take() }

    /// IMU calibration in use and where it comes from.
    pub fn imu_cal(&self) -> (ImuCal, ImuCalSource) { (*self.pad.imu_cal(), self.pad.imu_cal_source) }

    /// Measures the gyroscope bias with the controller still (`GYRO_CAL_MS`). Only accepted if the motion is
    /// minimal (noise ≤ `GYRO_REST_STD_MAX` °/s per axis); otherwise the previous bias is kept.
    pub fn calibrate_gyro(&mut self) -> GyroCalOutcome {
        let mut g: Vec<[f32; 3]> = Vec::new();
        let end = Instant::now() + Duration::from_millis(GYRO_CAL_MS);
        while Instant::now() < end {
            if let Ok(Some(State { imu: Some(raw), .. })) = self.pad.poll() {
                g.push(motion_from_raw(self.pad.imu_cal(), &raw).gyro);
            }
        }
        let out = judge_gyro_rest(&g);
        if let GyroCalOutcome::Done { bias, .. } = &out { self.gyro_bias = *bias; }
        out
    }

    /// Gyro bias in use (°/s).
    pub fn gyro_bias(&self) -> [f32; 3] { self.gyro_bias }

    /// Last battery read (None until the first valid report).
    pub fn battery(&self) -> Option<crate::pad::Battery> { self.battery.get() }

    /// Output report (rumble, see `rumble`).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> { self.pad.write_report(data) }

    /// Sets the player lights back to "player 1" (first LED only). Other programs (Steam, SDL games) number the pad
    /// themselves while it is visible, which leaves extra LEDs lit after Cloak turns off.
    pub fn reassert_player_light(&self) { let _ = self.pad.subcommand(0x30, &[PLAYER_1_LIGHT]); }

    pub fn bus(&self) -> Bus { self.pad.bus() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(buttons: u32, left: (u16, u16), right: (u16, u16)) -> State {
        State { buttons, left, right, battery: 9, imu: None }
    }
    const CAL: StickCal = StickCal { cx: 2000.0, cy: 2000.0, range: 1500.0 };
    fn conv(buttons: u32) -> PadState { switch_to_pad(&st(buttons, (2000, 2000), (2000, 2000)), &CAL, &CAL) }

    #[test]
    fn pro_controller_battery() {
        use crate::pad::Battery;
        assert_eq!(battery_from_nibble(0x8), Some(Battery { percent: 100, charging: false }));
        assert_eq!(battery_from_nibble(0x9), Some(Battery { percent: 100, charging: true }));
        assert_eq!(battery_from_nibble(0x6), Some(Battery { percent: 75, charging: false }));
        assert_eq!(battery_from_nibble(0x5), Some(Battery { percent: 50, charging: true }));
        assert_eq!(battery_from_nibble(0x2), Some(Battery { percent: 25, charging: false }));
        assert_eq!(battery_from_nibble(0x0), Some(Battery { percent: 5, charging: false }));
        assert_eq!(battery_from_nibble(0xE), None); // undocumented value
        // the nibble comes from byte 2 of the report, as `poll` extracts it
        let byte2 = 0x91u8; // full + charging, connection 1
        assert_eq!(battery_from_nibble(byte2 >> 4), Some(Battery { percent: 100, charging: true }));
    }

    #[test]
    fn plausible_center() {
        assert!(sane_center(2048.0, 2100.0));
        assert!(sane_center(1500.0, 2500.0));
        assert!(!sane_center(100.0, 2048.0));
        assert!(!sane_center(2048.0, 4000.0));
    }

    #[test]
    fn rest_gives_zeros() {
        let p = conv(0);
        assert_eq!((p.buttons, p.lt, p.rt, p.left, p.right), (0, 0, 0, (0, 0), (0, 0)));
    }

    #[test]
    fn faces_by_position() {
        assert_eq!(conv(S_B).buttons, btn::SOUTH); // Nintendo's B is at the bottom
        assert_eq!(conv(S_A).buttons, btn::EAST);
        assert_eq!(conv(S_Y).buttons, btn::WEST);
        assert_eq!(conv(S_X).buttons, btn::NORTH);
    }

    #[test]
    fn digital_triggers_become_analog() {
        let p = conv(S_ZL | S_ZR | S_L | S_R);
        assert_eq!((p.lt, p.rt), (255, 255));
        assert_eq!(p.buttons, btn::LB | btn::RB | btn::LT | btn::RT);
    }

    #[test]
    fn sticks_saturate_and_keep_sign() {
        let p = switch_to_pad(&st(0, (3500, 500), (2000, 2750)), &CAL, &CAL);
        assert_eq!(p.left, (32767, -32767));
        assert_eq!(p.right, (0, 16383));
    }

    #[test]
    fn all_buttons_distinct() {
        let all = [S_B, S_A, S_Y, S_X, S_L, S_R, S_MINUS, S_PLUS, S_HOME, S_CAP, S_L3, S_R3, S_UP, S_DOWN, S_LEFT, S_RIGHT];
        let mut seen = 0u32;
        for b in all {
            let r = conv(b).buttons;
            assert_eq!(r.count_ones(), 1, "{b:#x}");
            assert_eq!(seen & r, 0, "duplicate button");
            seen |= r;
        }
    }

    // ── IMU ──
    fn cal_bytes(v: [i16; 12]) -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() }

    #[test]
    fn imu_theoretical_scale() {
        let c = ImuCal::THEORETICAL;
        // 4096 LSB = 1 g (±8 G over 16 bits); 16384 LSB = 4 g
        let (a, g) = c.convert(&[4096, -4096, 0, 0, 0, 0]);
        assert!((a[0] - 1.0).abs() < 1e-6 && (a[1] + 1.0).abs() < 1e-6 && a[2] == 0.0, "{a:?}");
        assert_eq!(g, [0.0; 3]);
        // 0.06103 °/s per LSB: 16384 LSB = 1000 °/s
        let (_, g) = c.convert(&[0, 0, 0, 16384, 0, -1000]);
        assert!((g[0] - 1000.0).abs() < 1.0, "{g:?}");
        assert!((g[2] + 61.03).abs() < 0.05, "{g:?}");
    }

    #[test]
    fn calibration_subtracts_origin_and_rescales() {
        // non-zero origins and different coefficients per axis
        let b = cal_bytes([100, -50, 20, 16500, 16200, 16384, 30, -20, 10, 15400, 15300, 15335]);
        let c = ImuCal::parse(&b).expect("valid");
        // gyro: at its origin it gives 0 °/s
        let (_, g) = c.convert(&[0, 0, 0, 30, -20, 10]);
        assert!(g.iter().all(|x| x.abs() < 1e-6), "{g:?}");
        // a coefficient equals its full scale: accelerometer raw = coef → 4 g; gyro origin + (coef − origin) → 936 °/s
        let (a, g) = c.convert(&[16500, 16200, 16384, 30 + (15400 - 30), 0, 0]);
        assert!(a.iter().all(|x| (x - 4.0).abs() < 1e-4), "{a:?}");
        assert!((g[0] - 936.0).abs() < 1e-2, "{g:?}");
        // the accelerometer origin is not subtracted (see module comment)
        let (a, _) = c.convert(&[100, -50, 20, 0, 0, 0]);
        assert!(a[0] > 0.02, "{a:?}");
    }

    #[test]
    fn absurd_calibration_is_discarded() {
        assert!(ImuCal::parse(&[0xFF; 24]).is_none()); // unwritten SPI (−1 everywhere)
        assert!(ImuCal::parse(&[0u8; 24]).is_none()); // coefficients 0
        assert!(ImuCal::parse(&[0u8; 10]).is_none()); // short
        let nominal = cal_bytes([0, 0, 0, 16384, 16384, 16384, 0, 0, 0, 15335, 15335, 15335]);
        assert_eq!(ImuCal::parse(&nominal), Some(ImuCal::THEORETICAL));
    }

    #[test]
    fn samples_of_report_0x30() {
        let mut b = vec![0u8; 36];
        b[0..2].copy_from_slice(&4096i16.to_le_bytes()); // sample 0, acc x
        b[10..12].copy_from_slice(&(-300i16).to_le_bytes()); // sample 0, gyro z
        b[12 + 6..12 + 8].copy_from_slice(&500i16.to_le_bytes()); // sample 1, gyro x
        b[24 + 2..24 + 4].copy_from_slice(&(-1i16).to_le_bytes()); // sample 2, acc y
        let r = parse_imu(&b);
        assert_eq!((r[0][0], r[0][5], r[1][3], r[2][1]), (4096, -300, 500, -1));
        // the mean of the 3 samples
        let m = motion_from_raw(&ImuCal::THEORETICAL, &[[3 * 4096, 0, 0, 0, 0, 0], [0; 6], [0; 6]]);
        assert!((m.accel[1] - 1.0).abs() < 1e-5, "{m:?}"); // sensor x = nose = canonical y
    }

    /// Postures measured with the real controller (test of 2026-12-07): the gravity read by the sensor must end up
    /// on the canonical "up" axis (z) when flat, on y (nose) when standing on its nose and on
    /// x (right) when on its edge with the right side up.
    #[test]
    fn canonical_axes_with_the_measured_postures() {
        let flat = imu_axes([-0.17, 0.0, 1.0]);
        assert!(flat[2] > 0.99 && flat[0].abs() < 0.01 && flat[1].abs() < 0.2, "{flat:?}");
        let de_pie = imu_axes([0.99, -0.01, 0.12]);
        assert!(de_pie[1] > 0.98, "{de_pie:?}");
        let edge = imu_axes([-0.21, -0.98, 0.0]);
        assert!(edge[0] > 0.97, "{edge:?}");
        // proper: not a reflection (determinant +1) → the gyro does not change direction
        let (x, y, z) = (imu_axes([1.0, 0.0, 0.0]), imu_axes([0.0, 1.0, 0.0]), imu_axes([0.0, 0.0, 1.0]));
        let det = x[0] * (y[1] * z[2] - y[2] * z[1]) - x[1] * (y[0] * z[2] - y[2] * z[0]) + x[2] * (y[0] * z[1] - y[1] * z[0]);
        assert!((det - 1.0).abs() < 1e-6, "det {det}");
    }

    // ── Bluetooth ──

    /// 49-byte standard 0x30 report as Windows delivers it over Bluetooth (id included).
    fn bt_0x30() -> [u8; 49] {
        let mut r = [0u8; 49];
        r[0] = 0x30;
        r[1] = 0x7B; // timer
        r[2] = 0x91; // battery full + charging, connection 1
        r[3] = 0b0000_1010; // right: A (bit 3) and X (bit 1)
        r[4] = 0b0000_0010; // +
        r[5] = 0b0100_0001; // down (bit 0) and L (bit 6)
        // 12-bit sticks packed in 3 bytes each (x at 0..12, y at 12..24)
        let (lx, ly, rx, ry) = (0x7F5u16, 0x801u16, 0x123u16, 0xEDCu16);
        r[6] = lx as u8; r[7] = ((lx >> 8) as u8 & 0x0F) | ((ly & 0x0F) << 4) as u8; r[8] = (ly >> 4) as u8;
        r[9] = rx as u8; r[10] = ((rx >> 8) as u8 & 0x0F) | ((ry & 0x0F) << 4) as u8; r[11] = (ry >> 4) as u8;
        r[12] = 0x80; // rumble motor
        // IMU: sample 0 with accelerometer z = 4096 (1 g) and gyro x = 100
        r[13 + 4..13 + 6].copy_from_slice(&4096i16.to_le_bytes());
        r[13 + 6..13 + 8].copy_from_slice(&100i16.to_le_bytes());
        r
    }

    #[test]
    fn standard_report_bluetooth_buttons_sticks_battery() {
        let s = parse_standard(&bt_0x30()).expect("valid 0x30");
        assert_eq!(s.buttons & S_A, S_A);
        assert_eq!(s.buttons & S_X, S_X);
        assert_eq!(s.buttons & S_PLUS, S_PLUS);
        assert_eq!(s.buttons & S_DOWN, S_DOWN);
        assert_eq!(s.buttons & S_L, S_L);
        assert_eq!(s.buttons & (S_B | S_Y | S_ZL | S_ZR), 0);
        assert_eq!(s.left, (0x7F5, 0x801));
        assert_eq!(s.right, (0x123, 0xEDC));
        assert_eq!(battery_from_nibble(s.battery), Some(crate::pad::Battery { percent: 100, charging: true }));
        // translated the same as over USB
        let p = switch_to_pad(&s, &CAL, &CAL);
        assert_eq!(p.buttons, btn::EAST | btn::NORTH | btn::START | btn::DOWN | btn::LB);
    }

    #[test]
    fn standard_report_bluetooth_imu() {
        let s = parse_standard(&bt_0x30()).unwrap();
        let raw = s.imu.expect("49 bytes traen IMU");
        assert_eq!((raw[0][2], raw[0][3], raw[1], raw[2]), (4096, 100, [0; 6], [0; 6]));
        let m = motion_from_raw(&ImuCal::THEORETICAL, &raw);
        assert!((m.accel[2] - 1.0 / 3.0).abs() < 1e-4, "{m:?}"); // the mean of the 3 samples
        assert!(m.gyro[1] > 1.9 && m.gyro[1] < 2.1, "{m:?}"); // 100·0.061/3 ≈ 2.03 °/s (sensor x = canonical y)
        // a report without IMU (short) still gives buttons
        assert!(parse_standard(&bt_0x30()[..12]).unwrap().imu.is_none());
    }

    #[test]
    fn non_0x30_reports_are_ignored() {
        let mut simple = [0u8; 12]; // Bluetooth simple 0x3F report: 12 bytes with the id
        simple[0] = 0x3F;
        assert!(parse_standard(&simple).is_none());
        let mut r = bt_0x30();
        r[0] = 0x21; // reply to a subcommand
        assert!(parse_standard(&r).is_none());
        assert!(parse_standard(&[]).is_none());
        assert!(parse_standard(&[0x30; 8]).is_none());
    }

    #[test]
    fn activation_report_over_bluetooth() {
        // subcommand 0x03 (input report mode) = 0x30, with counter 5, 49 bytes
        let r = subcommand_report(5, 0x03, &[0x30], OUT_LEN_BT);
        assert_eq!(r.len(), 49);
        assert_eq!(&r[..11], &[0x01, 0x05, 0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40, 0x03]);
        assert_eq!(r[11], 0x30);
        assert!(r[12..].iter().all(|b| *b == 0));
        // the counter is 4 bits and wraps around
        assert_eq!(subcommand_report(0x17, 0x40, &[0x01], OUT_LEN_BT)[1], 0x07);
        // USB: same content, 64 bytes (previous behavior)
        let u = subcommand_report(0, 0x10, &[0x26, 0x80, 0x00, 0x00, 26], OUT_LEN_USB);
        assert_eq!((u.len(), u[0], u[10], &u[11..16]), (64, 0x01, 0x10, &[0x26u8, 0x80, 0, 0, 26][..]));
    }

    #[test]
    fn spi_reply() {
        let mut r = [0u8; 64];
        r[0] = 0x21; r[13] = 0x90; r[14] = 0x10;
        r[15..19].copy_from_slice(&0x6020u32.to_le_bytes());
        r[19] = 24;
        for i in 0..24 { r[20 + i] = i as u8; }
        let d = parse_spi_reply(&r, 0x6020, 24).unwrap();
        assert_eq!((d.len(), d[0], d[23]), (24, 0, 23));
        assert!(parse_spi_reply(&r, 0x8026, 24).is_none()); // another address
        assert!(parse_spi_reply(&r, 0x6020, 20).is_none()); // another length
        r[13] = 0x00; // no ack
        assert!(parse_spi_reply(&r, 0x6020, 24).is_none());
        r[13] = 0x90; r[0] = 0x30; // not a 0x21
        assert!(parse_spi_reply(&r, 0x6020, 24).is_none());
        assert!(parse_spi_reply(&r[..30], 0x6020, 24).is_none()); // truncated
    }

    #[test]
    fn gyro_calibration_at_rest() {
        // low noise with constant bias: accepted and the bias is measured
        let g: Vec<[f32; 3]> = (0..60).map(|i| { let n = if i % 2 == 0 { 0.2 } else { -0.2 }; [1.5 + n, -2.0 - n, 0.7] }).collect();
        match judge_gyro_rest(&g) {
            GyroCalOutcome::Done { bias, noise, samples } => {
                assert_eq!(samples, 60);
                assert!((bias[0] - 1.5).abs() < 1e-4 && (bias[1] + 2.0).abs() < 1e-4 && (bias[2] - 0.7).abs() < 1e-4, "{bias:?}");
                assert!(noise.iter().all(|n| *n < 0.3));
            }
            o => panic!("{o:?}"),
        }
        // movement during the measurement: rejected
        let mv: Vec<[f32; 3]> = (0..60).map(|i| [if i < 30 { 0.0 } else { 90.0 }, 0.0, 0.0]).collect();
        assert!(matches!(judge_gyro_rest(&mv), GyroCalOutcome::Moved { .. }));
        // constant absurd bias (controller spinning non-stop)
        assert!(matches!(judge_gyro_rest(&vec![[200.0, 0.0, 0.0]; 60]), GyroCalOutcome::Moved { .. }));
        // almost no readings
        assert!(matches!(judge_gyro_rest(&g[..5]), GyroCalOutcome::NoData { samples: 5 }));
        // after subtracting the bias, rest gives zero
        let (bias, _) = mean_std(&g);
        let after: Vec<[f32; 3]> = g.iter().map(|x| [x[0] - bias[0], x[1] - bias[1], x[2] - bias[2]]).collect();
        let (m, _) = mean_std(&after);
        assert!(m.iter().all(|x| x.abs() < 1e-4));
    }
}
