//! Gyroscope as an aiming input: pure logic (no clocks or I/O) that turns the controller's motion
//! (`pad::Motion`) into a push on the right stick or into mouse movement.
//!
//! Time comes in as a parameter (`now_ms`) and the minimal state (filters, pixel remainder, flick stick) lives in
//! [`GyroState`], owned by `tuning::TuningState`, so it is deterministic and tested with synthetic samples.
//!
//! Look-axis convention (everything is reduced to two speeds in deg/s):
//! * `h` > 0 = look right, `v` > 0 = look up.
//! * "Turn the controller" (`GyroAxes::Turn`): `h = -gz` (turning the controller left, counter-clockwise seen
//!   from above, is +z) and `v = +gx` (raising the nose is +x).
//! * "Tilt" (`GyroAxes::Tilt`): `h = +gy` (tilting right, sinking the right side, is +y) and `v = +gx`.
//!   Controller axes: x right, y forward, z up (see `pad::Motion`); verified with a real Switch Pro.
//!
//! # Units (`GyroUnits`)
//! Everything is reduced to three numbers ([`Scale`]): `ratio` (game degrees per wrist degree), `stick_dps` (camera deg/s with
//! the stick fully deflected) and `px_per_deg` (mouse pixels per camera degree).
//! * `Legacy`: `ratio = sensitivity`, 100 deg/s and 4 px/deg (identical to earlier versions).
//! * `Turn`: `ratio = 360 / turn_deg` ("full game turn = `turn_deg` degrees of wrist"); `stick_dps` and
//!   `px_per_deg = mouse_px_360 / 360` are supplied by the user because they depend on the game.
//! * `Real`: `ratio = real_world · sensitivity` ("real world" calibration + multiples).
//!
//! # Gyro pipeline
//! axes + inversions → radial dead zone (deg/s) → exponential smoothing (legacy) → short-window smoothing
//! with speed override → acceleration → `ratio` → output (stick with radial cap, or pixels).
//! It pauses (and the filters reset) when the button gate is closed or the ratchet is pressed.
//!
//! # Flick stick (design)
//! With `flick` active the PHYSICAL right stick stops being a camera stick (it is consumed) and instead sets a direction:
//! 1. On crossing `flick_threshold` the angle `θ = atan2(x, y)` is measured (0 = forward, + = right, −180..180°) and a
//!    horizontal turn of `θ` camera degrees is scheduled with the smooth `smoothstep` curve over `flick_time_ms`.
//! 2. While held, changes in the stick angle turn the view (smoothed by `flick_smooth_ms`), and the
//!    gyroscope keeps working as usual (the wrist rotates the view, vertically too).
//! 3. On release (below 0.9·threshold, hysteresis) everything returns to normal; a turn in progress finishes.
//!
//! **Mouse** output: exact, `θ` degrees = `θ · mouse_px_360 / 360` pixels (the pixels per game turn must be given).
//! **Stick** output: it is an APPROXIMATION. A stick does not send angles but a camera speed (`stick_turn_dps`
//! with the stick fully deflected), so the turn is emulated with a ramp of that speed. Since the maximum speed is
//! limited, the ramp is stretched to `1.5·|θ| / stick_turn_dps` if the turn does not fit in `flick_time_ms` (e.g. 180°
//! at 180 deg/s takes ≈ 1.5 s). Accuracy depends on `stick_turn_dps` matching the game (with the game's own camera
//! acceleration or dead zones the angle will not be exact). That is why the mouse is the recommended output.
use crate::pad::Motion;
use crate::settings::{GyroAxes, GyroGate, GyroMode, GyroTuning, GyroUnits};
use std::collections::VecDeque;

/// Time constant of the exponential smoothing at 100%.
const SMOOTH_MAX_TAU_MS: f32 = 150.0;
/// Speed (deg/s) that takes the stick fully deflected at sensitivity 1.0 in `Legacy` units.
const STICK_FULL_DPS: f32 = 100.0;
/// Pixels per degree at sensitivity 1.0 (mouse mode, `Legacy` units).
pub const MOUSE_PX_PER_DEG: f32 = 4.0;
/// The interval between samples is clamped to this range (ms): avoids jumps after a pause or bursts of reports.
const DT_MIN_MS: u64 = 1;
const DT_MAX_MS: u64 = 40;
/// Time constant (ms) of the moving average that feeds the preview's mouse indicator.
const VIEW_TAU_MS: f32 = 80.0;

/// Flick stick state between samples.
#[derive(Clone, Debug, Default)]
struct Flick {
    /// Is the stick above the threshold (held)?
    down: bool,
    /// Last measured angle (deg), also after release (for the preview).
    angle: Option<f32>,
    /// Stick angle in the previous sample (for the sweep turn).
    prev_angle: f32,
    /// Initial turn in progress: total (deg), duration (ms), elapsed time and progress already emitted (0..1).
    active: bool,
    total: f32,
    dur_ms: f32,
    t_ms: f32,
    emitted: f32,
    /// Sweep pending to emit (deg).
    pend: f32,
    last_ms: Option<u64>,
    /// Interval (ms) of the last call.
    dt_ms: f32,
    /// Pending pixel fraction (mouse).
    carry: f32,
    /// Stick output: degrees that did not fit in the stick's maximum speed and are emitted in the following samples.
    backlog: f32,
}

/// State between samples.
#[derive(Clone, Debug, Default)]
pub struct GyroState {
    smooth: [f32; 2],
    last_ms: Option<u64>,
    /// Pending pixel fraction (mouse mode).
    carry: [f32; 2],
    /// Recent samples (t, h, v) for window smoothing.
    win: VecDeque<(u64, f32, f32)>,
    flick: Flick,
    view: [f32; 2],
    view_last: Option<u64>,
    info: GyroInfo,
}

impl GyroState {
    /// Last computed state, for the interface preview.
    pub fn info(&self) -> GyroInfo { self.info }
    /// Resets only the gyro part (filters), not the flick stick.
    fn reset_gyro(&mut self) {
        self.smooth = [0.0; 2];
        self.last_ms = None;
        self.carry = [0.0; 2];
        self.win.clear();
    }
}

/// What the gyro contributes in this sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GyroOut {
    /// ADDED to the right stick (canonical: positive Y = up).
    pub stick: (i16, i16),
    /// Relative mouse movement in pixels (x right, y down).
    pub mouse: (i32, i32),
    /// The physical right stick is consumed by the flick stick: it must be zeroed before adding `stick`.
    pub consume_right: bool,
}

/// State for the live preview (does not take part in the computation).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GyroInfo {
    /// Is the gyroscope acting now (usable mode, gate open and no ratchet)?
    pub active: bool,
    /// Activation button gate open.
    pub gate_open: bool,
    /// Ratchet pressed.
    pub ratchet: bool,
    /// Total contribution (gyro + flick) to the right stick.
    pub stick: (i16, i16),
    /// Resulting mouse speed in pixels/s (moving average of ~80 ms).
    pub mouse_rate: (f32, f32),
    /// Flick stick: stick held above the threshold.
    pub flick_down: bool,
    /// Flick stick: initial turn in progress.
    pub flick_active: bool,
    /// Flick stick: last detected angle (deg, 0 = forward, + = right).
    pub flick_angle: Option<f32>,
}

/// Button and stick inputs of one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controls {
    /// Activation button gate open (see [`gate_open`]).
    pub gate: bool,
    /// Ratchet button pressed: pauses the gyro.
    pub ratchet: bool,
    /// Physical right stick (already shaped, after swaps): used by the flick stick.
    pub right: (i16, i16),
}

impl Default for Controls {
    fn default() -> Self { Self { gate: true, ratchet: false, right: (0, 0) } }
}

/// Unit conversion factors (see the module header).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    /// Camera degrees per wrist degree.
    pub ratio: f32,
    /// Camera deg/s with the stick fully deflected.
    pub stick_dps: f32,
    /// Mouse pixels per camera degree.
    pub px_per_deg: f32,
}

pub fn scale(g: &GyroTuning) -> Scale {
    match g.units {
        GyroUnits::Legacy => Scale { ratio: g.sensitivity, stick_dps: STICK_FULL_DPS, px_per_deg: MOUSE_PX_PER_DEG },
        GyroUnits::Turn => Scale { ratio: 360.0 / g.turn_deg.max(1.0), stick_dps: g.stick_turn_dps.max(1.0), px_per_deg: g.mouse_px_360 / 360.0 },
        GyroUnits::Real => Scale { ratio: g.real_world * g.sensitivity, stick_dps: g.stick_turn_dps.max(1.0), px_per_deg: g.mouse_px_360 / 360.0 },
    }
}

/// Gain of the speed-based acceleration (≥ 1) for a wrist speed `speed` (deg/s): rises along a smooth curve
/// (`smoothstep`) from 1 to `1 + accel` on reaching `accel_speed`.
pub fn accel_gain(g: &GyroTuning, speed: f32) -> f32 {
    if g.accel <= 0.0 { return 1.0; }
    let u = (speed / g.accel_speed.max(1.0)).clamp(0.0, 1.0);
    1.0 + g.accel * u * u * (3.0 - 2.0 * u)
}

/// Is the activation button gate open? `pressed` = the configured button is pressed
/// (with no button configured, always open).
pub fn gate_open(g: &GyroTuning, pressed: bool) -> bool {
    if g.button.is_none() { return true; }
    match g.gate { GyroGate::Hold => pressed, GyroGate::Disable => !pressed }
}

/// Look speeds `(h, v)` in deg/s from the controller's rotation, with inversions applied.
pub fn look_rates(m: &Motion, axes: GyroAxes, invert_x: bool, invert_y: bool) -> (f32, f32) {
    let [gx, gy, gz] = m.gyro;
    let (mut h, mut v) = match axes { GyroAxes::Turn => (-gz, gx), GyroAxes::Tilt => (gy, gx) };
    if invert_x { h = -h; }
    if invert_y { v = -v; }
    (h, v)
}

/// Radial dead zone with rescaling (no jump at the edge).
fn dead(h: f32, v: f32, dz: f32) -> (f32, f32) {
    let mag = h.hypot(v);
    if mag <= dz || mag == 0.0 { return (0.0, 0.0); }
    let k = (mag - dz) / mag;
    (h * k, v * k)
}

/// Saturating sum of two stick vectors.
pub fn add_stick(a: (i16, i16), b: (i16, i16)) -> (i16, i16) {
    (a.0.saturating_add(b.0), a.1.saturating_add(b.1))
}

fn quant(c: f32) -> i16 { (c * 32767.0).round().clamp(-32767.0, 32767.0) as i16 }

/// Equivalent angle in `(−180, 180]`.
fn wrap180(d: f32) -> f32 {
    let r = (d + 180.0).rem_euclid(360.0) - 180.0;
    if r == -180.0 { 180.0 } else { r }
}

/// Smooth 0..1 curve of the flick stick's initial turn.
fn smoothstep(u: f32) -> f32 { let u = u.clamp(0.0, 1.0); u * u * (3.0 - 2.0 * u) }

/// Processes one motion sample (no ratchet or flick stick: equivalent to [`process_ex`] with a resting stick).
///
/// * `m`: new motion (None = no sample; changes nothing and returns zero).
/// * `active`: is the activation button gate open?
/// * `mouse_ok`: can this platform (and this moment) move the mouse?
pub fn process(m: Option<&Motion>, g: &GyroTuning, active: bool, mouse_ok: bool, now_ms: u64, st: &mut GyroState) -> GyroOut {
    process_ex(m, g, &Controls { gate: active, ..Controls::default() }, mouse_ok, now_ms, st)
}

/// Processes a sample with all inputs (gate, ratchet and physical stick for the flick stick).
/// With the gyro disabled or unsupported (mouse on a platform without a mouse) all state is reset.
pub fn process_ex(m: Option<&Motion>, g: &GyroTuning, c: &Controls, mouse_ok: bool, now_ms: u64, st: &mut GyroState) -> GyroOut {
    let usable = match g.mode { GyroMode::Off => false, GyroMode::Stick => true, GyroMode::Mouse => mouse_ok };
    if !usable {
        *st = GyroState::default();
        st.info = GyroInfo { gate_open: c.gate, ratchet: c.ratchet, ..Default::default() };
        return GyroOut::default();
    }
    let sc = scale(g);
    let run = c.gate && !c.ratchet;
    let (mut stick, mut px) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    if run {
        if let Some(m) = m { (stick, px) = gyro_step(m, g, &sc, now_ms, st); }
    } else {
        st.reset_gyro();
    }
    // flick stick (independent of the gate and the ratchet: it depends on the stick, not the wrist)
    let mut consume = false;
    let mut fpx = 0.0;
    if g.flick {
        consume = true;
        let deg = flick_step(g, &sc, c.right, now_ms, &mut st.flick);
        match g.mode {
            GyroMode::Mouse => { st.flick.carry += deg * sc.px_per_deg; fpx = st.flick.carry.trunc(); st.flick.carry -= fpx; }
            _ => {
                // stick: the speed ramp (camera deg/s) as horizontal deflection; what does not fit in the
                // stick at full deflection goes to the following samples (with a cap, so it does not accumulate endlessly)
                let dt = st.flick.dt_ms.max(1.0);
                let want = deg + st.flick.backlog;
                let max = sc.stick_dps * dt / 1000.0;
                let e = want.clamp(-max, max);
                st.flick.backlog = (want - e).clamp(-720.0, 720.0);
                stick.0 += e / dt * 1000.0 / sc.stick_dps;
            }
        }
    } else {
        st.flick = Flick::default();
    }
    let out = match g.mode {
        GyroMode::Stick => GyroOut { stick: (quant(stick.0.clamp(-1.0, 1.0)), quant(stick.1)), mouse: (0, 0), consume_right: consume },
        _ => {
            st.carry[0] += px.0;
            st.carry[1] += px.1;
            let (dx, dy) = (st.carry[0].trunc(), st.carry[1].trunc());
            st.carry[0] -= dx;
            st.carry[1] -= dy;
            GyroOut { stick: (0, 0), mouse: (dx as i32 + fpx as i32, dy as i32), consume_right: consume }
        }
    };
    // preview
    let vdt = st.view_last.map_or(DT_MIN_MS, |l| now_ms.saturating_sub(l).clamp(DT_MIN_MS, 100)) as f32;
    st.view_last = Some(now_ms);
    let a = 1.0 - (-vdt / VIEW_TAU_MS).exp();
    for (i, d) in [out.mouse.0, out.mouse.1].into_iter().enumerate() { st.view[i] += a * (d as f32 / vdt * 1000.0 - st.view[i]); }
    st.info = GyroInfo {
        active: run, gate_open: c.gate, ratchet: c.ratchet, stick: out.stick, mouse_rate: (st.view[0], st.view[1]),
        flick_down: st.flick.down, flick_active: st.flick.active, flick_angle: st.flick.angle,
    };
    out
}

/// Wrist rotation → (normalized stick, untruncated pixels).
fn gyro_step(m: &Motion, g: &GyroTuning, sc: &Scale, now_ms: u64, st: &mut GyroState) -> ((f32, f32), (f32, f32)) {
    let first = st.last_ms.is_none();
    let dt_ms = st.last_ms.map_or(DT_MIN_MS, |l| now_ms.saturating_sub(l).clamp(DT_MIN_MS, DT_MAX_MS));
    st.last_ms = Some(now_ms);
    let dt = dt_ms as f32 / 1000.0;

    let (h, v) = look_rates(m, g.axes, g.invert_x, g.invert_y);
    let (h, v) = dead(h, v, g.deadzone);
    let raw_speed = h.hypot(v);
    let tau = g.smoothing.min(100) as f32 / 100.0 * SMOOTH_MAX_TAU_MS;
    let alpha = if tau <= 0.0 || first { 1.0 } else { 1.0 - (-(dt_ms as f32) / tau).exp() };
    st.smooth[0] += alpha * (h - st.smooth[0]);
    st.smooth[1] += alpha * (v - st.smooth[1]);
    let (mut h, mut v) = (st.smooth[0], st.smooth[1]);

    // short-window smoothing: average of the last `smooth_window_ms`, fading in from
    // `smooth_threshold`/2 and gone above `smooth_threshold` (fast turns suffer no delay)
    let w = g.smooth_window_ms as u64;
    if w == 0 {
        st.win.clear();
    } else {
        st.win.push_back((now_ms, h, v));
        while st.win.len() > 1 && st.win.front().is_some_and(|f| f.0 + w < now_ms) { st.win.pop_front(); }
        let n = st.win.len() as f32;
        let (ah, av) = (st.win.iter().map(|s| s.1).sum::<f32>() / n, st.win.iter().map(|s| s.2).sum::<f32>() / n);
        let s = if g.smooth_threshold <= 0.0 { 1.0 } else { ((g.smooth_threshold - raw_speed) / (g.smooth_threshold * 0.5)).clamp(0.0, 1.0) };
        h += s * (ah - h);
        v += s * (av - v);
    }

    let k = sc.ratio * accel_gain(g, h.hypot(v));
    match g.mode {
        GyroMode::Stick => {
            let kk = k / sc.stick_dps;
            let (mut x, mut y) = (h * kk, v * kk);
            let limit = g.limit.clamp(10, 100) as f32 / 100.0;
            let mag = x.hypot(y);
            if mag > limit { let s = limit / mag; x *= s; y *= s; }
            ((x, y), (0.0, 0.0))
        }
        GyroMode::Mouse => {
            if first { return ((0.0, 0.0), (0.0, 0.0)); } // no known interval, so nothing is integrated
            let kp = k * sc.px_per_deg * dt;
            ((0.0, 0.0), (h * kp, -v * kp)) // screen: y down
        }
        GyroMode::Off => ((0.0, 0.0), (0.0, 0.0)),
    }
}

/// One flick stick step: returns the camera degrees (horizontal, + = right) to emit in this interval.
fn flick_step(g: &GyroTuning, sc: &Scale, right: (i16, i16), now_ms: u64, f: &mut Flick) -> f32 {
    let dt_ms = f.last_ms.map_or(1, |l| now_ms.saturating_sub(l).clamp(1, 100)) as f32;
    f.last_ms = Some(now_ms);
    f.dt_ms = dt_ms;
    let (x, y) = (right.0 as f32 / 32767.0, right.1 as f32 / 32767.0);
    let mag = x.hypot(y);
    let thr = g.flick_threshold.clamp(50, 100) as f32 / 100.0;
    let angle = x.atan2(y).to_degrees();
    let mut deg = 0.0;
    let mut engaged_now = false;
    if !f.down && mag >= thr {
        f.down = true;
        engaged_now = true;
        f.angle = Some(angle);
        f.prev_angle = angle;
        f.pend = 0.0;
        // duration: the configured one; with stick output, never shorter than the stick at full deflection allows
        // (the peak of the smoothstep curve is 1.5 times the average speed)
        let mut dur = g.flick_time_ms.clamp(20, 500) as f32;
        if g.mode == GyroMode::Stick { dur = dur.max(1.5 * angle.abs() / sc.stick_dps * 1000.0); }
        f.total = angle;
        f.dur_ms = dur;
        f.t_ms = 0.0;
        f.emitted = 0.0;
        f.active = true;
    } else if f.down && mag < thr * 0.9 {
        f.down = false;
        f.pend = 0.0;
    }
    if f.down && !engaged_now {
        // sweep: the stick angle change turns the view, smoothed with a time constant
        f.pend += wrap180(angle - f.prev_angle);
        f.prev_angle = angle;
        f.angle = Some(angle);
        let tau = g.flick_smooth_ms as f32;
        let k = if tau <= 0.0 { 1.0 } else { 1.0 - (-dt_ms / tau).exp() };
        let e = f.pend * k;
        f.pend -= e;
        deg += e;
    }
    if f.active {
        f.t_ms += if engaged_now { 0.0 } else { dt_ms };
        let u = (f.t_ms / f.dur_ms).clamp(0.0, 1.0);
        let p = smoothstep(u);
        deg += f.total * (p - f.emitted);
        f.emitted = p;
        if u >= 1.0 { f.active = false; }
    }
    deg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gt(mode: GyroMode) -> GyroTuning {
        GyroTuning { mode, deadzone: 0.0, sensitivity: 1.0, units: GyroUnits::Legacy, ..Default::default() }
    }
    fn mv(gx: f32, gy: f32, gz: f32) -> Motion { Motion { gyro: [gx, gy, gz], accel: [0.0, 0.0, 1.0] } }
    fn run(m: &Motion, g: &GyroTuning) -> GyroOut { process(Some(m), g, true, true, 100, &mut GyroState::default()) }

    #[test]
    fn disabled_contributes_nothing() {
        assert_eq!(run(&mv(500.0, 500.0, 500.0), &gt(GyroMode::Off)), GyroOut::default());
    }

    #[test]
    fn rest_gives_exact_neutral() {
        let g = GyroTuning { deadzone: 2.0, ..gt(GyroMode::Stick) };
        assert_eq!(run(&mv(0.4, -0.7, 1.1), &g), GyroOut::default());
    }

    #[test]
    fn stick_scale_and_directions() {
        let g = gt(GyroMode::Stick);
        // 50 deg/s to the left (z+) at sensitivity 1 = half tilt to the left
        let o = run(&mv(0.0, 0.0, 50.0), &g);
        assert!((o.stick.0 as i32 + 16384).abs() <= 1 && o.stick.1 == 0, "{o:?}");
        // raise the nose (x+) = stick up
        let o = run(&mv(25.0, 0.0, 0.0), &g);
        assert!((o.stick.1 as i32 - 8192).abs() <= 1 && o.stick.0 == 0, "{o:?}");
        // double sensitivity, double output
        let o = run(&mv(25.0, 0.0, 0.0), &GyroTuning { sensitivity: 2.0, ..g });
        assert!((o.stick.1 as i32 - 16384).abs() <= 1);
    }

    #[test]
    fn tilt_uses_roll() {
        let g = GyroTuning { axes: GyroAxes::Tilt, ..gt(GyroMode::Stick) };
        let o = run(&mv(0.0, 40.0, 90.0), &g); // the z rotation is ignored
        assert!(o.stick.0 > 0 && o.stick.1 == 0, "{o:?}");
    }

    #[test]
    fn inversions() {
        let m = mv(30.0, 0.0, 30.0);
        let base = run(&m, &gt(GyroMode::Stick)).stick;
        let ix = run(&m, &GyroTuning { invert_x: true, ..gt(GyroMode::Stick) }).stick;
        let iy = run(&m, &GyroTuning { invert_y: true, ..gt(GyroMode::Stick) }).stick;
        assert_eq!(ix, (-base.0, base.1));
        assert_eq!(iy, (base.0, -base.1));
    }

    #[test]
    fn dead_zone_rescales_without_jump() {
        let g = GyroTuning { deadzone: 5.0, ..gt(GyroMode::Stick) };
        assert_eq!(run(&mv(4.9, 0.0, 0.0), &g).stick, (0, 0));
        let o = run(&mv(5.5, 0.0, 0.0), &g).stick; // just above: almost zero, not a jump of 5 deg/s
        assert!(o.1 > 0 && o.1 < 400, "{o:?}");
        let o = run(&mv(105.0, 0.0, 0.0), &g).stick; // 100 deg/s net = cap
        assert_eq!(o.1, 32767);
    }

    #[test]
    fn saturation_and_radial_cap() {
        let o = run(&mv(1000.0, 0.0, -1000.0), &gt(GyroMode::Stick)).stick;
        assert!(o.0 > 0 && o.1 > 0); // saturates without overflowing
        let mag = ((o.0 as f32).powi(2) + (o.1 as f32).powi(2)).sqrt();
        assert!(mag <= 32768.0, "{mag}");
        let g = GyroTuning { limit: 50, ..gt(GyroMode::Stick) };
        let o = run(&mv(1000.0, 0.0, 0.0), &g).stick;
        assert!((o.1 as i32 - 16384).abs() <= 1, "{o:?}");
    }

    #[test]
    fn saturating_sum_to_stick() {
        assert_eq!(add_stick((30000, -30000), (5000, -5000)), (32767, -32768));
        assert_eq!(add_stick((100, 200), (-50, 25)), (50, 225));
    }

    #[test]
    fn smoothing_depends_on_real_time() {
        let g = GyroTuning { smoothing: 100, ..gt(GyroMode::Stick) };
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, 0.0);
        let fast = mv(100.0, 0.0, 0.0);
        process(Some(&m), &g, true, true, 0, &mut st); // first sample: unfiltered, starts from 0
        let a = process(Some(&fast), &g, true, true, 15, &mut st).stick.1;
        let b = process(Some(&fast), &g, true, true, 30, &mut st).stick.1;
        let c = process(Some(&fast), &g, true, true, 70, &mut st).stick.1; // dt = 40 ms: rises more
        assert!(0 < a && a < b && b < c && c < 32767, "{a} {b} {c}");
        // deterministic: same sequence, same result
        let mut st2 = GyroState::default();
        process(Some(&m), &g, true, true, 0, &mut st2);
        assert_eq!(process(Some(&fast), &g, true, true, 15, &mut st2).stick.1, a);
        // no smoothing, immediate response
        let g0 = gt(GyroMode::Stick);
        assert_eq!(process(Some(&fast), &g0, true, true, 15, &mut GyroState::default()).stick.1, 32767);
    }

    #[test]
    fn activation_button() {
        let mut g = gt(GyroMode::Stick);
        assert!(gate_open(&g, false) && gate_open(&g, true)); // no button: always
        g.button = Some("LB".into());
        g.gate = GyroGate::Hold;
        assert!(!gate_open(&g, false) && gate_open(&g, true));
        g.gate = GyroGate::Disable;
        assert!(gate_open(&g, false) && !gate_open(&g, true));
        // gate closed: zero output and the filter resets
        let mut st = GyroState::default();
        let fast = mv(100.0, 0.0, 0.0);
        let g = GyroTuning { smoothing: 100, ..gt(GyroMode::Stick) };
        process(Some(&fast), &g, true, true, 0, &mut st);
        process(Some(&fast), &g, true, true, 15, &mut st);
        assert_eq!(process(Some(&fast), &g, false, true, 30, &mut st), GyroOut::default());
        assert_eq!(st.smooth, [0.0, 0.0]);
    }

    #[test]
    fn mouse_integrates_with_pixel_remainder() {
        let g = GyroTuning { sensitivity: 1.0, ..gt(GyroMode::Mouse) };
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -50.0); // turn right 50 deg/s
        assert_eq!(process(Some(&m), &g, true, true, 0, &mut st), GyroOut::default()); // first: no interval
        // 50 deg/s · 4 px/deg · 10 ms = 2 px per sample
        let mut tot = 0;
        for i in 1..=10 { let o = process(Some(&m), &g, true, true, i * 10, &mut st); assert_eq!(o.stick, (0, 0)); tot += o.mouse.0; assert_eq!(o.mouse.1, 0); }
        assert!((19..=20).contains(&tot), "{tot}"); // 20 px (±1 from f32 rounding in the remainder)
        // 7 ms · 50 · 4 = 1.4 px: the remainder accumulates
        let mut st = GyroState::default();
        process(Some(&m), &g, true, true, 0, &mut st);
        let xs: Vec<i32> = (1..=5).map(|i| process(Some(&m), &g, true, true, i * 7, &mut st).mouse.0).collect();
        let sum = xs.iter().sum::<i32>();
        assert!((6..=7).contains(&sum), "{xs:?}"); // 5·1.4 = 7 px, without losing the remainder
        // raise the nose = mouse up (negative y)
        let mut st = GyroState::default();
        process(Some(&mv(50.0, 0.0, 0.0)), &g, true, true, 0, &mut st);
        let o = process(Some(&mv(50.0, 0.0, 0.0)), &g, true, true, 10, &mut st).mouse;
        assert!(o.0 == 0 && (-2..=-1).contains(&o.1), "{o:?}");
    }

    #[test]
    fn mouse_without_support_does_nothing() {
        let o = process(Some(&mv(0.0, 0.0, 90.0)), &gt(GyroMode::Mouse), true, false, 10, &mut GyroState::default());
        assert_eq!(o, GyroOut::default());
    }

    #[test]
    fn interval_clamped_after_a_pause() {
        let g = gt(GyroMode::Mouse);
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -100.0);
        process(Some(&m), &g, true, true, 0, &mut st);
        // 5 s of pause count as 40 ms: 100 deg/s · 4 px/deg · 0.04 s = 16 px, not 2000
        assert!((15..=16).contains(&process(Some(&m), &g, true, true, 5000, &mut st).mouse.0));
    }

    #[test]
    fn no_sample_contributes_nothing() {
        let mut st = GyroState::default();
        assert_eq!(process(None, &gt(GyroMode::Stick), true, true, 10, &mut st), GyroOut::default());
    }

    // ───── advanced gyro: real units, ratchet, window, acceleration, flick stick ─────

    fn adv(mode: GyroMode) -> GyroTuning { GyroTuning { mode, deadzone: 0.0, ..Default::default() } } // Turn units (default)
    fn ctl(right: (i16, i16)) -> Controls { Controls { right, ..Controls::default() } }

    /// Turns the wrist `deg` degrees to the right at `dps` deg/s (samples every 10 ms) and sums the output.
    /// Returns (sum of pixels, sum of stick degrees = Σ stick·stick_dps·dt, final time).
    fn wrist_turn(g: &GyroTuning, deg: f32, dps: f32) -> (f32, f32, u64) {
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -dps);
        let (mut px, mut sdeg, mut t) = (0.0f32, 0.0f32, 0u64);
        let sc = scale(g);
        process(Some(&m), g, true, true, t, &mut st); // the first sample does not integrate
        let n = (deg / dps / 0.010).round() as u64;
        for _ in 0..n {
            t += 10;
            let o = process(Some(&m), g, true, true, t, &mut st);
            px += o.mouse.0 as f32;
            sdeg += o.stick.0 as f32 / 32767.0 * sc.stick_dps * 0.010;
        }
        (px, sdeg, t)
    }

    #[test]
    fn real_sensitivity_n_wrist_degrees_are_one_turn_with_mouse() {
        for (n, px360) in [(180.0f32, 8000.0f32), (90.0, 8000.0), (360.0, 12000.0), (45.0, 3000.0)] {
            let g = GyroTuning { turn_deg: n, mouse_px_360: px360, ..adv(GyroMode::Mouse) };
            let (px, _, _) = wrist_turn(&g, n, 90.0);
            assert!((px - px360).abs() <= px360 * 0.01 + 2.0, "N={n}: {px} px of {px360}");
            // half the wrist degrees = half a game turn
            let (px, _, _) = wrist_turn(&g, n / 2.0, 90.0);
            assert!((px - px360 / 2.0).abs() <= px360 * 0.01 + 2.0, "N/2={n}: {px}");
        }
    }

    #[test]
    fn real_sensitivity_n_wrist_degrees_are_one_turn_with_stick() {
        // 180° of wrist = 360° of camera; with the stick at 180 deg/s fully deflected, Σ stick·180·dt must give 360°
        let g = GyroTuning { turn_deg: 180.0, stick_turn_dps: 180.0, ..adv(GyroMode::Stick) };
        let (_, d, _) = wrist_turn(&g, 180.0, 45.0); // 45 deg/s of wrist = 90 deg/s of camera = half stick
        assert!((d - 360.0).abs() < 4.0, "{d}");
        let g = GyroTuning { turn_deg: 90.0, stick_turn_dps: 360.0, ..adv(GyroMode::Stick) };
        let (_, d, _) = wrist_turn(&g, 90.0, 60.0);
        assert!((d - 360.0).abs() < 4.0, "{d}");
        // direction: turning the controller left (+z) = stick left
        let o = run(&mv(0.0, 0.0, 30.0), &g);
        assert!(o.stick.0 < 0 && o.stick.1 == 0);
    }

    #[test]
    fn real_world_calibration_multiplies_by_sensitivity() {
        // 1.0 = 1:1: turning the wrist 360° = 360° of game = px_360 pixels
        let g = GyroTuning { units: GyroUnits::Real, real_world: 1.0, sensitivity: 1.0, mouse_px_360: 10000.0, ..adv(GyroMode::Mouse) };
        let (px, _, _) = wrist_turn(&g, 360.0, 180.0);
        assert!((px - 10000.0).abs() < 110.0, "{px}");
        // sensitivity ×2 and calibration ×1.5 = ×3
        let g = GyroTuning { real_world: 1.5, sensitivity: 2.0, ..g };
        let (px, _, _) = wrist_turn(&g, 120.0, 120.0);
        assert!((px - 10000.0).abs() < 110.0, "{px}"); // 120°·3 = 360°
        assert!((scale(&g).ratio - 3.0).abs() < 1e-6);
    }

    #[test]
    fn legacy_units_equal_their_conversion_to_turn() {
        for s in [0.5f32, 1.0, 2.5, 8.0] {
            let old = scale(&GyroTuning { units: GyroUnits::Legacy, sensitivity: s, ..Default::default() });
            let new = scale(&GyroTuning { units: GyroUnits::Turn, turn_deg: 360.0 / s, stick_turn_dps: 100.0, mouse_px_360: 1440.0, ..Default::default() });
            assert!((old.ratio - new.ratio).abs() < 1e-4 && (old.stick_dps - new.stick_dps).abs() < 1e-4 && (old.px_per_deg - new.px_per_deg).abs() < 1e-4, "{s}");
        }
    }

    #[test]
    fn ratchet_pauses_the_gyro_and_no_carryover_on_release() {
        let g = GyroTuning { smoothing: 100, ..adv(GyroMode::Stick) };
        let m = mv(0.0, 0.0, -60.0);
        let mut st = GyroState::default();
        let go = Controls::default();
        let rat = Controls { ratchet: true, ..go };
        let mut t = 0;
        let mut last = GyroOut::default();
        for _ in 0..20 { t += 10; last = process_ex(Some(&m), &g, &go, true, t, &mut st); }
        assert!(last.stick.0 > 0);
        assert!(st.info().active && !st.info().ratchet);
        // with the ratchet pressed the gyro is zero even if it keeps moving
        for _ in 0..10 { t += 10; assert_eq!(process_ex(Some(&m), &g, &rat, true, t, &mut st).stick, (0, 0)); }
        assert!(st.info().ratchet && !st.info().active);
        // on release, the filter starts from zero and from the first sample (without recovering the previous value at once)
        t += 10;
        let after = process_ex(Some(&m), &g, &go, true, t, &mut st).stick.0;
        assert!(after > 0);
        // mouse mode: no pixels or pending remainder during the ratchet
        let gm = adv(GyroMode::Mouse);
        let mut st = GyroState::default();
        process_ex(Some(&m), &gm, &go, true, 0, &mut st);
        let mut tot = 0;
        for i in 1..=10 { tot += process_ex(Some(&m), &gm, &rat, true, i * 10, &mut st).mouse.0; }
        assert_eq!(tot, 0);
        // the ratchet takes precedence over the gate: with the gate closed and the ratchet there is no output either
        assert_eq!(process_ex(Some(&m), &gm, &Controls { gate: false, ratchet: true, right: (0, 0) }, true, 200, &mut st).mouse, (0, 0));
    }

    #[test]
    fn window_smoothing_without_latency_on_fast_turns() {
        let mk = |thr: f32| GyroTuning { smooth_window_ms: 40, smooth_threshold: thr, ..adv(GyroMode::Stick) };
        let full_of = |g: &GyroTuning, dps: f32| quant(dps * scale(g).ratio / scale(g).stick_dps);
        // slow turn (10 deg/s, below threshold/2): rises gradually
        let g = mk(60.0);
        let mut st = GyroState::default();
        let slow = mv(10.0, 0.0, 0.0);
        process(Some(&mv(0.0, 0.0, 0.0)), &g, true, true, 0, &mut st);
        let outs: Vec<i16> = (1..=6).map(|i| process(Some(&slow), &g, true, true, i * 10, &mut st).stick.1).collect();
        let full = full_of(&g, 10.0);
        assert!(outs[0] <= full / 2 && outs.windows(2).all(|w| w[0] <= w[1]), "{outs:?} (completo {full})");
        assert!((outs[5] as i32 - full as i32).abs() <= full as i32 / 4, "{outs:?}");
        // fast turn (200 deg/s, above the threshold): immediate response
        let mut st = GyroState::default();
        let fast = mv(200.0, 0.0, 0.0);
        process(Some(&mv(0.0, 0.0, 0.0)), &g, true, true, 0, &mut st);
        assert_eq!(process(Some(&fast), &g, true, true, 10, &mut st).stick.1, full_of(&g, 200.0));
        // no window, immediate response
        let g0 = GyroTuning { smooth_window_ms: 0, ..g.clone() };
        assert_eq!(process(Some(&slow), &g0, true, true, 10, &mut GyroState::default()).stick.1, full);
        // threshold 0 = always smooths, even with fast turns
        let g1 = mk(0.0);
        let mut st = GyroState::default();
        process(Some(&mv(0.0, 0.0, 0.0)), &g1, true, true, 0, &mut st);
        let f80 = mv(80.0, 0.0, 0.0);
        assert!(process(Some(&f80), &g1, true, true, 10, &mut st).stick.1 <= full_of(&g1, 80.0) / 2 + 1);
    }

    #[test]
    fn speed_acceleration() {
        let g = GyroTuning { accel: 1.0, accel_speed: 40.0, ..adv(GyroMode::Stick) };
        assert_eq!(accel_gain(&GyroTuning { accel: 0.0, ..g.clone() }, 500.0), 1.0);
        assert_eq!(accel_gain(&g, 0.0), 1.0);
        assert!((accel_gain(&g, 20.0) - 1.5).abs() < 1e-5); // smoothstep(0.5) = 0.5
        assert!((accel_gain(&g, 40.0) - 2.0).abs() < 1e-5 && (accel_gain(&g, 900.0) - 2.0).abs() < 1e-5);
        // monotonic
        let v: Vec<f32> = (0..=20).map(|i| accel_gain(&g, i as f32 * 3.0)).collect();
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
        // fast = double that without acceleration
        let base = GyroTuning { accel: 0.0, ..g.clone() };
        let (a, b) = (run(&mv(40.0, 0.0, 0.0), &g).stick.1, run(&mv(40.0, 0.0, 0.0), &base).stick.1);
        assert!((a as i32 - 2 * b as i32).abs() <= 2, "{a} {b}");
        assert_eq!(run(&mv(0.0, 0.0, 0.0), &g), GyroOut::default());
    }

    /// Runs `steps` 10 ms samples with physical stick `right` and motion `m`; returns the sum of pixels,
    /// the sum of stick degrees and the last output.
    fn feed(g: &GyroTuning, st: &mut GyroState, t: &mut u64, steps: u32, right: (i16, i16), m: &Motion) -> (i32, f32, GyroOut) {
        let sc = scale(g);
        let (mut px, mut deg, mut last) = (0, 0.0f32, GyroOut::default());
        for _ in 0..steps {
            *t += 10;
            last = process_ex(Some(m), g, &ctl(right), true, *t, st);
            px += last.mouse.0;
            deg += last.stick.0 as f32 / 32767.0 * sc.stick_dps * 0.010;
        }
        (px, deg, last)
    }
    const EDGE_R: (i16, i16) = (32767, 0);
    const EDGE_UP: (i16, i16) = (0, 32767);
    fn still() -> Motion { mv(0.0, 0.0, 0.0) }
    /// Stick sweep from forward to `deg` degrees right, at full radius, in 10° steps.
    fn sweep_to(g: &GyroTuning, st: &mut GyroState, t: &mut u64, deg: u32) -> i32 {
        let mut px = 0;
        for i in 1..=deg / 10 {
            let a = (i as f32 * 10.0).to_radians();
            px += feed(g, st, t, 1, ((a.sin() * 32767.0) as i16, (a.cos() * 32767.0) as i16), &still()).0;
        }
        px
    }

    #[test]
    fn flick_stick_mouse_turns_the_angle_with_smooth_curve() {
        let g = GyroTuning { flick: true, flick_time_ms: 100, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) }; // 10 px per degree
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 3, (0, 0), &still());
        // stick to the right: 90° turn = 900 px, spread over 100 ms
        let (px5, _, o) = feed(&g, &mut st, &mut t, 5, EDGE_R, &still());
        assert!(o.consume_right);
        let (px_rest, _, _) = feed(&g, &mut st, &mut t, 10, EDGE_R, &still());
        let total = px5 + px_rest;
        assert!((total - 900).abs() <= 2, "{total}");
        // smooth curve: at half time ~half the turn
        assert!((px5 as f32 - 450.0).abs() < 150.0, "{px5}");
        // starts slowly: less than 20% in the first 30%
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 1, (0, 0), &still());
        let (early, _, _) = feed(&g, &mut st, &mut t, 3, EDGE_R, &still());
        assert!(early > 0 && (early as f32) < 0.2 * 900.0, "{early}");
        // turn finished, held and without turning the wrist: it does not keep turning
        feed(&g, &mut st, &mut t, 20, EDGE_R, &still());
        assert_eq!(feed(&g, &mut st, &mut t, 20, EDGE_R, &still()).0, 0);
    }

    #[test]
    fn flick_stick_angles_and_directions() {
        let g = GyroTuning { flick: true, flick_time_ms: 50, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) };
        let total = |right: (i16, i16)| {
            let (mut st, mut t) = (GyroState::default(), 0u64);
            feed(&g, &mut st, &mut t, 2, (0, 0), &still());
            let (a, _, _) = feed(&g, &mut st, &mut t, 20, right, &still());
            (a, st.info().flick_angle)
        };
        let (p, ang) = total(EDGE_R); assert!((p - 900).abs() <= 2 && (ang.unwrap() - 90.0).abs() < 0.1, "{p}");
        let (p, ang) = total((-32767, 0)); assert!((p + 900).abs() <= 2 && (ang.unwrap() + 90.0).abs() < 0.1, "{p}");
        let (p, _) = total(EDGE_UP); assert!(p.abs() <= 1, "{p}"); // forward = no turn
        let (p, ang) = total((0, -32767)); assert!((p.abs() - 1800).abs() <= 2 && (ang.unwrap().abs() - 180.0).abs() < 0.1, "{p}"); // back = half a turn
        let (p, ang) = total((23170, 23170)); assert!((p - 450).abs() <= 2 && (ang.unwrap() - 45.0).abs() < 0.1, "{p}");
        // below the threshold there is no flick
        let (p, ang) = total((20000, 0)); assert_eq!((p, ang), (0, None));
    }

    #[test]
    fn flick_stick_threshold_and_release_with_hysteresis() {
        let g = GyroTuning { flick: true, flick_threshold: 80, flick_time_ms: 20, ..adv(GyroMode::Mouse) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 3, (26000, 0), &still()); // 79.3%: not reached
        assert!(!st.info().flick_down);
        feed(&g, &mut st, &mut t, 3, (26500, 0), &still()); // 80.9%: yes
        assert!(st.info().flick_down && st.info().flick_angle.is_some());
        feed(&g, &mut st, &mut t, 3, (25000, 0), &still()); // 76%: still inside (hysteresis 0.9·threshold = 72%)
        assert!(st.info().flick_down);
        feed(&g, &mut st, &mut t, 3, (20000, 0), &still()); // 61%: released
        assert!(!st.info().flick_down);
        // a second flick, in another direction, starts anew
        feed(&g, &mut st, &mut t, 3, (0, 0), &still());
        let (px, _, _) = feed(&g, &mut st, &mut t, 10, (-32767, 0), &still());
        assert!(px < 0);
    }

    #[test]
    fn flick_stick_wrist_keeps_rotating_the_view_while_held() {
        let g = GyroTuning { flick: true, flick_time_ms: 40, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 15, EDGE_UP, &still()); // forward: no initial turn, stays held
        assert!(st.info().flick_down);
        // turn the wrist 36° to the right (turn_deg 180 → ratio 2 → 72°) = 720 px, with the stick held
        let m = mv(0.0, 0.0, -60.0);
        let (px, _, _) = feed(&g, &mut st, &mut t, 60, EDGE_UP, &m); // 0.6 s · 60 deg/s = 36°
        assert!((px - 720).abs() <= 12, "{px}");
        // release the stick: the gyro keeps working the same
        feed(&g, &mut st, &mut t, 5, (0, 0), &still());
        assert!(!st.info().flick_down);
        let (px, _, o) = feed(&g, &mut st, &mut t, 60, (0, 0), &m);
        assert!((px - 720).abs() <= 12, "{px}");
        assert!(o.consume_right); // the flick is still enabled: the physical stick is not sent
    }

    #[test]
    fn flick_stick_sweep_turns_with_the_angle_change() {
        let g = GyroTuning { flick: true, flick_time_ms: 20, flick_smooth_ms: 0, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 10, EDGE_UP, &still());
        let px = sweep_to(&g, &mut st, &mut t, 90);
        assert!((px - 900).abs() <= 12, "{px}"); // 90° · 10 px/°
        // with smoothing the total ends the same, but spread over time
        let g = GyroTuning { flick_smooth_ms: 60, ..g };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 10, EDGE_UP, &still());
        let mut px = sweep_to(&g, &mut st, &mut t, 90);
        assert!(px < 900 - 30, "{px}");
        px += feed(&g, &mut st, &mut t, 40, (32767, 0), &still()).0;
        assert!((px - 900).abs() <= 14, "{px}");
    }

    #[test]
    fn flick_stick_with_stick_output_is_a_bounded_ramp() {
        // 90° with the stick fully deflected at 180 deg/s: needs ≥ 1.5·90/180 = 0.75 s even if 100 ms are requested
        let g = GyroTuning { flick: true, flick_time_ms: 100, stick_turn_dps: 180.0, ..adv(GyroMode::Stick) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        let (mut peak, mut deg) = (0i16, 0.0f32);
        for _ in 0..120 {
            let (_, d, o) = feed(&g, &mut st, &mut t, 1, EDGE_R, &still());
            deg += d;
            peak = peak.max(o.stick.0);
            assert!(o.consume_right);
        }
        assert!((deg - 90.0).abs() < 2.0, "{deg}");
        assert!(peak > 20000, "{peak}"); // the peak almost reaches the cap (exactly what the ramp allows)
        // with a higher camera speed, it fits in the requested time
        let g = GyroTuning { stick_turn_dps: 1800.0, ..g };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        let (_, d, _) = feed(&g, &mut st, &mut t, 14, EDGE_R, &still());
        assert!((d - 90.0).abs() < 3.0, "{d}");
    }

    #[test]
    fn flick_disabled_does_not_consume_the_stick() {
        let g = adv(GyroMode::Mouse);
        let (mut st, mut t) = (GyroState::default(), 0u64);
        let (px, _, o) = feed(&g, &mut st, &mut t, 10, EDGE_R, &still());
        assert!(!o.consume_right && px == 0 && st.info().flick_angle.is_none());
        // gyro mode off: neither, even if flick is set
        let off = GyroTuning { flick: true, ..adv(GyroMode::Off) };
        assert!(!process_ex(Some(&still()), &off, &ctl(EDGE_R), true, 10, &mut GyroState::default()).consume_right);
    }

    #[test]
    fn preview_reflects_gate_ratchet_and_mouse() {
        let g = adv(GyroMode::Mouse);
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -90.0);
        for i in 0..40 { process_ex(Some(&m), &g, &Controls::default(), true, i * 10, &mut st); }
        let i = st.info();
        assert!(i.active && i.gate_open && !i.ratchet && i.mouse_rate.0 > 100.0, "{i:?}");
        process_ex(Some(&m), &g, &Controls { gate: false, ..Controls::default() }, true, 500, &mut st);
        assert!(!st.info().active && !st.info().gate_open);
    }
}
