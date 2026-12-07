//! Pure logic of the gyroscope test wizard (`cloakpad-cli gyro-test`): no console, no clocks
//! and no controller. Time comes in as a parameter (seconds) so it can be tested with synthetic signals.
//!
//! Convention (that of `pad::Motion` and `gyro.rs`): x = right, y = forward (the "nose", the ZL/ZR side),
//! z = up, with the controller flat and face up. Rotation follows the right-hand rule:
//! * turning left (seen from above, counter-clockwise) = +z
//! * raising the nose = +x
//! * tilting right (dropping the right side) = +y
//!
//! The movement and posture ids (`left`, `right`, `flat`...) are data written to the CSV files that `gyro-analyze`
//! reads back (`gyro-analyze` maps the old Spanish ids).
use crate::pad::{Motion, PadState};
use crate::settings::{GyroAxes, GyroMode, GyroTuning, Tuning};
use crate::switch::{GyroCalOutcome, GYRO_FULL_DPS};
use crate::tuning::{apply_motion, TuningState};
use std::collections::VecDeque;

/// Result of a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict { Pass, Warn, Fail }

impl Verdict {
    pub fn label(self) -> &'static str { match self { Verdict::Pass => "PASS", Verdict::Warn => "WARN", Verdict::Fail => "FAIL" } }
    /// The worse of two verdicts.
    pub fn worst(self, o: Verdict) -> Verdict { self.max(o) }
}

pub const AXIS_NAMES: [&str; 3] = ["x", "y", "z"];

/// A movement the user is asked to perform.
#[derive(Clone, Copy, Debug)]
pub struct Movement {
    pub id: &'static str,
    pub name: &'static str,
    /// Expected gyroscope axis (0 = x, 1 = y, 2 = z) and expected sign.
    pub axis: usize,
    pub sign: f32,
    pub degrees: f32,
}

pub const MOVEMENTS: [Movement; 6] = [
    Movement { id: "left", name: "turn 90° left: the nose (ZL/ZR) goes towards YOUR left, without lifting the controller off the table", axis: 2, sign: 1.0, degrees: 90.0 },
    Movement { id: "right", name: "turn 90° right: the nose (ZL/ZR) goes towards YOUR right, without lifting the controller off the table", axis: 2, sign: -1.0, degrees: 90.0 },
    Movement { id: "up", name: "raise the nose 90°", axis: 0, sign: 1.0, degrees: 90.0 },
    Movement { id: "down", name: "lower the nose 90°", axis: 0, sign: -1.0, degrees: 90.0 },
    Movement { id: "incd", name: "tilt right 90°: the RIGHT side goes down towards the table (the controller ends up on edge on its right side)", axis: 1, sign: 1.0, degrees: 90.0 },
    Movement { id: "incz", name: "tilt left 90°: the LEFT side goes down towards the table (the controller ends up on edge on its left side)", axis: 1, sign: -1.0, degrees: 90.0 },
];

// ---------------------------------------------------------------------------------------------------------
// Angle integration with automatic start and end detection
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct SegmenterCfg {
    /// Speed (deg/s, magnitude) that marks the movement as started.
    pub start_dps: f32,
    /// Below this speed (hysteresis) it counts as rest.
    pub stop_dps: f32,
    /// Consecutive seconds at rest that mark the movement as finished.
    pub rest_s: f32,
    /// Maximum duration of the movement (s).
    pub max_s: f32,
    /// Seconds before the trigger that are also integrated (a soft start stays below the threshold).
    pub preroll_s: f32,
}

impl Default for SegmenterCfg {
    fn default() -> Self { Self { start_dps: 20.0, stop_dps: 8.0, rest_s: 0.6, max_s: 15.0, preroll_s: 0.3 } }
}

/// A complete detected movement: samples `(t, gyro deg/s)` and their integral.
#[derive(Clone, Debug)]
pub struct Segment {
    pub samples: Vec<(f32, [f32; 3])>,
    /// Accumulated angle per axis (deg), trapezoidal integral.
    pub angles: [f32; 3],
    pub duration_s: f32,
    pub peak_dps: f32,
    /// Ended because of the maximum time and not because it went still.
    pub timed_out: bool,
}

#[derive(Clone, Debug)]
pub enum SegState {
    /// Waiting for the movement to start.
    Waiting,
    /// Moving: angle accumulated so far and seconds since the start.
    Moving { angles: [f32; 3], elapsed: f32 },
    Done(Segment),
}

pub struct Segmenter {
    cfg: SegmenterCfg,
    pre: VecDeque<(f32, [f32; 3])>,
    samples: Vec<(f32, [f32; 3])>,
    started: Option<f32>,
    rest_since: Option<f32>,
}

fn norm(v: &[f32; 3]) -> f32 { (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() }

/// Trapezoidal integral of the gyro (deg/s) in degrees per axis. Time jumps are limited to 0.1 s.
pub fn integrate(samples: &[(f32, [f32; 3])]) -> [f32; 3] {
    let mut a = [0.0f32; 3];
    for w in samples.windows(2) {
        let dt = (w[1].0 - w[0].0).clamp(0.0, 0.1);
        for i in 0..3 { a[i] += 0.5 * (w[0].1[i] + w[1].1[i]) * dt; }
    }
    a
}

impl Segmenter {
    pub fn new(cfg: SegmenterCfg) -> Self {
        Self { cfg, pre: VecDeque::new(), samples: Vec::new(), started: None, rest_since: None }
    }

    /// Feeds one sample (`t` in seconds, increasing; `gyro` in deg/s with the bias already subtracted).
    pub fn push(&mut self, t: f32, gyro: [f32; 3]) -> SegState {
        let mag = norm(&gyro);
        let Some(t0) = self.started else {
            self.pre.push_back((t, gyro));
            while self.pre.front().is_some_and(|(pt, _)| t - pt > self.cfg.preroll_s) { self.pre.pop_front(); }
            if mag < self.cfg.start_dps { return SegState::Waiting; }
            self.started = Some(self.pre.front().map_or(t, |p| p.0));
            self.samples = self.pre.drain(..).collect();
            return SegState::Moving { angles: integrate(&self.samples), elapsed: 0.0 };
        };
        self.samples.push((t, gyro));
        if mag < self.cfg.stop_dps {
            self.rest_since.get_or_insert(t);
        } else {
            self.rest_since = None;
        }
        let rested = self.rest_since.is_some_and(|r| t - r >= self.cfg.rest_s);
        let timed_out = t - t0 >= self.cfg.max_s;
        if rested || timed_out {
            let samples = std::mem::take(&mut self.samples);
            let peak = samples.iter().map(|s| norm(&s.1)).fold(0.0, f32::max);
            let duration_s = samples.last().map_or(0.0, |l| l.0) - samples.first().map_or(0.0, |f| f.0);
            return SegState::Done(Segment { angles: integrate(&samples), samples, duration_s, peak_dps: peak, timed_out: timed_out && !rested });
        }
        SegState::Moving { angles: integrate(&self.samples), elapsed: t - t0 }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Diagnosis of a rotation
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finding {
    /// Axis, sign and magnitude correct.
    Ok,
    /// Correct axis but with the opposite sign.
    WrongSign,
    /// Another axis (`found`) moved instead of the expected one; `sign` = sign measured on that axis.
    WrongAxis { found: usize, sign: f32 },
    /// Axis and sign correct but the magnitude is not the expected one.
    WrongScale,
    /// The expected axis dominates but there was a lot of rotation on the others (crooked movement).
    Unclean,
    /// Total angle too small to conclude anything.
    TooLittle,
}

#[derive(Clone, Copy, Debug)]
pub struct Diagnosis {
    pub verdict: Verdict,
    pub finding: Finding,
    /// Angle measured on the expected axis (deg, with the sensor's sign).
    pub measured_deg: f32,
    pub expected_deg: f32,
    /// |measured| / expected on the expected axis (or the dominant one if it is another).
    pub ratio: f32,
    /// Factor by which the gyro scale would have to be multiplied to give the expected angle.
    pub scale_factor: Option<f32>,
    /// Corrected `GYRO_FULL_DPS` (switch.rs) = current x factor.
    pub suggested_full_dps: Option<f32>,
}

/// Tolerance to accept the magnitude.
pub const SCALE_TOL: f32 = 0.15;
/// Above this deviation the scale is a failure, not a warning (a hand is not that imprecise).
pub const SCALE_FAIL: f32 = 0.30;
/// Below this fraction of the requested angle nothing is concluded.
pub const MIN_FRACTION: f32 = 0.25;
/// Rotation on other axes (relative to the main one) from which the movement is considered crooked.
pub const CROSS_MAX: f32 = 0.35;

/// Diagnoses the accumulated angles `angles` (deg) against what is expected: axis `axis`, sign `sign`, `expected` degrees.
pub fn diagnose(angles: [f32; 3], axis: usize, sign: f32, expected: f32) -> Diagnosis {
    let abs = [angles[0].abs(), angles[1].abs(), angles[2].abs()];
    let dom = (0..3).max_by(|&a, &b| abs[a].total_cmp(&abs[b])).unwrap_or(0);
    let mk = |verdict, finding, along: usize| {
        let m = abs[along];
        let f = if m > 1.0 { Some(expected / m) } else { None };
        Diagnosis {
            verdict, finding, measured_deg: angles[axis], expected_deg: expected, ratio: m / expected,
            scale_factor: f, suggested_full_dps: f.map(|f| GYRO_FULL_DPS * f),
        }
    };
    if norm(&angles) < MIN_FRACTION * expected { return mk(Verdict::Warn, Finding::TooLittle, dom); }
    // Another axis clearly dominant: swapped axes.
    if dom != axis && abs[axis] < 0.7 * abs[dom] {
        return mk(Verdict::Fail, Finding::WrongAxis { found: dom, sign: angles[dom].signum() }, dom);
    }
    if angles[axis] * sign < 0.0 { return mk(Verdict::Fail, Finding::WrongSign, axis); }
    let others = (0..3).filter(|&i| i != axis).map(|i| abs[i]).fold(0.0, f32::max);
    let dev = (abs[axis] / expected - 1.0).abs();
    if dev > SCALE_TOL {
        return mk(if dev > SCALE_FAIL { Verdict::Fail } else { Verdict::Warn }, Finding::WrongScale, axis);
    }
    if others > CROSS_MAX * abs[axis] { return mk(Verdict::Warn, Finding::Unclean, axis); }
    mk(Verdict::Pass, Finding::Ok, axis)
}

/// Consensus scale factor: the median of the factors if they all agree (spread < 15 %) and there are at
/// least two. `None` if there is no agreement (no global value is suggested).
pub fn consensus_factor(factors: &[f32]) -> Option<f32> {
    if factors.len() < 2 { return None; }
    let mut v = factors.to_vec();
    v.sort_by(f32::total_cmp);
    let med = v[v.len() / 2];
    v.iter().all(|f| (f / med - 1.0).abs() <= 0.15).then_some(med)
}

// ---------------------------------------------------------------------------------------------------------
// Common cause when all rotations fail
// ---------------------------------------------------------------------------------------------------------

/// Hint about the origin of a constant scale error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleHint { Half, Double, Other }

/// A cause that explains all the measured gestures at once.
#[derive(Clone, Debug, PartialEq)]
pub enum Cause {
    /// Almost no signal in any gesture.
    NoSignal { max_deg: f32 },
    /// One axis shows the same angle in all gestures (bias/drift).
    Drift { axis: usize, mean_deg: f32 },
    /// Axis permutation: `map[real axis] = Some((axis it arrives on, sign))`; `None` = not observed.
    AxisMap { map: [Option<(usize, f32)>; 3] },
    /// Sign inverted on these (real) axes in all gestures.
    Inverted { axes: Vec<usize> },
    /// Measured magnitude = `ratio` x expected, the same in all gestures (`factor` = 1 / ratio).
    Scale { ratio: f32, factor: f32, hint: ScaleHint },
    /// The gestures fail in different ways: there is no single cause.
    Mixed,
}

/// Looks for a cause common to the measured gestures: `obs` = (index in `MOVEMENTS`, accumulated angles in deg).
/// Normally it is called only when all of them fail (`common_cause_if_all_fail`).
pub fn common_cause(obs: &[(usize, [f32; 3])]) -> Vec<Cause> {
    let mut out = Vec::new();
    if obs.len() < 2 { return out; }
    let mut obs = obs.to_vec();
    let max_deg = obs.iter().map(|(_, a)| norm(a)).fold(0.0, f32::max);
    if max_deg < MIN_FRACTION * 90.0 { return vec![Cause::NoSignal { max_deg }]; }
    // Drift: an axis with the same angle (and sign) in all the gestures that should NOT move it.
    for k in 0..3 {
        let others: Vec<f32> = obs.iter().filter(|(i, _)| MOVEMENTS[*i].axis != k).map(|o| o.1[k]).collect();
        if others.len() < 2 { continue; }
        let mean = others.iter().sum::<f32>() / others.len() as f32;
        if mean.abs() >= MIN_FRACTION * 90.0 && others.iter().all(|v| v * mean > 0.0 && (v - mean).abs() <= 0.35 * mean.abs()) {
            out.push(Cause::Drift { axis: k, mean_deg: mean });
            for o in obs.iter_mut() { o.1[k] -= mean; }
        }
    }
    // Axis on which each gesture arrived (and with which sign relative to the expected one).
    let mut map: [Option<(usize, f32)>; 3] = [None; 3];
    let (mut conflict, mut ratios) = (false, Vec::new());
    for (i, a) in &obs {
        let m = MOVEMENTS[*i];
        let abs = [a[0].abs(), a[1].abs(), a[2].abs()];
        let d = (0..3).max_by(|&x, &y| abs[x].total_cmp(&abs[y])).unwrap_or(0);
        if abs[d] < 0.4 * m.degrees { conflict = true; continue; }
        let link = (d, a[d].signum() * m.sign);
        match map[m.axis] { None => map[m.axis] = Some(link), Some(p) if p != link => conflict = true, _ => {} }
        ratios.push(abs[d] / m.degrees);
    }
    let used: Vec<usize> = map.iter().flatten().map(|p| p.0).collect();
    if (0..3).any(|k| used.iter().filter(|&&u| u == k).count() > 1) { conflict = true; }
    if conflict { out.push(Cause::Mixed); return out; }
    if map.iter().enumerate().any(|(a, p)| p.is_some_and(|(d, _)| d != a)) {
        out.push(Cause::AxisMap { map });
    } else {
        let axes: Vec<usize> = (0..3).filter(|&a| map[a].is_some_and(|p| p.1 < 0.0)).collect();
        if !axes.is_empty() { out.push(Cause::Inverted { axes }); }
    }
    ratios.sort_by(f32::total_cmp);
    let med = ratios[ratios.len() / 2];
    if ratios.iter().any(|r| (r / med - 1.0).abs() > 0.2) { if !out.contains(&Cause::Mixed) { out.push(Cause::Mixed); } }
    else if (med - 1.0).abs() > SCALE_TOL {
        let hint = if (0.4..=0.62).contains(&med) { ScaleHint::Half } else if (1.6..=2.5).contains(&med) { ScaleHint::Double } else { ScaleHint::Other };
        out.push(Cause::Scale { ratio: med, factor: 1.0 / med, hint });
    }
    out
}

/// Common causes of the gestures that do NOT go well (at least two). Returns the causes and whether all the
/// measured gestures failed (`true`) or only some (`false`: the analysis is done only with the failing ones). `None` if
/// fewer than two fail.
pub fn failure_causes(obs: &[(usize, [f32; 3])]) -> Option<(Vec<Cause>, bool)> {
    let failing: Vec<(usize, [f32; 3])> = obs.iter().copied().filter(|(i, a)| { let m = MOVEMENTS[*i]; diagnose(*a, m.axis, m.sign, m.degrees).verdict != Verdict::Pass }).collect();
    if failing.len() < 2 { return None; }
    Some((common_cause(&failing), failing.len() == obs.len()))
}

fn num(x: f32, dec: usize) -> String { format!("{x:.dec$}").replace('.', ",") }

/// Human-readable text of a cause, with the numbers.
pub fn describe_cause(c: &Cause) -> String {
    let code = |f: &dyn Fn(usize) -> String| format!("[{}, {}, {}]", f(0), f(1), f(2));
    match c {
        Cause::NoSignal { max_deg } => format!("almost no rotation was measured (at most {}° in total, expected about 90° per gesture): the controller did not move, the gyro does not arrive, or noise/bias dominates the measurement.", num(*max_deg, 1)),
        Cause::Drift { axis, mean_deg } => format!("axis {} shows about {}° in ALL gestures, whatever you do: drift/bias (bad rest calibration or controller not still at the start; repeat step 1).", AXIS_NAMES[*axis], num(*mean_deg, 0)),
        Cause::AxisMap { map } => {
            let parts: Vec<String> = (0..3).filter_map(|a| map[a].map(|(d, s)| format!("real axis {} arrives on {}{}", AXIS_NAMES[a], if s < 0.0 { "-" } else { "+" }, AXIS_NAMES[d]))).collect();
            let expr = code(&|a| match map[a] { Some((d, s)) => format!("{}v[{d}]", if s < 0.0 { "-" } else { "" }), None => format!("v[{a}]") });
            format!("axes permuted in all gestures ({}). Exact mapping: in crates/cloakpad-core/src/switch.rs, applied on what arrives now, imu_axes(v) must return {expr}{}.", parts.join("; "), if map.iter().any(|m| m.is_none()) { " (the axis without data is left as it is: repeat that gesture to confirm it)" } else { "" })
        }
        Cause::Inverted { axes } => {
            let names: Vec<&str> = axes.iter().map(|&a| AXIS_NAMES[a]).collect();
            let expr = code(&|a| format!("{}v[{a}]", if axes.contains(&a) { "-" } else { "" }));
            format!("sign inverted on {} in all gestures{}. Applied on what arrives now, imu_axes(v) must return {expr}.", names.join(", "), if axes.len() == 3 { " (all three axes)" } else { "" })
        }
        Cause::Scale { ratio, factor, hint } => {
            let extra = match hint {
                ScaleHint::Half => " Angle about expected/2: suspect 3 samples per report badly averaged or a wrongly computed dt (half the real one).",
                ScaleHint::Double => " Angle about double: suspect a wrongly computed dt (twice the real one) or report samples counted twice.",
                ScaleHint::Other => "",
            };
            format!("constant ratio: the measured angle is {}x the expected one in all gestures (correction factor x{}); GYRO_FULL_DPS = {} instead of {}.{extra} `cloakpad-cli gyro-analyze <csv> --fixed-dt 15` helps to separate scale from clock.", num(*ratio, 2), num(*factor, 2), num(GYRO_FULL_DPS * factor, 0), num(GYRO_FULL_DPS, 0))
        }
        Cause::Mixed => "there is no single clear common cause: each gesture fails in a different way (mix of inconsistent axes, signs and/or scales). Look at the angles per gesture in the table.".into(),
    }
}

// ---------------------------------------------------------------------------------------------------------
// Rest (step 1) and gravity (step 4)
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct RestReport {
    pub verdict: Verdict,
    pub bias: Option<[f32; 3]>,
    pub noise: [f32; 3],
    pub residual_bias: [f32; 3],
    pub accel_mean: [f32; 3],
    pub accel_mag: f32,
    pub issues: Vec<String>,
}

/// |a| accepted as "1 g" (a real Switch Pro gives 1.02).
pub const ACCEL_MAG_TOL: f32 = 0.08;

/// Judges the measurement with the controller still: result of the gyro calibration (like the app) and later
/// readings (`gyro` = residual after subtracting the bias, `accel` in g).
pub fn judge_rest(cal: &GyroCalOutcome, gyro: &[[f32; 3]], accel: &[[f32; 3]]) -> RestReport {
    let (rm, rs) = crate::switch::mean_std(gyro);
    let (am, _) = crate::switch::mean_std(accel);
    let mag = norm(&am);
    let mut issues = Vec::new();
    let mut verdict = Verdict::Pass;
    let mut bias = None;
    match cal {
        GyroCalOutcome::Done { bias: b, .. } => bias = Some(*b),
        GyroCalOutcome::NoData { samples } => { verdict = Verdict::Fail; issues.push(format!("the controller delivered no motion data during calibration ({samples} reports)")); }
        GyroCalOutcome::Moved { .. } => { verdict = Verdict::Warn; issues.push("the controller moved during bias calibration (the previous one is kept)".into()); }
    }
    if gyro.len() < 20 || accel.len() < 20 { verdict = Verdict::Fail; issues.push(format!("too few IMU readings ({})", gyro.len())); }
    else {
        if rs.iter().any(|s| *s > crate::switch::GYRO_REST_STD_MAX) { verdict = verdict.worst(Verdict::Warn); issues.push("the gyro has too much noise: did the controller move or the table get touched?".into()); }
        if rm.iter().any(|b| b.abs() > 1.0) { verdict = verdict.worst(Verdict::Warn); issues.push("a residual bias > 1 deg/s remains after calibrating (the angle will drift)".into()); }
        if (mag - 1.0).abs() > ACCEL_MAG_TOL { verdict = verdict.worst(Verdict::Warn); issues.push(format!("|a| = {mag:.3} g is more than {:.0} % away from 1 g: accelerometer scale doubtful", ACCEL_MAG_TOL * 100.0)); }
    }
    RestReport { verdict, bias, noise: rs, residual_bias: rm, accel_mean: am, accel_mag: mag, issues }
}

/// A resting posture for the accelerometer: which controller axis points "up" (the gravity measured
/// by the accelerometer is +1 g on the axis that faces up).
#[derive(Clone, Copy, Debug)]
pub struct Posture { pub id: &'static str, pub name: &'static str, pub axis: usize, pub sign: f32 }

pub const POSTURES: [Posture; 3] = [
    Posture { id: "flat", name: "flat on the table, face up", axis: 2, sign: 1.0 },
    Posture { id: "edge", name: "on edge on its left side (the right side faces the ceiling)", axis: 0, sign: 1.0 },
    Posture { id: "nose", name: "standing on its bottom side, with the nose towards the ceiling", axis: 1, sign: 1.0 },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GravityFinding {
    Ok,
    WrongSign,
    WrongAxis { found: usize, sign: f32 },
    /// Crooked posture or moving controller: gravity does not fall cleanly on one axis.
    Unclear,
}

#[derive(Clone, Copy, Debug)]
pub struct GravityDiagnosis { pub verdict: Verdict, pub finding: GravityFinding, pub mag: f32 }

/// Compares the mean acceleration at rest (g) with the requested posture.
pub fn check_gravity(mean: [f32; 3], axis: usize, sign: f32) -> GravityDiagnosis {
    let mag = norm(&mean);
    let abs = [mean[0].abs(), mean[1].abs(), mean[2].abs()];
    let dom = (0..3).max_by(|&a, &b| abs[a].total_cmp(&abs[b])).unwrap_or(0);
    let mk = |verdict, finding| GravityDiagnosis { verdict, finding, mag };
    if mag < 0.3 { return mk(Verdict::Fail, GravityFinding::Unclear); }
    // "clean" = the dominant axis holds almost all of the gravity.
    let clean = abs[dom] >= 0.85 * mag;
    if !clean { return mk(Verdict::Warn, GravityFinding::Unclear); }
    if dom != axis { return mk(Verdict::Fail, GravityFinding::WrongAxis { found: dom, sign: mean[dom].signum() }); }
    if mean[axis] * sign < 0.0 { return mk(Verdict::Fail, GravityFinding::WrongSign); }
    mk(if (mag - 1.0).abs() > ACCEL_MAG_TOL { Verdict::Warn } else { Verdict::Pass }, GravityFinding::Ok)
}

// ---------------------------------------------------------------------------------------------------------
// Output: which right stick the movement would produce with the app's real pipeline
// ---------------------------------------------------------------------------------------------------------

/// Contribution of the gyro to the right stick (`tuning::apply_motion`, default settings of the "right stick" mode
/// with the axes `axes`) when replaying the movement samples. Returns the sample with the largest magnitude.
pub fn simulate_stick(samples: &[(f32, [f32; 3])], axes: GyroAxes) -> (i16, i16) {
    let t = Tuning { gyro: GyroTuning { mode: GyroMode::Stick, axes, ..Default::default() }, ..Default::default() };
    let mut st = TuningState::default();
    let mut best = (0i16, 0i16);
    let mag = |s: (i16, i16)| (s.0 as f32).hypot(s.1 as f32);
    for (i, (ts, g)) in samples.iter().enumerate() {
        let m = Motion { gyro: *g, accel: [0.0, 0.0, 1.0] };
        let out = apply_motion(PadState::default(), &t, (ts * 1000.0) as u64 + i as u64, &mut st, Some(&m), false).state.right;
        if mag(out) > mag(best) { best = out; }
    }
    best
}

/// Expected stick direction `(x, y)` (signs -1/0/+1) for a movement and some axes. `(0, 0)` = the rotation
/// of that movement must be ignored in that mode.
pub fn expected_stick(m: &Movement, axes: GyroAxes) -> (i8, i8) {
    match (m.axis, axes) {
        (2, GyroAxes::Turn) => (-(m.sign as i8), 0), // turn left (z+) = look left
        (1, GyroAxes::Tilt) => (m.sign as i8, 0),    // tilt right (y+) = look right
        (0, _) => (0, m.sign as i8),                 // raise the nose (x+) = up
        _ => (0, 0),
    }
}

/// Threshold (out of 32767) from which an output counts as "there is a response".
pub const STICK_MIN: i32 = 3000;

/// Compares the simulated output with the expected direction.
pub fn check_stick(out: (i16, i16), exp: (i8, i8)) -> Verdict {
    let (x, y) = (out.0 as i32, out.1 as i32);
    if exp == (0, 0) {
        return if x.abs().max(y.abs()) < STICK_MIN { Verdict::Pass } else { Verdict::Warn };
    }
    let along = x * exp.0 as i32 + y * exp.1 as i32;
    let cross = if exp.0 != 0 { y.abs() } else { x.abs() };
    if along >= STICK_MIN && cross <= along { Verdict::Pass }
    else if along <= -STICK_MIN { Verdict::Fail }
    else { Verdict::Warn }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic noise generator (LCG) in [-1, 1].
    struct Rng(u32);
    impl Rng { fn next(&mut self) -> f32 { self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223); (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0 } }

    /// Synthetic signal: `lead` s at rest, a rotation of `deg` degrees about `axis` with a bell-shaped speed
    /// profile of `dur` s (with scale `gain`, `bias` and `noise` in deg/s), and `tail` s of rest. 15 ms per sample.
    fn synth(axis: usize, deg: f32, dur: f32, gain: f32, bias: [f32; 3], noise: f32, seed: u32) -> Vec<(f32, [f32; 3])> {
        let mut rng = Rng(seed);
        let (lead, tail, dt) = (0.5f32, 1.5f32, 0.015f32);
        let n = ((lead + dur + tail) / dt) as usize;
        (0..n).map(|i| {
            let t = i as f32 * dt;
            let rate = if t >= lead && t <= lead + dur {
                let p = (t - lead) / dur;
                deg * 2.0 * (std::f32::consts::PI * p).sin().powi(2) / dur // ∫ = deg
            } else { 0.0 };
            let mut g = [0.0; 3];
            for k in 0..3 { g[k] = bias[k] + noise * rng.next() + if k == axis { rate * gain } else { 0.0 }; }
            (t, g)
        }).collect()
    }

    fn run(sig: &[(f32, [f32; 3])]) -> Option<Segment> {
        let mut s = Segmenter::new(SegmenterCfg::default());
        for (t, g) in sig { if let SegState::Done(seg) = s.push(*t, *g) { return Some(seg); } }
        None
    }

    #[test]
    fn clean_turn_gives_90_degrees() {
        let seg = run(&synth(2, 90.0, 1.2, 1.0, [0.0; 3], 0.0, 1)).expect("segmento");
        assert!((seg.angles[2] - 90.0).abs() < 3.0, "{:?}", seg.angles);
        assert!(seg.angles[0].abs() < 0.5 && seg.angles[1].abs() < 0.5);
        assert!(!seg.timed_out && seg.duration_s > 1.2);
        let d = diagnose(seg.angles, 2, 1.0, 90.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Pass, Finding::Ok));
    }

    #[test]
    fn gyro_with_noise_and_small_bias_still_ok() {
        // residual bias of 0.4 deg/s and noise of 0.3 deg/s: over 1.5 s of final rest it adds < 1 deg
        let seg = run(&synth(0, 90.0, 1.0, 1.0, [0.3, -0.4, 0.4], 0.3, 7)).expect("segmento");
        assert!((seg.angles[0] - 90.0).abs() < 4.0, "{:?}", seg.angles);
        assert_eq!(diagnose(seg.angles, 0, 1.0, 90.0).verdict, Verdict::Pass);
    }

    #[test]
    fn no_movement_gives_no_segment() {
        assert!(run(&synth(2, 0.0, 1.0, 1.0, [0.2, -0.1, 0.3], 0.1, 3)).is_none());
    }

    #[test]
    fn max_time_cuts_the_movement() {
        let mut s = Segmenter::new(SegmenterCfg { max_s: 2.0, ..Default::default() });
        let mut out = None;
        for i in 0..400 { if let SegState::Done(seg) = s.push(i as f32 * 0.015, [0.0, 0.0, 50.0]) { out = Some(seg); break; } }
        let seg = out.expect("must cut");
        assert!(seg.timed_out && seg.duration_s < 2.5, "{}", seg.duration_s);
    }

    #[test]
    fn a_short_pause_does_not_end_the_movement() {
        // two half rotations separated by 0.3 s of rest (< 0.6 s): they count as a single movement
        let half = |axis_dps: f32| synth(2, 45.0, 0.6, 1.0, [0.0; 3], 0.0, 1).into_iter().take_while(|(t, _)| *t <= 1.1).map(|(t, g)| (t, [g[0], g[1], g[2] * axis_dps])).collect::<Vec<_>>();
        let mut sig = half(1.0); // 0.5 s of rest + 0.6 s of rotation
        let t_end = sig.last().unwrap().0;
        // 0.3 s of rest and the second half rotation (the initial rest part of `half` is discarded)
        sig.extend(half(1.0).into_iter().filter(|(t, _)| *t > 0.5).map(|(t, g)| (t + t_end - 0.5 + 0.3, g)));
        let t_last = sig.last().unwrap().0;
        sig.extend((1..=80).map(|i| (t_last + i as f32 * 0.015, [0.0; 3]))); // rest tail
        let seg = run(&sig).expect("segmento");
        assert!((seg.angles[2] - 90.0).abs() < 5.0, "{:?}", seg.angles);
    }

    #[test]
    fn inverted_sign() {
        let seg = run(&synth(2, 90.0, 1.0, -1.0, [0.0; 3], 0.0, 1)).unwrap();
        let d = diagnose(seg.angles, 2, 1.0, 90.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Fail, Finding::WrongSign));
        assert!(d.measured_deg < -80.0);
    }

    #[test]
    fn swapped_axis() {
        // we ask for rotation on z (left) and the sensor reports it on y
        let seg = run(&synth(1, 90.0, 1.0, 1.0, [0.0; 3], 0.0, 1)).unwrap();
        let d = diagnose(seg.angles, 2, 1.0, 90.0);
        assert_eq!(d.verdict, Verdict::Fail);
        assert!(matches!(d.finding, Finding::WrongAxis { found: 1, sign } if sign > 0.0), "{:?}", d.finding);
    }

    #[test]
    fn sensor_scales_give_the_right_factor() {
        // The code converts with 0.0610 deg/s per LSB. If the real scale is `real`, the reported rotation comes out
        // x (0.0610 / real) and the correction factor is real / 0.0610.
        for (real, verdict) in [(0.0610f32, Verdict::Pass), (0.0532, Verdict::Pass), (0.0700, Verdict::Pass), (0.1000, Verdict::Fail), (0.0300, Verdict::Fail)] {
            let gain = 0.0610 / real;
            let seg = run(&synth(2, 90.0, 1.2, gain, [0.0; 3], 0.05, 5)).unwrap();
            let d = diagnose(seg.angles, 2, 1.0, 90.0);
            let f = d.scale_factor.unwrap();
            assert!((f - real / 0.0610).abs() < 0.04 * f, "real {real}: factor {f}");
            let want = GYRO_FULL_DPS * real / 0.0610;
            assert!((d.suggested_full_dps.unwrap() - want).abs() < 0.04 * want, "real {real}");
            // 0.0532 and 0.0700 sit around the +-15 % edge: Pass or Warn is accepted; the extremes are Fail
            if verdict == Verdict::Fail { assert_eq!(d.verdict, Verdict::Fail, "real {real}"); assert_eq!(d.finding, Finding::WrongScale); }
            else { assert_ne!(d.verdict, Verdict::Fail, "real {real}"); }
        }
    }

    #[test]
    fn half_scale_is_warning_not_failure() {
        let d = diagnose([0.0, 0.0, 70.0], 2, 1.0, 90.0); // 78 %
        assert_eq!((d.verdict, d.finding), (Verdict::Warn, Finding::WrongScale));
        assert!((d.scale_factor.unwrap() - 90.0 / 70.0).abs() < 1e-4);
    }

    #[test]
    fn crooked_and_too_small_movement() {
        assert_eq!(diagnose([0.0, 40.0, 88.0], 2, 1.0, 90.0).finding, Finding::Unclean);
        let d = diagnose([1.0, 2.0, 5.0], 2, 1.0, 90.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Warn, Finding::TooLittle));
    }

    #[test]
    fn all_movements_with_correct_signal_pass() {
        for m in MOVEMENTS {
            let seg = run(&synth(m.axis, 90.0 * m.sign, 1.1, 1.0, [0.0; 3], 0.1, 9)).unwrap();
            let d = diagnose(seg.angles, m.axis, m.sign, m.degrees);
            assert_eq!(d.verdict, Verdict::Pass, "{}: {:?}", m.id, seg.angles);
        }
    }

    #[test]
    fn scale_consensus() {
        assert!((consensus_factor(&[0.86, 0.88, 0.87]).unwrap() - 0.87).abs() < 0.02);
        assert!(consensus_factor(&[0.5, 1.0, 1.4]).is_none());
        assert!(consensus_factor(&[0.9]).is_none());
    }

    #[test]
    fn rest_normal_and_with_movement() {
        let still: Vec<[f32; 3]> = (0..60).map(|i| [0.05 * ((i % 3) as f32 - 1.0), 0.0, 0.03]).collect();
        let acc: Vec<[f32; 3]> = vec![[-0.17, 0.0, 1.007]; 60];
        let cal = GyroCalOutcome::Done { bias: [0.1, 0.0, -0.4], noise: [0.05; 3], samples: 60 };
        let r = judge_rest(&cal, &still, &acc);
        assert_eq!(r.verdict, Verdict::Pass, "{:?}", r.issues);
        let r = judge_rest(&GyroCalOutcome::Moved { noise: [9.0; 3], samples: 60 }, &still, &acc);
        assert_eq!(r.verdict, Verdict::Warn);
        let r = judge_rest(&GyroCalOutcome::NoData { samples: 0 }, &[], &[]);
        assert_eq!(r.verdict, Verdict::Fail);
        let bad: Vec<[f32; 3]> = vec![[0.0, 0.0, 1.3]; 60];
        assert_eq!(judge_rest(&cal, &still, &bad).verdict, Verdict::Warn);
    }

    #[test]
    fn gravity_by_posture() {
        let ok = check_gravity([0.01, -0.02, 1.02], 2, 1.0);
        assert_eq!((ok.verdict, ok.finding), (Verdict::Pass, GravityFinding::Ok));
        // "on edge" requested but gravity is still on z: the posture was not changed
        let d = check_gravity([0.0, 0.0, 1.0], 0, 1.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Fail, GravityFinding::WrongAxis { found: 2, sign: 1.0 }));
        let d = check_gravity([-1.0, 0.0, 0.0], 0, 1.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Fail, GravityFinding::WrongSign));
        assert_eq!(check_gravity([0.0, 0.6, 0.8], 1, 1.0).finding, GravityFinding::Unclear);
        assert_eq!(check_gravity([0.0, 1.3, 0.0], 1, 1.0).verdict, Verdict::Warn);
    }

    /// Verifies with the app's REAL pipeline that what the documentation promises holds:
    /// turn left -> stick X negative; nose up -> Y positive; tilt right ("tilt"
    /// mode) -> X positive; in each mode the rotation of the other axis is ignored.
    #[test]
    fn output_matches_the_documentation() {
        for axes in [GyroAxes::Turn, GyroAxes::Tilt] {
            for m in MOVEMENTS {
                let seg = run(&synth(m.axis, 90.0 * m.sign, 1.0, 1.0, [0.0; 3], 0.0, 2)).unwrap();
                let out = simulate_stick(&seg.samples, axes);
                let exp = expected_stick(&m, axes);
                assert_eq!(check_stick(out, exp), Verdict::Pass, "{axes:?} {}: {out:?} esperado {exp:?}", m.id);
            }
        }
        let left = simulate_stick(&run(&synth(2, 90.0, 1.0, 1.0, [0.0; 3], 0.0, 2)).unwrap().samples, GyroAxes::Turn);
        assert!(left.0 < -STICK_MIN as i16 && left.1 == 0, "{left:?}");
        let up = simulate_stick(&run(&synth(0, 90.0, 1.0, 1.0, [0.0; 3], 0.0, 2)).unwrap().samples, GyroAxes::Turn);
        assert!(up.1 > STICK_MIN as i16 && up.0 == 0, "{up:?}");
    }

    /// Angles of the 6 gestures with the synthetic signal distorted by `f` (what a sensor error would do).
    fn obs_with(f: impl Fn([f32; 3]) -> [f32; 3]) -> Vec<(usize, [f32; 3])> {
        MOVEMENTS.iter().enumerate().map(|(i, m)| {
            let sig = synth(m.axis, 90.0 * m.sign, 1.1, 1.0, [0.0; 3], 0.05, 11 + i as u32);
            let seg = run(&sig).unwrap();
            let bad: Vec<(f32, [f32; 3])> = seg.samples.iter().map(|(t, g)| (*t, f(*g))).collect();
            (i, integrate(&bad))
        }).collect()
    }

    #[test]
    fn common_cause_without_error_is_not_triggered() {
        assert!(failure_causes(&obs_with(|g| g)).is_none());
    }

    #[test]
    fn cause_scale_half() {
        let obs = obs_with(|g| g.map(|v| v * 0.5));
        let (causes, all) = failure_causes(&obs).expect("fallan"); assert!(all);
        assert!(matches!(causes.as_slice(), [Cause::Scale { ratio, hint: ScaleHint::Half, .. }] if (*ratio - 0.5).abs() < 0.05), "{causes:?}");
        assert!(describe_cause(&causes[0]).contains("expected/2"));
    }

    #[test]
    fn cause_scale_double() {
        let (causes, _) = failure_causes(&obs_with(|g| g.map(|v| v * 2.0))).unwrap();
        assert!(matches!(causes.as_slice(), [Cause::Scale { ratio, hint: ScaleHint::Double, factor }] if (*ratio - 2.0).abs() < 0.2 && (*factor - 0.5).abs() < 0.05), "{causes:?}");
    }

    #[test]
    fn cause_axes_x_z_swapped() {
        // the y axis is still fine: only 4 of 6 fail and those are analysed
        let (causes, all) = failure_causes(&obs_with(|g| [g[2], g[1], g[0]])).unwrap();
        assert!(!all);
        match causes.as_slice() {
            [Cause::AxisMap { map }] => assert_eq!(*map, [Some((2, 1.0)), None, Some((0, 1.0))]),
            c => panic!("{c:?}"),
        }
        assert!(describe_cause(&causes[0]).contains("[v[2], v[1], v[0]]"));
    }

    #[test]
    fn cause_all_inverted() {
        let (causes, all) = failure_causes(&obs_with(|g| g.map(|v| -v))).unwrap();
        assert!(all);
        assert_eq!(causes, vec![Cause::Inverted { axes: vec![0, 1, 2] }]);
        assert!(describe_cause(&causes[0]).contains("[-v[0], -v[1], -v[2]]"));
    }

    #[test]
    fn cause_mix_permutation_sign_and_scale() {
        // x<->z, z (real) inverted and everything halved
        let (causes, all) = failure_causes(&obs_with(|g| [g[2] * 0.5, g[1] * 0.5, -g[0] * 0.5])).unwrap();
        assert!(all);
        assert!(causes.iter().any(|c| matches!(c, Cause::AxisMap { map } if map[0] == Some((2, -1.0)) && map[2] == Some((0, 1.0)) && map[1] == Some((1, 1.0)))), "{causes:?}");
        assert!(causes.iter().any(|c| matches!(c, Cause::Scale { hint: ScaleHint::Half, .. })), "{causes:?}");
    }

    #[test]
    fn cause_incoherent_mix() {
        // x halved and z doubled: no single cause
        let (causes, _) = failure_causes(&obs_with(|g| [g[0] * 0.5, g[1], g[2] * 2.0])).unwrap();
        assert!(causes.contains(&Cause::Mixed), "{causes:?}");
    }

    #[test]
    fn cause_no_signal_and_drift() {
        let (causes, _) = failure_causes(&obs_with(|g| g.map(|v| v * 0.02))).unwrap();
        assert!(matches!(causes.as_slice(), [Cause::NoSignal { .. }]), "{causes:?}");
        // correct signal but z shows +40 deg too much in all gestures: drift on z (and nothing else)
        let obs: Vec<(usize, [f32; 3])> = MOVEMENTS.iter().enumerate().map(|(i, m)| { let mut a = [0.0; 3]; a[m.axis] = 90.0 * m.sign; a[2] += 40.0; (i, a) }).collect();
        let causes = common_cause(&obs);
        assert!(matches!(causes.as_slice(), [Cause::Drift { axis: 2, mean_deg }] if (*mean_deg - 40.0).abs() < 1.0), "{causes:?}");
    }

    #[test]
    fn check_stick_detects_inversion() {
        assert_eq!(check_stick((20000, 0), (-1, 0)), Verdict::Fail);
        assert_eq!(check_stick((-20000, 0), (-1, 0)), Verdict::Pass);
        assert_eq!(check_stick((100, 0), (-1, 0)), Verdict::Warn);
        assert_eq!(check_stick((0, 0), (0, 0)), Verdict::Pass);
    }
}
