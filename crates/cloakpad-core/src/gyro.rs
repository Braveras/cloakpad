//! Giroscopio como entrada de apuntado: lógica pura (sin relojes ni E/S) que convierte el movimiento del
//! mando (`pad::Motion`) en un empujón al stick derecho o en movimiento de ratón.
//!
//! El tiempo entra como parámetro (`now_ms`) y el estado mínimo (filtro, resto de píxeles) vive en
//! [`GyroState`], propiedad de `tuning::TuningState`, así que es determinista y se prueba con muestras sintéticas.
//!
//! Convención de ejes de mirada (se reduce todo a dos velocidades en °/s):
//! * `h` > 0 = mirar a la derecha, `v` > 0 = mirar arriba.
//! * «Girar el mando» (`GyroAxes::Turn`): `h = -gz` (girar el mando a la izquierda, giro antihorario visto
//!   desde arriba, es +z) y `v = +gx` (subir el morro es +x).
//! * «Inclinar» (`GyroAxes::Tilt`): `h = +gy` (inclinar a la derecha, hundir el lado derecho, es +y) y `v = +gx`.
//!   Ejes del mando: x derecha, y delante, z arriba (ver `pad::Motion`); si en algún mando el sentido sale
//!   al revés, las casillas de inversión de la interfaz lo corrigen sin tocar esto.
use crate::pad::Motion;
use crate::settings::{GyroAxes, GyroGate, GyroMode, GyroTuning};

/// Constante de tiempo del suavizado al 100 %.
const SMOOTH_MAX_TAU_MS: f32 = 150.0;
/// Velocidad (°/s) que lleva el stick al tope con sensibilidad 1,0.
const STICK_FULL_DPS: f32 = 100.0;
/// Píxeles por grado con sensibilidad 1,0 (modo ratón).
pub const MOUSE_PX_PER_DEG: f32 = 4.0;
/// El intervalo entre muestras se limita a este rango (ms): evita saltos tras una pausa o ráfagas de informes.
const DT_MIN_MS: u64 = 1;
const DT_MAX_MS: u64 = 40;

/// Estado entre muestras.
#[derive(Clone, Debug, Default)]
pub struct GyroState {
    smooth: [f32; 2],
    last_ms: Option<u64>,
    /// Fracción de píxel pendiente (modo ratón).
    carry: [f32; 2],
}

/// Lo que el giro aporta en esta muestra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GyroOut {
    /// Se SUMA al stick derecho (canónico: Y positivo = arriba).
    pub stick: (i16, i16),
    /// Movimiento relativo de ratón en píxeles (x a la derecha, y hacia abajo).
    pub mouse: (i32, i32),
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

/// Procesa una muestra de movimiento.
///
/// * `m`: movimiento nuevo (None = no hay muestra; no cambia nada y devuelve cero).
/// * `active`: ¿está abierta la puerta del botón de activación?
/// * `mouse_ok`: ¿puede esta plataforma (y este momento) mover el ratón?
///
/// Orden: ejes + inversiones → zona muerta (°/s) → suavizado (exponencial según el intervalo real) →
/// sensibilidad → tope radial. Con el giro desactivado, la puerta cerrada o sin soporte, el estado se reinicia
/// (al reabrir no hay arrastre del movimiento anterior).
pub fn process(m: Option<&Motion>, g: &GyroTuning, active: bool, mouse_ok: bool, now_ms: u64, st: &mut GyroState) -> GyroOut {
    let usable = match g.mode { GyroMode::Off => false, GyroMode::Stick => true, GyroMode::Mouse => mouse_ok };
    if !usable || !active {
        *st = GyroState::default();
        return GyroOut::default();
    }
    let Some(m) = m else { return GyroOut::default() };
    let first = st.last_ms.is_none();
    let dt_ms = st.last_ms.map_or(DT_MIN_MS, |l| now_ms.saturating_sub(l).clamp(DT_MIN_MS, DT_MAX_MS));
    st.last_ms = Some(now_ms);
    let dt = dt_ms as f32 / 1000.0;

    let (h, v) = look_rates(m, g.axes, g.invert_x, g.invert_y);
    let (h, v) = dead(h, v, g.deadzone);
    let tau = g.smoothing.min(100) as f32 / 100.0 * SMOOTH_MAX_TAU_MS;
    let alpha = if tau <= 0.0 || first { 1.0 } else { 1.0 - (-(dt_ms as f32) / tau).exp() };
    st.smooth[0] += alpha * (h - st.smooth[0]);
    st.smooth[1] += alpha * (v - st.smooth[1]);
    let (h, v) = (st.smooth[0], st.smooth[1]);

    match g.mode {
        GyroMode::Stick => {
            let k = g.sensitivity / STICK_FULL_DPS;
            let (mut x, mut y) = (h * k, v * k);
            let limit = g.limit.clamp(10, 100) as f32 / 100.0;
            let mag = x.hypot(y);
            if mag > limit { let s = limit / mag; x *= s; y *= s; }
            let q = |c: f32| (c * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
            GyroOut { stick: (q(x), q(y)), mouse: (0, 0) }
        }
        GyroMode::Mouse => {
            if first { return GyroOut::default(); } // sin intervalo conocido no se integra
            let k = g.sensitivity * MOUSE_PX_PER_DEG * dt;
            st.carry[0] += h * k;
            st.carry[1] += -v * k; // pantalla: y hacia abajo
            let (dx, dy) = (st.carry[0].trunc(), st.carry[1].trunc());
            st.carry[0] -= dx;
            st.carry[1] -= dy;
            GyroOut { stick: (0, 0), mouse: (dx as i32, dy as i32) }
        }
        GyroMode::Off => GyroOut::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gt(mode: GyroMode) -> GyroTuning {
        GyroTuning { mode, deadzone: 0.0, sensitivity: 1.0, ..Default::default() }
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
}
