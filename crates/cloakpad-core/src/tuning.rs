//! Ajustes que se aplican al estado canónico antes de emitir el mando virtual.
use crate::pad::{btn, PadState};
use crate::settings::Tuning;

fn swap_bits(b: u32, a: u32, c: u32) -> u32 {
    let (ha, hc) = (b & a != 0, b & c != 0);
    let mut r = b & !(a | c);
    if ha { r |= c; }
    if hc { r |= a; }
    r
}

/// Zona muerta radial con reescalado (la salida arranca en 0 justo al salir de la zona).
pub fn deadzone(v: (i16, i16), percent: u8) -> (i16, i16) {
    if percent == 0 { return v; }
    let (x, y) = (v.0 as f32, v.1 as f32);
    let mag = (x * x + y * y).sqrt();
    let dz = 32767.0 * (percent.min(30) as f32) / 100.0;
    if mag <= dz { return (0, 0); }
    let k = ((mag - dz) / (32767.0 - dz)).min(1.0) * 32767.0 / mag;
    let f = |c: f32| (c * k).round().clamp(-32768.0, 32767.0) as i16;
    (f(x), f(y))
}

pub fn apply(mut s: PadState, t: &Tuning) -> PadState {
    if t.swap_ab { s.buttons = swap_bits(s.buttons, btn::SOUTH, btn::EAST); }
    if t.swap_xy { s.buttons = swap_bits(s.buttons, btn::WEST, btn::NORTH); }
    if t.swap_triggers_bumpers {
        // Gatillos ↔ hombros: el analógico del gatillo pasa a ser el digital del hombro y viceversa.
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
    s.left = deadzone(s.left, t.deadzone_left);
    s.right = deadzone(s.right, t.deadzone_right);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Tuning { Tuning::default() }

    #[test]
    fn sin_ajustes_no_cambia_nada() {
        let s = PadState { buttons: btn::SOUTH | btn::LB, lt: 10, rt: 200, left: (100, -200), right: (5, 5) };
        assert_eq!(apply(s, &none()), s);
    }

    #[test]
    fn intercambia_ab_y_xy_y_es_involutivo() {
        let s = PadState { buttons: btn::SOUTH | btn::NORTH | btn::START, ..Default::default() };
        let t = Tuning { swap_ab: true, swap_xy: true, ..none() };
        let r = apply(s, &t);
        assert_eq!(r.buttons, btn::EAST | btn::WEST | btn::START);
        assert_eq!(apply(r, &t), s);
        // ambos pulsados se mantienen ambos
        let both = PadState { buttons: btn::SOUTH | btn::EAST, ..Default::default() };
        assert_eq!(apply(both, &Tuning { swap_ab: true, ..none() }).buttons, btn::SOUTH | btn::EAST);
    }

    #[test]
    fn intercambia_sticks_y_clics() {
        let s = PadState { buttons: btn::LSTICK, left: (1000, 2000), right: (-3, 4), ..Default::default() };
        let r = apply(s, &Tuning { swap_sticks: true, ..none() });
        assert_eq!(r.left, (-3, 4));
        assert_eq!(r.right, (1000, 2000));
        assert_eq!(r.buttons, btn::RSTICK);
    }

    #[test]
    fn gatillos_y_hombros_se_cruzan() {
        let t = Tuning { swap_triggers_bumpers: true, ..none() };
        let s = PadState { buttons: btn::LB, rt: 255, ..Default::default() };
        let r = apply(s, &t);
        assert_eq!(r.lt, 255);
        assert_eq!(r.rt, 0);
        assert!(r.buttons & btn::LT != 0 && r.buttons & btn::RB != 0);
        assert!(r.buttons & btn::LB == 0 && r.buttons & btn::RT == 0);
    }

    #[test]
    fn zona_muerta() {
        assert_eq!(deadzone((1000, 1000), 0), (1000, 1000));
        assert_eq!(deadzone((1000, 1000), 10), (0, 0)); // dentro de la zona
        let (x, y) = deadzone((32767, 0), 10);
        assert_eq!((x, y), (32767, 0)); // el máximo sigue siendo el máximo
        let (x, _) = deadzone((6000, 0), 10); // justo fuera de la zona (3277): ya se mueve poco
        assert!(x > 0 && x < 6000);
        // no cambia la dirección
        let (x, y) = deadzone((20000, 20000), 10);
        assert_eq!(x, y);
        // extremos del rango no desbordan
        let _ = deadzone((-32768, -32768), 30);
    }
}
