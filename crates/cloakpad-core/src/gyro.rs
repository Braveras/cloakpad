//! Giroscopio como entrada de apuntado: lógica pura (sin relojes ni E/S) que convierte el movimiento del
//! mando (`pad::Motion`) en un empujón al stick derecho o en movimiento de ratón.
//!
//! El tiempo entra como parámetro (`now_ms`) y el estado mínimo (filtros, resto de píxeles, flick stick) vive en
//! [`GyroState`], propiedad de `tuning::TuningState`, así que es determinista y se prueba con muestras sintéticas.
//!
//! Convención de ejes de mirada (se reduce todo a dos velocidades en °/s):
//! * `h` > 0 = mirar a la derecha, `v` > 0 = mirar arriba.
//! * «Girar el mando» (`GyroAxes::Turn`): `h = -gz` (girar el mando a la izquierda, giro antihorario visto
//!   desde arriba, es +z) y `v = +gx` (subir el morro es +x).
//! * «Inclinar» (`GyroAxes::Tilt`): `h = +gy` (inclinar a la derecha, hundir el lado derecho, es +y) y `v = +gx`.
//!   Ejes del mando: x derecha, y delante, z arriba (ver `pad::Motion`); verificado con un Switch Pro real.
//!
//! # Unidades (`GyroUnits`)
//! Todo se reduce a tres números ([`Scale`]): `ratio` (grados del juego por grado de muñeca), `stick_dps` (°/s de
//! cámara con el stick al tope) y `px_per_deg` (píxeles de ratón por grado de cámara).
//! * `Legacy`: `ratio = sensitivity`, 100 °/s y 4 px/° (idéntico a las versiones anteriores).
//! * `Turn`: `ratio = 360 / turn_deg` («vuelta completa del juego = `turn_deg` grados de muñeca»); `stick_dps` y
//!   `px_per_deg = mouse_px_360 / 360` los da el usuario porque dependen del juego.
//! * `Real`: `ratio = real_world · sensitivity` (calibración «real world» + múltiplos).
//!
//! # Pipeline del giro
//! ejes + inversiones → zona muerta radial (°/s) → suavizado exponencial (antiguo) → suavizado por ventana corta
//! con anulación por velocidad → aceleración → `ratio` → salida (stick con tope radial, o píxeles).
//! Se pausa (y se reinician los filtros) con la puerta del botón cerrada o con el ratchet pulsado.
//!
//! # Flick stick (diseño)
//! Con `flick` activo el stick derecho FÍSICO deja de ser un stick de cámara (se consume) y pasa a fijar una dirección:
//! 1. Al cruzar `flick_threshold` se mide el ángulo `θ = atan2(x, y)` (0 = delante, + = derecha, −180..180°) y se
//!    programa un giro horizontal de `θ` grados de cámara con la curva suave `smoothstep` durante `flick_time_ms`.
//! 2. Mientras se mantiene, los cambios de ángulo del stick giran la vista (con suavizado `flick_smooth_ms`), y el
//!    giroscopio sigue actuando con normalidad (la muñeca rota la vista, también en vertical).
//! 3. Al soltar (por debajo de 0,9·umbral, histéresis) todo vuelve a la normalidad; un giro en curso termina.
//!
//! Salida **ratón**: exacta, `θ` grados = `θ · mouse_px_360 / 360` píxeles (hay que dar los píxeles por vuelta del juego).
//! Salida **stick**: es una APROXIMACIÓN. Un stick no manda ángulos sino una velocidad de cámara (`stick_turn_dps`
//! con el stick al tope), así que el giro se emula con una rampa de esa velocidad. Como la velocidad máxima está
//! limitada, la rampa se alarga hasta `1,5·|θ| / stick_turn_dps` si el giro no cabe en `flick_time_ms` (p. ej. 180°
//! con 180 °/s tarda ≈ 1,5 s). La precisión depende de que `stick_turn_dps` coincida con el juego (con aceleración de
//! cámara o zonas muertas propias del juego el ángulo no será exacto). Por eso el ratón es la salida recomendada.
use crate::pad::Motion;
use crate::settings::{GyroAxes, GyroGate, GyroMode, GyroTuning, GyroUnits};
use std::collections::VecDeque;

/// Constante de tiempo del suavizado exponencial al 100 %.
const SMOOTH_MAX_TAU_MS: f32 = 150.0;
/// Velocidad (°/s) que lleva el stick al tope con sensibilidad 1,0 en unidades `Legacy`.
const STICK_FULL_DPS: f32 = 100.0;
/// Píxeles por grado con sensibilidad 1,0 (modo ratón, unidades `Legacy`).
pub const MOUSE_PX_PER_DEG: f32 = 4.0;
/// El intervalo entre muestras se limita a este rango (ms): evita saltos tras una pausa o ráfagas de informes.
const DT_MIN_MS: u64 = 1;
const DT_MAX_MS: u64 = 40;
/// Constante de tiempo (ms) de la media móvil que alimenta el indicador de ratón de la vista previa.
const VIEW_TAU_MS: f32 = 80.0;

/// Estado del flick stick entre muestras.
#[derive(Clone, Debug, Default)]
struct Flick {
    /// ¿Está el stick por encima del umbral (mantenido)?
    down: bool,
    /// Último ángulo medido (°), también tras soltar (para la vista previa).
    angle: Option<f32>,
    /// Ángulo del stick en la muestra anterior (para el giro por barrido).
    prev_angle: f32,
    /// Giro inicial en curso: total (°), duración (ms), tiempo transcurrido y progreso ya emitido (0..1).
    active: bool,
    total: f32,
    dur_ms: f32,
    t_ms: f32,
    emitted: f32,
    /// Barrido pendiente de emitir (°).
    pend: f32,
    last_ms: Option<u64>,
    /// Intervalo (ms) de la última llamada.
    dt_ms: f32,
    /// Fracción de píxel pendiente (ratón).
    carry: f32,
    /// Salida a stick: grados que no cupieron en la velocidad máxima del stick y se emiten en las muestras siguientes.
    backlog: f32,
}

/// Estado entre muestras.
#[derive(Clone, Debug, Default)]
pub struct GyroState {
    smooth: [f32; 2],
    last_ms: Option<u64>,
    /// Fracción de píxel pendiente (modo ratón).
    carry: [f32; 2],
    /// Muestras recientes (t, h, v) para el suavizado por ventana.
    win: VecDeque<(u64, f32, f32)>,
    flick: Flick,
    view: [f32; 2],
    view_last: Option<u64>,
    info: GyroInfo,
}

impl GyroState {
    /// Último estado calculado, para la vista previa de la interfaz.
    pub fn info(&self) -> GyroInfo { self.info }
    /// Reinicia solo la parte del giro (filtros), no el flick stick.
    fn reset_gyro(&mut self) {
        self.smooth = [0.0; 2];
        self.last_ms = None;
        self.carry = [0.0; 2];
        self.win.clear();
    }
}

/// Lo que el giro aporta en esta muestra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GyroOut {
    /// Se SUMA al stick derecho (canónico: Y positivo = arriba).
    pub stick: (i16, i16),
    /// Movimiento relativo de ratón en píxeles (x a la derecha, y hacia abajo).
    pub mouse: (i32, i32),
    /// El stick derecho físico lo consume el flick stick: hay que ponerlo a cero antes de sumar `stick`.
    pub consume_right: bool,
}

/// Estado para la vista previa en vivo (no interviene en el cálculo).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GyroInfo {
    /// ¿Está el giroscopio actuando ahora (modo usable, puerta abierta y sin ratchet)?
    pub active: bool,
    /// Puerta del botón de activación abierta.
    pub gate_open: bool,
    /// Ratchet pulsado.
    pub ratchet: bool,
    /// Aportación total (giro + flick) al stick derecho.
    pub stick: (i16, i16),
    /// Velocidad de ratón resultante en píxeles/s (media móvil de ~80 ms).
    pub mouse_rate: (f32, f32),
    /// Flick stick: stick mantenido por encima del umbral.
    pub flick_down: bool,
    /// Flick stick: giro inicial en curso.
    pub flick_active: bool,
    /// Flick stick: último ángulo detectado (°, 0 = delante, + = derecha).
    pub flick_angle: Option<f32>,
}

/// Entradas de botones y stick de una muestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controls {
    /// Puerta del botón de activación abierta (ver [`gate_open`]).
    pub gate: bool,
    /// Botón de ratchet pulsado: pausa el giro.
    pub ratchet: bool,
    /// Stick derecho físico (ya con su forma, tras los intercambios): lo usa el flick stick.
    pub right: (i16, i16),
}

impl Default for Controls {
    fn default() -> Self { Self { gate: true, ratchet: false, right: (0, 0) } }
}

/// Factores de conversión de unidades (ver la cabecera del módulo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    /// Grados de cámara por grado de muñeca.
    pub ratio: f32,
    /// °/s de cámara con el stick al tope.
    pub stick_dps: f32,
    /// Píxeles de ratón por grado de cámara.
    pub px_per_deg: f32,
}

pub fn scale(g: &GyroTuning) -> Scale {
    match g.units {
        GyroUnits::Legacy => Scale { ratio: g.sensitivity, stick_dps: STICK_FULL_DPS, px_per_deg: MOUSE_PX_PER_DEG },
        GyroUnits::Turn => Scale { ratio: 360.0 / g.turn_deg.max(1.0), stick_dps: g.stick_turn_dps.max(1.0), px_per_deg: g.mouse_px_360 / 360.0 },
        GyroUnits::Real => Scale { ratio: g.real_world * g.sensitivity, stick_dps: g.stick_turn_dps.max(1.0), px_per_deg: g.mouse_px_360 / 360.0 },
    }
}

/// Ganancia de la aceleración por velocidad (≥ 1) para una velocidad de muñeca `speed` (°/s): sube con una curva
/// suave (`smoothstep`) de 1 a `1 + accel` al llegar a `accel_speed`.
pub fn accel_gain(g: &GyroTuning, speed: f32) -> f32 {
    if g.accel <= 0.0 { return 1.0; }
    let u = (speed / g.accel_speed.max(1.0)).clamp(0.0, 1.0);
    1.0 + g.accel * u * u * (3.0 - 2.0 * u)
}

/// ¿Está abierta la puerta del botón de activación? `pressed` = el botón configurado está pulsado
/// (sin botón configurado, siempre abierta).
pub fn gate_open(g: &GyroTuning, pressed: bool) -> bool {
    if g.button.is_none() { return true; }
    match g.gate { GyroGate::Hold => pressed, GyroGate::Disable => !pressed }
}

/// Velocidades de mirada `(h, v)` en °/s a partir del giro del mando, con las inversiones aplicadas.
pub fn look_rates(m: &Motion, axes: GyroAxes, invert_x: bool, invert_y: bool) -> (f32, f32) {
    let [gx, gy, gz] = m.gyro;
    let (mut h, mut v) = match axes { GyroAxes::Turn => (-gz, gx), GyroAxes::Tilt => (gy, gx) };
    if invert_x { h = -h; }
    if invert_y { v = -v; }
    (h, v)
}

/// Zona muerta radial con reescalado (sin salto en el borde).
fn dead(h: f32, v: f32, dz: f32) -> (f32, f32) {
    let mag = h.hypot(v);
    if mag <= dz || mag == 0.0 { return (0.0, 0.0); }
    let k = (mag - dz) / mag;
    (h * k, v * k)
}

/// Suma saturada de dos vectores de stick.
pub fn add_stick(a: (i16, i16), b: (i16, i16)) -> (i16, i16) {
    (a.0.saturating_add(b.0), a.1.saturating_add(b.1))
}

fn quant(c: f32) -> i16 { (c * 32767.0).round().clamp(-32767.0, 32767.0) as i16 }

/// Ángulo `(−180, 180]` equivalente.
fn wrap180(d: f32) -> f32 {
    let r = (d + 180.0).rem_euclid(360.0) - 180.0;
    if r == -180.0 { 180.0 } else { r }
}

/// Curva suave 0..1 del giro inicial del flick stick.
fn smoothstep(u: f32) -> f32 { let u = u.clamp(0.0, 1.0); u * u * (3.0 - 2.0 * u) }

/// Procesa una muestra de movimiento (sin ratchet ni flick stick: equivale a [`process_ex`] con un stick en reposo).
///
/// * `m`: movimiento nuevo (None = no hay muestra; no cambia nada y devuelve cero).
/// * `active`: ¿está abierta la puerta del botón de activación?
/// * `mouse_ok`: ¿puede esta plataforma (y este momento) mover el ratón?
pub fn process(m: Option<&Motion>, g: &GyroTuning, active: bool, mouse_ok: bool, now_ms: u64, st: &mut GyroState) -> GyroOut {
    process_ex(m, g, &Controls { gate: active, ..Controls::default() }, mouse_ok, now_ms, st)
}

/// Procesa una muestra con todas las entradas (puerta, ratchet y stick físico para el flick stick).
/// Con el giro desactivado o sin soporte (ratón en una plataforma sin ratón) todo el estado se reinicia.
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
    // flick stick (independiente de la puerta y del ratchet: depende del stick, no de la muñeca)
    let mut consume = false;
    let mut fpx = 0.0;
    if g.flick {
        consume = true;
        let deg = flick_step(g, &sc, c.right, now_ms, &mut st.flick);
        match g.mode {
            GyroMode::Mouse => { st.flick.carry += deg * sc.px_per_deg; fpx = st.flick.carry.trunc(); st.flick.carry -= fpx; }
            _ => {
                // stick: la rampa de velocidad (°/s de cámara) como desviación horizontal; lo que no cabe en el
                // stick al tope pasa a las muestras siguientes (con un tope, para que no se acumule sin fin)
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
    // vista previa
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

/// Giro de la muñeca → (stick normalizado, píxeles sin truncar).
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

    // suavizado por ventana corta: media de los últimos `smooth_window_ms`, que se desvanece a partir de
    // `smooth_threshold`/2 y desaparece por encima de `smooth_threshold` (los giros rápidos no sufren retardo)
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
            if first { return ((0.0, 0.0), (0.0, 0.0)); } // sin intervalo conocido no se integra
            let kp = k * sc.px_per_deg * dt;
            ((0.0, 0.0), (h * kp, -v * kp)) // pantalla: y hacia abajo
        }
        GyroMode::Off => ((0.0, 0.0), (0.0, 0.0)),
    }
}

/// Un paso del flick stick: devuelve los grados de cámara (horizontales, + = derecha) a emitir en este intervalo.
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
        // duración: la configurada; con salida a stick, nunca más corta de lo que permite el stick al tope
        // (el pico de la curva smoothstep es 1,5 veces la velocidad media)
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
        // barrido: el cambio de ángulo del stick gira la vista, suavizado con una constante de tiempo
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
    fn desactivado_no_aporta_nada() {
        assert_eq!(run(&mv(500.0, 500.0, 500.0), &gt(GyroMode::Off)), GyroOut::default());
    }

    #[test]
    fn reposo_da_neutro_exacto() {
        let g = GyroTuning { deadzone: 2.0, ..gt(GyroMode::Stick) };
        assert_eq!(run(&mv(0.4, -0.7, 1.1), &g), GyroOut::default());
    }

    #[test]
    fn stick_escala_y_sentidos() {
        let g = gt(GyroMode::Stick);
        // 50 °/s a la izquierda (z+) con sensibilidad 1 = media inclinación a la izquierda
        let o = run(&mv(0.0, 0.0, 50.0), &g);
        assert!((o.stick.0 as i32 + 16384).abs() <= 1 && o.stick.1 == 0, "{o:?}");
        // subir el morro (x+) = stick arriba
        let o = run(&mv(25.0, 0.0, 0.0), &g);
        assert!((o.stick.1 as i32 - 8192).abs() <= 1 && o.stick.0 == 0, "{o:?}");
        // doble sensibilidad, doble salida
        let o = run(&mv(25.0, 0.0, 0.0), &GyroTuning { sensitivity: 2.0, ..g });
        assert!((o.stick.1 as i32 - 16384).abs() <= 1);
    }

    #[test]
    fn inclinar_usa_alabeo() {
        let g = GyroTuning { axes: GyroAxes::Tilt, ..gt(GyroMode::Stick) };
        let o = run(&mv(0.0, 40.0, 90.0), &g); // el giro en z se ignora
        assert!(o.stick.0 > 0 && o.stick.1 == 0, "{o:?}");
    }

    #[test]
    fn inversiones() {
        let m = mv(30.0, 0.0, 30.0);
        let base = run(&m, &gt(GyroMode::Stick)).stick;
        let ix = run(&m, &GyroTuning { invert_x: true, ..gt(GyroMode::Stick) }).stick;
        let iy = run(&m, &GyroTuning { invert_y: true, ..gt(GyroMode::Stick) }).stick;
        assert_eq!(ix, (-base.0, base.1));
        assert_eq!(iy, (base.0, -base.1));
    }

    #[test]
    fn zona_muerta_reescala_sin_salto() {
        let g = GyroTuning { deadzone: 5.0, ..gt(GyroMode::Stick) };
        assert_eq!(run(&mv(4.9, 0.0, 0.0), &g).stick, (0, 0));
        let o = run(&mv(5.5, 0.0, 0.0), &g).stick; // justo por encima: casi cero, no un salto de 5 °/s
        assert!(o.1 > 0 && o.1 < 400, "{o:?}");
        let o = run(&mv(105.0, 0.0, 0.0), &g).stick; // 100 °/s netos = tope
        assert_eq!(o.1, 32767);
    }

    #[test]
    fn saturacion_y_tope_radial() {
        let o = run(&mv(1000.0, 0.0, -1000.0), &gt(GyroMode::Stick)).stick;
        assert!(o.0 > 0 && o.1 > 0); // satura sin desbordar
        let mag = ((o.0 as f32).powi(2) + (o.1 as f32).powi(2)).sqrt();
        assert!(mag <= 32768.0, "{mag}");
        let g = GyroTuning { limit: 50, ..gt(GyroMode::Stick) };
        let o = run(&mv(1000.0, 0.0, 0.0), &g).stick;
        assert!((o.1 as i32 - 16384).abs() <= 1, "{o:?}");
    }

    #[test]
    fn suma_saturada_al_stick() {
        assert_eq!(add_stick((30000, -30000), (5000, -5000)), (32767, -32768));
        assert_eq!(add_stick((100, 200), (-50, 25)), (50, 225));
    }

    #[test]
    fn suavizado_depende_del_tiempo_real() {
        let g = GyroTuning { smoothing: 100, ..gt(GyroMode::Stick) };
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, 0.0);
        let fast = mv(100.0, 0.0, 0.0);
        process(Some(&m), &g, true, true, 0, &mut st); // primera muestra: sin filtrar, parte de 0
        let a = process(Some(&fast), &g, true, true, 15, &mut st).stick.1;
        let b = process(Some(&fast), &g, true, true, 30, &mut st).stick.1;
        let c = process(Some(&fast), &g, true, true, 70, &mut st).stick.1; // dt = 40 ms: sube más
        assert!(0 < a && a < b && b < c && c < 32767, "{a} {b} {c}");
        // determinista: misma secuencia, mismo resultado
        let mut st2 = GyroState::default();
        process(Some(&m), &g, true, true, 0, &mut st2);
        assert_eq!(process(Some(&fast), &g, true, true, 15, &mut st2).stick.1, a);
        // sin suavizado, respuesta inmediata
        let g0 = gt(GyroMode::Stick);
        assert_eq!(process(Some(&fast), &g0, true, true, 15, &mut GyroState::default()).stick.1, 32767);
    }

    #[test]
    fn boton_de_activacion() {
        let mut g = gt(GyroMode::Stick);
        assert!(gate_open(&g, false) && gate_open(&g, true)); // sin botón: siempre
        g.button = Some("LB".into());
        g.gate = GyroGate::Hold;
        assert!(!gate_open(&g, false) && gate_open(&g, true));
        g.gate = GyroGate::Disable;
        assert!(gate_open(&g, false) && !gate_open(&g, true));
        // puerta cerrada: salida cero y el filtro se reinicia
        let mut st = GyroState::default();
        let fast = mv(100.0, 0.0, 0.0);
        let g = GyroTuning { smoothing: 100, ..gt(GyroMode::Stick) };
        process(Some(&fast), &g, true, true, 0, &mut st);
        process(Some(&fast), &g, true, true, 15, &mut st);
        assert_eq!(process(Some(&fast), &g, false, true, 30, &mut st), GyroOut::default());
        assert_eq!(st.smooth, [0.0, 0.0]);
    }

    #[test]
    fn raton_integra_con_resto_de_pixel() {
        let g = GyroTuning { sensitivity: 1.0, ..gt(GyroMode::Mouse) };
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -50.0); // girar a la derecha 50 °/s
        assert_eq!(process(Some(&m), &g, true, true, 0, &mut st), GyroOut::default()); // primera: sin intervalo
        // 50 °/s · 4 px/° · 10 ms = 2 px por muestra
        let mut tot = 0;
        for i in 1..=10 { let o = process(Some(&m), &g, true, true, i * 10, &mut st); assert_eq!(o.stick, (0, 0)); tot += o.mouse.0; assert_eq!(o.mouse.1, 0); }
        assert!((19..=20).contains(&tot), "{tot}"); // 20 px (±1 por redondeo de f32 en el resto)
        // 7 ms · 50 · 4 = 1,4 px: se acumula el resto
        let mut st = GyroState::default();
        process(Some(&m), &g, true, true, 0, &mut st);
        let xs: Vec<i32> = (1..=5).map(|i| process(Some(&m), &g, true, true, i * 7, &mut st).mouse.0).collect();
        let sum = xs.iter().sum::<i32>();
        assert!((6..=7).contains(&sum), "{xs:?}"); // 5·1,4 = 7 px, sin perder el resto
        // subir el morro = ratón hacia arriba (y negativa)
        let mut st = GyroState::default();
        process(Some(&mv(50.0, 0.0, 0.0)), &g, true, true, 0, &mut st);
        let o = process(Some(&mv(50.0, 0.0, 0.0)), &g, true, true, 10, &mut st).mouse;
        assert!(o.0 == 0 && (-2..=-1).contains(&o.1), "{o:?}");
    }

    #[test]
    fn raton_sin_soporte_no_hace_nada() {
        let o = process(Some(&mv(0.0, 0.0, 90.0)), &gt(GyroMode::Mouse), true, false, 10, &mut GyroState::default());
        assert_eq!(o, GyroOut::default());
    }

    #[test]
    fn intervalo_acotado_tras_una_pausa() {
        let g = gt(GyroMode::Mouse);
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -100.0);
        process(Some(&m), &g, true, true, 0, &mut st);
        // 5 s de pausa cuentan como 40 ms: 100 °/s · 4 px/° · 0,04 s = 16 px, no 2000
        assert!((15..=16).contains(&process(Some(&m), &g, true, true, 5000, &mut st).mouse.0));
    }

    #[test]
    fn sin_muestra_no_aporta() {
        let mut st = GyroState::default();
        assert_eq!(process(None, &gt(GyroMode::Stick), true, true, 10, &mut st), GyroOut::default());
    }

    // ───── giroscopio avanzado: unidades reales, ratchet, ventana, aceleración, flick stick ─────

    fn adv(mode: GyroMode) -> GyroTuning { GyroTuning { mode, deadzone: 0.0, ..Default::default() } } // unidades Turn (por defecto)
    fn ctl(right: (i16, i16)) -> Controls { Controls { right, ..Controls::default() } }

    /// Gira la muñeca `deg` grados a la derecha a `dps` °/s (muestras cada 10 ms) y suma lo que sale.
    /// Devuelve (suma de píxeles, suma de grados de stick = Σ stick·stick_dps·dt, tiempo final).
    fn wrist_turn(g: &GyroTuning, deg: f32, dps: f32) -> (f32, f32, u64) {
        let mut st = GyroState::default();
        let m = mv(0.0, 0.0, -dps);
        let (mut px, mut sdeg, mut t) = (0.0f32, 0.0f32, 0u64);
        let sc = scale(g);
        process(Some(&m), g, true, true, t, &mut st); // la primera muestra no integra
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
    fn sensibilidad_real_n_grados_de_muneca_son_una_vuelta_con_raton() {
        for (n, px360) in [(180.0f32, 8000.0f32), (90.0, 8000.0), (360.0, 12000.0), (45.0, 3000.0)] {
            let g = GyroTuning { turn_deg: n, mouse_px_360: px360, ..adv(GyroMode::Mouse) };
            let (px, _, _) = wrist_turn(&g, n, 90.0);
            assert!((px - px360).abs() <= px360 * 0.01 + 2.0, "N={n}: {px} px de {px360}");
            // la mitad de grados de muñeca = media vuelta del juego
            let (px, _, _) = wrist_turn(&g, n / 2.0, 90.0);
            assert!((px - px360 / 2.0).abs() <= px360 * 0.01 + 2.0, "N/2={n}: {px}");
        }
    }

    #[test]
    fn sensibilidad_real_n_grados_de_muneca_son_una_vuelta_con_stick() {
        // 180° de muñeca = 360° de cámara; con el stick a 180 °/s al tope, Σ stick·180·dt debe dar 360°
        let g = GyroTuning { turn_deg: 180.0, stick_turn_dps: 180.0, ..adv(GyroMode::Stick) };
        let (_, d, _) = wrist_turn(&g, 180.0, 45.0); // 45 °/s de muñeca = 90 °/s de cámara = medio stick
        assert!((d - 360.0).abs() < 4.0, "{d}");
        let g = GyroTuning { turn_deg: 90.0, stick_turn_dps: 360.0, ..adv(GyroMode::Stick) };
        let (_, d, _) = wrist_turn(&g, 90.0, 60.0);
        assert!((d - 360.0).abs() < 4.0, "{d}");
        // la dirección: girar el mando a la izquierda (+z) = stick a la izquierda
        let o = run(&mv(0.0, 0.0, 30.0), &g);
        assert!(o.stick.0 < 0 && o.stick.1 == 0);
    }

    #[test]
    fn calibracion_real_world_multiplica_por_la_sensibilidad() {
        // 1,0 = 1:1: girar 360° de muñeca = 360° de juego = px_360 píxeles
        let g = GyroTuning { units: GyroUnits::Real, real_world: 1.0, sensitivity: 1.0, mouse_px_360: 10000.0, ..adv(GyroMode::Mouse) };
        let (px, _, _) = wrist_turn(&g, 360.0, 180.0);
        assert!((px - 10000.0).abs() < 110.0, "{px}");
        // sensibilidad ×2 y calibración ×1,5 = ×3
        let g = GyroTuning { real_world: 1.5, sensitivity: 2.0, ..g };
        let (px, _, _) = wrist_turn(&g, 120.0, 120.0);
        assert!((px - 10000.0).abs() < 110.0, "{px}"); // 120°·3 = 360°
        assert!((scale(&g).ratio - 3.0).abs() < 1e-6);
    }

    #[test]
    fn unidades_antiguas_equivalen_a_su_conversion_a_turn() {
        for s in [0.5f32, 1.0, 2.5, 8.0] {
            let old = scale(&GyroTuning { units: GyroUnits::Legacy, sensitivity: s, ..Default::default() });
            let new = scale(&GyroTuning { units: GyroUnits::Turn, turn_deg: 360.0 / s, stick_turn_dps: 100.0, mouse_px_360: 1440.0, ..Default::default() });
            assert!((old.ratio - new.ratio).abs() < 1e-4 && (old.stick_dps - new.stick_dps).abs() < 1e-4 && (old.px_per_deg - new.px_per_deg).abs() < 1e-4, "{s}");
        }
    }

    #[test]
    fn ratchet_pausa_el_giro_y_al_soltar_no_hay_arrastre() {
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
        // con el ratchet pulsado el giro vale cero aunque se siga moviendo
        for _ in 0..10 { t += 10; assert_eq!(process_ex(Some(&m), &g, &rat, true, t, &mut st).stick, (0, 0)); }
        assert!(st.info().ratchet && !st.info().active);
        // al soltarlo, el filtro parte de cero y de la primera muestra (sin recuperar el valor anterior de golpe)
        t += 10;
        let after = process_ex(Some(&m), &g, &go, true, t, &mut st).stick.0;
        assert!(after > 0);
        // modo ratón: nada de píxeles ni resto pendiente durante el ratchet
        let gm = adv(GyroMode::Mouse);
        let mut st = GyroState::default();
        process_ex(Some(&m), &gm, &go, true, 0, &mut st);
        let mut tot = 0;
        for i in 1..=10 { tot += process_ex(Some(&m), &gm, &rat, true, i * 10, &mut st).mouse.0; }
        assert_eq!(tot, 0);
        // el ratchet manda sobre la puerta: con la puerta cerrada y ratchet tampoco hay salida
        assert_eq!(process_ex(Some(&m), &gm, &Controls { gate: false, ratchet: true, right: (0, 0) }, true, 200, &mut st).mouse, (0, 0));
    }

    #[test]
    fn suavizado_por_ventana_sin_latencia_en_giros_rapidos() {
        let mk = |thr: f32| GyroTuning { smooth_window_ms: 40, smooth_threshold: thr, ..adv(GyroMode::Stick) };
        let full_of = |g: &GyroTuning, dps: f32| quant(dps * scale(g).ratio / scale(g).stick_dps);
        // giro lento (10 °/s, por debajo de umbral/2): sube gradualmente
        let g = mk(60.0);
        let mut st = GyroState::default();
        let slow = mv(10.0, 0.0, 0.0);
        process(Some(&mv(0.0, 0.0, 0.0)), &g, true, true, 0, &mut st);
        let outs: Vec<i16> = (1..=6).map(|i| process(Some(&slow), &g, true, true, i * 10, &mut st).stick.1).collect();
        let full = full_of(&g, 10.0);
        assert!(outs[0] <= full / 2 && outs.windows(2).all(|w| w[0] <= w[1]), "{outs:?} (completo {full})");
        assert!((outs[5] as i32 - full as i32).abs() <= full as i32 / 4, "{outs:?}");
        // giro rápido (200 °/s, por encima del umbral): respuesta inmediata
        let mut st = GyroState::default();
        let fast = mv(200.0, 0.0, 0.0);
        process(Some(&mv(0.0, 0.0, 0.0)), &g, true, true, 0, &mut st);
        assert_eq!(process(Some(&fast), &g, true, true, 10, &mut st).stick.1, full_of(&g, 200.0));
        // sin ventana, respuesta inmediata
        let g0 = GyroTuning { smooth_window_ms: 0, ..g.clone() };
        assert_eq!(process(Some(&slow), &g0, true, true, 10, &mut GyroState::default()).stick.1, full);
        // umbral 0 = siempre suaviza, hasta con giros rápidos
        let g1 = mk(0.0);
        let mut st = GyroState::default();
        process(Some(&mv(0.0, 0.0, 0.0)), &g1, true, true, 0, &mut st);
        let f80 = mv(80.0, 0.0, 0.0);
        assert!(process(Some(&f80), &g1, true, true, 10, &mut st).stick.1 <= full_of(&g1, 80.0) / 2 + 1);
    }

    #[test]
    fn aceleracion_por_velocidad() {
        let g = GyroTuning { accel: 1.0, accel_speed: 40.0, ..adv(GyroMode::Stick) };
        assert_eq!(accel_gain(&GyroTuning { accel: 0.0, ..g.clone() }, 500.0), 1.0);
        assert_eq!(accel_gain(&g, 0.0), 1.0);
        assert!((accel_gain(&g, 20.0) - 1.5).abs() < 1e-5); // smoothstep(0,5) = 0,5
        assert!((accel_gain(&g, 40.0) - 2.0).abs() < 1e-5 && (accel_gain(&g, 900.0) - 2.0).abs() < 1e-5);
        // monótona
        let v: Vec<f32> = (0..=20).map(|i| accel_gain(&g, i as f32 * 3.0)).collect();
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
        // rápido = el doble que sin aceleración
        let base = GyroTuning { accel: 0.0, ..g.clone() };
        let (a, b) = (run(&mv(40.0, 0.0, 0.0), &g).stick.1, run(&mv(40.0, 0.0, 0.0), &base).stick.1);
        assert!((a as i32 - 2 * b as i32).abs() <= 2, "{a} {b}");
        assert_eq!(run(&mv(0.0, 0.0, 0.0), &g), GyroOut::default());
    }

    /// Ejecuta `steps` muestras de 10 ms con el stick físico `right` y movimiento `m`; devuelve la suma de píxeles,
    /// la de grados de stick y la última salida.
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
    /// Barrido del stick desde delante hasta `deg` grados a la derecha, a radio máximo, en pasos de 10°.
    fn sweep_to(g: &GyroTuning, st: &mut GyroState, t: &mut u64, deg: u32) -> i32 {
        let mut px = 0;
        for i in 1..=deg / 10 {
            let a = (i as f32 * 10.0).to_radians();
            px += feed(g, st, t, 1, ((a.sin() * 32767.0) as i16, (a.cos() * 32767.0) as i16), &still()).0;
        }
        px
    }

    #[test]
    fn flick_stick_raton_gira_el_angulo_con_curva_suave() {
        let g = GyroTuning { flick: true, flick_time_ms: 100, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) }; // 10 px por grado
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 3, (0, 0), &still());
        // stick a la derecha: giro de 90° = 900 px, repartidos en 100 ms
        let (px5, _, o) = feed(&g, &mut st, &mut t, 5, EDGE_R, &still());
        assert!(o.consume_right);
        let (px_rest, _, _) = feed(&g, &mut st, &mut t, 10, EDGE_R, &still());
        let total = px5 + px_rest;
        assert!((total - 900).abs() <= 2, "{total}");
        // curva suave: a mitad de tiempo ~mitad del giro
        assert!((px5 as f32 - 450.0).abs() < 150.0, "{px5}");
        // arranca despacio: menos del 20 % en el primer 30 %
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 1, (0, 0), &still());
        let (early, _, _) = feed(&g, &mut st, &mut t, 3, EDGE_R, &still());
        assert!(early > 0 && (early as f32) < 0.2 * 900.0, "{early}");
        // acabado el giro, mantenido y sin girar la muñeca: no sigue girando
        feed(&g, &mut st, &mut t, 20, EDGE_R, &still());
        assert_eq!(feed(&g, &mut st, &mut t, 20, EDGE_R, &still()).0, 0);
    }

    #[test]
    fn flick_stick_angulos_y_sentidos() {
        let g = GyroTuning { flick: true, flick_time_ms: 50, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) };
        let total = |right: (i16, i16)| {
            let (mut st, mut t) = (GyroState::default(), 0u64);
            feed(&g, &mut st, &mut t, 2, (0, 0), &still());
            let (a, _, _) = feed(&g, &mut st, &mut t, 20, right, &still());
            (a, st.info().flick_angle)
        };
        let (p, ang) = total(EDGE_R); assert!((p - 900).abs() <= 2 && (ang.unwrap() - 90.0).abs() < 0.1, "{p}");
        let (p, ang) = total((-32767, 0)); assert!((p + 900).abs() <= 2 && (ang.unwrap() + 90.0).abs() < 0.1, "{p}");
        let (p, _) = total(EDGE_UP); assert!(p.abs() <= 1, "{p}"); // hacia delante = sin giro
        let (p, ang) = total((0, -32767)); assert!((p.abs() - 1800).abs() <= 2 && (ang.unwrap().abs() - 180.0).abs() < 0.1, "{p}"); // atrás = media vuelta
        let (p, ang) = total((23170, 23170)); assert!((p - 450).abs() <= 2 && (ang.unwrap() - 45.0).abs() < 0.1, "{p}");
        // por debajo del umbral no hay flick
        let (p, ang) = total((20000, 0)); assert_eq!((p, ang), (0, None));
    }

    #[test]
    fn flick_stick_umbral_y_soltar_con_histeresis() {
        let g = GyroTuning { flick: true, flick_threshold: 80, flick_time_ms: 20, ..adv(GyroMode::Mouse) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 3, (26000, 0), &still()); // 79,3 %: no llega
        assert!(!st.info().flick_down);
        feed(&g, &mut st, &mut t, 3, (26500, 0), &still()); // 80,9 %: sí
        assert!(st.info().flick_down && st.info().flick_angle.is_some());
        feed(&g, &mut st, &mut t, 3, (25000, 0), &still()); // 76 %: aún dentro (histéresis 0,9·umbral = 72 %)
        assert!(st.info().flick_down);
        feed(&g, &mut st, &mut t, 3, (20000, 0), &still()); // 61 %: soltado
        assert!(!st.info().flick_down);
        // un segundo flick, en otra dirección, empieza de nuevo
        feed(&g, &mut st, &mut t, 3, (0, 0), &still());
        let (px, _, _) = feed(&g, &mut st, &mut t, 10, (-32767, 0), &still());
        assert!(px < 0);
    }

    #[test]
    fn flick_stick_la_muneca_sigue_rotando_la_vista_mientras_se_mantiene() {
        let g = GyroTuning { flick: true, flick_time_ms: 40, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 15, EDGE_UP, &still()); // adelante: sin giro inicial, queda mantenido
        assert!(st.info().flick_down);
        // girar la muñeca 36° a la derecha (turn_deg 180 → ratio 2 → 72°) = 720 px, con el stick mantenido
        let m = mv(0.0, 0.0, -60.0);
        let (px, _, _) = feed(&g, &mut st, &mut t, 60, EDGE_UP, &m); // 0,6 s · 60 °/s = 36°
        assert!((px - 720).abs() <= 12, "{px}");
        // soltar el stick: el giro sigue funcionando igual
        feed(&g, &mut st, &mut t, 5, (0, 0), &still());
        assert!(!st.info().flick_down);
        let (px, _, o) = feed(&g, &mut st, &mut t, 60, (0, 0), &m);
        assert!((px - 720).abs() <= 12, "{px}");
        assert!(o.consume_right); // el flick sigue activado: el stick físico no se envía
    }

    #[test]
    fn flick_stick_barrido_gira_con_el_cambio_de_angulo() {
        let g = GyroTuning { flick: true, flick_time_ms: 20, flick_smooth_ms: 0, mouse_px_360: 3600.0, ..adv(GyroMode::Mouse) };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        feed(&g, &mut st, &mut t, 10, EDGE_UP, &still());
        let px = sweep_to(&g, &mut st, &mut t, 90);
        assert!((px - 900).abs() <= 12, "{px}"); // 90° · 10 px/°
        // con suavizado el total acaba igual, pero repartido en el tiempo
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
    fn flick_stick_con_salida_a_stick_es_una_rampa_acotada() {
        // 90° con el stick al tope a 180 °/s: necesita ≥ 1,5·90/180 = 0,75 s aunque se pidan 100 ms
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
        assert!(peak > 20000, "{peak}"); // el pico llega casi al tope (justo lo que permite la rampa)
        // con una velocidad de cámara mayor, cabe en el tiempo pedido
        let g = GyroTuning { stick_turn_dps: 1800.0, ..g };
        let (mut st, mut t) = (GyroState::default(), 0u64);
        feed(&g, &mut st, &mut t, 2, (0, 0), &still());
        let (_, d, _) = feed(&g, &mut st, &mut t, 14, EDGE_R, &still());
        assert!((d - 90.0).abs() < 3.0, "{d}");
    }

    #[test]
    fn flick_desactivado_no_consume_el_stick() {
        let g = adv(GyroMode::Mouse);
        let (mut st, mut t) = (GyroState::default(), 0u64);
        let (px, _, o) = feed(&g, &mut st, &mut t, 10, EDGE_R, &still());
        assert!(!o.consume_right && px == 0 && st.info().flick_angle.is_none());
        // modo del giro apagado: tampoco, aunque flick esté marcado
        let off = GyroTuning { flick: true, ..adv(GyroMode::Off) };
        assert!(!process_ex(Some(&still()), &off, &ctl(EDGE_R), true, 10, &mut GyroState::default()).consume_right);
    }

    #[test]
    fn vista_previa_refleja_puerta_ratchet_y_raton() {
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
