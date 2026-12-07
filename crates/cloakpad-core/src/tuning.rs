//! Settings applied to the canonical state before emitting the virtual controller.
//!
//! ORDER OF APPLICATION (`apply_at`; changing it changes what the user sees, so it is documented here):
//!
//! 1. **Swaps** (A↔B, X↔Y, triggers↔shoulders, sticks). Everything after speaks of buttons
//!    "after the swap", which are the ones the user sees in the remap table.
//! 2. **Stick shaping** (inversion, dead zones, curve).
//! 2b. **Gyroscope** (`gyro.rs`), right AFTER shaping the sticks: in "right stick" mode its contribution
//!    is ADDED (with saturation) to the already shaped right stick. That way it does not go through the dead zone, curve or
//!    inversion of the physical stick (which are meant for an analog spring and would kill small turns or
//!    distort them) and it uses its own (threshold in deg/s, smoothing, inversion, cap). "Right" is the right one after the
//!    stick swap. The gyro activation button is read at this point (physical button after the
//!    swaps, before Shift/remap) and is NOT consumed. In "mouse" mode the stick is not touched: the
//!    displacement is returned in `Applied::mouse` and the engine sends it. With flick stick active, the physical right stick
//!    is CONSUMED (zeroed) and only sets the direction of the turn; the ratchet button (gyro pause) is read
//!    the same way as the activation one and is not consumed either.
//! 3. **Shift / remap.** The layer state is decided with the Shift button as it is at this point
//!    (before remapping: it is the physical button, not its target). With Shift pressed the button does not reach the game and
//!    `shift_remap` is used instead of `remap`.
//! 4. **Turbo**, on the OUTPUT buttons (the ones the game sees after remapping), so that "turbo on A"
//!    affects what the game receives as A even if it comes from another button.
//!
//! Time comes in as a parameter (`now_ms`) and the minimal state (turbo) lives in [`TuningState`], owned
//! by the engine: the logic uses no clocks and is deterministic.
use crate::gyro::{self, Controls, GyroInfo, GyroState};
use crate::pad::{btn, Motion, PadState};
use crate::settings::{Curve, Tuning, TurboMode};
use std::collections::BTreeMap;

fn swap_bits(b: u32, a: u32, c: u32) -> u32 {
    let (ha, hc) = (b & a != 0, b & c != 0);
    let mut r = b & !(a | c);
    if ha { r |= c; }
    if hc { r |= a; }
    r
}

fn curve(t: f32, c: Curve) -> f32 {
    match c {
        Curve::Linear => t,
        Curve::Soft => t.powf(1.6),
        Curve::Sharp => t.powf(0.6),
    }
}

/// Shapes a stick: inversion, inner dead zone (with rescaling), outer dead zone and curve.
pub fn shape_stick(v: (i16, i16), inner: u8, outer: u8, c: Curve, inv_x: bool, inv_y: bool) -> (i16, i16) {
    // With no adjustments, the stick passes untouched (corners of square-gate controllers too).
    if inner == 0 && outer == 0 && c == Curve::Linear && !inv_x && !inv_y { return v; }
    let sx = if inv_x { -1.0 } else { 1.0 };
    let sy = if inv_y { -1.0 } else { 1.0 };
    let (x, y) = (v.0 as f32 * sx, v.1 as f32 * sy);
    let mag = (x * x + y * y).sqrt();
    let dz = 32767.0 * (inner.min(30) as f32) / 100.0;
    let maxr = 32767.0 * (1.0 - outer.min(20) as f32 / 100.0);
    if mag <= dz || mag == 0.0 { return (0, 0); }
    let t = curve(((mag - dz) / (maxr - dz)).clamp(0.0, 1.0), c);
    let k = t * 32767.0 / mag;
    let f = |c: f32| (c * k).round().clamp(-32768.0, 32767.0) as i16;
    (f(x), f(y))
}

/// Simple radial dead zone (no curve or outer zone).
pub fn deadzone(v: (i16, i16), percent: u8) -> (i16, i16) {
    shape_stick(v, percent, 0, Curve::Linear, false, false)
}

fn remap(s: &mut PadState, map: &BTreeMap<String, String>) {
    if map.is_empty() { return; }
    let src = *s;
    let (mut out, mut lt, mut rt) = (0u32, 0u8, 0u8);
    for (name, mask) in btn::NAMES {
        let (pressed, analog) = match name {
            "LT" => (src.lt > 30 || src.buttons & btn::LT != 0, if src.lt > 0 { src.lt } else { 255 }),
            "RT" => (src.rt > 30 || src.buttons & btn::RT != 0, if src.rt > 0 { src.rt } else { 255 }),
            _ => (src.buttons & mask != 0, 255),
        };
        if !pressed { continue; }
        let dest = map.get(name).map(String::as_str).unwrap_or(name);
        if dest == "NONE" { continue; }
        let Some(dm) = btn::NAMES.iter().find(|(n, _)| *n == dest).map(|(_, m)| *m) else { out |= mask; continue };
        out |= dm;
        if dest == "LT" { lt = lt.max(analog); }
        if dest == "RT" { rt = rt.max(analog); }
    }
    // Low zone of the analog trigger (below the "pressed" threshold): if that trigger is not
    // remapped elsewhere, its value passes through as is.
    let keeps = |name: &str| map.get(name).map_or(true, |d| d == name);
    if keeps("LT") && src.lt > 0 { lt = lt.max(src.lt); }
    if keeps("RT") && src.rt > 0 { rt = rt.max(src.rt); }
    s.buttons = out;
    s.lt = lt;
    s.rt = rt;
}

fn mask_of(name: &str) -> Option<u32> { btn::NAMES.iter().find(|(n, _)| *n == name).map(|(_, m)| *m) }

/// Is the canonical button `name` pressed? Triggers count by their analog value or their digital bit.
fn is_pressed(s: &PadState, name: &str) -> bool {
    match name {
        "LT" => s.lt > 30 || s.buttons & btn::LT != 0,
        "RT" => s.rt > 30 || s.buttons & btn::RT != 0,
        _ => mask_of(name).is_some_and(|m| s.buttons & m != 0),
    }
}

/// Releases a button (and the analog value, if it is a trigger).
fn release(s: &mut PadState, name: &str) {
    if let Some(m) = mask_of(name) { s.buttons &= !m; }
    match name { "LT" => s.lt = 0, "RT" => s.rt = 0, _ => {} }
}

/// Forces a button pressed (triggers, fully, if they had no analog value).
fn press(s: &mut PadState, name: &str) {
    if let Some(m) = mask_of(name) { s.buttons |= m; }
    match name { "LT" if s.lt == 0 => s.lt = 255, "RT" if s.rt == 0 => s.rt = 255, _ => {} }
}

#[derive(Clone, Copy, Debug, Default)]
struct TurboBtn {
    /// Was the button (input to the turbo) pressed in the previous sample?
    prev: bool,
    /// Toggle mode only: is it in turbo?
    latched: bool,
    /// Instant (ms) at which the current cycle started (the press, or the tap that activated it).
    start: u64,
}

/// Minimal state the turbo needs between samples. Owned by the engine; reset when Cloak is activated.
#[derive(Clone, Debug, Default)]
pub struct TuningState {
    turbo: BTreeMap<u32, TurboBtn>,
    mode: TurboMode,
    gyro: GyroState,
}

/// Result of applying the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Applied {
    pub state: PadState,
    /// Is the Shift layer active (the configured Shift button is pressed)?
    pub shift: bool,
    /// Mouse displacement (px) requested by the gyroscope in "mouse" mode; the engine sends it.
    pub mouse: (i32, i32),
    /// Gyroscope state for the interface preview (gate, ratchet, output, flick stick).
    pub gyro: GyroInfo,
}

/// Turbo on `s` (already remapped): cycle of `1000 / hz` ms, half pressed and half released, starting pressed.
fn turbo(s: &mut PadState, t: &Tuning, now_ms: u64, st: &mut TuningState) {
    if st.mode != t.turbo_mode { st.turbo.clear(); st.mode = t.turbo_mode; }
    let masks: Vec<u32> = t.turbo_buttons.iter().filter_map(|n| mask_of(n)).collect();
    st.turbo.retain(|m, _| masks.contains(m));
    let period = (1000 / t.turbo_hz.clamp(1, 30) as u64).max(2);
    let phase_on = |start: u64| now_ms.wrapping_sub(start) % period < period / 2;
    for name in &t.turbo_buttons {
        let Some(mask) = mask_of(name) else { continue };
        let pressed = is_pressed(s, name);
        let b = st.turbo.entry(mask).or_default();
        let rising = pressed && !b.prev;
        b.prev = pressed;
        let on = match t.turbo_mode {
            TurboMode::Hold => {
                if rising { b.start = now_ms; }
                pressed && phase_on(b.start)
            }
            TurboMode::Toggle => {
                if rising {
                    b.latched = !b.latched;
                    if b.latched { b.start = now_ms; }
                }
                b.latched && phase_on(b.start)
            }
        };
        if on { press(s, name); } else { release(s, name); }
    }
}

/// Applies all settings statelessly (turbo at its first instant). Useful for logic without turbo and for tests.
pub fn apply(s: PadState, t: &Tuning) -> PadState {
    apply_at(s, t, 0, &mut TuningState::default()).state
}

pub fn apply_at(s: PadState, t: &Tuning, now_ms: u64, st: &mut TuningState) -> Applied {
    apply_motion(s, t, now_ms, st, None, false)
}

/// Like [`apply_at`], with the controller's motion sample (if any) and whether the platform can move the mouse.
pub fn apply_motion(mut s: PadState, t: &Tuning, now_ms: u64, st: &mut TuningState, motion: Option<&Motion>, mouse_ok: bool) -> Applied {
    if t.swap_ab { s.buttons = swap_bits(s.buttons, btn::SOUTH, btn::EAST); }
    if t.swap_xy { s.buttons = swap_bits(s.buttons, btn::WEST, btn::NORTH); }
    if t.swap_triggers_bumpers {
        // Triggers ↔ shoulders: the trigger's analog value becomes the shoulder's digital one and vice versa.
        let (lt_on, rt_on) = (s.lt > 30 || s.buttons & btn::LT != 0, s.rt > 30 || s.buttons & btn::RT != 0);
        let (lb_on, rb_on) = (s.buttons & btn::LB != 0, s.buttons & btn::RB != 0);
        s.buttons &= !(btn::LT | btn::RT | btn::LB | btn::RB);
        if lt_on { s.buttons |= btn::LB; }
        if rt_on { s.buttons |= btn::RB; }
        if lb_on { s.buttons |= btn::LT; }
        if rb_on { s.buttons |= btn::RT; }
        s.lt = if lb_on { 255 } else { 0 };
        s.rt = if rb_on { 255 } else { 0 };
    }
    if t.swap_sticks {
        std::mem::swap(&mut s.left, &mut s.right);
        s.buttons = swap_bits(s.buttons, btn::LSTICK, btn::RSTICK);
    }
    s.left = shape_stick(s.left, t.deadzone_left, t.outer_left, t.curve_left, t.invert_lx, t.invert_ly);
    s.right = shape_stick(s.right, t.deadzone_right, t.outer_right, t.curve_right, t.invert_rx, t.invert_ry);
    let held = |b: &Option<String>| b.as_deref().is_some_and(|b| is_pressed(&s, b));
    let ctl = Controls { gate: gyro::gate_open(&t.gyro, held(&t.gyro.button)), ratchet: held(&t.gyro.ratchet_button), right: s.right };
    let g = gyro::process_ex(motion, &t.gyro, &ctl, mouse_ok, now_ms, &mut st.gyro);
    if g.consume_right { s.right = (0, 0); } // flick stick: the physical stick sets the direction, it is not sent as a camera stick
    s.right = gyro::add_stick(s.right, g.stick);
    let shift = t.shift_button.as_deref().is_some_and(|b| is_pressed(&s, b));
    if shift {
        if let Some(b) = t.shift_button.as_deref() { release(&mut s, b); } // the modifier does not reach the game
        remap(&mut s, &t.shift_remap);
    } else {
        remap(&mut s, &t.remap);
    }
    turbo(&mut s, t, now_ms, st);
    Applied { state: s, shift, mouse: g.mouse, gyro: st.gyro.info() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Tuning { Tuning::default() }

    #[test]
    fn no_settings_changes_nothing() {
        let s = PadState { buttons: btn::SOUTH | btn::LB, lt: 10, rt: 200, left: (100, -200), right: (5, 5) };
        assert_eq!(apply(s, &none()), s);
    }

    #[test]
    fn swaps_ab_and_xy_and_is_involutive() {
        let s = PadState { buttons: btn::SOUTH | btn::NORTH | btn::START, ..Default::default() };
        let t = Tuning { swap_ab: true, swap_xy: true, ..none() };
        let r = apply(s, &t);
        assert_eq!(r.buttons, btn::EAST | btn::WEST | btn::START);
        assert_eq!(apply(r, &t), s);
        let both = PadState { buttons: btn::SOUTH | btn::EAST, ..Default::default() };
        assert_eq!(apply(both, &Tuning { swap_ab: true, ..none() }).buttons, btn::SOUTH | btn::EAST);
    }

    #[test]
    fn swaps_sticks_and_clicks() {
        let s = PadState { buttons: btn::LSTICK, left: (1000, 2000), right: (-3, 4), ..Default::default() };
        let r = apply(s, &Tuning { swap_sticks: true, ..none() });
        assert_eq!(r.left, (-3, 4));
        assert_eq!(r.right, (1000, 2000));
        assert_eq!(r.buttons, btn::RSTICK);
    }

    #[test]
    fn triggers_and_shoulders_cross() {
        let t = Tuning { swap_triggers_bumpers: true, ..none() };
        let s = PadState { buttons: btn::LB, rt: 255, ..Default::default() };
        let r = apply(s, &t);
        assert_eq!(r.lt, 255);
        assert_eq!(r.rt, 0);
        assert!(r.buttons & btn::LT != 0 && r.buttons & btn::RB != 0);
        assert!(r.buttons & btn::LB == 0 && r.buttons & btn::RT == 0);
    }

    #[test]
    fn dead_zone_test() {
        assert_eq!(deadzone((1000, 1000), 0), (1000, 1000));
        assert_eq!(deadzone((1000, 1000), 10), (0, 0));
        assert_eq!(deadzone((32767, 0), 10), (32767, 0));
        let (x, _) = deadzone((6000, 0), 10);
        assert!(x > 0 && x < 6000);
        let (x, y) = deadzone((20000, 20000), 10);
        assert_eq!(x, y);
        let _ = deadzone((-32768, -32768), 30);
    }

    #[test]
    fn outer_zone_reaches_maximum_earlier() {
        // with 10% outer, 90% of the travel already gives the maximum
        let (x, _) = shape_stick((29491, 0), 0, 10, Curve::Linear, false, false);
        assert!(x >= 32700, "x={x}");
        let (x, _) = shape_stick((16000, 0), 0, 10, Curve::Linear, false, false);
        assert!(x > 16000 && x < 20000);
    }

    #[test]
    fn curves() {
        let mid = |c| shape_stick((16384, 0), 0, 0, c, false, false).0;
        assert!(mid(Curve::Soft) < mid(Curve::Linear));
        assert!(mid(Curve::Sharp) > mid(Curve::Linear));
        // the extremes do not change
        for c in [Curve::Linear, Curve::Soft, Curve::Sharp] {
            assert_eq!(shape_stick((32767, 0), 0, 0, c, false, false).0, 32767);
            assert_eq!(shape_stick((0, 0), 5, 5, c, false, false), (0, 0));
        }
    }

    #[test]
    fn axis_inversion() {
        let r = shape_stick((1000, -2000), 0, 0, Curve::Linear, true, true);
        assert_eq!(r, (-1000, 2000));
        let r = shape_stick((-32768, 0), 0, 0, Curve::Linear, true, false);
        assert_eq!(r.0, 32767); // without overflowing
    }

    fn map(pairs: &[(&str, &str)]) -> Tuning {
        Tuning { remap: pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..none() }
    }

    #[test]
    fn button_remap() {
        let s = PadState { buttons: btn::SOUTH | btn::START, ..Default::default() };
        // S -> N ; START untouched
        let r = apply(s, &map(&[("S", "N")]));
        assert_eq!(r.buttons, btn::NORTH | btn::START);
        // disable
        let r = apply(s, &map(&[("S", "NONE")]));
        assert_eq!(r.buttons, btn::START);
        // two inputs to the same target: they are mixed
        let both = PadState { buttons: btn::SOUTH | btn::EAST, ..Default::default() };
        assert_eq!(apply(both, &map(&[("S", "W"), ("E", "W")])).buttons, btn::WEST);
    }

    #[test]
    fn remap_with_analog_triggers() {
        // button RB -> left trigger: comes out as full analog
        let s = PadState { buttons: btn::RB, ..Default::default() };
        let r = apply(s, &map(&[("RB", "LT")]));
        assert_eq!(r.lt, 255);
        assert!(r.buttons & btn::LT != 0 && r.buttons & btn::RB == 0);
        // partial analog trigger RT -> button S: presses the button; the trigger no longer comes out
        let s = PadState { rt: 120, ..Default::default() };
        let r = apply(s, &map(&[("RT", "S")]));
        assert_eq!((r.rt, r.buttons), (0, btn::SOUTH));
        // partial analog trigger without remap keeps its value, also the low zone
        for v in [120u8, 10] {
            let s = PadState { lt: v, ..Default::default() };
            let r = apply(s, &map(&[("S", "N")]));
            assert_eq!(r.lt, v);
        }
        // square-gate corners intact without adjustments
        let s = PadState { left: (32767, 32767), ..Default::default() };
        assert_eq!(apply(s, &none()).left, (32767, 32767));
    }

    #[test]
    fn invalid_remap_is_sanitized() {
        let t = map(&[("S", "S"), ("ZZ", "N"), ("S", "ZZ"), ("E", "NONE"), ("NONE", "N")]).sanitized();
        assert_eq!(t.remap.len(), 1);
        assert_eq!(t.remap.get("E").map(String::as_str), Some("NONE"));
    }

    // ───── shift ─────
    fn pairs(v: &[(&str, &str)]) -> BTreeMap<String, String> { v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    fn shifted(shift: &str, base: &[(&str, &str)], layer: &[(&str, &str)]) -> Tuning {
        Tuning { shift_button: Some(shift.into()), remap: pairs(base), shift_remap: pairs(layer), ..none() }
    }
    fn run(s: PadState, t: &Tuning) -> Applied { apply_at(s, t, 0, &mut TuningState::default()) }

    #[test]
    fn shift_switches_map_and_does_not_reach_the_game() {
        let t = shifted("LB", &[("S", "E")], &[("S", "N")]);
        // without Shift: normal map
        let r = run(PadState { buttons: btn::SOUTH, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::EAST, false));
        // with Shift: second map, and LB does not come out
        let r = run(PadState { buttons: btn::SOUTH | btn::LB, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::NORTH, true));
        // Shift alone: nothing comes out
        let r = run(PadState { buttons: btn::LB, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (0, true));
        // buttons outside both maps pass the same with and without Shift
        let r = run(PadState { buttons: btn::START | btn::LB, ..Default::default() }, &t);
        assert_eq!(r.state.buttons, btn::START);
    }

    #[test]
    fn shift_on_analog_trigger() {
        let t = shifted("LT", &[], &[("S", "N")]);
        let r = run(PadState { buttons: btn::SOUTH, lt: 200, ..Default::default() }, &t);
        assert!(r.shift);
        assert_eq!((r.state.lt, r.state.buttons), (0, btn::NORTH)); // neither digital nor analog
        // below the threshold it does not activate the layer and the analog passes
        let r = run(PadState { lt: 10, ..Default::default() }, &t);
        assert_eq!((r.shift, r.state.lt), (false, 10));
        // RT remapped to something else in the layer, digital
        let t = shifted("RT", &[], &[("LB", "NONE")]);
        let r = run(PadState { buttons: btn::RT | btn::LB, rt: 255, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.state.rt), (0, 0));
    }

    #[test]
    fn shift_decides_before_remap_but_after_swaps() {
        // LB remapped to something else in the base map: Shift is still the physical LB
        let t = Tuning { shift_button: Some("LB".into()), remap: pairs(&[("LB", "S")]), shift_remap: pairs(&[("E", "W")]), ..none() };
        let r = run(PadState { buttons: btn::LB | btn::EAST, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::WEST, true));
        // with swap_ab, the user's button S is the physical E: Shift = S activates with it
        let t = Tuning { swap_ab: true, shift_button: Some("S".into()), shift_remap: pairs(&[("LB", "RB")]), ..none() };
        let r = run(PadState { buttons: btn::EAST | btn::LB, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::RB, true));
        // without Shift configured there is never a layer
        assert!(!run(PadState { buttons: btn::LB, ..Default::default() }, &none()).shift);
    }

    // ───── turbo ─────
    fn turbo_t(btns: &[&str], hz: u8, mode: TurboMode) -> Tuning {
        Tuning { turbo_buttons: btns.iter().map(|s| s.to_string()).collect(), turbo_hz: hz, turbo_mode: mode, ..none() }
    }
    fn at(t: &Tuning, st: &mut TuningState, ms: u64, pressed: bool) -> u32 {
        let s = PadState { buttons: if pressed { btn::SOUTH } else { 0 }, ..Default::default() };
        apply_at(s, t, ms, st).state.buttons & btn::SOUTH
    }

    #[test]
    fn turbo_hold_at_10_hz_toggles_every_50_ms() {
        let t = turbo_t(&["S"], 10, TurboMode::Hold);
        let mut st = TuningState::default();
        // press at t=1000: period 100 ms → pressed 0..50, released 50..100, …
        let seq: Vec<bool> = [1000, 1010, 1049, 1050, 1099, 1100, 1149, 1150, 1200].iter().map(|ms| at(&t, &mut st, *ms, true) != 0).collect();
        assert_eq!(seq, vec![true, true, true, false, false, true, true, false, true]);
        // releasing cuts off at once and a new press starts pressed
        assert_eq!(at(&t, &mut st, 1210, false), 0);
        assert!(at(&t, &mut st, 1333, true) != 0);
    }

    #[test]
    fn turbo_frequency_limits_and_sanitized() {
        for hz in [1u8, 30] {
            let t = turbo_t(&["S"], hz, TurboMode::Hold).sanitized();
            let mut st = TuningState::default();
            let period = 1000 / hz as u64;
            assert!(at(&t, &mut st, 0, true) != 0);
            assert!(at(&t, &mut st, period / 2 - 1, true) != 0);
            assert_eq!(at(&t, &mut st, period / 2, true), 0);
            assert!(at(&t, &mut st, period, true) != 0);
        }
        // 0 and 99 are sanitized; unsanitized 0 does not divide by zero
        assert_eq!(turbo_t(&["S"], 99, TurboMode::Hold).sanitized().turbo_hz, 30);
        let t = turbo_t(&["S"], 0, TurboMode::Hold);
        let mut st = TuningState::default();
        let _ = at(&t, &mut st, 5, true);
    }

    #[test]
    fn turbo_only_on_chosen_buttons_and_does_nothing_unpressed() {
        let t = turbo_t(&["S"], 10, TurboMode::Hold);
        let mut st = TuningState::default();
        let s = PadState { buttons: btn::EAST | btn::SOUTH, ..Default::default() };
        // in the released phase, S disappears but E stays
        let _ = apply_at(s, &t, 0, &mut st);
        let r = apply_at(s, &t, 60, &mut st).state;
        assert_eq!(r.buttons, btn::EAST);
        assert_eq!(at(&t, &mut st, 70, false), 0);
        // without turbo configured everything passes as is
        let r = apply_at(s, &none(), 60, &mut TuningState::default()).state;
        assert_eq!(r.buttons, btn::EAST | btn::SOUTH);
    }

    #[test]
    fn turbo_toggle_one_tap_sets_it_and_another_removes_it() {
        let t = turbo_t(&["S"], 10, TurboMode::Toggle);
        let mut st = TuningState::default();
        // tap 1 (presses and releases)
        assert!(at(&t, &mut st, 1000, true) != 0);
        let _ = at(&t, &mut st, 1030, false); // releases the button: the turbo continues
        // already released, still in turbo: 1100 pressed (1000+100), 1160 released
        assert!(at(&t, &mut st, 1100, false) != 0);
        assert_eq!(at(&t, &mut st, 1160, false), 0);
        assert!(at(&t, &mut st, 1200, false) != 0);
        // tap 2 in the released phase: removes it and nothing else comes out
        assert_eq!(at(&t, &mut st, 1260, true), 0);
        assert_eq!(at(&t, &mut st, 1300, false), 0);
        assert_eq!(at(&t, &mut st, 1400, false), 0);
        // and another tap activates it again
        assert!(at(&t, &mut st, 2000, true) != 0);
    }

    #[test]
    fn turbo_with_digital_and_analog_trigger() {
        let t = turbo_t(&["RT"], 10, TurboMode::Hold);
        let mut st = TuningState::default();
        let s = PadState { buttons: btn::RT, rt: 255, ..Default::default() };
        let on = apply_at(s, &t, 0, &mut st).state;
        assert_eq!((on.rt, on.buttons & btn::RT != 0), (255, true));
        let off = apply_at(s, &t, 60, &mut st).state;
        assert_eq!((off.rt, off.buttons & btn::RT), (0, 0));
        // toggle: stays in turbo without touching the trigger, fully pressed in the pressed phase
        let t = turbo_t(&["RT"], 10, TurboMode::Toggle);
        let mut st = TuningState::default();
        let _ = apply_at(s, &t, 0, &mut st);
        let r = apply_at(PadState::default(), &t, 100, &mut st).state;
        assert_eq!((r.rt, r.buttons & btn::RT != 0), (255, true));
    }

    #[test]
    fn turbo_acts_on_the_output_button_after_remap() {
        // E → S and turbo on S: pressing E turbos S; pressing the physical S (remapped to something else) does not
        let t = Tuning { remap: pairs(&[("E", "S"), ("S", "N")]), ..turbo_t(&["S"], 10, TurboMode::Hold) };
        let mut st = TuningState::default();
        let e = PadState { buttons: btn::EAST, ..Default::default() };
        assert_eq!(apply_at(e, &t, 0, &mut st).state.buttons, btn::SOUTH);
        assert_eq!(apply_at(e, &t, 60, &mut st).state.buttons, 0);
        let s = PadState { buttons: btn::SOUTH, ..Default::default() };
        let mut st = TuningState::default();
        assert_eq!(apply_at(s, &t, 60, &mut st).state.buttons, btn::NORTH);
    }

    #[test]
    fn turbo_and_shift_together_and_state_resets_on_mode_change() {
        // the Shift button does not turbo even if it is in the list; the layer is applied before
        let t = Tuning { shift_button: Some("LB".into()), shift_remap: pairs(&[("E", "S")]), ..turbo_t(&["S", "LB"], 10, TurboMode::Hold) };
        let mut st = TuningState::default();
        let s = PadState { buttons: btn::LB | btn::EAST, ..Default::default() };
        assert_eq!(apply_at(s, &t, 0, &mut st).state.buttons, btn::SOUTH);
        assert_eq!(apply_at(s, &t, 60, &mut st).state.buttons, 0);
        // toggle enabled and switched to hold: the toggle is discarded
        let tt = turbo_t(&["S"], 10, TurboMode::Toggle);
        let mut st = TuningState::default();
        let _ = at(&tt, &mut st, 0, true);
        let th = turbo_t(&["S"], 10, TurboMode::Hold);
        assert_eq!(at(&th, &mut st, 10, false), 0);
    }

    // ── gyroscope ──
    use crate::settings::{GyroGate, GyroMode, GyroTuning};

    fn gyro_t(g: GyroTuning) -> Tuning { Tuning { gyro: g, ..none() } }
    fn stick_gyro() -> GyroTuning { GyroTuning { mode: GyroMode::Stick, deadzone: 0.0, units: crate::settings::GyroUnits::Legacy, ..Default::default() } }
    fn turning(dps: f32) -> Motion { Motion { gyro: [0.0, 0.0, dps], accel: [0.0, 0.0, 1.0] } }

    #[test]
    fn gyro_is_added_to_right_stick_after_shaping() {
        // the physical stick's dead zone (30%) kills the stick, but not the gyro's contribution
        let t = Tuning { deadzone_right: 30, ..gyro_t(stick_gyro()) };
        let s = PadState { right: (1000, 0), ..Default::default() };
        let a = apply_motion(s, &t, 0, &mut TuningState::default(), Some(&turning(-50.0)), false);
        assert_eq!(a.state.right.0, 16384); // 50 deg/s to the right = half travel; the physical stick stayed at 0
        assert_eq!(a.state.left, (0, 0));
        assert_eq!(a.mouse, (0, 0));
        // and it saturates when added to a stick already at the cap
        let s = PadState { right: (30000, 0), ..Default::default() };
        let a = apply_motion(s, &gyro_t(stick_gyro()), 0, &mut TuningState::default(), Some(&turning(-100.0)), false);
        assert_eq!(a.state.right.0, 32767);
    }

    #[test]
    fn still_or_off_gyro_leaves_the_stick_intact() {
        let s = PadState { right: (1234, -4321), buttons: btn::SOUTH, ..Default::default() };
        let quiet = Motion { gyro: [0.3, -0.2, 0.5], accel: [0.0, 0.0, 1.0] };
        let on = Tuning { gyro: GyroTuning { deadzone: 2.0, ..stick_gyro() }, ..none() };
        assert_eq!(apply_motion(s, &on, 0, &mut TuningState::default(), Some(&quiet), false).state, s);
        let off = none();
        assert_eq!(apply_motion(s, &off, 0, &mut TuningState::default(), Some(&turning(500.0)), false).state, s);
        // without a sample (controller without IMU) nothing changes either
        assert_eq!(apply_motion(s, &on, 0, &mut TuningState::default(), None, false).state, s);
    }

    #[test]
    fn gyro_with_activation_button() {
        let hold = GyroTuning { button: Some("LB".into()), gate: GyroGate::Hold, ..stick_gyro() };
        let t = gyro_t(hold);
        let m = turning(-50.0);
        let free = PadState::default();
        let held = PadState { buttons: btn::LB, ..Default::default() };
        assert_eq!(apply_motion(free, &t, 0, &mut TuningState::default(), Some(&m), false).state.right, (0, 0));
        // the button is not consumed: it still reaches the game
        let a = apply_motion(held, &t, 0, &mut TuningState::default(), Some(&m), false).state;
        assert_eq!((a.right.0, a.buttons), (16384, btn::LB));
        let dis = gyro_t(GyroTuning { button: Some("LB".into()), gate: GyroGate::Disable, ..stick_gyro() });
        assert_eq!(apply_motion(held, &dis, 0, &mut TuningState::default(), Some(&m), false).state.right, (0, 0));
        assert_eq!(apply_motion(free, &dis, 0, &mut TuningState::default(), Some(&m), false).state.right.0, 16384);
    }

    #[test]
    fn gyro_mouse_mode_does_not_touch_the_stick() {
        let t = gyro_t(GyroTuning { mode: GyroMode::Mouse, deadzone: 0.0, units: crate::settings::GyroUnits::Legacy, ..Default::default() });
        let mut st = TuningState::default();
        let m = turning(-50.0);
        apply_motion(PadState::default(), &t, 0, &mut st, Some(&m), true);
        let a = apply_motion(PadState::default(), &t, 10, &mut st, Some(&m), true);
        assert_eq!(a.state.right, (0, 0));
        assert!((1..=2).contains(&a.mouse.0));
        // platform without a mouse: nothing
        let a = apply_motion(PadState::default(), &t, 20, &mut TuningState::default(), Some(&m), false);
        assert_eq!(a.mouse, (0, 0));
    }

    // ── advanced gyro in the full chain ──
    fn adv_t(g: GyroTuning) -> Tuning { Tuning { gyro: GyroTuning { deadzone: 0.0, ..g }, ..none() } }
    fn gmouse(g: GyroTuning) -> GyroTuning { GyroTuning { mode: GyroMode::Mouse, ..g } }
    fn mouse_total(t: &Tuning, pad: PadState, m: &Motion, n: u64) -> (i32, PadState) {
        let mut st = TuningState::default();
        let (mut px, mut last) = (0, pad);
        for i in 0..n {
            let a = apply_motion(pad, t, i * 10, &mut st, Some(m), true);
            px += a.mouse.0;
            last = a.state;
        }
        (px, last)
    }

    #[test]
    fn ratchet_by_button_pauses_gyro_without_consuming_the_button() {
        let t = adv_t(GyroTuning { ratchet_button: Some("RB".into()), ..gmouse(GyroTuning::default()) });
        let m = turning(-90.0);
        let (free, _) = mouse_total(&t, PadState::default(), &m, 30);
        assert!(free > 100, "{free}");
        let held = PadState { buttons: btn::RB, ..Default::default() };
        let (px, out) = mouse_total(&t, held, &m, 30);
        assert_eq!(px, 0);
        assert_eq!(out.buttons, btn::RB); // the button still reaches the game
        // stick mode: there is no contribution to the right stick either
        let ts = adv_t(GyroTuning { ratchet_button: Some("RB".into()), ..GyroTuning { mode: GyroMode::Stick, ..Default::default() } });
        let a = apply_motion(held, &ts, 0, &mut TuningState::default(), Some(&m), false);
        assert_eq!(a.state.right, (0, 0));
        assert!(a.gyro.ratchet && !a.gyro.active);
        let a = apply_motion(PadState::default(), &ts, 0, &mut TuningState::default(), Some(&m), false);
        assert!(a.state.right.0 > 0 && !a.gyro.ratchet && a.gyro.active);
    }

    #[test]
    fn activation_always_hold_and_disable_with_the_same_button() {
        let m = turning(-90.0);
        let lt = PadState { lt: 255, ..Default::default() };
        let base = gmouse(GyroTuning::default());
        // always active (no button)
        let (a, _) = mouse_total(&adv_t(base.clone()), PadState::default(), &m, 30);
        assert!(a > 100);
        // only while I hold ZL (analog trigger)
        let hold = adv_t(GyroTuning { button: Some("LT".into()), gate: GyroGate::Hold, ..base.clone() });
        assert_eq!(mouse_total(&hold, PadState::default(), &m, 30).0, 0);
        assert!(mouse_total(&hold, lt, &m, 30).0 > 100);
        // disabled while I hold ZL
        let dis = adv_t(GyroTuning { button: Some("LT".into()), gate: GyroGate::Disable, ..base });
        assert!(mouse_total(&dis, PadState::default(), &m, 30).0 > 100);
        assert_eq!(mouse_total(&dis, lt, &m, 30).0, 0);
    }

    #[test]
    fn flick_stick_consumes_the_physical_stick_and_turns_in_the_full_chain() {
        let g = GyroTuning { flick: true, flick_time_ms: 50, mouse_px_360: 3600.0, ..gmouse(GyroTuning::default()) };
        let t = adv_t(g);
        let still = Motion { gyro: [0.0; 3], accel: [0.0, 0.0, 1.0] };
        let pad = PadState { right: (32767, 0), buttons: btn::SOUTH, ..Default::default() };
        let (px, out) = mouse_total(&t, pad, &still, 20);
        assert!((px - 900).abs() <= 2, "{px}"); // 90° · 10 px/°
        assert_eq!(out.right, (0, 0)); // the physical stick does not arrive as a camera stick
        assert_eq!(out.buttons, btn::SOUTH);
        // the left stick is not touched
        let pad = PadState { left: (1234, -5), right: (32767, 0), ..Default::default() };
        assert_eq!(mouse_total(&t, pad, &still, 5).1.left, (1234, -5));
        // without flick, the right stick passes as is
        let t0 = adv_t(gmouse(GyroTuning::default()));
        assert_eq!(mouse_total(&t0, PadState { right: (32767, 0), ..Default::default() }, &still, 5).1.right, (32767, 0));
        // flick with stick output: the resulting stick is the horizontal ramp (never the raw physical stick)
        let ts = adv_t(GyroTuning { flick: true, flick_time_ms: 100, stick_turn_dps: 360.0, mode: GyroMode::Stick, ..Default::default() });
        let mut st = TuningState::default();
        let mut xs = vec![];
        for i in 0..60 {
            let a = apply_motion(PadState { right: (0, 32767), ..Default::default() }, &ts, i * 10, &mut st, Some(&still), false);
            xs.push(a.state.right);
        }
        assert!(xs.iter().all(|r| *r == (0, 0))); // forward: no turn, and the "forward" stick is not sent
        let mut deg = 0.0f32;
        for i in 60..200 {
            let a = apply_motion(PadState { right: (23170, 23170), ..Default::default() }, &ts, i * 10, &mut st, Some(&still), false);
            deg += a.state.right.0 as f32 / 32767.0 * 360.0 * 0.010;
            assert_eq!(a.state.right.1, 0);
        }
        assert!(deg > 40.0 && deg < 50.0, "{deg}"); // 45° (plus the sweep from 0° when the angle locks on)
    }

    #[test]
    fn preview_in_applied() {
        let t = adv_t(gmouse(GyroTuning::default()));
        let mut st = TuningState::default();
        let m = turning(-90.0);
        let mut last = None;
        for i in 0..40 { last = Some(apply_motion(PadState::default(), &t, i * 10, &mut st, Some(&m), true)); }
        let g = last.unwrap().gyro;
        assert!(g.active && g.gate_open && g.mouse_rate.0 > 100.0);
        // without Cloak/gyro off: reports gate and ratchet but not activity
        let off = apply_motion(PadState::default(), &none(), 0, &mut TuningState::default(), Some(&m), true).gyro;
        assert!(!off.active && off.stick == (0, 0));
    }

    #[test]
    fn classic_gyro_unchanged_with_new_settings_at_neutral_value() {
        // same inputs as the classic test, with all the new fields explicit at their neutral value
        let g = GyroTuning {
            units: crate::settings::GyroUnits::Legacy, mode: GyroMode::Stick, deadzone: 0.0, ratchet_button: None, smooth_window_ms: 0, accel: 0.0, flick: false, ..Default::default()
        };
        let a = apply_motion(PadState { right: (1000, 0), ..Default::default() }, &Tuning { deadzone_right: 30, ..gyro_t(g) }, 0, &mut TuningState::default(), Some(&turning(-50.0)), false);
        assert_eq!(a.state.right.0, 16384);
    }
}
