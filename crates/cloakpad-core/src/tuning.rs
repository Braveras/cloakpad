//! Ajustes que se aplican al estado canónico antes de emitir el mando virtual.
//!
//! ORDEN DE APLICACIÓN (`apply_at`; cambiarlo cambia lo que ve el usuario, así que se documenta aquí):
//!
//! 1. **Intercambios** (A↔B, X↔Y, gatillos↔hombros, sticks). Todo lo posterior habla ya de botones
//!    «tras el intercambio», que son los que ve el usuario en la tabla de reasignación.
//! 2. **Forma de los sticks** (inversión, zonas muertas, curva).
//! 2b. **Giroscopio** (`gyro.rs`), justo DESPUÉS de dar forma a los sticks: en modo «stick derecho» su aportación
//!    se SUMA (con saturación) al stick derecho ya formado. Así no pasa por la zona muerta, la curva ni la
//!    inversión del stick físico (que están pensadas para un muelle analógico y apagarían los giros pequeños o
//!    lo deformarían) y usa los suyos (umbral en °/s, suavizado, inversión, tope). «Derecho» es el derecho tras el
//!    intercambio de sticks. El botón de activación del giro se lee en este punto (botón físico tras los
//!    intercambios, antes de Shift/remapeo) y NO se consume. En modo «ratón» no se toca el stick: se devuelve
//!    el desplazamiento en `Applied::mouse` y lo envía el motor. Con el flick stick activo, el stick derecho físico
//!    se CONSUME (se pone a cero) y solo fija la dirección del giro; el botón de ratchet (pausa del giro) se lee
//!    igual que el de activación y tampoco se consume.
//! 3. **Shift / remapeo.** El estado de la capa se decide con el botón Shift tal como está en este punto
//!    (antes de remapear: es el botón físico, no su destino). Con Shift pulsado el botón no llega al juego y
//!    se usa `shift_remap` en vez de `remap`.
//! 4. **Turbo**, sobre los botones de SALIDA (los que ve el juego tras remapear), para que «turbo en A»
//!    afecte a lo que el juego recibe como A aunque venga de otro botón.
//!
//! El tiempo entra como parámetro (`now_ms`) y el estado mínimo (turbo) vive en [`TuningState`], propiedad
//! del motor: la lógica no usa relojes y es determinista.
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

fn mask_of(name: &str) -> Option<u32> { btn::NAMES.iter().find(|(n, _)| *n == name).map(|(_, m)| *m) }

/// ¿Está pulsado el botón canónico `name`? Los gatillos cuentan por su valor analógico o su bit digital.
fn is_pressed(s: &PadState, name: &str) -> bool {
    match name {
        "LT" => s.lt > 30 || s.buttons & btn::LT != 0,
        "RT" => s.rt > 30 || s.buttons & btn::RT != 0,
        _ => mask_of(name).is_some_and(|m| s.buttons & m != 0),
    }
}

/// Suelta un botón (y el analógico, si es un gatillo).
fn release(s: &mut PadState, name: &str) {
    if let Some(m) = mask_of(name) { s.buttons &= !m; }
    match name { "LT" => s.lt = 0, "RT" => s.rt = 0, _ => {} }
}

/// Fuerza un botón pulsado (los gatillos, a fondo si no traían valor analógico).
fn press(s: &mut PadState, name: &str) {
    if let Some(m) = mask_of(name) { s.buttons |= m; }
    match name { "LT" if s.lt == 0 => s.lt = 255, "RT" if s.rt == 0 => s.rt = 255, _ => {} }
}

#[derive(Clone, Copy, Debug, Default)]
struct TurboBtn {
    /// ¿Estaba pulsado el botón (de entrada al turbo) en la muestra anterior?
    prev: bool,
    /// Solo modo toggle: ¿está en turbo?
    latched: bool,
    /// Instante (ms) en que empezó el ciclo actual (la pulsación, o el toque que lo activó).
    start: u64,
}

/// Estado mínimo que necesita el turbo entre muestras. Lo posee el motor; se reinicia al activar Cloak.
#[derive(Clone, Debug, Default)]
pub struct TuningState {
    turbo: BTreeMap<u32, TurboBtn>,
    mode: TurboMode,
    gyro: GyroState,
}

/// Resultado de aplicar los ajustes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Applied {
    pub state: PadState,
    /// ¿Está activa la capa Shift (el botón Shift configurado está pulsado)?
    pub shift: bool,
    /// Desplazamiento de ratón (px) que pide el giroscopio en modo «ratón»; lo envía el motor.
    pub mouse: (i32, i32),
    /// Estado del giroscopio para la vista previa de la interfaz (puerta, ratchet, salida, flick stick).
    pub gyro: GyroInfo,
}

/// Turbo sobre `s` (ya remapeado): ciclo de `1000 / hz` ms, mitad pulsado y mitad suelto, empezando pulsado.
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

/// Aplica todos los ajustes sin estado (turbo en su primer instante). Útil para lógica sin turbo y para pruebas.
pub fn apply(s: PadState, t: &Tuning) -> PadState {
    apply_at(s, t, 0, &mut TuningState::default()).state
}

pub fn apply_at(s: PadState, t: &Tuning, now_ms: u64, st: &mut TuningState) -> Applied {
    apply_motion(s, t, now_ms, st, None, false)
}

/// Como [`apply_at`], con la muestra de movimiento del mando (si la hay) y si la plataforma puede mover el ratón.
pub fn apply_motion(mut s: PadState, t: &Tuning, now_ms: u64, st: &mut TuningState, motion: Option<&Motion>, mouse_ok: bool) -> Applied {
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
    let held = |b: &Option<String>| b.as_deref().is_some_and(|b| is_pressed(&s, b));
    let ctl = Controls { gate: gyro::gate_open(&t.gyro, held(&t.gyro.button)), ratchet: held(&t.gyro.ratchet_button), right: s.right };
    let g = gyro::process_ex(motion, &t.gyro, &ctl, mouse_ok, now_ms, &mut st.gyro);
    if g.consume_right { s.right = (0, 0); } // flick stick: el stick físico fija la dirección, no se envía como stick de cámara
    s.right = gyro::add_stick(s.right, g.stick);
    let shift = t.shift_button.as_deref().is_some_and(|b| is_pressed(&s, b));
    if shift {
        if let Some(b) = t.shift_button.as_deref() { release(&mut s, b); } // el modificador no llega al juego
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

    // ───── shift ─────
    fn pairs(v: &[(&str, &str)]) -> BTreeMap<String, String> { v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    fn shifted(shift: &str, base: &[(&str, &str)], layer: &[(&str, &str)]) -> Tuning {
        Tuning { shift_button: Some(shift.into()), remap: pairs(base), shift_remap: pairs(layer), ..none() }
    }
    fn run(s: PadState, t: &Tuning) -> Applied { apply_at(s, t, 0, &mut TuningState::default()) }

    #[test]
    fn shift_cambia_de_mapa_y_no_llega_al_juego() {
        let t = shifted("LB", &[("S", "E")], &[("S", "N")]);
        // sin Shift: mapa normal
        let r = run(PadState { buttons: btn::SOUTH, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::EAST, false));
        // con Shift: segundo mapa, y LB no sale
        let r = run(PadState { buttons: btn::SOUTH | btn::LB, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::NORTH, true));
        // Shift solo: nada sale
        let r = run(PadState { buttons: btn::LB, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (0, true));
        // los botones fuera de ambos mapas pasan igual con y sin Shift
        let r = run(PadState { buttons: btn::START | btn::LB, ..Default::default() }, &t);
        assert_eq!(r.state.buttons, btn::START);
    }

    #[test]
    fn shift_en_gatillo_analogico() {
        let t = shifted("LT", &[], &[("S", "N")]);
        let r = run(PadState { buttons: btn::SOUTH, lt: 200, ..Default::default() }, &t);
        assert!(r.shift);
        assert_eq!((r.state.lt, r.state.buttons), (0, btn::NORTH)); // ni digital ni analógico
        // por debajo del umbral no activa la capa y el analógico pasa
        let r = run(PadState { lt: 10, ..Default::default() }, &t);
        assert_eq!((r.shift, r.state.lt), (false, 10));
        // el RT remapeado a otra cosa en la capa, digital
        let t = shifted("RT", &[], &[("LB", "NONE")]);
        let r = run(PadState { buttons: btn::RT | btn::LB, rt: 255, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.state.rt), (0, 0));
    }

    #[test]
    fn shift_decide_antes_del_remapeo_pero_tras_los_intercambios() {
        // LB remapeado a otra cosa en el mapa base: Shift sigue siendo LB físico
        let t = Tuning { shift_button: Some("LB".into()), remap: pairs(&[("LB", "S")]), shift_remap: pairs(&[("E", "W")]), ..none() };
        let r = run(PadState { buttons: btn::LB | btn::EAST, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::WEST, true));
        // con swap_ab, el botón S del usuario es el E físico: Shift = S se activa con él
        let t = Tuning { swap_ab: true, shift_button: Some("S".into()), shift_remap: pairs(&[("LB", "RB")]), ..none() };
        let r = run(PadState { buttons: btn::EAST | btn::LB, ..Default::default() }, &t);
        assert_eq!((r.state.buttons, r.shift), (btn::RB, true));
        // sin Shift configurado nunca hay capa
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
    fn turbo_hold_a_10_hz_alterna_cada_50_ms() {
        let t = turbo_t(&["S"], 10, TurboMode::Hold);
        let mut st = TuningState::default();
        // pulsa en t=1000: periodo 100 ms → pulsado 0..50, suelto 50..100, …
        let seq: Vec<bool> = [1000, 1010, 1049, 1050, 1099, 1100, 1149, 1150, 1200].iter().map(|ms| at(&t, &mut st, *ms, true) != 0).collect();
        assert_eq!(seq, vec![true, true, true, false, false, true, true, false, true]);
        // soltar corta de inmediato y una nueva pulsación empieza pulsada
        assert_eq!(at(&t, &mut st, 1210, false), 0);
        assert!(at(&t, &mut st, 1333, true) != 0);
    }

    #[test]
    fn turbo_frecuencias_limite_y_saneadas() {
        for hz in [1u8, 30] {
            let t = turbo_t(&["S"], hz, TurboMode::Hold).sanitized();
            let mut st = TuningState::default();
            let period = 1000 / hz as u64;
            assert!(at(&t, &mut st, 0, true) != 0);
            assert!(at(&t, &mut st, period / 2 - 1, true) != 0);
            assert_eq!(at(&t, &mut st, period / 2, true), 0);
            assert!(at(&t, &mut st, period, true) != 0);
        }
        // 0 y 99 se sanean; 0 sin sanear no divide por cero
        assert_eq!(turbo_t(&["S"], 99, TurboMode::Hold).sanitized().turbo_hz, 30);
        let t = turbo_t(&["S"], 0, TurboMode::Hold);
        let mut st = TuningState::default();
        let _ = at(&t, &mut st, 5, true);
    }

    #[test]
    fn turbo_solo_en_los_botones_elegidos_y_sin_pulsar_no_hace_nada() {
        let t = turbo_t(&["S"], 10, TurboMode::Hold);
        let mut st = TuningState::default();
        let s = PadState { buttons: btn::EAST | btn::SOUTH, ..Default::default() };
        // en la fase suelta, S desaparece pero E sigue
        let _ = apply_at(s, &t, 0, &mut st);
        let r = apply_at(s, &t, 60, &mut st).state;
        assert_eq!(r.buttons, btn::EAST);
        assert_eq!(at(&t, &mut st, 70, false), 0);
        // sin turbo configurado todo pasa tal cual
        let r = apply_at(s, &none(), 60, &mut TuningState::default()).state;
        assert_eq!(r.buttons, btn::EAST | btn::SOUTH);
    }

    #[test]
    fn turbo_toggle_un_toque_lo_deja_y_otro_lo_quita() {
        let t = turbo_t(&["S"], 10, TurboMode::Toggle);
        let mut st = TuningState::default();
        // toque 1 (pulsa y suelta)
        assert!(at(&t, &mut st, 1000, true) != 0);
        let _ = at(&t, &mut st, 1030, false); // suelta el botón: el turbo sigue
        // ya soltado, sigue en turbo: 1100 pulsado (1000+100), 1160 suelto
        assert!(at(&t, &mut st, 1100, false) != 0);
        assert_eq!(at(&t, &mut st, 1160, false), 0);
        assert!(at(&t, &mut st, 1200, false) != 0);
        // toque 2 en la fase suelta: lo quita y no sale nada más
        assert_eq!(at(&t, &mut st, 1260, true), 0);
        assert_eq!(at(&t, &mut st, 1300, false), 0);
        assert_eq!(at(&t, &mut st, 1400, false), 0);
        // y otro toque lo vuelve a activar
        assert!(at(&t, &mut st, 2000, true) != 0);
    }

    #[test]
    fn turbo_con_gatillo_digital_y_analogico() {
        let t = turbo_t(&["RT"], 10, TurboMode::Hold);
        let mut st = TuningState::default();
        let s = PadState { buttons: btn::RT, rt: 255, ..Default::default() };
        let on = apply_at(s, &t, 0, &mut st).state;
        assert_eq!((on.rt, on.buttons & btn::RT != 0), (255, true));
        let off = apply_at(s, &t, 60, &mut st).state;
        assert_eq!((off.rt, off.buttons & btn::RT), (0, 0));
        // toggle: queda en turbo sin tocar el gatillo, a fondo en la fase pulsada
        let t = turbo_t(&["RT"], 10, TurboMode::Toggle);
        let mut st = TuningState::default();
        let _ = apply_at(s, &t, 0, &mut st);
        let r = apply_at(PadState::default(), &t, 100, &mut st).state;
        assert_eq!((r.rt, r.buttons & btn::RT != 0), (255, true));
    }

    #[test]
    fn turbo_actua_sobre_el_boton_de_salida_tras_el_remapeo() {
        // E → S y turbo en S: pulsar E hace turbo de S; pulsar S físico (remapeado a otro) no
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
    fn turbo_y_shift_juntos_y_estado_se_reinicia_al_cambiar_de_modo() {
        // el botón Shift no hace turbo aunque esté en la lista; la capa sí se aplica antes
        let t = Tuning { shift_button: Some("LB".into()), shift_remap: pairs(&[("E", "S")]), ..turbo_t(&["S", "LB"], 10, TurboMode::Hold) };
        let mut st = TuningState::default();
        let s = PadState { buttons: btn::LB | btn::EAST, ..Default::default() };
        assert_eq!(apply_at(s, &t, 0, &mut st).state.buttons, btn::SOUTH);
        assert_eq!(apply_at(s, &t, 60, &mut st).state.buttons, 0);
        // toggle activado y se cambia a hold: se descarta el toggle
        let tt = turbo_t(&["S"], 10, TurboMode::Toggle);
        let mut st = TuningState::default();
        let _ = at(&tt, &mut st, 0, true);
        let th = turbo_t(&["S"], 10, TurboMode::Hold);
        assert_eq!(at(&th, &mut st, 10, false), 0);
    }

    // ── giroscopio ──
    use crate::settings::{GyroGate, GyroMode, GyroTuning};

    fn gyro_t(g: GyroTuning) -> Tuning { Tuning { gyro: g, ..none() } }
    fn stick_gyro() -> GyroTuning { GyroTuning { mode: GyroMode::Stick, deadzone: 0.0, units: crate::settings::GyroUnits::Legacy, ..Default::default() } }
    fn turning(dps: f32) -> Motion { Motion { gyro: [0.0, 0.0, dps], accel: [0.0, 0.0, 1.0] } }

    #[test]
    fn giro_se_suma_al_stick_derecho_despues_de_darle_forma() {
        // la zona muerta del stick físico (30 %) apaga el stick, pero no el aporte del giro
        let t = Tuning { deadzone_right: 30, ..gyro_t(stick_gyro()) };
        let s = PadState { right: (1000, 0), ..Default::default() };
        let a = apply_motion(s, &t, 0, &mut TuningState::default(), Some(&turning(-50.0)), false);
        assert_eq!(a.state.right.0, 16384); // 50 °/s a la derecha = media carrera; el stick físico quedó en 0
        assert_eq!(a.state.left, (0, 0));
        assert_eq!(a.mouse, (0, 0));
        // y satura al sumar con un stick ya al tope
        let s = PadState { right: (30000, 0), ..Default::default() };
        let a = apply_motion(s, &gyro_t(stick_gyro()), 0, &mut TuningState::default(), Some(&turning(-100.0)), false);
        assert_eq!(a.state.right.0, 32767);
    }

    #[test]
    fn giro_quieto_o_apagado_deja_el_stick_intacto() {
        let s = PadState { right: (1234, -4321), buttons: btn::SOUTH, ..Default::default() };
        let quiet = Motion { gyro: [0.3, -0.2, 0.5], accel: [0.0, 0.0, 1.0] };
        let on = Tuning { gyro: GyroTuning { deadzone: 2.0, ..stick_gyro() }, ..none() };
        assert_eq!(apply_motion(s, &on, 0, &mut TuningState::default(), Some(&quiet), false).state, s);
        let off = none();
        assert_eq!(apply_motion(s, &off, 0, &mut TuningState::default(), Some(&turning(500.0)), false).state, s);
        // sin muestra (mando sin IMU) tampoco cambia nada
        assert_eq!(apply_motion(s, &on, 0, &mut TuningState::default(), None, false).state, s);
    }

    #[test]
    fn giro_con_boton_de_activacion() {
        let hold = GyroTuning { button: Some("LB".into()), gate: GyroGate::Hold, ..stick_gyro() };
        let t = gyro_t(hold);
        let m = turning(-50.0);
        let free = PadState::default();
        let held = PadState { buttons: btn::LB, ..Default::default() };
        assert_eq!(apply_motion(free, &t, 0, &mut TuningState::default(), Some(&m), false).state.right, (0, 0));
        // el botón no se consume: sigue llegando al juego
        let a = apply_motion(held, &t, 0, &mut TuningState::default(), Some(&m), false).state;
        assert_eq!((a.right.0, a.buttons), (16384, btn::LB));
        let dis = gyro_t(GyroTuning { button: Some("LB".into()), gate: GyroGate::Disable, ..stick_gyro() });
        assert_eq!(apply_motion(held, &dis, 0, &mut TuningState::default(), Some(&m), false).state.right, (0, 0));
        assert_eq!(apply_motion(free, &dis, 0, &mut TuningState::default(), Some(&m), false).state.right.0, 16384);
    }

    #[test]
    fn giro_modo_raton_no_toca_el_stick() {
        let t = gyro_t(GyroTuning { mode: GyroMode::Mouse, deadzone: 0.0, units: crate::settings::GyroUnits::Legacy, ..Default::default() });
        let mut st = TuningState::default();
        let m = turning(-50.0);
        apply_motion(PadState::default(), &t, 0, &mut st, Some(&m), true);
        let a = apply_motion(PadState::default(), &t, 10, &mut st, Some(&m), true);
        assert_eq!(a.state.right, (0, 0));
        assert!((1..=2).contains(&a.mouse.0));
        // plataforma sin ratón: nada
        let a = apply_motion(PadState::default(), &t, 20, &mut TuningState::default(), Some(&m), false);
        assert_eq!(a.mouse, (0, 0));
    }

    // ── giroscopio avanzado en la cadena completa ──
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
    fn ratchet_por_boton_pausa_el_giro_sin_consumir_el_boton() {
        let t = adv_t(GyroTuning { ratchet_button: Some("RB".into()), ..gmouse(GyroTuning::default()) });
        let m = turning(-90.0);
        let (free, _) = mouse_total(&t, PadState::default(), &m, 30);
        assert!(free > 100, "{free}");
        let held = PadState { buttons: btn::RB, ..Default::default() };
        let (px, out) = mouse_total(&t, held, &m, 30);
        assert_eq!(px, 0);
        assert_eq!(out.buttons, btn::RB); // el botón sigue llegando al juego
        // modo stick: tampoco hay aportación al stick derecho
        let ts = adv_t(GyroTuning { ratchet_button: Some("RB".into()), ..GyroTuning { mode: GyroMode::Stick, ..Default::default() } });
        let a = apply_motion(held, &ts, 0, &mut TuningState::default(), Some(&m), false);
        assert_eq!(a.state.right, (0, 0));
        assert!(a.gyro.ratchet && !a.gyro.active);
        let a = apply_motion(PadState::default(), &ts, 0, &mut TuningState::default(), Some(&m), false);
        assert!(a.state.right.0 > 0 && !a.gyro.ratchet && a.gyro.active);
    }

    #[test]
    fn activacion_siempre_mantener_y_desactivar_con_el_mismo_boton() {
        let m = turning(-90.0);
        let lt = PadState { lt: 255, ..Default::default() };
        let base = gmouse(GyroTuning::default());
        // siempre activo (sin botón)
        let (a, _) = mouse_total(&adv_t(base.clone()), PadState::default(), &m, 30);
        assert!(a > 100);
        // solo mientras mantengo ZL (gatillo analógico)
        let hold = adv_t(GyroTuning { button: Some("LT".into()), gate: GyroGate::Hold, ..base.clone() });
        assert_eq!(mouse_total(&hold, PadState::default(), &m, 30).0, 0);
        assert!(mouse_total(&hold, lt, &m, 30).0 > 100);
        // desactivado mientras mantengo ZL
        let dis = adv_t(GyroTuning { button: Some("LT".into()), gate: GyroGate::Disable, ..base });
        assert!(mouse_total(&dis, PadState::default(), &m, 30).0 > 100);
        assert_eq!(mouse_total(&dis, lt, &m, 30).0, 0);
    }

    #[test]
    fn flick_stick_consume_el_stick_fisico_y_gira_en_la_cadena_completa() {
        let g = GyroTuning { flick: true, flick_time_ms: 50, mouse_px_360: 3600.0, ..gmouse(GyroTuning::default()) };
        let t = adv_t(g);
        let still = Motion { gyro: [0.0; 3], accel: [0.0, 0.0, 1.0] };
        let pad = PadState { right: (32767, 0), buttons: btn::SOUTH, ..Default::default() };
        let (px, out) = mouse_total(&t, pad, &still, 20);
        assert!((px - 900).abs() <= 2, "{px}"); // 90° · 10 px/°
        assert_eq!(out.right, (0, 0)); // el stick físico no llega como stick de cámara
        assert_eq!(out.buttons, btn::SOUTH);
        // el stick izquierdo no se toca
        let pad = PadState { left: (1234, -5), right: (32767, 0), ..Default::default() };
        assert_eq!(mouse_total(&t, pad, &still, 5).1.left, (1234, -5));
        // sin flick, el stick derecho pasa tal cual
        let t0 = adv_t(gmouse(GyroTuning::default()));
        assert_eq!(mouse_total(&t0, PadState { right: (32767, 0), ..Default::default() }, &still, 5).1.right, (32767, 0));
        // flick con salida a stick: el stick resultante es la rampa horizontal (nunca el stick físico crudo)
        let ts = adv_t(GyroTuning { flick: true, flick_time_ms: 100, stick_turn_dps: 360.0, mode: GyroMode::Stick, ..Default::default() });
        let mut st = TuningState::default();
        let mut xs = vec![];
        for i in 0..60 {
            let a = apply_motion(PadState { right: (0, 32767), ..Default::default() }, &ts, i * 10, &mut st, Some(&still), false);
            xs.push(a.state.right);
        }
        assert!(xs.iter().all(|r| *r == (0, 0))); // adelante: sin giro, y el stick de «delante» no se envía
        let mut deg = 0.0f32;
        for i in 60..200 {
            let a = apply_motion(PadState { right: (23170, 23170), ..Default::default() }, &ts, i * 10, &mut st, Some(&still), false);
            deg += a.state.right.0 as f32 / 32767.0 * 360.0 * 0.010;
            assert_eq!(a.state.right.1, 0);
        }
        assert!(deg > 40.0 && deg < 50.0, "{deg}"); // 45° (más el barrido desde 0° al engancharse el ángulo)
    }

    #[test]
    fn vista_previa_en_applied() {
        let t = adv_t(gmouse(GyroTuning::default()));
        let mut st = TuningState::default();
        let m = turning(-90.0);
        let mut last = None;
        for i in 0..40 { last = Some(apply_motion(PadState::default(), &t, i * 10, &mut st, Some(&m), true)); }
        let g = last.unwrap().gyro;
        assert!(g.active && g.gate_open && g.mouse_rate.0 > 100.0);
        // sin Cloak/giro apagado: informa de puerta y ratchet pero no de actividad
        let off = apply_motion(PadState::default(), &none(), 0, &mut TuningState::default(), Some(&m), true).gyro;
        assert!(!off.active && off.stick == (0, 0));
    }

    #[test]
    fn giro_clasico_no_cambia_con_los_ajustes_nuevos_en_su_valor_neutro() {
        // mismas entradas que el test clásico, con todos los campos nuevos explícitos en su valor neutro
        let g = GyroTuning {
            units: crate::settings::GyroUnits::Legacy, mode: GyroMode::Stick, deadzone: 0.0, ratchet_button: None, smooth_window_ms: 0, accel: 0.0, flick: false, ..Default::default()
        };
        let a = apply_motion(PadState { right: (1000, 0), ..Default::default() }, &Tuning { deadzone_right: 30, ..gyro_t(g) }, 0, &mut TuningState::default(), Some(&turning(-50.0)), false);
        assert_eq!(a.state.right.0, 16384);
    }
}
