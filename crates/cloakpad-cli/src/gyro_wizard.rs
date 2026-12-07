//! `cloakpad-cli gyro-test`: asistente guided wizard to check the gyroscope and accelerometer of the
//! Switch Pro (axes, signs, scale and output to the right stick). All the decision logic lives in
//! `cloakpad_core::gyrotest` (pure and tested); here there is only console and controller reading.
//! It does not touch HidHide or ViGEm: it only reads the controller.
//! The Spanish flag names (`--sin-pausa`, `--cuenta`, `--espera`, `--reposo`, `--quieto`, `--pasos`, `--ayuda`) are
//! still accepted as hidden aliases. The CSV metadata keys are kept in Spanish because `gyro-analyze` reads them back.
use cloakpad_core::devices::{self, Input};
use cloakpad_core::gyrotest::*;
use cloakpad_core::settings::GyroAxes;
use cloakpad_core::switch::{GyroCalOutcome, SwitchPad, GYRO_FULL_DPS};
use hidapi::HidApi;
use std::io::{BufRead, IsTerminal, Write};
use std::time::{Duration, Instant};

use crate::gyro_log;

// Inside this module everything printed with `println!`/`print!`/`eprintln!` is also copied to the log
// (`logs/gyro-test-resultado-*.txt`, see `gyro_log`). To write ONLY to the console (progress bars with `\r`)
// `std::print!` / `std::println!` are used explicitly.
macro_rules! println {
    () => { gyro_log::emit("", true) };
    ($($a:tt)*) => { gyro_log::emit(&format!($($a)*), true) };
}
macro_rules! print { ($($a:tt)*) => { gyro_log::emit(&format!($($a)*), false) }; }
macro_rules! eprintln {
    ($($a:tt)*) => {{ let t = format!($($a)*); std::eprintln!("{t}"); gyro_log::log_only(&format!("{t}\n")); }};
}

/// Nominal time covered by one Switch Pro report: 3 IMU samples 5 ms apart.
const NOMINAL_DT_S: f32 = 0.015;

/// deg/s per LSB that corresponds to `GYRO_FULL_DPS` with the theoretical/factory coefficient (15335).
const COEF: f32 = 15335.0;

pub const USAGE: &str = "Usage: cloakpad-cli gyro-test [--auto] [--no-pause] [--countdown N] [--wait S] [--max S] [--rest S] [--still S] [--steps 1,2,3,4,5]
  --auto        does not wait for any key (only for automated tests; implies --no-pause)
  --no-pause    skips the final 'Press Enter to close' pause (it still waits for Enter between tests)
  --countdown N seconds of countdown before each test (3)
  --wait S      maximum seconds to wait for you to start moving the controller (20)
  --max S       maximum duration of a movement (15)
  --rest S      seconds of stillness that end a movement (0.6)
  --still S     seconds of measurement with the controller still (1)
  --steps LIST  steps to run (0 and the summary always): 1 rest, 2 turn left/right, 3 pitch and roll, 4 accelerometer, 5 stick output";

struct Opts { auto: bool, no_pause: bool, countdown: u32, wait: f32, max: f32, rest: f32, still: f32, steps: Vec<u8> }

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { auto: false, no_pause: false, countdown: 3, wait: 20.0, max: 15.0, rest: 0.6, still: 1.0, steps: vec![1, 2, 3, 4, 5] };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        let num = |s: &str, name: &str| s.replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| format!("{name}: \"{s}\" is not a valid number"));
        match a.as_str() {
            "--auto" => { o.auto = true; o.no_pause = true; }
            "--no-pause" | "--sin-pausa" => o.no_pause = true,
            "--countdown" | "--cuenta" => o.countdown = num(val("--countdown")?, "--countdown")? as u32,
            "--wait" | "--espera" => o.wait = num(val("--wait")?, "--wait")?,
            "--max" => o.max = num(val("--max")?, "--max")?.max(1.0),
            "--rest" | "--reposo" => o.rest = num(val("--rest")?, "--rest")?.max(0.1),
            "--still" | "--quieto" => o.still = num(val("--still")?, "--still")?.max(0.3),
            "--steps" | "--pasos" => o.steps = val("--steps")?.split(',').filter_map(|p| p.trim().parse().ok()).collect(),
            "-h" | "--help" | "--ayuda" => return Err(String::new()),
            x => return Err(format!("unknown option: {x}")),
        }
    }
    Ok(o)
}

/// Number with a decimal comma.
fn n(x: f32, dec: usize) -> String { format!("{x:.dec$}").replace('.', ",") }
fn ns(x: f32, dec: usize) -> String { format!("{x:+.dec$}").replace('.', ",") }

struct Row { name: String, verdict: Verdict, detail: String }

struct Ctx<'a> {
    pad: SwitchPad,
    o: &'a Opts,
    rows: Vec<Row>,
    segs: Vec<Option<Segment>>,
    factors: Vec<f32>,
    todo: Vec<String>,
    lost: bool,
}

const DRAWING: &str = r#"
   Standard posture: the controller HORIZONTAL on the table, FACE UP (buttons towards the ceiling)
   and the "nose" (the shoulder side, ZL / ZR) AWAY from you.

                          AWAY FROM YOU  (nose)
                  ZL                                  ZR
              .--------------------------------------------.
             /   (L)                         (X)             \
            |    left stick              (Y)    (A)  buttons  |
            |                                (B)             |
            |           [+]  d-pad             (R)            |
             \     ___________________________ right stick /
              '---'                                    '---'
                          CLOSE TO YOU

   Controller axes:  x = towards your RIGHT     y = towards the NOSE (away from you)     z = towards the CEILING
   (if in the end they do not match the ones here, the wizard will tell you what to adjust)
"#;

impl Ctx<'_> {
    fn pump(&self, secs: f32) {
        let end = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < end { let _ = self.pad.poll(); let _ = self.pad.take_motion(); }
    }

    /// Waits for Enter (unless `--auto`). An empty `Enter` or EOF continues.
    fn enter(&self, msg: &str) {
        if self.o.auto { return; }
        print!("{msg}"); let _ = std::io::stdout().flush();
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        gyro_log::log_only("\n");
        self.pump(0.3); // drains the reports accumulated while we waited
    }

    /// Asks whether to repeat a test that did not go well (interactive only).
    fn retry(&self) -> bool {
        if self.o.auto { return false; }
        print!("   Enter = continue, 'r' + Enter = repeat this test: "); let _ = std::io::stdout().flush();
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        gyro_log::log_only(&format!("{}\n", s.trim()));
        self.pump(0.3);
        s.trim().eq_ignore_ascii_case("r")
    }

    fn countdown(&self) {
        for i in (1..=self.o.countdown).rev() { print!("   {i}... "); let _ = std::io::stdout().flush(); self.pump(1.0); }
        println!();
    }

    fn add(&mut self, name: &str, verdict: Verdict, detail: String) {
        println!("   => [{}] {detail}", verdict.label());
        self.rows.push(Row { name: name.into(), verdict, detail });
    }

    fn todo(&mut self, s: String) { if !self.todo.contains(&s) { self.todo.push(s); } }

    /// Measures for `secs` s with the controller still: (gyro after bias, accelerometer).
    fn collect_still(&self, secs: f32) -> Result<(Vec<[f32; 3]>, Vec<[f32; 3]>), String> {
        let (mut g, mut a) = (Vec::new(), Vec::new());
        let t0 = Instant::now();
        let end = t0 + Duration::from_secs_f32(secs);
        while Instant::now() < end {
            self.pad.poll().map_err(|e| e.to_string())?;
            if let Some(m) = self.pad.take_motion() {
                gyro_log::csv_sample(t0.elapsed().as_secs_f32() * 1000.0, m.gyro, m.accel, self.pad.gyro_bias());
                g.push(m.gyro); a.push(m.accel);
            }
        }
        Ok((g, a))
    }

    /// Waits for and measures a movement. `Ok(None)` = none was detected.
    fn capture(&self) -> Result<Option<Segment>, String> {
        let mut seg = Segmenter::new(SegmenterCfg { rest_s: self.o.rest, max_s: self.o.max, ..Default::default() });
        let t0 = Instant::now();
        let tty = std::io::stdout().is_terminal();
        let mut moving_since: Option<Instant> = None;
        loop {
            let waited = t0.elapsed().as_secs_f32();
            if moving_since.is_none() && waited > self.o.wait { return Ok(None); }
            if moving_since.is_some_and(|m| m.elapsed().as_secs_f32() > self.o.max + 3.0) { return Ok(None); } // the controller stopped reporting
            self.pad.poll().map_err(|e| e.to_string())?;
            let Some(m) = self.pad.take_motion() else { continue };
            let waited = t0.elapsed().as_secs_f32(); // instant at which the report arrived (not the one from before waiting for it)
            gyro_log::csv_sample(waited * 1000.0, m.gyro, m.accel, self.pad.gyro_bias());
            match seg.push(waited, m.gyro) {
                SegState::Waiting => {}
                SegState::Moving { angles, .. } => {
                    moving_since.get_or_insert_with(Instant::now);
                    if tty { std::print!("\r   measuring...  x {}°  y {}°  z {}°   ", ns(angles[0], 0), ns(angles[1], 0), ns(angles[2], 0)); let _ = std::io::stdout().flush(); }
                }
                SegState::Done(s) => { if tty { std::println!(); } return Ok(Some(s)); }
            }
        }
    }
}

fn axis_label(i: usize, sign: f32) -> String { format!("{}{}", if sign < 0.0 { "-" } else { "+" }, AXIS_NAMES[i]) }

/// Which checkbox of the app inverts each axis and what to change in `imu_axes()` for the opposite sign.
fn sign_fix(axis: usize) -> String {
    let (app, code) = match axis {
        2 => ("Gyroscope tab, 'Turn the controller' mode: tick 'Invert horizontal'", "[v[0], v[1], -v[2]]"),
        0 => ("Gyroscope tab: tick 'Invert vertical'", "[-v[0], v[1], v[2]]"),
        _ => ("Gyroscope tab, 'Tilt the controller' mode: tick 'Invert horizontal'", "[v[0], -v[1], v[2]]"),
    };
    format!("Sign of axis {} is reversed. In the app ({app}). At the root: in crates/cloakpad-core/src/switch.rs, imu_axes() must return {code} (note: it also affects the accelerometer; repeat step 4).", AXIS_NAMES[axis])
}

fn run_gesture(c: &mut Ctx, idx: usize, label: &str) -> Result<(), String> {
    let m = MOVEMENTS[idx];
    loop {
        gyro_log::csv_begin(if idx < 2 { 2 } else { 3 }, m.id, m.name);
        println!("\n   >> Test: {}.", m.name);
        println!("      Do it at normal speed, without rushing, and stay STILL when you finish (the wizard detects it by itself).");
        c.enter("      Press Enter when you are ready... ");
        c.countdown();
        println!("   GO! Move the controller ({}).", m.name);
        let Some(seg) = c.capture()? else {
            c.add(label, Verdict::Warn, format!("inconclusive: no movement was detected in {} s (the controller did not move or the gyro did not arrive).", n(c.o.wait, 0)));
            c.todo("No movement was detected in some test: repeat it moving the controller decisively (more than 20 deg/s) and check that it is still connected over USB.".into());
            if c.retry() { continue; }
            return Ok(());
        };
        let d = diagnose(seg.angles, m.axis, m.sign, m.degrees);
        println!("   Accumulated angles: x {}°  y {}°  z {}°   (duration {} s, peak {} deg/s{})",
            ns(seg.angles[0], 1), ns(seg.angles[1], 1), ns(seg.angles[2], 1), n(seg.duration_s, 1), n(seg.peak_dps, 0),
            if seg.timed_out { ", cut by the maximum time" } else { "" });
        gyro_log::csv_summary(seg.angles, seg.duration_s, seg.peak_dps);
        // Clock check: the same movement integrated with the nominal report rate (15 ms each).
        let nominal = integrate(&seg.samples.iter().enumerate().map(|(i, s)| (i as f32 * NOMINAL_DT_S, s.1)).collect::<Vec<_>>());
        let dt_obs = if seg.samples.len() > 1 { seg.duration_s / (seg.samples.len() - 1) as f32 } else { 0.0 };
        println!("   With the nominal report rate ({} ms): x {}°  y {}°  z {}°   (real mean dt {} ms, {} reports)",
            n(NOMINAL_DT_S * 1000.0, 0), ns(nominal[0], 1), ns(nominal[1], 1), ns(nominal[2], 1), n(dt_obs * 1000.0, 1), seg.samples.len());
        println!("   Expected: {}{}° on axis {}.",if m.sign < 0.0 { "-" } else { "+" }, n(m.degrees, 0), AXIS_NAMES[m.axis]);
        let (detail, fix): (String, Option<String>) = match d.finding {
            Finding::Ok => (format!("{}° on {} ({} % of expected).", ns(d.measured_deg, 0), AXIS_NAMES[m.axis], n(d.ratio * 100.0, 0)), None),
            Finding::WrongSign => (
                format!("axis {} comes out with the OPPOSITE sign ({}° instead of {}{}°).", AXIS_NAMES[m.axis], ns(d.measured_deg, 0), if m.sign < 0.0 { "-" } else { "+" }, n(m.degrees, 0)),
                Some(sign_fix(m.axis))),
            Finding::WrongAxis { found, sign } => (
                format!("the movement appeared on axis {} instead of {}: swapped axes.", axis_label(found, sign), AXIS_NAMES[m.axis]),
                Some(format!("Gyroscope axes swapped: '{}' arrived on axis {} and should arrive on {}. There is no checkbox in the app: fix crates/cloakpad-core/src/switch.rs, imu_axes() (swap/negate components). Repeat the other tests to confirm it is always the same permutation.", m.name, axis_label(found, sign), axis_label(m.axis, m.sign)))),
            Finding::WrongScale => {
                let (f, s) = (d.scale_factor.unwrap_or(1.0), d.suggested_full_dps.unwrap_or(GYRO_FULL_DPS));
                (format!("magnitude {} % of expected (correction factor x{}).", n(d.ratio * 100.0, 0), n(f, 2)),
                 Some(format!("Gyro scale: in crates/cloakpad-core/src/switch.rs change GYRO_FULL_DPS from {} to about {} (= {} deg/s per LSB; now {}). Without touching code, in the app compensate by multiplying the gyro sensitivity by x{}. Confirm with several repetitions: by hand 90° is never exact.", n(GYRO_FULL_DPS, 0), n(s, 0), n(s / COEF, 4), n(GYRO_FULL_DPS / COEF, 4), n(f, 2))))
            }
            Finding::Unclean => (format!("correct axis and sign ({}°) but there was a lot of rotation on other axes: crooked movement; repeat it straighter.", ns(d.measured_deg, 0)), None),
            Finding::TooLittle => (format!("movement too small ({}° in total): cannot conclude.", n(seg.angles.iter().map(|a| a * a).sum::<f32>().sqrt(), 0)), Some(format!("'{}': movement too short. Repeat, really turning 90°.", m.name))),
        };
        if matches!(d.finding, Finding::Ok | Finding::WrongScale | Finding::Unclean) { if let Some(f) = d.scale_factor { c.factors.push(f); } }
        c.add(label, d.verdict, detail);
        if let Some(f) = fix { println!("      What to do: {f}"); c.todo(f); }
        c.segs[idx] = Some(seg);
        if d.verdict != Verdict::Pass && c.retry() { continue; }
        return Ok(());
    }
}

fn step_rest(c: &mut Ctx) -> Result<(), String> {
    println!("\n== Step 1: rest (noise, bias and gravity) ==");
    println!("   Leave the controller STILL on the table, face up, and do not touch the table.");
    c.enter("   Press Enter when it is still... ");
    c.countdown();
    println!("   Calibrating the gyro bias (0.8 s) and measuring {} s. Do not move it...", n(c.o.still, 1));
    let cal = c.pad.calibrate_gyro();
    gyro_log::csv_meta("sesgo_dps", &format!("{:?}", c.pad.gyro_bias()));
    gyro_log::csv_begin(1, "reposo", "rest: noise, bias and gravity");
    let (g, a) = c.collect_still(c.o.still)?;
    let r = judge_rest(&cal, &g, &a);
    if let Some(b) = r.bias { println!("   Calibrated bias (deg/s): x {}  y {}  z {}", ns(b[0], 3), ns(b[1], 3), ns(b[2], 3)); }
    println!("   Gyro noise (std deg/s): x {}  y {}  z {}   | residual bias: x {} y {} z {}", n(r.noise[0], 3), n(r.noise[1], 3), n(r.noise[2], 3), ns(r.residual_bias[0], 3), ns(r.residual_bias[1], 3), ns(r.residual_bias[2], 3));
    println!("   Mean gravity (g): x {}  y {}  z {}   |a| = {} g (should be about 1)   [{} reports]", ns(r.accel_mean[0], 3), ns(r.accel_mean[1], 3), ns(r.accel_mean[2], 3), n(r.accel_mag, 3), g.len());
    let detail = if r.issues.is_empty() { format!("noise {} deg/s, |a| = {} g.", n(r.noise.iter().cloned().fold(0.0, f32::max), 3), n(r.accel_mag, 3)) } else { r.issues.join("; ") + "." };
    if r.verdict != Verdict::Pass {
        c.todo(match matches!(cal, GyroCalOutcome::NoData { .. }) {
            true => "The controller delivers no IMU data: close Steam/other programs that use it, unplug and replug the USB cable and repeat.".into(),
            false => "Repeat step 1 with the controller completely still on a firm surface (no vibrations).".into(),
        });
    }
    c.add("1. Rest: noise, bias and |a| about 1 g", r.verdict, detail);
    Ok(())
}

fn step_posture(c: &mut Ctx) -> Result<(), String> {
    println!("\n== Step 4: accelerometer (where gravity falls) ==");
    println!("   With the controller still, the accelerometer reads +1 g on the axis that points to the ceiling.");
    for p in POSTURES {
        loop {
            println!("\n   >> Put the controller {}.", p.name);
            c.enter("      Press Enter when you have it still in that posture... ");
            c.countdown();
            c.pump(0.5);
            gyro_log::csv_begin(4, p.id, p.name);
            let (g, a) = c.collect_still(c.o.still)?;
            let label = format!("4. Gravity: {}", p.id);
            if a.len() < 10 { c.add(&label, Verdict::Fail, format!("too few accelerometer readings ({}).", a.len())); break; }
            let (am, _) = cloakpad_core::switch::mean_std(&a);
            let (_, gs) = cloakpad_core::switch::mean_std(&g);
            let d = check_gravity(am, p.axis, p.sign);
            println!("   Measured gravity (g): x {}  y {}  z {}   |a| = {}", ns(am[0], 3), ns(am[1], 3), ns(am[2], 3), n(d.mag, 3));
            let moved = gs.iter().any(|s| *s > 3.0);
            let (v, detail) = match d.finding {
                GravityFinding::Ok => (d.verdict, format!("gravity falls on {} as expected (|a| = {} g).", axis_label(p.axis, p.sign), n(d.mag, 3))),
                GravityFinding::WrongSign => {
                    c.todo(format!("Accelerometer: axis {} comes out with the opposite sign. In crates/cloakpad-core/src/switch.rs, imu_axes() must negate that component (it also affects the gyro: repeat steps 2-3).", AXIS_NAMES[p.axis]));
                    (d.verdict, format!("gravity falls on {} (opposite sign to the expected one, {}).", axis_label(p.axis, -p.sign), axis_label(p.axis, p.sign)))
                }
                GravityFinding::WrongAxis { found, sign } => {
                    let same = p.id != "plano" && found == 2;
                    if !same { c.todo(format!("Accelerometer: in posture '{}' gravity fell on {} instead of {}: swapped axes (imu_axes() in crates/cloakpad-core/src/switch.rs).", p.id, axis_label(found, sign), axis_label(p.axis, p.sign))); }
                    (if same { Verdict::Warn } else { d.verdict }, format!("gravity falls on {} and {} was expected{}", axis_label(found, sign), axis_label(p.axis, p.sign), if same { ": inconclusive, it looks like you did not change posture (still face up); repeat it." } else { "." }))
                }
                GravityFinding::Unclear => (d.verdict, "gravity does not fall cleanly on one axis: crooked posture or moving controller; repeat it straighter and stiller.".into()),
            };
            let v = if moved && v == Verdict::Pass { Verdict::Warn } else { v };
            let detail = if moved { format!("{detail} (the gyro moved during the measurement)") } else { detail };
            c.add(&label, v, detail);
            if v != Verdict::Pass && c.retry() { continue; }
            break;
        }
    }
    Ok(())
}

fn dir_name(e: (i8, i8)) -> &'static str {
    match e { (-1, _) => "left", (1, _) => "right", (_, 1) => "up", (_, -1) => "down", _ => "nothing (ignored)" }
}

fn step_output(c: &mut Ctx) {
    println!("\n== Step 5: right stick output (with the SAME pipeline as the app) ==");
    println!("   Your real movements are replayed with the default settings of the 'right stick' mode");
    println!("   (sensitivity 1.0, dead zone 2 deg/s, no smoothing or inversions) in each axes mode.");
    println!("   In gyro.rs: 'Turn': horizontal = -gz, vertical = +gx; 'Tilt': horizontal = +gy, vertical = +gx.");
    println!("   That matches what docs/FEATURES.md promises (turn left = stick X negative, nose up = Y positive).");
    println!("   If a FAIL shows up below, the cause is the sensor axes (steps 2-3), not the output logic.");
    if c.segs.iter().all(|s| s.is_none()) {
        c.add("5. Right stick output", Verdict::Warn, "no movements measured (steps 2-3 skipped or no movement): nothing to simulate.".into());
        return;
    }
    for (axes, name) in [(GyroAxes::Turn, "Turn"), (GyroAxes::Tilt, "Tilt")] {
        println!("\n   Mode '{name}':");
        let (mut worst, mut seen, mut fails) = (Verdict::Pass, 0, Vec::new());
        for (i, m) in MOVEMENTS.iter().enumerate() {
            let Some(seg) = &c.segs[i] else { continue };
            seen += 1;
            let out = simulate_stick(&seg.samples, axes);
            let exp = expected_stick(m, axes);
            let v = check_stick(out, exp);
            println!("     {:<48} stick X {:+6}  Y {:+6}   expected: {:<18} [{}]", m.name, out.0, out.1, dir_name(exp), v.label());
            if v == Verdict::Fail { fails.push(m.id); }
            worst = worst.worst(v);
        }
        let detail = if worst == Verdict::Pass { format!("{seen} movements with the expected direction.") } else { format!("wrong directions or no response{}.", if fails.is_empty() { String::new() } else { format!(" (inverted: {})", fails.join(", ")) }) };
        if worst == Verdict::Fail { c.todo(format!("Output in '{name}' mode: the stick moves the wrong way in {}. Look at the corresponding step 2/3: fix the sign/axis there (or tick the app's inversion checkbox).", fails.join(", "))); }
        c.add(&format!("5. Right stick output, '{name}' mode"), worst, detail);
    }
}

pub fn run(args: &[String]) -> i32 {
    let o = match parse(args) {
        Ok(o) => o,
        Err(e) => { if !e.is_empty() { eprintln!("{e}"); } eprintln!("{USAGE}"); return if e.is_empty() { 0 } else { 2 } }
    };
    match gyro_log::init() {
        Ok((log, csv)) => {
            let _ = ctrlc::set_handler(|| {
                println!("\n[INTERRUPTED] The wizard was closed with Ctrl+C at {}. What was measured so far is saved.", gyro_log::now_text());
                what_to_send();
                std::process::exit(130);
            });
            println!("Automatic log (written line by line; if something is cut short, what was already done is kept):");
            println!("   Result: {}\n   Data:   {}\n", log.display(), csv.display());
        }
        Err(e) => std::eprintln!("[WARNING] Could not create the log ({e}): the test continues, but nothing will be saved."),
    }
    let cmdline = args.join(" ");
    println!("Date: {}   Version: cloakpad-cli {}   Parameters: {}", gyro_log::now_text(), env!("CARGO_PKG_VERSION"), if cmdline.is_empty() { "(none)".into() } else { cmdline.clone() });
    gyro_log::csv_meta("formato", "cloakpad gyro-test data v1; decimals with a dot; t_ms since the start of each test (PC clock when each report is read)");
    gyro_log::csv_meta("fecha", &gyro_log::now_text());
    gyro_log::csv_meta("version", &format!("cloakpad-cli {}", env!("CARGO_PKG_VERSION")));
    gyro_log::csv_meta("parametros", &cmdline);
    gyro_log::csv_meta("reposo_s", &o.rest.to_string());
    gyro_log::csv_meta("max_s", &o.max.to_string());
    gyro_log::csv_meta("raw", "mean of the 3 samples of each report, reconstructed with the calibration (not an exact i16)");
    let code = run_inner(&o);
    what_to_send();
    if !o.auto && !o.no_pause {
        print!("\nPress Enter to close... "); let _ = std::io::stdout().flush();
        let mut s = String::new(); let _ = std::io::stdin().lock().read_line(&mut s);
        gyro_log::log_only("\n");
    }
    code
}

/// Where the log and the data ended up (absolute paths) and what to send if something goes wrong.
fn what_to_send() {
    if let Some((log, csv)) = gyro_log::paths() {
        println!("\n What to send (if there is any FAIL, send these two files; the CSV lets the analysis be redone without repeating the test):");
        println!("   1. Result: {}", log.display());
        println!("   2. Data:   {}", csv.display());
        println!("   Re-analysis:  cloakpad-cli gyro-analyze \"{}\"", csv.display());
    }
}

fn run_inner(o: &Opts) -> i32 {
    println!("==================================================================");
    println!("  Gyroscope test wizard - Cloakpad");
    println!("==================================================================");
    println!("I will guide you step by step (about 5 minutes). It only READS the controller: it neither hides nor emulates anything.");
    println!("Close Steam and other programs that use the controller while the test lasts.\n{DRAWING}");

    println!("== Step 0: checks ==");
    let api = match HidApi::new() { Ok(a) => a, Err(e) => { println!("   [FAIL] could not start HID access: {e}"); return 4 } };
    let devs = devices::list(&api);
    let Some(info) = devs.iter().find(|d| d.model.has_motion()) else {
        println!("   [FAIL] No controller with a gyroscope found (Switch Pro).");
        println!("   What to do: turn on the Switch Pro (press a button if it is on Bluetooth and was asleep) or connect it with the USB cable, and wait a few seconds; if it was already connected, disconnect it and connect it again.");
        println!("   If Cloakpad had it hidden, run 'cloakpad-cli hh-restore' to restore it and try again.");
        return 4;
    };
    println!("   [OK] The Cloakpad app is not running.");
    let pad = match Input::open(&api, info, true) { Ok(Input::Switch(p)) => p, Ok(_) => { println!("   [FAIL] the controller is not a Switch Pro."); return 4 } Err(e) => {
        println!("   [FAIL] could not open '{}': {e}", info.name);
        println!("   What to do: close Steam, Dolphin, the Cloakpad app and any program that uses the controller; plug it in again and try again.");
        return 4;
    } };
    println!("   [OK] Controller connected: {}", info.name);
    let (cal, src) = pad.imu_cal();
    println!("   IMU calibration: {src:?} (gyro coef. {:?}); GYRO_FULL_DPS = {}", cal.gyro_coef, n(GYRO_FULL_DPS, 0));
    let (conn, path) = (format!("{:?}", pad.bus()), info.path.to_string_lossy().to_string());
    println!("   Controller: {} | VID:PID {:04X}:{:04X} | connection {conn} | path {path}", info.name, info.vid, info.pid);
    println!("   Calibration: gyro origin {:?}, gyro coef. {:?}, GYRO_FULL_DPS = {} (= {} deg/s per unit)", cal.gyro_origin, cal.gyro_coef, n(GYRO_FULL_DPS, 0), n(GYRO_FULL_DPS / (cal.gyro_coef[0] - cal.gyro_origin[0]), 5));
    gyro_log::set_cal(cal);
    gyro_log::csv_meta("mando", &info.name);
    gyro_log::csv_meta("vid_pid", &format!("{:04X}:{:04X}", info.vid, info.pid));
    gyro_log::csv_meta("ruta", &path);
    gyro_log::csv_meta("conexion", &conn);
    gyro_log::csv_meta("calibracion", &format!("{src:?}"));
    gyro_log::csv_meta("gyro_origen", &format!("{:?}", cal.gyro_origin));
    gyro_log::csv_meta("gyro_coef", &format!("{:?}", cal.gyro_coef));
    gyro_log::csv_meta("gyro_full_dps", &GYRO_FULL_DPS.to_string());
    gyro_log::csv_meta("dps_por_unidad", &(GYRO_FULL_DPS / (cal.gyro_coef[0] - cal.gyro_origin[0])).to_string());
    gyro_log::csv_meta("sesgo_dps", &format!("{:?}", pad.gyro_bias()));
    let mut c = Ctx { pad, o, rows: Vec::new(), segs: vec![None; MOVEMENTS.len()], factors: Vec::new(), todo: Vec::new(), lost: false };
    // is the IMU data arriving?
    let (mut reports, mut nonzero) = (0u32, 0u32);
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end && reports < 30 {
        if let Ok(Some(_)) = c.pad.poll() { if let Some(m) = c.pad.take_motion() { reports += 1; if m.accel != [0.0; 3] { nonzero += 1; } } }
    }
    if reports == 0 || nonzero == 0 {
        println!("   [FAIL] The controller connects but NO gyroscope data arrives ({reports} reports with IMU, {nonzero} with data).");
        println!("   What to do: some program (Steam, Dolphin, Cloakpad) may have switched the IMU off. Close them, unplug the controller, plug it in again and repeat.");
        return 4;
    }
    println!("   [OK] Gyroscope and accelerometer data arrives ({reports} reports in the initial test).");
    c.rows.push(Row { name: "0. Controller connected, IMU active, app closed".into(), verdict: Verdict::Pass, detail: format!("{} with {src:?}.", info.name) });
    c.enter("\nPress Enter to start... ");

    let want = |s: u8| o.steps.contains(&s);
    let mut res: Result<(), String> = Ok(());
    if want(1) && res.is_ok() { res = step_rest(&mut c); }
    if want(2) && res.is_ok() {
        println!("\n== Step 2: turn left and right ==");
        println!("   Controller FLAT on the table, face up, with the nose (ZL/ZR) away from you. Turn it WITHOUT lifting it, like a clock hand seen from the ceiling:");
        println!();
        println!("                  12   <- the nose (ZL/ZR) starts here");
        println!("          9    [ PAD ]      3");
        println!("                   6   <- you, sitting at the table");
        println!();
        println!("   LEFT  = the nose goes from 12 to 9 (a quarter turn, counter-clockwise).");
        println!("   RIGHT = the nose goes from 12 to 3 (a quarter turn, clockwise).");
        println!("   Turn at normal speed and stop dead when you get there: the wizard detects it by itself.");
        for (i, l) in [(0, "2. Turn left (z +90°)"), (1, "2. Turn right (z -90°)")] { if res.is_ok() { res = run_gesture(&mut c, i, l); } }
    }
    if want(3) && res.is_ok() {
        println!("\n== Step 3: pitch (nose up/down) and roll (tilt sideways) ==");
        println!("   Pitch: raise the nose (ZL/ZR) towards the ceiling. Roll: 'right' = the RIGHT side goes down towards the table (it ends up on edge on that side); 'left' = the left side goes down.");
        for (i, l) in [(2, "3. Raise the nose (x +90°)"), (3, "3. Lower the nose (x -90°)"), (4, "3. Tilt right (y +90°)"), (5, "3. Tilt left (y -90°)")] { if res.is_ok() { res = run_gesture(&mut c, i, l); } }
    }
    if want(4) && res.is_ok() { res = step_posture(&mut c); }
    if let Err(e) = res {
        c.lost = true;
        println!("\n   [FAIL] Communication with the controller was lost: {e}");
        c.rows.push(Row { name: "Connection during the test".into(), verdict: Verdict::Fail, detail: format!("read error: {e}") });
        c.todo("The connection was cut: check the USB cable and repeat the test.".into());
    }
    if want(5) && !c.lost { step_output(&mut c); }

    // Summary
    println!("\n==================================================================");
    println!("  SUMMARY");
    println!("==================================================================");
    for r in &c.rows { println!(" [{:<5}] {:<46} {}", r.verdict.label(), r.name, r.detail); }
    if let Some(f) = consensus_factor(&c.factors).filter(|f| (f - 1.0).abs() > 0.05) {
        c.todo.push(format!("Consistent scale across several rotations: GYRO_FULL_DPS = {} (now {}) in crates/cloakpad-core/src/switch.rs, i.e. {} deg/s per LSB.", n(GYRO_FULL_DPS * f, 0), n(GYRO_FULL_DPS, 0), n(GYRO_FULL_DPS * f / COEF, 4)));
    }
    let worst = c.rows.iter().map(|r| r.verdict).max().unwrap_or(Verdict::Pass);
    let count = |v| c.rows.iter().filter(|r| r.verdict == v).count();
    println!("\n PASS: {}   WARN: {}   FAIL: {}", count(Verdict::Pass), count(Verdict::Warn), count(Verdict::Fail));
    if c.todo.is_empty() && worst == Verdict::Pass { println!(" {}", if c.rows.len() > 2 { "Everything is correct in the tests performed: the gyroscope is correctly oriented and scaled." } else { "The tests that were run went well (the movements are missing to consider the gyroscope good)." });
    } else if !c.todo.is_empty() {
        println!("\n What to do:");
        for (i, t) in c.todo.iter().enumerate() { println!("  {}. {t}", i + 1); }
    }
    // Common cause when the rotations fail (all or several)
    let obs: Vec<(usize, [f32; 3])> = c.segs.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.angles))).collect();
    if let Some((causes, all)) = failure_causes(&obs) {
        println!("\n Probable cause ({}; angles measured per gesture, deg):", if all { format!("all {} measured rotations failed", obs.len()) } else { "only the rotations that failed are analysed".to_string() });
        for (i, a) in &obs { println!("   {:<5} x {:>8}  y {:>8}  z {:>8}   (expected {}{}° on {})", MOVEMENTS[*i].id, ns(a[0], 1), ns(a[1], 1), ns(a[2], 1), if MOVEMENTS[*i].sign < 0.0 { "-" } else { "+" }, n(MOVEMENTS[*i].degrees, 0), AXIS_NAMES[MOVEMENTS[*i].axis]); }
        if causes.is_empty() { println!("   No recognisable common cause: the failures do not follow a single pattern."); }
        for cause in &causes { println!("   * {}", describe_cause(cause)); }
    }
    if worst == Verdict::Fail { 1 } else { 0 }
}
