//! `cloakpad-cli gyro-analyze <datos.csv> [--escala <dps_por_unidad>] [--dt-fijo <ms>]`: relee el CSV que deja
//! `gyro-test` y vuelve a calcular los ángulos de cada prueba y el diagnóstico, sin tener que repetir los
//! movimientos. Usa las funciones puras de `cloakpad_core::gyrotest`.
use cloakpad_core::gyrotest::*;
use cloakpad_core::switch::{mean_std, GYRO_FULL_DPS};

pub const USAGE: &str = "Uso: cloakpad-cli gyro-analyze <datos.csv> [--escala <dps_por_unidad>] [--dt-fijo <ms>]
  --escala E    recalcula los ángulos con otra escala del giro (°/s por unidad cruda; la usada en la prueba está en la
                cabecera del CSV, dps_por_unidad)
  --dt-fijo MS  intervalo nominal entre informes para el cálculo «sin reloj» (15 ms por defecto: 3 muestras de 5 ms)";

fn n(x: f32, dec: usize) -> String { format!("{x:.dec$}").replace('.', ",") }
fn ns(x: f32, dec: usize) -> String { format!("{x:+.dec$}").replace('.', ",") }

#[derive(Default)]
struct Test { step: u8, id: String, attempt: u32, t: Vec<f32>, gyro: Vec<[f32; 3]>, accel: Vec<[f32; 3]> }

#[derive(Default)]
struct Data { meta: Vec<(String, String)>, tests: Vec<Test> }

impl Data {
    fn meta_f(&self, key: &str) -> Option<f32> { self.meta.iter().find(|m| m.0 == key).and_then(|m| m.1.trim().parse().ok()) }
    fn meta_s(&self, key: &str) -> Option<&str> { self.meta.iter().find(|m| m.0 == key).map(|m| m.1.as_str()) }
}

fn parse_csv(text: &str) -> Result<Data, String> {
    let mut d = Data::default();
    for (ln, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("tipo,") { continue; }
        if let Some(rest) = line.strip_prefix("# ") {
            if let Some((k, v)) = rest.split_once('=') { if !k.starts_with("PRUEBA") { d.meta.push((k.trim().to_string(), v.to_string())); } }
            continue;
        }
        let f: Vec<&str> = line.split(',').collect();
        if f.first() != Some(&"M") { continue; }
        if f.len() < 15 { return Err(format!("línea {}: faltan columnas ({} de 20)", ln + 1, f.len())); }
        let num = |i: usize| f[i].parse::<f32>().map_err(|_| format!("línea {}: «{}» no es un número", ln + 1, f[i]));
        let (step, id, attempt) = (f[1].parse::<u8>().map_err(|_| format!("línea {}: paso inválido", ln + 1))?, f[2], f[3].parse::<u32>().unwrap_or(1));
        if !d.tests.last().is_some_and(|t| t.step == step && t.id == id && t.attempt == attempt) {
            d.tests.push(Test { step, id: id.to_string(), attempt, ..Default::default() });
        }
        let t = d.tests.last_mut().unwrap();
        t.t.push(num(4)? / 1000.0);
        t.gyro.push([num(5)?, num(6)?, num(7)?]);
        t.accel.push([num(11)?, num(12)?, num(13)?]);
    }
    Ok(d)
}

/// Segmenta con el mismo algoritmo que el asistente. Si el archivo se cortó en pleno movimiento, se cierra con
/// una cola de reposo sintética.
fn segment(samples: &[(f32, [f32; 3])], cfg: SegmenterCfg) -> Option<Segment> {
    let mut s = Segmenter::new(cfg);
    for (t, g) in samples { if let SegState::Done(seg) = s.push(*t, *g) { return Some(seg); } }
    let mut t = samples.last()?.0;
    for _ in 0..((cfg.rest_s / 0.015) as usize + 8) {
        t += 0.015;
        if let SegState::Done(seg) = s.push(t, [0.0; 3]) { return Some(seg); }
    }
    None
}

fn finding_text(m: &Movement, d: &Diagnosis) -> String {
    match d.finding {
        Finding::Ok => format!("{}° en {} ({} % de lo esperado)", ns(d.measured_deg, 0), AXIS_NAMES[m.axis], n(d.ratio * 100.0, 0)),
        Finding::WrongSign => format!("signo CONTRARIO en {} ({}°)", AXIS_NAMES[m.axis], ns(d.measured_deg, 0)),
        Finding::WrongAxis { found, sign } => format!("apareció en el eje {}{} en vez de {}", if sign < 0.0 { "-" } else { "+" }, AXIS_NAMES[found], AXIS_NAMES[m.axis]),
        Finding::WrongScale => format!("magnitud {} % de la esperada (factor ×{})", n(d.ratio * 100.0, 0), n(d.scale_factor.unwrap_or(1.0), 2)),
        Finding::Unclean => "eje y signo correctos pero con mucho giro en otros ejes".into(),
        Finding::TooLittle => "movimiento demasiado pequeño para concluir".into(),
    }
}

pub fn run(args: &[String]) -> i32 {
    let (mut path, mut escala, mut dt_fijo) = (None::<String>, None::<f32>, 15.0f32);
    let mut it = args.iter();
    let parse = |s: Option<&String>, name: &str| -> Result<f32, String> {
        s.ok_or_else(|| format!("{name} necesita un valor"))?.replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| format!("{name}: valor no válido"))
    };
    while let Some(a) = it.next() {
        let r = match a.as_str() {
            "--escala" => parse(it.next(), "--escala").map(|v| escala = Some(v)),
            "--dt-fijo" => parse(it.next(), "--dt-fijo").map(|v| dt_fijo = v),
            "-h" | "--help" | "--ayuda" => { println!("{USAGE}"); return 0; }
            x if !x.starts_with("--") && path.is_none() => { path = Some(x.to_string()); Ok(()) }
            x => Err(format!("opción desconocida: {x}")),
        };
        if let Err(e) = r { eprintln!("{e}\n{USAGE}"); return 2; }
    }
    let Some(path) = path else { eprintln!("{USAGE}"); return 2 };
    let text = match std::fs::read(&path) { Ok(b) => String::from_utf8_lossy(&b).into_owned(), Err(e) => { eprintln!("No se pudo leer «{path}»: {e}"); return 2 } };
    let data = match parse_csv(&text) { Ok(d) => d, Err(e) => { eprintln!("CSV no válido: {e}"); return 2 } };

    println!("Análisis de {path}");
    for k in ["fecha", "version", "mando", "vid_pid", "conexion", "ruta", "calibracion", "gyro_coef", "gyro_full_dps", "parametros"] {
        if let Some(v) = data.meta_s(k) { println!("   {k:<14} {v}"); }
    }
    let e0 = data.meta_f("dps_por_unidad").unwrap_or(GYRO_FULL_DPS / 15335.0);
    let factor = escala.map_or(1.0, |e| e / e0);
    match escala {
        Some(e) => println!("   Escala: recalculado con {} °/s por unidad (en la prueba: {}) = ×{}", n(e, 5), n(e0, 5), n(factor, 3)),
        None => println!("   Escala usada en la prueba: {} °/s por unidad (GYRO_FULL_DPS = {})", n(e0, 5), n(data.meta_f("gyro_full_dps").unwrap_or(GYRO_FULL_DPS), 0)),
    }
    println!("   Tasa nominal para el cálculo sin reloj: {} ms por informe", n(dt_fijo, 1));
    let cfg = SegmenterCfg { rest_s: data.meta_f("reposo_s").unwrap_or(0.6), max_s: data.meta_f("max_s").unwrap_or(15.0), ..Default::default() };
    println!("   {} pruebas, {} muestras en total.", data.tests.len(), data.tests.iter().map(|t| t.t.len()).sum::<usize>());

    let mut last_by_id: Vec<(usize, [f32; 3])> = Vec::new();
    for t in &data.tests {
        let tag = format!("[{}] paso {} intento {}", t.id, t.step, t.attempt);
        match t.step {
            2 | 3 => {
                let Some(mi) = MOVEMENTS.iter().position(|m| m.id == t.id) else { println!("\n{tag}: prueba desconocida"); continue };
                let m = MOVEMENTS[mi];
                println!("\n{tag}: {} informes; esperado {}{}° en {}", t.t.len(), if m.sign < 0.0 { "-" } else { "+" }, n(m.degrees, 0), AXIS_NAMES[m.axis]);
                let g: Vec<[f32; 3]> = t.gyro.iter().map(|v| v.map(|x| x * factor)).collect();
                let by_clock: Vec<(f32, [f32; 3])> = t.t.iter().copied().zip(g.iter().copied()).collect();
                let nominal: Vec<(f32, [f32; 3])> = g.iter().enumerate().map(|(i, v)| (i as f32 * dt_fijo / 1000.0, *v)).collect();
                let show = |label: &str, seg: Option<Segment>| -> Option<[f32; 3]> {
                    let Some(s) = seg else { println!("   {label}: no se detectó ningún movimiento (>20 °/s)"); return None };
                    let d = diagnose(s.angles, m.axis, m.sign, m.degrees);
                    let dt = if s.samples.len() > 1 { s.duration_s / (s.samples.len() - 1) as f32 * 1000.0 } else { 0.0 };
                    println!("   {label}: x {}°  y {}°  z {}°   (duración {} s, pico {} °/s, dt medio {} ms)  => [{}] {}",
                        ns(s.angles[0], 1), ns(s.angles[1], 1), ns(s.angles[2], 1), n(s.duration_s, 2), n(s.peak_dps, 0), n(dt, 1), d.verdict.label(), finding_text(&m, &d));
                    Some(s.angles)
                };
                let clock = show("reloj de los informes ", segment(&by_clock, cfg));
                show(&format!("tasa nominal {:>4} ms   ", n(dt_fijo, 1)), segment(&nominal, cfg));
                if let Some(a) = clock {
                    last_by_id.retain(|(i, _)| *i != mi);
                    last_by_id.push((mi, a));
                }
            }
            1 => {
                let (_, sd) = mean_std(&t.gyro);
                let (am, _) = mean_std(&t.accel);
                println!("\n{tag}: {} informes en reposo: ruido del giro x {} y {} z {} °/s; gravedad media x {} y {} z {} g, |a| = {} g",
                    t.t.len(), n(sd[0] * factor, 3), n(sd[1] * factor, 3), n(sd[2] * factor, 3), ns(am[0], 3), ns(am[1], 3), ns(am[2], 3), n((am[0] * am[0] + am[1] * am[1] + am[2] * am[2]).sqrt(), 3));
            }
            4 => {
                let Some(p) = POSTURES.iter().find(|p| p.id == t.id) else { continue };
                let (am, _) = mean_std(&t.accel);
                let d = check_gravity(am, p.axis, p.sign);
                println!("\n{tag}: {} informes; gravedad x {} y {} z {} g, |a| = {} g  => [{}] {:?}", t.t.len(), ns(am[0], 3), ns(am[1], 3), ns(am[2], 3), n(d.mag, 3), d.verdict.label(), d.finding);
            }
            _ => {}
        }
    }

    println!("\n== Diagnóstico ==");
    last_by_id.sort_by_key(|(i, _)| *i);
    match failure_causes(&last_by_id) {
        Some((causes, all)) => {
            println!(" Causa probable ({}):", if all { format!("fallaron los {} giros medidos", last_by_id.len()) } else { "solo se analizan los giros que fallaron".to_string() });
            if causes.is_empty() { println!("   Ninguna causa común reconocible: los fallos no siguen un patrón único."); }
            for c in &causes { println!("   * {}", describe_cause(c)); }
        }
        None if last_by_id.is_empty() => println!(" No hay giros medidos en el archivo."),
        None => println!(" Ningún patrón de fallo común: como mucho falla un giro (revisa el detalle de arriba)."),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_csv_y_agrupa_pruebas() {
        let csv = "# dps_por_unidad=0.061\n# reposo_s=0.6\ntipo,paso,prueba,intento,t_ms,gyro_x\n\
M,2,izq,1,0.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,0.00,,,,,\nM,2,izq,1,15.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,15.00,,,,,\n\
R,2,izq,1,,,,,,,,,,,,1.0,2.0,3.0,1.0,5.0\nM,2,izq,2,0.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,0.00,,,,,\n";
        let d = parse_csv(csv).unwrap();
        assert_eq!(d.tests.len(), 2);
        assert_eq!((d.tests[0].t.len(), d.tests[1].attempt), (2, 2));
        assert_eq!(d.meta_f("dps_por_unidad"), Some(0.061));
        assert!((d.tests[0].t[1] - 0.015).abs() < 1e-6);
    }
}
