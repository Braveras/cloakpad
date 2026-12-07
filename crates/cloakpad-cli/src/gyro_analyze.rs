//! `cloakpad-cli gyro-analyze <data.csv> [--scale <dps_per_unit>] [--fixed-dt <ms>]`: re-reads the CSV left by
//! `gyro-test` and recomputes the angles of each test and the diagnosis, without having to repeat the
//! movements. Uses the pure functions of `cloakpad_core::gyrotest`.
//! CSV files written by older versions (Spanish column header, metadata keys and test ids) are still readable:
//! `legacy_key` / `legacy_id` translate them on read.
use cloakpad_core::gyrotest::*;
use cloakpad_core::switch::{mean_std, GYRO_FULL_DPS};

pub const USAGE: &str = "Usage: cloakpad-cli gyro-analyze <data.csv> [--scale <dps_per_unit>] [--fixed-dt <ms>]
  --scale S     recomputes the angles with another gyro scale (deg/s per raw unit; the one used in the test is in the
                CSV header, dps_per_unit)
  --fixed-dt MS nominal interval between reports for the \"no clock\" computation (15 ms by default: 3 samples of 5 ms)";

fn n(x: f32, dec: usize) -> String { format!("{x:.dec$}") }
fn ns(x: f32, dec: usize) -> String { format!("{x:+.dec$}") }

/// Metadata key used by old (Spanish) CSV files -> current key.
fn legacy_key(k: &str) -> &str {
    match k {
        "calibracion" => "calibration", "conexion" => "connection", "dps_por_unidad" => "dps_per_unit", "fecha" => "date",
        "formato" => "format", "gyro_origen" => "gyro_origin", "mando" => "controller", "parametros" => "params",
        "reposo_s" => "rest_s", "ruta" => "path", "sesgo_dps" => "bias_dps",
        other => other,
    }
}

/// Test id used by old (Spanish) CSV files -> current id.
fn legacy_id(id: &str) -> &str {
    match id {
        "izq" => "left", "der" => "right", "sube" => "up", "baja" => "down", "plano" => "flat", "canto" => "edge", "morro" => "nose", "reposo" => "rest",
        other => other,
    }
}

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
        if line.is_empty() || line.starts_with("tipo,") || line.starts_with("type,") { continue; }
        if let Some(rest) = line.strip_prefix("# ") {
            if let Some((k, v)) = rest.split_once('=') { if !k.starts_with("PRUEBA") && !k.starts_with("TEST") { d.meta.push((legacy_key(k.trim()).to_string(), v.to_string())); } }
            continue;
        }
        let f: Vec<&str> = line.split(',').collect();
        if f.first() != Some(&"M") { continue; }
        if f.len() < 15 { return Err(format!("line {}: missing columns ({} of 20)", ln + 1, f.len())); }
        let num = |i: usize| f[i].parse::<f32>().map_err(|_| format!("line {}: \"{}\" is not a number", ln + 1, f[i]));
        let (step, id, attempt) = (f[1].parse::<u8>().map_err(|_| format!("line {}: invalid step", ln + 1))?, legacy_id(f[2]), f[3].parse::<u32>().unwrap_or(1));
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

/// Segments with the same algorithm as the wizard. If the file was cut mid-movement, it is closed with
/// a synthetic rest tail.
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
        Finding::Ok => format!("{}° on {} ({} % of expected)", ns(d.measured_deg, 0), AXIS_NAMES[m.axis], n(d.ratio * 100.0, 0)),
        Finding::WrongSign => format!("OPPOSITE sign on {} ({}°)", AXIS_NAMES[m.axis], ns(d.measured_deg, 0)),
        Finding::WrongAxis { found, sign } => format!("appeared on axis {}{} instead of {}", if sign < 0.0 { "-" } else { "+" }, AXIS_NAMES[found], AXIS_NAMES[m.axis]),
        Finding::WrongScale => format!("magnitude {} % of expected (factor x{})", n(d.ratio * 100.0, 0), n(d.scale_factor.unwrap_or(1.0), 2)),
        Finding::Unclean => "correct axis and sign but with a lot of rotation on other axes".into(),
        Finding::TooLittle => "movement too small to conclude".into(),
    }
}

pub fn run(args: &[String]) -> i32 {
    let (mut path, mut scale, mut fixed_dt) = (None::<String>, None::<f32>, 15.0f32);
    let mut it = args.iter();
    let parse = |s: Option<&String>, name: &str| -> Result<f32, String> {
        s.ok_or_else(|| format!("{name} needs a value"))?.replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| format!("{name}: invalid value"))
    };
    while let Some(a) = it.next() {
        let r = match a.as_str() {
            "--scale" => parse(it.next(), "--scale").map(|v| scale = Some(v)),
            "--fixed-dt" => parse(it.next(), "--fixed-dt").map(|v| fixed_dt = v),
            "-h" | "--help" => { println!("{USAGE}"); return 0; }
            x if !x.starts_with("--") && path.is_none() => { path = Some(x.to_string()); Ok(()) }
            x => Err(format!("unknown option: {x}")),
        };
        if let Err(e) = r { eprintln!("{e}\n{USAGE}"); return 2; }
    }
    let Some(path) = path else { eprintln!("{USAGE}"); return 2 };
    let text = match std::fs::read(&path) { Ok(b) => String::from_utf8_lossy(&b).into_owned(), Err(e) => { eprintln!("Could not read \"{path}\": {e}"); return 2 } };
    let data = match parse_csv(&text) { Ok(d) => d, Err(e) => { eprintln!("Invalid CSV: {e}"); return 2 } };

    println!("Analysis of {path}");
    for k in ["date", "version", "controller", "vid_pid", "connection", "path", "calibration", "gyro_coef", "gyro_full_dps", "params"] {
        if let Some(v) = data.meta_s(k) { println!("   {k:<14} {v}"); }
    }
    let e0 = data.meta_f("dps_per_unit").unwrap_or(GYRO_FULL_DPS / 15335.0);
    let factor = scale.map_or(1.0, |e| e / e0);
    match scale {
        Some(e) => println!("   Scale: recomputed with {} deg/s per unit (in the test: {}) = x{}", n(e, 5), n(e0, 5), n(factor, 3)),
        None => println!("   Scale used in the test: {} deg/s per unit (GYRO_FULL_DPS = {})", n(e0, 5), n(data.meta_f("gyro_full_dps").unwrap_or(GYRO_FULL_DPS), 0)),
    }
    println!("   Nominal rate for the no-clock computation: {} ms per report", n(fixed_dt, 1));
    let cfg = SegmenterCfg { rest_s: data.meta_f("rest_s").unwrap_or(0.6), max_s: data.meta_f("max_s").unwrap_or(15.0), ..Default::default() };
    println!("   {} tests, {} samples in total.", data.tests.len(), data.tests.iter().map(|t| t.t.len()).sum::<usize>());

    let mut last_by_id: Vec<(usize, [f32; 3])> = Vec::new();
    for t in &data.tests {
        let tag = format!("[{}] step {} attempt {}", t.id, t.step, t.attempt);
        match t.step {
            2 | 3 => {
                let Some(mi) = MOVEMENTS.iter().position(|m| m.id == t.id) else { println!("\n{tag}: unknown test"); continue };
                let m = MOVEMENTS[mi];
                println!("\n{tag}: {} reports; expected {}{}° on {}", t.t.len(), if m.sign < 0.0 { "-" } else { "+" }, n(m.degrees, 0), AXIS_NAMES[m.axis]);
                let g: Vec<[f32; 3]> = t.gyro.iter().map(|v| v.map(|x| x * factor)).collect();
                let by_clock: Vec<(f32, [f32; 3])> = t.t.iter().copied().zip(g.iter().copied()).collect();
                let nominal: Vec<(f32, [f32; 3])> = g.iter().enumerate().map(|(i, v)| (i as f32 * fixed_dt / 1000.0, *v)).collect();
                let show = |label: &str, seg: Option<Segment>| -> Option<[f32; 3]> {
                    let Some(s) = seg else { println!("   {label}: no movement detected (>20 deg/s)"); return None };
                    let d = diagnose(s.angles, m.axis, m.sign, m.degrees);
                    let dt = if s.samples.len() > 1 { s.duration_s / (s.samples.len() - 1) as f32 * 1000.0 } else { 0.0 };
                    println!("   {label}: x {}°  y {}°  z {}°   (duration {} s, peak {} deg/s, mean dt {} ms)  => [{}] {}",
                        ns(s.angles[0], 1), ns(s.angles[1], 1), ns(s.angles[2], 1), n(s.duration_s, 2), n(s.peak_dps, 0), n(dt, 1), d.verdict.label(), finding_text(&m, &d));
                    Some(s.angles)
                };
                let clock = show("report clock         ", segment(&by_clock, cfg));
                show(&format!("nominal rate {:>4} ms ", n(fixed_dt, 1)), segment(&nominal, cfg));
                if let Some(a) = clock {
                    last_by_id.retain(|(i, _)| *i != mi);
                    last_by_id.push((mi, a));
                }
            }
            1 => {
                let (_, sd) = mean_std(&t.gyro);
                let (am, _) = mean_std(&t.accel);
                println!("\n{tag}: {} reports at rest: gyro noise x {} y {} z {} deg/s; mean gravity x {} y {} z {} g, |a| = {} g",
                    t.t.len(), n(sd[0] * factor, 3), n(sd[1] * factor, 3), n(sd[2] * factor, 3), ns(am[0], 3), ns(am[1], 3), ns(am[2], 3), n((am[0] * am[0] + am[1] * am[1] + am[2] * am[2]).sqrt(), 3));
            }
            4 => {
                let Some(p) = POSTURES.iter().find(|p| p.id == t.id) else { continue };
                let (am, _) = mean_std(&t.accel);
                let d = check_gravity(am, p.axis, p.sign);
                println!("\n{tag}: {} reports; gravity x {} y {} z {} g, |a| = {} g  => [{}] {:?}", t.t.len(), ns(am[0], 3), ns(am[1], 3), ns(am[2], 3), n(d.mag, 3), d.verdict.label(), d.finding);
            }
            _ => {}
        }
    }

    println!("\n== Diagnosis ==");
    last_by_id.sort_by_key(|(i, _)| *i);
    match failure_causes(&last_by_id) {
        Some((causes, all)) => {
            println!(" Probable cause ({}):", if all { format!("all {} measured rotations failed", last_by_id.len()) } else { "only the rotations that failed are analysed".to_string() });
            if causes.is_empty() { println!("   No recognisable common cause: the failures do not follow a single pattern."); }
            for c in &causes { println!("   * {}", describe_cause(c)); }
        }
        None if last_by_id.is_empty() => println!(" No measured rotations in the file."),
        None => println!(" No common failure pattern: at most one rotation fails (see the detail above)."),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_csv_and_groups_tests() {
        let csv = "# dps_per_unit=0.061\n# rest_s=0.6\ntype,step,test,attempt,t_ms,gyro_x\n\
M,2,left,1,0.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,0.00,,,,,\nM,2,left,1,15.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,15.00,,,,,\n\
R,2,left,1,,,,,,,,,,,,1.0,2.0,3.0,1.0,5.0\nM,2,left,2,0.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,0.00,,,,,\n";
        let d = parse_csv(csv).unwrap();
        assert_eq!(d.tests.len(), 2);
        assert_eq!((d.tests[0].t.len(), d.tests[1].attempt), (2, 2));
        assert_eq!(d.meta_f("dps_per_unit"), Some(0.061));
        assert!((d.tests[0].t[1] - 0.015).abs() < 1e-6);
    }

    #[test]
    fn reads_legacy_spanish_csv() {
        let csv = "# dps_por_unidad=0.061
# reposo_s=0.6
# PRUEBA paso=2 id=izq intento=1 nombre=x
tipo,paso,prueba,intento,t_ms,gyro_x
M,2,izq,1,0.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,0.00,,,,,
M,2,izq,1,15.00,0.1,0.2,0.3,1,2,3,0.0,0.0,1.0,15.00,,,,,
";
        let d = parse_csv(csv).unwrap();
        assert_eq!(d.tests.len(), 1);
        assert_eq!(d.tests[0].id, "left");
        assert_eq!(d.meta_f("dps_per_unit"), Some(0.061));
        assert_eq!(d.meta_f("rest_s"), Some(0.6));
    }
}
