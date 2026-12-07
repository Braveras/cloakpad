//! Lógica pura del asistente de prueba del giroscopio (`cloakpad-cli gyro-test`): sin consola, sin relojes
//! y sin mando. El tiempo entra como parámetro (segundos) para probarlo con señales sintéticas.
//!
//! Convención (la de `pad::Motion` y `gyro.rs`): x = derecha, y = delante (el «morro», lado de ZL/ZR),
//! z = arriba, con el mando plano y boca arriba. Giro con la regla de la mano derecha:
//! * girar a la izquierda (visto desde arriba, antihorario) = +z
//! * subir el morro = +x
//! * inclinar a la derecha (hundir el lado derecho) = +y
use crate::pad::{Motion, PadState};
use crate::settings::{GyroAxes, GyroMode, GyroTuning, Tuning};
use crate::switch::{GyroCalOutcome, GYRO_FULL_DPS};
use crate::tuning::{apply_motion, TuningState};
use std::collections::VecDeque;

/// Resultado de una prueba.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict { Pass, Warn, Fail }

impl Verdict {
    pub fn label(self) -> &'static str { match self { Verdict::Pass => "PASS", Verdict::Warn => "AVISO", Verdict::Fail => "FALLO" } }
    /// El peor de dos veredictos.
    pub fn worst(self, o: Verdict) -> Verdict { self.max(o) }
}

pub const AXIS_NAMES: [&str; 3] = ["x", "y", "z"];

/// Un movimiento que se pide al usuario.
#[derive(Clone, Copy, Debug)]
pub struct Movement {
    pub id: &'static str,
    pub name: &'static str,
    /// Eje del giroscopio esperado (0 = x, 1 = y, 2 = z) y signo esperado.
    pub axis: usize,
    pub sign: f32,
    pub degrees: f32,
}

pub const MOVEMENTS: [Movement; 6] = [
    Movement { id: "izq", name: "girar 90° a la izquierda: el morro (ZL/ZR) se va hacia TU izquierda, sin levantar el mando de la mesa", axis: 2, sign: 1.0, degrees: 90.0 },
    Movement { id: "der", name: "girar 90° a la derecha: el morro (ZL/ZR) se va hacia TU derecha, sin levantar el mando de la mesa", axis: 2, sign: -1.0, degrees: 90.0 },
    Movement { id: "sube", name: "subir el morro 90°", axis: 0, sign: 1.0, degrees: 90.0 },
    Movement { id: "baja", name: "bajar el morro 90°", axis: 0, sign: -1.0, degrees: 90.0 },
    Movement { id: "incd", name: "inclinar a la derecha 90°: el lado DERECHO baja hacia la mesa (el mando queda de canto sobre su lado derecho)", axis: 1, sign: 1.0, degrees: 90.0 },
    Movement { id: "incz", name: "inclinar a la izquierda 90°: el lado IZQUIERDO baja hacia la mesa (el mando queda de canto sobre su lado izquierdo)", axis: 1, sign: -1.0, degrees: 90.0 },
];

// ---------------------------------------------------------------------------------------------------------
// Integración de ángulo con detección automática de inicio y fin
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct SegmenterCfg {
    /// Velocidad (°/s, módulo) que da por empezado el movimiento.
    pub start_dps: f32,
    /// Por debajo de esta velocidad (histéresis) se cuenta como reposo.
    pub stop_dps: f32,
    /// Segundos seguidos en reposo que dan por terminado el movimiento.
    pub rest_s: f32,
    /// Duración máxima del movimiento (s).
    pub max_s: f32,
    /// Segundos anteriores al disparo que también se integran (el arranque suave queda por debajo del umbral).
    pub preroll_s: f32,
}

impl Default for SegmenterCfg {
    fn default() -> Self { Self { start_dps: 20.0, stop_dps: 8.0, rest_s: 0.6, max_s: 15.0, preroll_s: 0.3 } }
}

/// Un movimiento completo detectado: muestras `(t, giro °/s)` y su integral.
#[derive(Clone, Debug)]
pub struct Segment {
    pub samples: Vec<(f32, [f32; 3])>,
    /// Ángulo acumulado por eje (°), integral trapezoidal.
    pub angles: [f32; 3],
    pub duration_s: f32,
    pub peak_dps: f32,
    /// Terminó por el tiempo máximo y no por quedarse quieto.
    pub timed_out: bool,
}

#[derive(Clone, Debug)]
pub enum SegState {
    /// Esperando a que empiece el movimiento.
    Waiting,
    /// En movimiento: ángulo acumulado hasta ahora y segundos desde el inicio.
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

/// Integral trapezoidal del giro (°/s) en grados por eje. Los saltos de tiempo se limitan a 0,1 s.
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

    /// Alimenta una muestra (`t` en segundos, creciente; `gyro` en °/s con el sesgo ya restado).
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
// Diagnóstico de un giro
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finding {
    /// Eje, signo y magnitud correctos.
    Ok,
    /// Eje correcto pero con el signo contrario.
    WrongSign,
    /// Se movió otro eje (`found`) en lugar del esperado; `sign` = signo medido en ese eje.
    WrongAxis { found: usize, sign: f32 },
    /// Eje y signo correctos pero la magnitud no es la esperada.
    WrongScale,
    /// El eje esperado domina pero hubo mucho giro en los otros (movimiento torcido).
    Unclean,
    /// Ángulo total demasiado pequeño para concluir nada.
    TooLittle,
}

#[derive(Clone, Copy, Debug)]
pub struct Diagnosis {
    pub verdict: Verdict,
    pub finding: Finding,
    /// Ángulo medido en el eje esperado (°, con signo del sensor).
    pub measured_deg: f32,
    pub expected_deg: f32,
    /// |medido| / esperado en el eje esperado (o el dominante si es otro).
    pub ratio: f32,
    /// Factor por el que habría que multiplicar la escala del giro para que dé el ángulo esperado.
    pub scale_factor: Option<f32>,
    /// `GYRO_FULL_DPS` corregido (switch.rs) = actual × factor.
    pub suggested_full_dps: Option<f32>,
}

/// Tolerancia para dar por buena la magnitud.
pub const SCALE_TOL: f32 = 0.15;
/// Por encima de esta desviación la escala es un fallo, no un aviso (la mano no es tan imprecisa).
pub const SCALE_FAIL: f32 = 0.30;
/// Por debajo de esta fracción del ángulo pedido no se concluye nada.
pub const MIN_FRACTION: f32 = 0.25;
/// Giro en otros ejes (respecto al principal) a partir del cual el movimiento se considera torcido.
pub const CROSS_MAX: f32 = 0.35;

/// Diagnostica los ángulos acumulados `angles` (°) frente a lo esperado: eje `axis`, signo `sign`, `expected` grados.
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
    // Otro eje claramente dominante: ejes cambiados.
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

/// Factor de escala de consenso: la mediana de los factores si todos coinciden (dispersión < 15 %) y hay al
/// menos dos. `None` si no hay acuerdo (no se sugiere un valor global).
pub fn consensus_factor(factors: &[f32]) -> Option<f32> {
    if factors.len() < 2 { return None; }
    let mut v = factors.to_vec();
    v.sort_by(f32::total_cmp);
    let med = v[v.len() / 2];
    v.iter().all(|f| (f / med - 1.0).abs() <= 0.15).then_some(med)
}

// ---------------------------------------------------------------------------------------------------------
// Causa común cuando fallan todos los giros
// ---------------------------------------------------------------------------------------------------------

/// Pista sobre el origen de un error de escala constante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleHint { Half, Double, Other }

/// Una causa que explica a la vez todos los gestos medidos.
#[derive(Clone, Debug, PartialEq)]
pub enum Cause {
    /// Casi no hay señal en ningún gesto.
    NoSignal { max_deg: f32 },
    /// Un eje marca el mismo ángulo en todos los gestos (sesgo/deriva).
    Drift { axis: usize, mean_deg: f32 },
    /// Permutación de ejes: `map[eje real] = Some((eje por el que llega, signo))`; `None` = no observado.
    AxisMap { map: [Option<(usize, f32)>; 3] },
    /// Signo invertido en estos ejes (reales) en todos los gestos.
    Inverted { axes: Vec<usize> },
    /// Magnitud medida = `ratio` × esperada, igual en todos los gestos (`factor` = 1 / ratio).
    Scale { ratio: f32, factor: f32, hint: ScaleHint },
    /// Los gestos fallan de forma distinta: no hay una única causa.
    Mixed,
}

/// Busca una causa común a los gestos medidos: `obs` = (índice en `MOVEMENTS`, ángulos acumulados °).
/// Lo normal es llamarla solo cuando todos fallan (`common_cause_if_all_fail`).
pub fn common_cause(obs: &[(usize, [f32; 3])]) -> Vec<Cause> {
    let mut out = Vec::new();
    if obs.len() < 2 { return out; }
    let mut obs = obs.to_vec();
    let max_deg = obs.iter().map(|(_, a)| norm(a)).fold(0.0, f32::max);
    if max_deg < MIN_FRACTION * 90.0 { return vec![Cause::NoSignal { max_deg }]; }
    // Deriva: un eje con el mismo ángulo (y signo) en todos los gestos que NO deberían moverlo.
    for k in 0..3 {
        let others: Vec<f32> = obs.iter().filter(|(i, _)| MOVEMENTS[*i].axis != k).map(|o| o.1[k]).collect();
        if others.len() < 2 { continue; }
        let mean = others.iter().sum::<f32>() / others.len() as f32;
        if mean.abs() >= MIN_FRACTION * 90.0 && others.iter().all(|v| v * mean > 0.0 && (v - mean).abs() <= 0.35 * mean.abs()) {
            out.push(Cause::Drift { axis: k, mean_deg: mean });
            for o in obs.iter_mut() { o.1[k] -= mean; }
        }
    }
    // Eje por el que llegó cada gesto (y con qué signo relativo al esperado).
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

/// Causas comunes de los gestos que NO salen bien (al menos dos). Devuelve las causas y si fallaron todos los
/// gestos medidos (`true`) o solo una parte (`false`: el análisis se hace solo con los que fallan). `None` si
/// fallan menos de dos.
pub fn failure_causes(obs: &[(usize, [f32; 3])]) -> Option<(Vec<Cause>, bool)> {
    let failing: Vec<(usize, [f32; 3])> = obs.iter().copied().filter(|(i, a)| { let m = MOVEMENTS[*i]; diagnose(*a, m.axis, m.sign, m.degrees).verdict != Verdict::Pass }).collect();
    if failing.len() < 2 { return None; }
    Some((common_cause(&failing), failing.len() == obs.len()))
}

fn num(x: f32, dec: usize) -> String { format!("{x:.dec$}").replace('.', ",") }

/// Texto en español de una causa, con los números.
pub fn describe_cause(c: &Cause) -> String {
    let code = |f: &dyn Fn(usize) -> String| format!("[{}, {}, {}]", f(0), f(1), f(2));
    match c {
        Cause::NoSignal { max_deg } => format!("casi no se midió giro (como mucho {}° en total, esperado ≈90° por gesto): el mando no se movió, el giro no llega, o el ruido/sesgo domina la medida.", num(*max_deg, 1)),
        Cause::Drift { axis, mean_deg } => format!("el eje {} marca ≈{}° en TODOS los gestos, hagas lo que hagas: deriva/sesgo (calibración del reposo mala o mando no quieto al empezar; repite el paso 1).", AXIS_NAMES[*axis], num(*mean_deg, 0)),
        Cause::AxisMap { map } => {
            let parts: Vec<String> = (0..3).filter_map(|a| map[a].map(|(d, s)| format!("el eje real {} llega por {}{}", AXIS_NAMES[a], if s < 0.0 { "-" } else { "+" }, AXIS_NAMES[d]))).collect();
            let expr = code(&|a| match map[a] { Some((d, s)) => format!("{}v[{d}]", if s < 0.0 { "-" } else { "" }), None => format!("v[{a}]") });
            format!("ejes permutados en todos los gestos ({}). Mapeo exacto: en crates/cloakpad-core/src/switch.rs, aplicando sobre lo que llega ahora, imu_axes(v) debe devolver {expr}{}.", parts.join("; "), if map.iter().any(|m| m.is_none()) { " (el eje sin datos se deja como está: repite ese gesto para confirmarlo)" } else { "" })
        }
        Cause::Inverted { axes } => {
            let names: Vec<&str> = axes.iter().map(|&a| AXIS_NAMES[a]).collect();
            let expr = code(&|a| format!("{}v[{a}]", if axes.contains(&a) { "-" } else { "" }));
            format!("signo invertido en {} en todos los gestos{}. Aplicando sobre lo que llega ahora, imu_axes(v) debe devolver {expr}.", names.join(", "), if axes.len() == 3 { " (los tres ejes)" } else { "" })
        }
        Cause::Scale { ratio, factor, hint } => {
            let extra = match hint {
                ScaleHint::Half => " Ángulo ≈ esperado/2: sospecha de 3 muestras por informe mal promediadas o de un dt mal calculado (la mitad del real).",
                ScaleHint::Double => " Ángulo ≈ el doble: sospecha de un dt mal calculado (el doble del real) o de muestras del informe contadas dos veces.",
                ScaleHint::Other => "",
            };
            format!("relación constante: el ángulo medido es {}× el esperado en todos los gestos (factor de corrección ×{}); GYRO_FULL_DPS = {} en vez de {}.{extra} `cloakpad-cli gyro-analyze <csv> --dt-fijo 15` ayuda a separar escala de reloj.", num(*ratio, 2), num(*factor, 2), num(GYRO_FULL_DPS * factor, 0), num(GYRO_FULL_DPS, 0))
        }
        Cause::Mixed => "no hay una única causa común clara: cada gesto falla de forma distinta (mezcla de ejes, signos y/o escalas incoherentes). Mira los ángulos por gesto en la tabla.".into(),
    }
}

// ---------------------------------------------------------------------------------------------------------
// Reposo (paso 1) y gravedad (paso 4)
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

/// |a| aceptado como «1 g» (el Switch Pro real da 1,02).
pub const ACCEL_MAG_TOL: f32 = 0.08;

/// Juzga la medida con el mando quieto: resultado de la calibración del giro (como la app) y lecturas
/// posteriores (`gyro` = residuo tras restar el sesgo, `accel` en g).
pub fn judge_rest(cal: &GyroCalOutcome, gyro: &[[f32; 3]], accel: &[[f32; 3]]) -> RestReport {
    let (rm, rs) = crate::switch::mean_std(gyro);
    let (am, _) = crate::switch::mean_std(accel);
    let mag = norm(&am);
    let mut issues = Vec::new();
    let mut verdict = Verdict::Pass;
    let mut bias = None;
    match cal {
        GyroCalOutcome::Done { bias: b, .. } => bias = Some(*b),
        GyroCalOutcome::NoData { samples } => { verdict = Verdict::Fail; issues.push(format!("el mando no entregó datos de movimiento durante la calibración ({samples} informes)")); }
        GyroCalOutcome::Moved { .. } => { verdict = Verdict::Warn; issues.push("el mando se movió durante la calibración del sesgo (se conserva el anterior)".into()); }
    }
    if gyro.len() < 20 || accel.len() < 20 { verdict = Verdict::Fail; issues.push(format!("muy pocas lecturas del IMU ({})", gyro.len())); }
    else {
        if rs.iter().any(|s| *s > crate::switch::GYRO_REST_STD_MAX) { verdict = verdict.worst(Verdict::Warn); issues.push("el giro tiene demasiado ruido: ¿se movió el mando o se tocó la mesa?".into()); }
        if rm.iter().any(|b| b.abs() > 1.0) { verdict = verdict.worst(Verdict::Warn); issues.push("queda un sesgo residual > 1 °/s tras calibrar (el ángulo derivará)".into()); }
        if (mag - 1.0).abs() > ACCEL_MAG_TOL { verdict = verdict.worst(Verdict::Warn); issues.push(format!("|a| = {mag:.3} g se aleja de 1 g más de un {:.0} %: escala del acelerómetro dudosa", ACCEL_MAG_TOL * 100.0)); }
    }
    RestReport { verdict, bias, noise: rs, residual_bias: rm, accel_mean: am, accel_mag: mag, issues }
}

/// Una postura de reposo para el acelerómetro: hacia qué eje del mando apunta «arriba» (la gravedad medida
/// por el acelerómetro es +1 g en el eje que mira hacia arriba).
#[derive(Clone, Copy, Debug)]
pub struct Posture { pub id: &'static str, pub name: &'static str, pub axis: usize, pub sign: f32 }

pub const POSTURES: [Posture; 3] = [
    Posture { id: "plano", name: "plano sobre la mesa, boca arriba", axis: 2, sign: 1.0 },
    Posture { id: "canto", name: "de canto sobre su lado izquierdo (el lado derecho mira al techo)", axis: 0, sign: 1.0 },
    Posture { id: "morro", name: "de pie sobre su lado de abajo, con el morro hacia el techo", axis: 1, sign: 1.0 },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GravityFinding {
    Ok,
    WrongSign,
    WrongAxis { found: usize, sign: f32 },
    /// Postura torcida o mando en movimiento: la gravedad no cae limpia en un eje.
    Unclear,
}

#[derive(Clone, Copy, Debug)]
pub struct GravityDiagnosis { pub verdict: Verdict, pub finding: GravityFinding, pub mag: f32 }

/// Compara la aceleración media en reposo (g) con la postura pedida.
pub fn check_gravity(mean: [f32; 3], axis: usize, sign: f32) -> GravityDiagnosis {
    let mag = norm(&mean);
    let abs = [mean[0].abs(), mean[1].abs(), mean[2].abs()];
    let dom = (0..3).max_by(|&a, &b| abs[a].total_cmp(&abs[b])).unwrap_or(0);
    let mk = |verdict, finding| GravityDiagnosis { verdict, finding, mag };
    if mag < 0.3 { return mk(Verdict::Fail, GravityFinding::Unclear); }
    // «limpio» = el eje dominante concentra casi toda la gravedad.
    let clean = abs[dom] >= 0.85 * mag;
    if !clean { return mk(Verdict::Warn, GravityFinding::Unclear); }
    if dom != axis { return mk(Verdict::Fail, GravityFinding::WrongAxis { found: dom, sign: mean[dom].signum() }); }
    if mean[axis] * sign < 0.0 { return mk(Verdict::Fail, GravityFinding::WrongSign); }
    mk(if (mag - 1.0).abs() > ACCEL_MAG_TOL { Verdict::Warn } else { Verdict::Pass }, GravityFinding::Ok)
}

// ---------------------------------------------------------------------------------------------------------
// Salida: qué stick derecho produciría el movimiento con el pipeline real de la app
// ---------------------------------------------------------------------------------------------------------

/// Aportación del giro al stick derecho (`tuning::apply_motion`, ajustes por defecto del modo «stick derecho»
/// con los ejes `axes`) al reproducir las muestras del movimiento. Devuelve la muestra de mayor módulo.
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

/// Dirección esperada del stick `(x, y)` (signos −1/0/+1) para un movimiento y unos ejes. `(0, 0)` = el giro
/// de ese movimiento debe ignorarse en ese modo.
pub fn expected_stick(m: &Movement, axes: GyroAxes) -> (i8, i8) {
    match (m.axis, axes) {
        (2, GyroAxes::Turn) => (-(m.sign as i8), 0), // girar a la izquierda (z+) = mirar a la izquierda
        (1, GyroAxes::Tilt) => (m.sign as i8, 0),    // inclinar a la derecha (y+) = mirar a la derecha
        (0, _) => (0, m.sign as i8),                 // subir el morro (x+) = arriba
        _ => (0, 0),
    }
}

/// Umbral (de 32767) a partir del cual una salida cuenta como «hay respuesta».
pub const STICK_MIN: i32 = 3000;

/// Compara la salida simulada con la dirección esperada.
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

    /// Generador determinista de ruido (LCG) en [-1, 1].
    struct Rng(u32);
    impl Rng { fn next(&mut self) -> f32 { self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223); (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0 } }

    /// Señal sintética: `lead` s en reposo, un giro de `deg` grados sobre `axis` con perfil de velocidad en
    /// campana de `dur` s (con `gain` de escala, `bias` y `noise` °/s), y `tail` s de reposo. 15 ms por muestra.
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
    fn giro_limpio_da_90_grados() {
        let seg = run(&synth(2, 90.0, 1.2, 1.0, [0.0; 3], 0.0, 1)).expect("segmento");
        assert!((seg.angles[2] - 90.0).abs() < 3.0, "{:?}", seg.angles);
        assert!(seg.angles[0].abs() < 0.5 && seg.angles[1].abs() < 0.5);
        assert!(!seg.timed_out && seg.duration_s > 1.2);
        let d = diagnose(seg.angles, 2, 1.0, 90.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Pass, Finding::Ok));
    }

    #[test]
    fn giro_con_ruido_y_sesgo_pequeno_sigue_bien() {
        // sesgo residual de 0,4 °/s y ruido de 0,3 °/s: durante 1,5 s de reposo final aporta < 1°
        let seg = run(&synth(0, 90.0, 1.0, 1.0, [0.3, -0.4, 0.4], 0.3, 7)).expect("segmento");
        assert!((seg.angles[0] - 90.0).abs() < 4.0, "{:?}", seg.angles);
        assert_eq!(diagnose(seg.angles, 0, 1.0, 90.0).verdict, Verdict::Pass);
    }

    #[test]
    fn sin_movimiento_no_hay_segmento() {
        assert!(run(&synth(2, 0.0, 1.0, 1.0, [0.2, -0.1, 0.3], 0.1, 3)).is_none());
    }

    #[test]
    fn el_tiempo_maximo_corta_el_movimiento() {
        let mut s = Segmenter::new(SegmenterCfg { max_s: 2.0, ..Default::default() });
        let mut out = None;
        for i in 0..400 { if let SegState::Done(seg) = s.push(i as f32 * 0.015, [0.0, 0.0, 50.0]) { out = Some(seg); break; } }
        let seg = out.expect("debe cortar");
        assert!(seg.timed_out && seg.duration_s < 2.5, "{}", seg.duration_s);
    }

    #[test]
    fn una_pausa_corta_no_termina_el_movimiento() {
        // dos medios giros separados por 0,3 s de reposo (< 0,6 s): cuentan como un solo movimiento
        let half = |axis_dps: f32| synth(2, 45.0, 0.6, 1.0, [0.0; 3], 0.0, 1).into_iter().take_while(|(t, _)| *t <= 1.1).map(|(t, g)| (t, [g[0], g[1], g[2] * axis_dps])).collect::<Vec<_>>();
        let mut sig = half(1.0); // 0,5 s de reposo + 0,6 s de giro
        let t_end = sig.last().unwrap().0;
        // 0,3 s de reposo y segundo medio giro (la parte de reposo inicial de `half` se descarta)
        sig.extend(half(1.0).into_iter().filter(|(t, _)| *t > 0.5).map(|(t, g)| (t + t_end - 0.5 + 0.3, g)));
        let t_last = sig.last().unwrap().0;
        sig.extend((1..=80).map(|i| (t_last + i as f32 * 0.015, [0.0; 3]))); // cola en reposo
        let seg = run(&sig).expect("segmento");
        assert!((seg.angles[2] - 90.0).abs() < 5.0, "{:?}", seg.angles);
    }

    #[test]
    fn signo_invertido() {
        let seg = run(&synth(2, 90.0, 1.0, -1.0, [0.0; 3], 0.0, 1)).unwrap();
        let d = diagnose(seg.angles, 2, 1.0, 90.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Fail, Finding::WrongSign));
        assert!(d.measured_deg < -80.0);
    }

    #[test]
    fn eje_cambiado() {
        // pedimos giro en z (izquierda) y el sensor lo notifica en y
        let seg = run(&synth(1, 90.0, 1.0, 1.0, [0.0; 3], 0.0, 1)).unwrap();
        let d = diagnose(seg.angles, 2, 1.0, 90.0);
        assert_eq!(d.verdict, Verdict::Fail);
        assert!(matches!(d.finding, Finding::WrongAxis { found: 1, sign } if sign > 0.0), "{:?}", d.finding);
    }

    #[test]
    fn escalas_del_sensor_dan_el_factor_correcto() {
        // El código convierte con 0,0610 °/s por LSB. Si la escala real es `real`, el giro notificado sale
        // × (0,0610 / real) y el factor de corrección es real / 0,0610.
        for (real, verdict) in [(0.0610f32, Verdict::Pass), (0.0532, Verdict::Pass), (0.0700, Verdict::Pass), (0.1000, Verdict::Fail), (0.0300, Verdict::Fail)] {
            let gain = 0.0610 / real;
            let seg = run(&synth(2, 90.0, 1.2, gain, [0.0; 3], 0.05, 5)).unwrap();
            let d = diagnose(seg.angles, 2, 1.0, 90.0);
            let f = d.scale_factor.unwrap();
            assert!((f - real / 0.0610).abs() < 0.04 * f, "real {real}: factor {f}");
            let want = GYRO_FULL_DPS * real / 0.0610;
            assert!((d.suggested_full_dps.unwrap() - want).abs() < 0.04 * want, "real {real}");
            // 0,0532 y 0,0700 quedan en torno al borde de ±15 %: se admite Pass o Warn; los extremos son Fail
            if verdict == Verdict::Fail { assert_eq!(d.verdict, Verdict::Fail, "real {real}"); assert_eq!(d.finding, Finding::WrongScale); }
            else { assert_ne!(d.verdict, Verdict::Fail, "real {real}"); }
        }
    }

    #[test]
    fn escala_a_medias_es_aviso_no_fallo() {
        let d = diagnose([0.0, 0.0, 70.0], 2, 1.0, 90.0); // 78 %
        assert_eq!((d.verdict, d.finding), (Verdict::Warn, Finding::WrongScale));
        assert!((d.scale_factor.unwrap() - 90.0 / 70.0).abs() < 1e-4);
    }

    #[test]
    fn movimiento_torcido_y_demasiado_pequeno() {
        assert_eq!(diagnose([0.0, 40.0, 88.0], 2, 1.0, 90.0).finding, Finding::Unclean);
        let d = diagnose([1.0, 2.0, 5.0], 2, 1.0, 90.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Warn, Finding::TooLittle));
    }

    #[test]
    fn todos_los_movimientos_con_senal_correcta_pasan() {
        for m in MOVEMENTS {
            let seg = run(&synth(m.axis, 90.0 * m.sign, 1.1, 1.0, [0.0; 3], 0.1, 9)).unwrap();
            let d = diagnose(seg.angles, m.axis, m.sign, m.degrees);
            assert_eq!(d.verdict, Verdict::Pass, "{}: {:?}", m.id, seg.angles);
        }
    }

    #[test]
    fn consenso_de_escala() {
        assert!((consensus_factor(&[0.86, 0.88, 0.87]).unwrap() - 0.87).abs() < 0.02);
        assert!(consensus_factor(&[0.5, 1.0, 1.4]).is_none());
        assert!(consensus_factor(&[0.9]).is_none());
    }

    #[test]
    fn reposo_normal_y_con_movimiento() {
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
    fn gravedad_por_postura() {
        let ok = check_gravity([0.01, -0.02, 1.02], 2, 1.0);
        assert_eq!((ok.verdict, ok.finding), (Verdict::Pass, GravityFinding::Ok));
        // «de canto» pedido pero la gravedad sigue en z: no se cambió de postura
        let d = check_gravity([0.0, 0.0, 1.0], 0, 1.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Fail, GravityFinding::WrongAxis { found: 2, sign: 1.0 }));
        let d = check_gravity([-1.0, 0.0, 0.0], 0, 1.0);
        assert_eq!((d.verdict, d.finding), (Verdict::Fail, GravityFinding::WrongSign));
        assert_eq!(check_gravity([0.0, 0.6, 0.8], 1, 1.0).finding, GravityFinding::Unclear);
        assert_eq!(check_gravity([0.0, 1.3, 0.0], 1, 1.0).verdict, Verdict::Warn);
    }

    /// Verifica con el pipeline REAL de la app que lo que promete la documentación se cumple:
    /// girar a la izquierda → stick X negativo; morro arriba → Y positivo; inclinar a la derecha (modo
    /// «inclinar») → X positivo; en cada modo el giro del otro eje se ignora.
    #[test]
    fn la_salida_cumple_lo_documentado() {
        for axes in [GyroAxes::Turn, GyroAxes::Tilt] {
            for m in MOVEMENTS {
                let seg = run(&synth(m.axis, 90.0 * m.sign, 1.0, 1.0, [0.0; 3], 0.0, 2)).unwrap();
                let out = simulate_stick(&seg.samples, axes);
                let exp = expected_stick(&m, axes);
                assert_eq!(check_stick(out, exp), Verdict::Pass, "{axes:?} {}: {out:?} esperado {exp:?}", m.id);
            }
        }
        let izq = simulate_stick(&run(&synth(2, 90.0, 1.0, 1.0, [0.0; 3], 0.0, 2)).unwrap().samples, GyroAxes::Turn);
        assert!(izq.0 < -STICK_MIN as i16 && izq.1 == 0, "{izq:?}");
        let arriba = simulate_stick(&run(&synth(0, 90.0, 1.0, 1.0, [0.0; 3], 0.0, 2)).unwrap().samples, GyroAxes::Turn);
        assert!(arriba.1 > STICK_MIN as i16 && arriba.0 == 0, "{arriba:?}");
    }

    /// Ángulos de los 6 gestos con la señal sintética deformada por `f` (lo que haría un error del sensor).
    fn obs_with(f: impl Fn([f32; 3]) -> [f32; 3]) -> Vec<(usize, [f32; 3])> {
        MOVEMENTS.iter().enumerate().map(|(i, m)| {
            let sig = synth(m.axis, 90.0 * m.sign, 1.1, 1.0, [0.0; 3], 0.05, 11 + i as u32);
            let seg = run(&sig).unwrap();
            let bad: Vec<(f32, [f32; 3])> = seg.samples.iter().map(|(t, g)| (*t, f(*g))).collect();
            (i, integrate(&bad))
        }).collect()
    }

    #[test]
    fn causa_comun_sin_error_no_se_activa() {
        assert!(failure_causes(&obs_with(|g| g)).is_none());
    }

    #[test]
    fn causa_escala_la_mitad() {
        let obs = obs_with(|g| g.map(|v| v * 0.5));
        let (causes, all) = failure_causes(&obs).expect("fallan"); assert!(all);
        assert!(matches!(causes.as_slice(), [Cause::Scale { ratio, hint: ScaleHint::Half, .. }] if (*ratio - 0.5).abs() < 0.05), "{causes:?}");
        assert!(describe_cause(&causes[0]).contains("mitad"));
    }

    #[test]
    fn causa_escala_el_doble() {
        let (causes, _) = failure_causes(&obs_with(|g| g.map(|v| v * 2.0))).unwrap();
        assert!(matches!(causes.as_slice(), [Cause::Scale { ratio, hint: ScaleHint::Double, factor }] if (*ratio - 2.0).abs() < 0.2 && (*factor - 0.5).abs() < 0.05), "{causes:?}");
    }

    #[test]
    fn causa_ejes_x_z_cambiados() {
        // el eje y sigue bien: fallan solo 4 de 6 y se analizan esos
        let (causes, all) = failure_causes(&obs_with(|g| [g[2], g[1], g[0]])).unwrap();
        assert!(!all);
        match causes.as_slice() {
            [Cause::AxisMap { map }] => assert_eq!(*map, [Some((2, 1.0)), None, Some((0, 1.0))]),
            c => panic!("{c:?}"),
        }
        assert!(describe_cause(&causes[0]).contains("[v[2], v[1], v[0]]"));
    }

    #[test]
    fn causa_todos_invertidos() {
        let (causes, all) = failure_causes(&obs_with(|g| g.map(|v| -v))).unwrap();
        assert!(all);
        assert_eq!(causes, vec![Cause::Inverted { axes: vec![0, 1, 2] }]);
        assert!(describe_cause(&causes[0]).contains("[-v[0], -v[1], -v[2]]"));
    }

    #[test]
    fn causa_mezcla_permutacion_signo_y_escala() {
        // x<->z, z (real) invertido y todo a la mitad
        let (causes, all) = failure_causes(&obs_with(|g| [g[2] * 0.5, g[1] * 0.5, -g[0] * 0.5])).unwrap();
        assert!(all);
        assert!(causes.iter().any(|c| matches!(c, Cause::AxisMap { map } if map[0] == Some((2, -1.0)) && map[2] == Some((0, 1.0)) && map[1] == Some((1, 1.0)))), "{causes:?}");
        assert!(causes.iter().any(|c| matches!(c, Cause::Scale { hint: ScaleHint::Half, .. })), "{causes:?}");
    }

    #[test]
    fn causa_mezcla_incoherente() {
        // x a la mitad y z al doble: ninguna causa única
        let (causes, _) = failure_causes(&obs_with(|g| [g[0] * 0.5, g[1], g[2] * 2.0])).unwrap();
        assert!(causes.contains(&Cause::Mixed), "{causes:?}");
    }

    #[test]
    fn causa_sin_senal_y_deriva() {
        let (causes, _) = failure_causes(&obs_with(|g| g.map(|v| v * 0.02))).unwrap();
        assert!(matches!(causes.as_slice(), [Cause::NoSignal { .. }]), "{causes:?}");
        // señal correcta pero z marca +40° de más en todos los gestos: deriva en z (y nada más)
        let obs: Vec<(usize, [f32; 3])> = MOVEMENTS.iter().enumerate().map(|(i, m)| { let mut a = [0.0; 3]; a[m.axis] = 90.0 * m.sign; a[2] += 40.0; (i, a) }).collect();
        let causes = common_cause(&obs);
        assert!(matches!(causes.as_slice(), [Cause::Drift { axis: 2, mean_deg }] if (*mean_deg - 40.0).abs() < 1.0), "{causes:?}");
    }

    #[test]
    fn check_stick_detecta_inversion() {
        assert_eq!(check_stick((20000, 0), (-1, 0)), Verdict::Fail);
        assert_eq!(check_stick((-20000, 0), (-1, 0)), Verdict::Pass);
        assert_eq!(check_stick((100, 0), (-1, 0)), Verdict::Warn);
        assert_eq!(check_stick((0, 0), (0, 0)), Verdict::Pass);
    }
}
