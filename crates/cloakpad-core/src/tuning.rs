//! Ajustes que se aplican al estado canónico antes de emitir el mando virtual.
use crate::pad::{btn, PadState};
use crate::settings::{Curve, Tuning};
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

/// Forma un stick: inversión, zona muerta interior (con reescalado), zona muerta exterior y curva.
pub fn shape_stick(v: (i16, i16), inner: u8, outer: u8, c: Curve, inv_x: bool, inv_y: bool) -> (i16, i16) {
    // Sin ajustes, el stick pasa intacto (también las esquinas de mandos con puerta cuadrada).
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

/// Zona muerta radial simple (sin curva ni zona exterior).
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
    // Zona baja del gatillo analógico (por debajo del umbral de "pulsado"): si ese gatillo no se
    // remapea a otro sitio, su valor pasa tal cual.
    let keeps = |name: &str| map.get(name).map_or(true, |d| d == name);
    if keeps("LT") && src.lt > 0 { lt = lt.max(src.lt); }
    if keeps("RT") && src.rt > 0 { rt = rt.max(src.rt); }
    s.buttons = out;
    s.lt = lt;
    s.rt = rt;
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
    s.left = shape_stick(s.left, t.deadzone_left, t.outer_left, t.curve_left, t.invert_lx, t.invert_ly);
    s.right = shape_stick(s.right, t.deadzone_right, t.outer_right, t.curve_right, t.invert_rx, t.invert_ry);
    remap(&mut s, &t.remap);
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
        assert_eq!(deadzone((1000, 1000), 10), (0, 0));
        assert_eq!(deadzone((32767, 0), 10), (32767, 0));
        let (x, _) = deadzone((6000, 0), 10);
        assert!(x > 0 && x < 6000);
        let (x, y) = deadzone((20000, 20000), 10);
        assert_eq!(x, y);
        let _ = deadzone((-32768, -32768), 30);
    }

    #[test]
    fn zona_exterior_llega_al_maximo_antes() {
        // con 10 % exterior, el 90 % del recorrido ya da el máximo
        let (x, _) = shape_stick((29491, 0), 0, 10, Curve::Linear, false, false);
        assert!(x >= 32700, "x={x}");
        let (x, _) = shape_stick((16000, 0), 0, 10, Curve::Linear, false, false);
        assert!(x > 16000 && x < 20000);
    }

    #[test]
    fn curvas() {
        let mid = |c| shape_stick((16384, 0), 0, 0, c, false, false).0;
        assert!(mid(Curve::Soft) < mid(Curve::Linear));
        assert!(mid(Curve::Sharp) > mid(Curve::Linear));
        // los extremos no cambian
        for c in [Curve::Linear, Curve::Soft, Curve::Sharp] {
            assert_eq!(shape_stick((32767, 0), 0, 0, c, false, false).0, 32767);
            assert_eq!(shape_stick((0, 0), 5, 5, c, false, false), (0, 0));
        }
    }

    #[test]
    fn inversion_de_ejes() {
        let r = shape_stick((1000, -2000), 0, 0, Curve::Linear, true, true);
        assert_eq!(r, (-1000, 2000));
        let r = shape_stick((-32768, 0), 0, 0, Curve::Linear, true, false);
        assert_eq!(r.0, 32767); // sin desbordar
    }

    fn map(pairs: &[(&str, &str)]) -> Tuning {
        Tuning { remap: pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..none() }
    }

    #[test]
    fn remapeo_de_botones() {
        let s = PadState { buttons: btn::SOUTH | btn::START, ..Default::default() };
        // S -> N ; START intacto
        let r = apply(s, &map(&[("S", "N")]));
        assert_eq!(r.buttons, btn::NORTH | btn::START);
        // desactivar
        let r = apply(s, &map(&[("S", "NONE")]));
        assert_eq!(r.buttons, btn::START);
        // dos entradas al mismo destino: se mezclan
        let both = PadState { buttons: btn::SOUTH | btn::EAST, ..Default::default() };
        assert_eq!(apply(both, &map(&[("S", "W"), ("E", "W")])).buttons, btn::WEST);
    }

    #[test]
    fn remapeo_con_gatillos_analogicos() {
        // botón RB -> gatillo izquierdo: sale analógico completo
        let s = PadState { buttons: btn::RB, ..Default::default() };
        let r = apply(s, &map(&[("RB", "LT")]));
        assert_eq!(r.lt, 255);
        assert!(r.buttons & btn::LT != 0 && r.buttons & btn::RB == 0);
        // gatillo analógico parcial RT -> botón S: pulsa el botón; el gatillo ya no sale
        let s = PadState { rt: 120, ..Default::default() };
        let r = apply(s, &map(&[("RT", "S")]));
        assert_eq!((r.rt, r.buttons), (0, btn::SOUTH));
        // gatillo analógico parcial sin remapear conserva su valor, también la zona baja
        for v in [120u8, 10] {
            let s = PadState { lt: v, ..Default::default() };
            let r = apply(s, &map(&[("S", "N")]));
            assert_eq!(r.lt, v);
        }
        // esquinas de puerta cuadrada intactas sin ajustes
        let s = PadState { left: (32767, 32767), ..Default::default() };
        assert_eq!(apply(s, &none()).left, (32767, 32767));
    }

    #[test]
    fn remapeo_invalido_se_sanea() {
        let t = map(&[("S", "S"), ("ZZ", "N"), ("S", "ZZ"), ("E", "NONE"), ("NONE", "N")]).sanitized();
        assert_eq!(t.remap.len(), 1);
        assert_eq!(t.remap.get("E").map(String::as_str), Some("NONE"));
    }
}
