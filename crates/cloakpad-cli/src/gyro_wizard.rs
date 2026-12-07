//! `cloakpad-cli gyro-test`: asistente guiado, en español, para comprobar el giroscopio y el acelerómetro del
//! Switch Pro (ejes, signos, escala y salida al stick derecho). Toda la lógica de decisión vive en
//! `cloakpad_core::gyrotest` (pura y con tests); aquí solo hay consola y lectura del mando.
//! No toca HidHide ni ViGEm: solo lee el mando.
use cloakpad_core::devices::{self, Input};
use cloakpad_core::gyrotest::*;
use cloakpad_core::settings::GyroAxes;
use cloakpad_core::switch::{GyroCalOutcome, SwitchPad, GYRO_FULL_DPS};
use hidapi::HidApi;
use std::io::{BufRead, IsTerminal, Write};
use std::time::{Duration, Instant};

use crate::gyro_log;

// Dentro de este módulo todo lo que se imprime con `println!`/`print!`/`eprintln!` se copia además al registro
// (`logs/gyro-test-resultado-*.txt`, ver `gyro_log`). Para escribir SOLO en consola (barras de progreso con `\r`)
// se usa `std::print!` / `std::println!` explícitamente.
macro_rules! println {
    () => { gyro_log::emit("", true) };
    ($($a:tt)*) => { gyro_log::emit(&format!($($a)*), true) };
}
macro_rules! print { ($($a:tt)*) => { gyro_log::emit(&format!($($a)*), false) }; }
macro_rules! eprintln {
    ($($a:tt)*) => {{ let t = format!($($a)*); std::eprintln!("{t}"); gyro_log::log_only(&format!("{t}\n")); }};
}

/// Tiempo nominal que cubre un informe del Switch Pro: 3 muestras de IMU separadas 5 ms.
const NOMINAL_DT_S: f32 = 0.015;

/// °/s por LSB que corresponde a `GYRO_FULL_DPS` con el coeficiente teórico/de fábrica (15335).
const COEF: f32 = 15335.0;

pub const USAGE: &str = "Uso: cloakpad-cli gyro-test [--auto] [--sin-pausa] [--cuenta N] [--espera S] [--max S] [--reposo S] [--quieto S] [--pasos 1,2,3,4,5]
  --auto        no espera a ninguna tecla (solo para pruebas automáticas; implica --sin-pausa)
  --sin-pausa   no hace la pausa final «Pulsa Intro para cerrar» (sigue esperando Intro entre pruebas)
  --cuenta N    segundos de cuenta atrás antes de cada prueba (3)
  --espera S    segundos máximos esperando a que empieces a mover el mando (20)
  --max S       duración máxima de un movimiento (15)
  --reposo S    segundos quieto que dan por terminado un movimiento (0,6)
  --quieto S    segundos de medida con el mando quieto (1)
  --pasos LISTA pasos a ejecutar (el 0 y el resumen siempre): 1 reposo, 2 giro izq/der, 3 cabeceo y alabeo, 4 acelerómetro, 5 salida al stick";

struct Opts { auto: bool, sin_pausa: bool, cuenta: u32, espera: f32, max: f32, reposo: f32, quieto: f32, pasos: Vec<u8> }

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { auto: false, sin_pausa: false, cuenta: 3, espera: 20.0, max: 15.0, reposo: 0.6, quieto: 1.0, pasos: vec![1, 2, 3, 4, 5] };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().ok_or_else(|| format!("{name} necesita un valor"));
        let num = |s: &str, name: &str| s.replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| format!("{name}: «{s}» no es un número válido"));
        match a.as_str() {
            "--auto" => { o.auto = true; o.sin_pausa = true; }
            "--sin-pausa" => o.sin_pausa = true,
            "--cuenta" => o.cuenta = num(val("--cuenta")?, "--cuenta")? as u32,
            "--espera" => o.espera = num(val("--espera")?, "--espera")?,
            "--max" => o.max = num(val("--max")?, "--max")?.max(1.0),
            "--reposo" => o.reposo = num(val("--reposo")?, "--reposo")?.max(0.1),
            "--quieto" => o.quieto = num(val("--quieto")?, "--quieto")?.max(0.3),
            "--pasos" => o.pasos = val("--pasos")?.split(',').filter_map(|p| p.trim().parse().ok()).collect(),
            "-h" | "--help" | "--ayuda" => return Err(String::new()),
            x => return Err(format!("opción desconocida: {x}")),
        }
    }
    Ok(o)
}

/// Número con coma decimal.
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
   Postura estándar: el mando HORIZONTAL sobre la mesa, BOCA ARRIBA (botones hacia el techo)
   y el «morro» (el lado de los hombros ZL / ZR) LEJOS de ti.

                          LEJOS DE TI  (morro)
                  ZL                                  ZR
              .--------------------------------------------.
             /   (L)                         (X)             \
            |    stick izq.              (Y)    (A)  botones  |
            |                                (B)             |
            |           [+]  cruceta           (R)            |
             \     ___________________________ stick der.   /
              '---'                                    '---'
                          CERCA DE TI

   Ejes del mando:   x = hacia tu DERECHA     y = hacia el MORRO (lejos de ti)     z = hacia el TECHO
   (si al final no coinciden con los de aquí, el asistente te dirá qué ajustar)
"#;

impl Ctx<'_> {
    fn pump(&self, secs: f32) {
        let end = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < end { let _ = self.pad.poll(); let _ = self.pad.take_motion(); }
    }

    /// Espera Intro (salvo `--auto`). Un `Intro` vacío o EOF continúan.
    fn enter(&self, msg: &str) {
        if self.o.auto { return; }
        print!("{msg}"); let _ = std::io::stdout().flush();
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        gyro_log::log_only("\n");
        self.pump(0.3); // drena los informes acumulados mientras esperábamos
    }

    /// Pregunta si repetir una prueba que no ha salido bien (solo interactivo).
    fn retry(&self) -> bool {
        if self.o.auto { return false; }
        print!("   Intro = seguir, «r» + Intro = repetir esta prueba: "); let _ = std::io::stdout().flush();
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        gyro_log::log_only(&format!("{}\n", s.trim()));
        self.pump(0.3);
        s.trim().eq_ignore_ascii_case("r")
    }

    fn countdown(&self) {
        for i in (1..=self.o.cuenta).rev() { print!("   {i}... "); let _ = std::io::stdout().flush(); self.pump(1.0); }
        println!();
    }

    fn add(&mut self, name: &str, verdict: Verdict, detail: String) {
        println!("   => [{}] {detail}", verdict.label());
        self.rows.push(Row { name: name.into(), verdict, detail });
    }

    fn todo(&mut self, s: String) { if !self.todo.contains(&s) { self.todo.push(s); } }

    /// Mide `secs` s con el mando quieto: (giro tras sesgo, acelerómetro).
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

    /// Espera y mide un movimiento. `Ok(None)` = no se detectó ninguno.
    fn capture(&self) -> Result<Option<Segment>, String> {
        let mut seg = Segmenter::new(SegmenterCfg { rest_s: self.o.reposo, max_s: self.o.max, ..Default::default() });
        let t0 = Instant::now();
        let tty = std::io::stdout().is_terminal();
        let mut moving_since: Option<Instant> = None;
        loop {
            let waited = t0.elapsed().as_secs_f32();
            if moving_since.is_none() && waited > self.o.espera { return Ok(None); }
            if moving_since.is_some_and(|m| m.elapsed().as_secs_f32() > self.o.max + 3.0) { return Ok(None); } // el mando dejó de informar
            self.pad.poll().map_err(|e| e.to_string())?;
            let Some(m) = self.pad.take_motion() else { continue };
            let waited = t0.elapsed().as_secs_f32(); // instante en que llegó el informe (no el de antes de esperarlo)
            gyro_log::csv_sample(waited * 1000.0, m.gyro, m.accel, self.pad.gyro_bias());
            match seg.push(waited, m.gyro) {
                SegState::Waiting => {}
                SegState::Moving { angles, .. } => {
                    moving_since.get_or_insert_with(Instant::now);
                    if tty { std::print!("\r   midiendo...  x {}°  y {}°  z {}°   ", ns(angles[0], 0), ns(angles[1], 0), ns(angles[2], 0)); let _ = std::io::stdout().flush(); }
                }
                SegState::Done(s) => { if tty { std::println!(); } return Ok(Some(s)); }
            }
        }
    }
}

fn axis_label(i: usize, sign: f32) -> String { format!("{}{}", if sign < 0.0 { "-" } else { "+" }, AXIS_NAMES[i]) }

/// Qué casilla de la app invierte cada eje y qué cambiar en `imu_axes()` para un signo contrario.
fn sign_fix(axis: usize) -> String {
    let (app, code) = match axis {
        2 => ("pestaña Giroscopio, modo «Girar»: marca «Invertir horizontal»", "[v[0], v[1], -v[2]]"),
        0 => ("pestaña Giroscopio: marca «Invertir vertical»", "[-v[0], v[1], v[2]]"),
        _ => ("pestaña Giroscopio, modo «Inclinar»: marca «Invertir horizontal»", "[v[0], -v[1], v[2]]"),
    };
    format!("Signo del eje {} al revés. En la app ({app}). De raíz: en crates/cloakpad-core/src/switch.rs, imu_axes() debe devolver {code} (ojo: afecta también al acelerómetro; repite el paso 4).", AXIS_NAMES[axis])
}

fn run_gesture(c: &mut Ctx, idx: usize, label: &str) -> Result<(), String> {
    let m = MOVEMENTS[idx];
    loop {
        gyro_log::csv_begin(if idx < 2 { 2 } else { 3 }, m.id, m.name);
        println!("\n   >> Prueba: {}.", m.name);
        println!("      Hazlo a velocidad normal, sin prisas, y quédate QUIETO al terminar (el asistente lo detecta solo).");
        c.enter("      Pulsa Intro cuando estés listo... ");
        c.countdown();
        println!("   ¡YA! Mueve el mando ({}).", m.name);
        let Some(seg) = c.capture()? else {
            c.add(label, Verdict::Warn, format!("no concluyente: en {} s no se detectó ningún movimiento (el mando no se movió o no llegó el giro).", n(c.o.espera, 0)));
            c.todo("En alguna prueba no se detectó movimiento: repítela moviendo el mando con decisión (más de 20 °/s) y comprueba que sigue conectado por USB.".into());
            if c.retry() { continue; }
            return Ok(());
        };
        let d = diagnose(seg.angles, m.axis, m.sign, m.degrees);
        println!("   Ángulos acumulados: x {}°  y {}°  z {}°   (duración {} s, pico {} °/s{})",
            ns(seg.angles[0], 1), ns(seg.angles[1], 1), ns(seg.angles[2], 1), n(seg.duration_s, 1), n(seg.peak_dps, 0),
            if seg.timed_out { ", cortado por el tiempo máximo" } else { "" });
        gyro_log::csv_summary(seg.angles, seg.duration_s, seg.peak_dps);
        // Comprobación del reloj: el mismo movimiento integrado con la tasa nominal de informes (15 ms cada uno).
        let nominal = integrate(&seg.samples.iter().enumerate().map(|(i, s)| (i as f32 * NOMINAL_DT_S, s.1)).collect::<Vec<_>>());
        let dt_obs = if seg.samples.len() > 1 { seg.duration_s / (seg.samples.len() - 1) as f32 } else { 0.0 };
        println!("   Con la tasa nominal de informes ({} ms): x {}°  y {}°  z {}°   (dt medio real {} ms, {} informes)",
            n(NOMINAL_DT_S * 1000.0, 0), ns(nominal[0], 1), ns(nominal[1], 1), ns(nominal[2], 1), n(dt_obs * 1000.0, 1), seg.samples.len());
        println!("   Esperado: {}{}° en el eje {}.",if m.sign < 0.0 { "-" } else { "+" }, n(m.degrees, 0), AXIS_NAMES[m.axis]);
        let (detail, fix): (String, Option<String>) = match d.finding {
            Finding::Ok => (format!("{}° en {} ({} % de lo esperado).", ns(d.measured_deg, 0), AXIS_NAMES[m.axis], n(d.ratio * 100.0, 0)), None),
            Finding::WrongSign => (
                format!("el eje {} sale con el signo CONTRARIO ({}° en vez de {}{}°).", AXIS_NAMES[m.axis], ns(d.measured_deg, 0), if m.sign < 0.0 { "-" } else { "+" }, n(m.degrees, 0)),
                Some(sign_fix(m.axis))),
            Finding::WrongAxis { found, sign } => (
                format!("el movimiento apareció en el eje {} en vez del {}: ejes cambiados.", axis_label(found, sign), AXIS_NAMES[m.axis]),
                Some(format!("Ejes del giroscopio cambiados: «{}» llegó por el eje {} y debería llegar por {}. No hay casilla en la app: corrige crates/cloakpad-core/src/switch.rs, imu_axes() (intercambiar/negar componentes). Repite las otras pruebas para confirmar que es siempre la misma permutación.", m.name, axis_label(found, sign), axis_label(m.axis, m.sign)))),
            Finding::WrongScale => {
                let (f, s) = (d.scale_factor.unwrap_or(1.0), d.suggested_full_dps.unwrap_or(GYRO_FULL_DPS));
                (format!("magnitud {} % de la esperada (factor de corrección ×{}).", n(d.ratio * 100.0, 0), n(f, 2)),
                 Some(format!("Escala del giro: en crates/cloakpad-core/src/switch.rs cambia GYRO_FULL_DPS de {} a ≈{} (= {} °/s por LSB; ahora {}). Sin tocar código, en la app compensa multiplicando la sensibilidad del giro por ×{}. Confirma con varias repeticiones: a mano el 90° nunca es exacto.", n(GYRO_FULL_DPS, 0), n(s, 0), n(s / COEF, 4), n(GYRO_FULL_DPS / COEF, 4), n(f, 2))))
            }
            Finding::Unclean => (format!("eje y signo correctos ({}°) pero hubo mucho giro en otros ejes: movimiento torcido; repítelo más recto.", ns(d.measured_deg, 0)), None),
            Finding::TooLittle => (format!("movimiento demasiado pequeño ({}° en total): no se puede concluir.", n(seg.angles.iter().map(|a| a * a).sum::<f32>().sqrt(), 0)), Some(format!("«{}»: movimiento demasiado corto. Repite girando de verdad 90°.", m.name))),
        };
        if matches!(d.finding, Finding::Ok | Finding::WrongScale | Finding::Unclean) { if let Some(f) = d.scale_factor { c.factors.push(f); } }
        c.add(label, d.verdict, detail);
        if let Some(f) = fix { println!("      Qué hacer: {f}"); c.todo(f); }
        c.segs[idx] = Some(seg);
        if d.verdict != Verdict::Pass && c.retry() { continue; }
        return Ok(());
    }
}

fn step_rest(c: &mut Ctx) -> Result<(), String> {
    println!("\n== Paso 1: reposo (ruido, sesgo y gravedad) ==");
    println!("   Deja el mando QUIETO sobre la mesa, boca arriba, y no toques la mesa.");
    c.enter("   Pulsa Intro cuando esté quieto... ");
    c.countdown();
    println!("   Calibrando el sesgo del giro (0,8 s) y midiendo {} s. No lo muevas...", n(c.o.quieto, 1));
    let cal = c.pad.calibrate_gyro();
    gyro_log::csv_meta("sesgo_dps", &format!("{:?}", c.pad.gyro_bias()));
    gyro_log::csv_begin(1, "reposo", "reposo: ruido, sesgo y gravedad");
    let (g, a) = c.collect_still(c.o.quieto)?;
    let r = judge_rest(&cal, &g, &a);
    if let Some(b) = r.bias { println!("   Sesgo calibrado (°/s): x {}  y {}  z {}", ns(b[0], 3), ns(b[1], 3), ns(b[2], 3)); }
    println!("   Ruido del giro (desv. °/s): x {}  y {}  z {}   | sesgo residual: x {} y {} z {}", n(r.noise[0], 3), n(r.noise[1], 3), n(r.noise[2], 3), ns(r.residual_bias[0], 3), ns(r.residual_bias[1], 3), ns(r.residual_bias[2], 3));
    println!("   Gravedad media (g): x {}  y {}  z {}   |a| = {} g (debe ser ≈ 1)   [{} informes]", ns(r.accel_mean[0], 3), ns(r.accel_mean[1], 3), ns(r.accel_mean[2], 3), n(r.accel_mag, 3), g.len());
    let detail = if r.issues.is_empty() { format!("ruido {} °/s, |a| = {} g.", n(r.noise.iter().cloned().fold(0.0, f32::max), 3), n(r.accel_mag, 3)) } else { r.issues.join("; ") + "." };
    if r.verdict != Verdict::Pass {
        c.todo(match matches!(cal, GyroCalOutcome::NoData { .. }) {
            true => "El mando no entrega IMU: cierra Steam/otros programas que lo usen, desconecta y vuelve a conectar el cable USB y repite.".into(),
            false => "Repite el paso 1 con el mando completamente quieto sobre una superficie firme (sin vibraciones).".into(),
        });
    }
    c.add("1. Reposo: ruido, sesgo y |a| ≈ 1 g", r.verdict, detail);
    Ok(())
}

fn step_posture(c: &mut Ctx) -> Result<(), String> {
    println!("\n== Paso 4: acelerómetro (hacia dónde cae la gravedad) ==");
    println!("   Con el mando quieto, el acelerómetro marca +1 g en el eje que apunta hacia el techo.");
    for p in POSTURES {
        loop {
            println!("\n   >> Pon el mando {}.", p.name);
            c.enter("      Pulsa Intro cuando lo tengas quieto en esa postura... ");
            c.countdown();
            c.pump(0.5);
            gyro_log::csv_begin(4, p.id, p.name);
            let (g, a) = c.collect_still(c.o.quieto)?;
            let label = format!("4. Gravedad: {}", p.id);
            if a.len() < 10 { c.add(&label, Verdict::Fail, format!("muy pocas lecturas del acelerómetro ({}).", a.len())); break; }
            let (am, _) = cloakpad_core::switch::mean_std(&a);
            let (_, gs) = cloakpad_core::switch::mean_std(&g);
            let d = check_gravity(am, p.axis, p.sign);
            println!("   Gravedad medida (g): x {}  y {}  z {}   |a| = {}", ns(am[0], 3), ns(am[1], 3), ns(am[2], 3), n(d.mag, 3));
            let moved = gs.iter().any(|s| *s > 3.0);
            let (v, detail) = match d.finding {
                GravityFinding::Ok => (d.verdict, format!("la gravedad cae en {} como se esperaba (|a| = {} g).", axis_label(p.axis, p.sign), n(d.mag, 3))),
                GravityFinding::WrongSign => {
                    c.todo(format!("Acelerómetro: el eje {} sale con signo contrario. En crates/cloakpad-core/src/switch.rs, imu_axes() debe negar ese componente (afecta también al giro: repite los pasos 2-3).", AXIS_NAMES[p.axis]));
                    (d.verdict, format!("la gravedad cae en {} (signo contrario al esperado, {}).", axis_label(p.axis, -p.sign), axis_label(p.axis, p.sign)))
                }
                GravityFinding::WrongAxis { found, sign } => {
                    let same = p.id != "plano" && found == 2;
                    if !same { c.todo(format!("Acelerómetro: en la postura «{}» la gravedad cayó en {} en vez de {}: ejes cambiados (imu_axes() en crates/cloakpad-core/src/switch.rs).", p.id, axis_label(found, sign), axis_label(p.axis, p.sign))); }
                    (if same { Verdict::Warn } else { d.verdict }, format!("la gravedad cae en {} y se esperaba {}{}", axis_label(found, sign), axis_label(p.axis, p.sign), if same { ": no concluyente, parece que no cambiaste de postura (sigue boca arriba); repítela." } else { "." }))
                }
                GravityFinding::Unclear => (d.verdict, "la gravedad no cae limpia en un eje: postura torcida o mando en movimiento; repítela más recta y quieta.".into()),
            };
            let v = if moved && v == Verdict::Pass { Verdict::Warn } else { v };
            let detail = if moved { format!("{detail} (el giro se movió durante la medida)") } else { detail };
            c.add(&label, v, detail);
            if v != Verdict::Pass && c.retry() { continue; }
            break;
        }
    }
    Ok(())
}

fn dir_name(e: (i8, i8)) -> &'static str {
    match e { (-1, _) => "izquierda", (1, _) => "derecha", (_, 1) => "arriba", (_, -1) => "abajo", _ => "nada (se ignora)" }
}

fn step_output(c: &mut Ctx) {
    println!("\n== Paso 5: salida al stick derecho (con el MISMO pipeline que la app) ==");
    println!("   Se reproducen tus movimientos reales con los ajustes por defecto del modo «stick derecho»");
    println!("   (sensibilidad 1,0, zona muerta 2 °/s, sin suavizado ni inversiones) en cada modo de ejes.");
    println!("   En gyro.rs: «Girar»: horizontal = -gz, vertical = +gx; «Inclinar»: horizontal = +gy, vertical = +gx.");
    println!("   Eso coincide con lo que promete docs/FUNCIONES.md (girar izq. = stick X negativo, morro arriba = Y positivo).");
    println!("   Si abajo sale algún FALLO, la causa son los ejes del sensor (pasos 2-3), no la lógica de salida.");
    if c.segs.iter().all(|s| s.is_none()) {
        c.add("5. Salida al stick derecho", Verdict::Warn, "sin movimientos medidos (pasos 2-3 omitidos o sin movimiento): no hay nada que simular.".into());
        return;
    }
    for (axes, name) in [(GyroAxes::Turn, "Girar"), (GyroAxes::Tilt, "Inclinar")] {
        println!("\n   Modo «{name}»:");
        let (mut worst, mut seen, mut fails) = (Verdict::Pass, 0, Vec::new());
        for (i, m) in MOVEMENTS.iter().enumerate() {
            let Some(seg) = &c.segs[i] else { continue };
            seen += 1;
            let out = simulate_stick(&seg.samples, axes);
            let exp = expected_stick(m, axes);
            let v = check_stick(out, exp);
            println!("     {:<48} stick X {:+6}  Y {:+6}   esperado: {:<18} [{}]", m.name, out.0, out.1, dir_name(exp), v.label());
            if v == Verdict::Fail { fails.push(m.id); }
            worst = worst.worst(v);
        }
        let detail = if worst == Verdict::Pass { format!("{seen} movimientos con la dirección esperada.") } else { format!("direcciones incorrectas o sin respuesta{}.", if fails.is_empty() { String::new() } else { format!(" (invertido: {})", fails.join(", ")) }) };
        if worst == Verdict::Fail { c.todo(format!("Salida en modo «{name}»: el stick se mueve al revés en {}. Mira el paso 2/3 correspondiente: corrige el signo/eje allí (o marca la casilla de inversión de la app).", fails.join(", "))); }
        c.add(&format!("5. Salida stick derecho, modo «{name}»"), worst, detail);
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
                println!("\n[INTERRUMPIDO] Se cerró el asistente con Ctrl+C a las {}. Lo medido hasta aquí queda guardado.", gyro_log::now_text());
                que_enviar();
                std::process::exit(130);
            });
            println!("Registro automático (se escribe línea a línea; si algo se corta, lo ya hecho queda guardado):");
            println!("   Resultado: {}\n   Datos:     {}\n", log.display(), csv.display());
        }
        Err(e) => std::eprintln!("[AVISO] No se pudo crear el registro ({e}): la prueba sigue, pero no quedará nada guardado."),
    }
    let cmdline = args.join(" ");
    println!("Fecha: {}   Versión: cloakpad-cli {}   Parámetros: {}", gyro_log::now_text(), env!("CARGO_PKG_VERSION"), if cmdline.is_empty() { "(ninguno)".into() } else { cmdline.clone() });
    gyro_log::csv_meta("formato", "cloakpad gyro-test datos v1; decimales con punto; t_ms desde el inicio de cada prueba (reloj del PC al leer cada informe)");
    gyro_log::csv_meta("fecha", &gyro_log::now_text());
    gyro_log::csv_meta("version", &format!("cloakpad-cli {}", env!("CARGO_PKG_VERSION")));
    gyro_log::csv_meta("parametros", &cmdline);
    gyro_log::csv_meta("reposo_s", &o.reposo.to_string());
    gyro_log::csv_meta("max_s", &o.max.to_string());
    gyro_log::csv_meta("raw", "media de las 3 muestras de cada informe, reconstruida con la calibracion (no es un i16 exacto)");
    let code = run_inner(&o);
    que_enviar();
    if !o.auto && !o.sin_pausa {
        print!("\nPulsa Intro para cerrar... "); let _ = std::io::stdout().flush();
        let mut s = String::new(); let _ = std::io::stdin().lock().read_line(&mut s);
        gyro_log::log_only("\n");
    }
    code
}

/// Dónde han quedado el registro y los datos (rutas absolutas) y qué mandar si algo no va bien.
fn que_enviar() {
    if let Some((log, csv)) = gyro_log::paths() {
        println!("\n Qué enviar (si hay algún FALLO, manda estos dos archivos; con el CSV se puede reanalizar sin repetir la prueba):");
        println!("   1. Resultado: {}", log.display());
        println!("   2. Datos:     {}", csv.display());
        println!("   Reanálisis:   cloakpad-cli gyro-analyze \"{}\"", csv.display());
    }
}

fn run_inner(o: &Opts) -> i32 {
    println!("==================================================================");
    println!("  Asistente de prueba del giroscopio — Cloakpad");
    println!("==================================================================");
    println!("Te guiaré paso a paso (unos 5 minutos). Solo LEE el mando: no oculta ni emula nada.");
    println!("Cierra Steam y otros programas que usen el mando mientras dura la prueba.\n{DRAWING}");

    println!("== Paso 0: comprobaciones ==");
    let api = match HidApi::new() { Ok(a) => a, Err(e) => { println!("   [FALLO] no se pudo iniciar el acceso HID: {e}"); return 4 } };
    let devs = devices::list(&api);
    let Some(info) = devs.iter().find(|d| d.model.has_motion()) else {
        println!("   [FALLO] No encuentro ningún mando con giroscopio (Switch Pro).");
        println!("   Qué hacer: enciende el Switch Pro (pulsa un botón si va por Bluetooth y estaba dormido) o conéctalo con el cable USB, y espera unos segundos; si ya estaba conectado, desconéctalo y vuelve a conectarlo.");
        println!("   Si Cloakpad lo tenía oculto, ejecuta «cloakpad-cli hh-restore» para restaurarlo y reinténtalo.");
        return 4;
    };
    println!("   [OK] La aplicación Cloakpad no está en ejecución.");
    let pad = match Input::open(&api, info, true) { Ok(Input::Switch(p)) => p, Ok(_) => { println!("   [FALLO] el mando no es un Switch Pro."); return 4 } Err(e) => {
        println!("   [FALLO] no se pudo abrir «{}»: {e}", info.name);
        println!("   Qué hacer: cierra Steam, Dolphin, la app Cloakpad y cualquier programa que use el mando; vuelve a enchufarlo e inténtalo de nuevo.");
        return 4;
    } };
    println!("   [OK] Mando conectado: {}", info.name);
    let (cal, src) = pad.imu_cal();
    println!("   Calibración del IMU: {src:?} (coef. giro {:?}); GYRO_FULL_DPS = {}", cal.gyro_coef, n(GYRO_FULL_DPS, 0));
    let (conn, path) = (format!("{:?}", pad.bus()), info.path.to_string_lossy().to_string());
    println!("   Mando: {} | VID:PID {:04X}:{:04X} | conexión {conn} | ruta {path}", info.name, info.vid, info.pid);
    println!("   Calibración: origen del giro {:?}, coef. del giro {:?}, GYRO_FULL_DPS = {} (= {} °/s por unidad)", cal.gyro_origin, cal.gyro_coef, n(GYRO_FULL_DPS, 0), n(GYRO_FULL_DPS / (cal.gyro_coef[0] - cal.gyro_origin[0]), 5));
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
    // ¿llega el IMU?
    let (mut reports, mut nonzero) = (0u32, 0u32);
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end && reports < 30 {
        if let Ok(Some(_)) = c.pad.poll() { if let Some(m) = c.pad.take_motion() { reports += 1; if m.accel != [0.0; 3] { nonzero += 1; } } }
    }
    if reports == 0 || nonzero == 0 {
        println!("   [FALLO] El mando conecta pero NO llegan datos del giroscopio ({reports} informes con IMU, {nonzero} con datos).");
        println!("   Qué hacer: algún programa (Steam, Dolphin, Cloakpad) puede haber apagado el IMU. Ciérralos, desenchufa el mando, vuelve a enchufarlo y repite.");
        return 4;
    }
    println!("   [OK] Llegan datos del giroscopio y el acelerómetro ({reports} informes en la prueba inicial).");
    c.rows.push(Row { name: "0. Mando conectado, IMU activo, app cerrada".into(), verdict: Verdict::Pass, detail: format!("{} con {src:?}.", info.name) });
    c.enter("\nPulsa Intro para empezar... ");

    let want = |s: u8| o.pasos.contains(&s);
    let mut res: Result<(), String> = Ok(());
    if want(1) && res.is_ok() { res = step_rest(&mut c); }
    if want(2) && res.is_ok() {
        println!("\n== Paso 2: giro a izquierda y derecha ==");
        println!("   Mando PLANO sobre la mesa, boca arriba, con el morro (ZL/ZR) lejos de ti. Se gira SIN levantarlo, como la aguja de un reloj vista desde el techo:");
        println!();
        println!("                  12   <- el morro (ZL/ZR) empieza aquí");
        println!("          9    [ MANDO ]    3");
        println!("                   6   <- tú, sentado/a ante la mesa");
        println!();
        println!("   IZQUIERDA = el morro pasa de las 12 a las 9 (un cuarto de vuelta, sentido antihorario).");
        println!("   DERECHA   = el morro pasa de las 12 a las 3 (un cuarto de vuelta, sentido horario).");
        println!("   Gira a velocidad normal y para en seco al llegar: el asistente lo detecta solo.");
        for (i, l) in [(0, "2. Girar a la izquierda (z +90°)"), (1, "2. Girar a la derecha (z -90°)")] { if res.is_ok() { res = run_gesture(&mut c, i, l); } }
    }
    if want(3) && res.is_ok() {
        println!("\n== Paso 3: cabeceo (morro arriba/abajo) y alabeo (inclinar a los lados) ==");
        println!("   Cabeceo: levanta el morro (ZL/ZR) hacia el techo. Alabeo: «derecha» = el lado DERECHO baja hacia la mesa (queda de canto sobre ese lado); «izquierda» = baja el izquierdo.");
        for (i, l) in [(2, "3. Subir el morro (x +90°)"), (3, "3. Bajar el morro (x -90°)"), (4, "3. Inclinar a la derecha (y +90°)"), (5, "3. Inclinar a la izquierda (y -90°)")] { if res.is_ok() { res = run_gesture(&mut c, i, l); } }
    }
    if want(4) && res.is_ok() { res = step_posture(&mut c); }
    if let Err(e) = res {
        c.lost = true;
        println!("\n   [FALLO] Se perdió la comunicación con el mando: {e}");
        c.rows.push(Row { name: "Conexión durante la prueba".into(), verdict: Verdict::Fail, detail: format!("error de lectura: {e}") });
        c.todo("Se cortó la conexión: revisa el cable USB y repite la prueba.".into());
    }
    if want(5) && !c.lost { step_output(&mut c); }

    // Resumen
    println!("\n==================================================================");
    println!("  RESUMEN");
    println!("==================================================================");
    for r in &c.rows { println!(" [{:<5}] {:<46} {}", r.verdict.label(), r.name, r.detail); }
    if let Some(f) = consensus_factor(&c.factors).filter(|f| (f - 1.0).abs() > 0.05) {
        c.todo.push(format!("Escala coherente en varios giros: GYRO_FULL_DPS = {} (ahora {}) en crates/cloakpad-core/src/switch.rs, es decir {} °/s por LSB.", n(GYRO_FULL_DPS * f, 0), n(GYRO_FULL_DPS, 0), n(GYRO_FULL_DPS * f / COEF, 4)));
    }
    let worst = c.rows.iter().map(|r| r.verdict).max().unwrap_or(Verdict::Pass);
    let count = |v| c.rows.iter().filter(|r| r.verdict == v).count();
    println!("\n PASS: {}   AVISO: {}   FALLO: {}", count(Verdict::Pass), count(Verdict::Warn), count(Verdict::Fail));
    if c.todo.is_empty() && worst == Verdict::Pass { println!(" {}", if c.rows.len() > 2 { "Todo correcto en las pruebas realizadas: el giroscopio está bien orientado y escalado." } else { "Las pruebas ejecutadas han salido bien (faltan los movimientos para dar por bueno el giroscopio)." });
    } else if !c.todo.is_empty() {
        println!("\n Qué hacer:");
        for (i, t) in c.todo.iter().enumerate() { println!("  {}. {t}", i + 1); }
    }
    // Causa común cuando fallan los giros (todos o varios)
    let obs: Vec<(usize, [f32; 3])> = c.segs.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.angles))).collect();
    if let Some((causes, all)) = failure_causes(&obs) {
        println!("\n Causa probable ({}; ángulos medidos por gesto, °):", if all { format!("fallaron los {} giros medidos", obs.len()) } else { "solo se analizan los giros que fallaron".to_string() });
        for (i, a) in &obs { println!("   {:<5} x {:>8}  y {:>8}  z {:>8}   (esperado {}{}° en {})", MOVEMENTS[*i].id, ns(a[0], 1), ns(a[1], 1), ns(a[2], 1), if MOVEMENTS[*i].sign < 0.0 { "-" } else { "+" }, n(MOVEMENTS[*i].degrees, 0), AXIS_NAMES[MOVEMENTS[*i].axis]); }
        if causes.is_empty() { println!("   Ninguna causa común reconocible: los fallos no siguen un patrón único."); }
        for cause in &causes { println!("   * {}", describe_cause(cause)); }
    }
    if worst == Verdict::Fail { 1 } else { 0 }
}
