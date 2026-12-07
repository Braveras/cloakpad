//! Registro del asistente `gyro-test`: todo lo que se imprime se copia a un `.txt` (sin colores ni retornos de
//! carro) y todas las muestras del giroscopio van a un `.csv`. Los dos archivos se escriben de forma incremental
//! y con flush en cada escritura: si el programa se interrumpe (Ctrl+C, error, ventana cerrada) queda lo ya hecho.
use cloakpad_core::switch::ImuCal;
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Columnas del CSV de datos (las líneas `M` son muestras y las `R` el resumen de cada prueba).
pub const CSV_HEADER: &str = "tipo,paso,prueba,intento,t_ms,gyro_x,gyro_y,gyro_z,raw_gx,raw_gy,raw_gz,acc_x,acc_y,acc_z,dt_ms,ang_x,ang_y,ang_z,duracion_s,pico_dps";

struct Session {
    log: Option<File>,
    csv: Option<File>,
    log_path: PathBuf,
    csv_path: PathBuf,
    cal: Option<ImuCal>,
    cur: (u8, String, u32),
    attempts: HashMap<(u8, String), u32>,
    last_t: Option<f32>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f)
}

/// Fecha y hora locales (año, mes, día, hora, minuto, segundo).
pub fn local_now() -> (u32, u32, u32, u32, u32, u32) {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime { y: u16, mo: u16, dow: u16, d: u16, h: u16, mi: u16, s: u16, ms: u16 }
        #[link(name = "kernel32")]
        extern "system" { fn GetLocalTime(t: *mut SystemTime); }
        let mut t = SystemTime::default();
        // SAFETY: `t` es un SYSTEMTIME válido y escribible.
        unsafe { GetLocalTime(&mut t) };
        (t.y as u32, t.mo as u32, t.d as u32, t.h as u32, t.mi as u32, t.s as u32)
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let (days, rem) = ((secs / 86400) as i64, secs % 86400);
        // días desde 1970-01-01 → fecha civil (UTC)
        let z = days + 719468;
        let era = z.div_euclid(146097);
        let doe = z.rem_euclid(146097);
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = (yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as u32;
        (y, m, d, (rem / 3600) as u32, (rem % 3600 / 60) as u32, (rem % 60) as u32)
    }
}

/// «2026-12-07 15:04:05»
pub fn now_text() -> String { let (y, mo, d, h, mi, s) = local_now(); format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}") }

/// Quita retornos de carro y secuencias de escape ANSI.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {}
            '\x1b' => { if it.peek() == Some(&'[') { it.next(); for n in it.by_ref() { if n.is_ascii_alphabetic() { break; } } } }
            c => out.push(c),
        }
    }
    out
}

/// Ruta absoluta legible (sin el prefijo `\\?\` de Windows).
fn absolute(p: &std::path::Path) -> PathBuf {
    let a = std::fs::canonicalize(p).unwrap_or_else(|_| std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf()));
    PathBuf::from(a.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// Crea `logs/` en el directorio de trabajo y abre los dos archivos con la fecha actual. Devuelve (txt, csv).
pub fn init() -> Result<(PathBuf, PathBuf), String> {
    let (y, mo, d, h, mi, s) = local_now();
    let stamp = format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}");
    let dir = PathBuf::from("logs");
    std::fs::create_dir_all(&dir).map_err(|e| format!("no se pudo crear la carpeta logs: {e}"))?;
    let dir = absolute(&dir);
    let (log_path, csv_path) = (dir.join(format!("gyro-test-resultado-{stamp}.txt")), dir.join(format!("gyro-test-datos-{stamp}.csv")));
    let log = File::create(&log_path).map_err(|e| format!("no se pudo crear {}: {e}", log_path.display()))?;
    let mut csv = File::create(&csv_path).map_err(|e| format!("no se pudo crear {}: {e}", csv_path.display()))?;
    let _ = writeln!(csv, "{CSV_HEADER}");
    let _ = csv.flush();
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(Session {
        log: Some(log), csv: Some(csv), log_path: log_path.clone(), csv_path: csv_path.clone(), cal: None,
        cur: (0, String::new(), 0), attempts: HashMap::new(), last_t: None,
    });
    Ok((log_path, csv_path))
}

/// Rutas absolutas (txt, csv) si el registro está activo.
pub fn paths() -> Option<(PathBuf, PathBuf)> { with(|s| (s.log_path.clone(), s.csv_path.clone())) }

/// Escribe en el `.txt` solamente (sin imprimir).
pub fn log_only(text: &str) {
    with(|s| if let Some(f) = s.log.as_mut() { let _ = f.write_all(clean(text).as_bytes()); let _ = f.flush(); });
}

/// Imprime en la consola y copia al registro.
pub fn emit(text: &str, newline: bool) {
    if newline { std::println!("{text}"); } else { std::print!("{text}"); }
    if newline { log_only(&format!("{text}\n")); } else { log_only(text); }
}

fn csv_line(line: &str) {
    with(|s| if let Some(f) = s.csv.as_mut() { let _ = writeln!(f, "{line}"); let _ = f.flush(); });
}

/// Línea de metadatos del CSV: `# clave=valor`.
pub fn csv_meta(key: &str, value: &str) { csv_line(&format!("# {key}={}", value.replace(['\n', '\r'], " "))); }

/// Calibración del IMU en uso (sirve para reconstruir el valor crudo de cada muestra).
pub fn set_cal(cal: ImuCal) { with(|s| s.cal = Some(cal)); }

/// Empieza una prueba (cada intento nuevo de la misma prueba tiene su propio número).
pub fn csv_begin(step: u8, id: &str, name: &str) {
    let attempt = with(|s| {
        let n = s.attempts.entry((step, id.to_string())).or_insert(0);
        *n += 1;
        s.cur = (step, id.to_string(), *n);
        s.last_t = None;
        *n
    }).unwrap_or(1);
    csv_line(&format!("# PRUEBA paso={step} id={id} intento={attempt} nombre={}", name.replace(',', ";")));
}

/// Una muestra (un informe del mando): `t_ms` desde el inicio de la prueba, giro calibrado (°/s, sin sesgo),
/// acelerómetro (g) y `bias` con el que se restó el sesgo. El valor crudo es la media de las 3 muestras del
/// informe reconstruida con la calibración (el mando solo expone la media), no un i16 exacto.
pub fn csv_sample(t_ms: f32, gyro: [f32; 3], accel: [f32; 3], bias: [f32; 3]) {
    let line = with(|s| {
        let cal = s.cal.unwrap_or(ImuCal::THEORETICAL);
        let dt = s.last_t.map_or(0.0, |l| (t_ms - l).clamp(0.0, 100.0));
        s.last_t = Some(t_ms);
        let raw = |i: usize| (gyro[i] + bias[i]) * (cal.gyro_coef[i] - cal.gyro_origin[i]) / cloakpad_core::switch::GYRO_FULL_DPS + cal.gyro_origin[i];
        format!("M,{},{},{},{t_ms:.2},{:.4},{:.4},{:.4},{:.1},{:.1},{:.1},{:.5},{:.5},{:.5},{dt:.2},,,,,",
            s.cur.0, s.cur.1, s.cur.2, gyro[0], gyro[1], gyro[2], raw(0), raw(1), raw(2), accel[0], accel[1], accel[2])
    });
    if let Some(l) = line { csv_line(&l); }
}

/// Línea de resumen de una prueba de giro: ángulos integrados, duración y pico.
pub fn csv_summary(angles: [f32; 3], duration_s: f32, peak_dps: f32) {
    with(|s| format!("R,{},{},{},,,,,,,,,,,,{:.3},{:.3},{:.3},{duration_s:.3},{peak_dps:.1}", s.cur.0, s.cur.1, s.cur.2, angles[0], angles[1], angles[2]))
        .map(|l| csv_line(&l));
}
