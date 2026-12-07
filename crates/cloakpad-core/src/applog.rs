//! Registro local de Cloakpad. SIEMPRE activo, SOLO en disco y SIN red: nada de lo que se escribe aquí sale
//! del equipo salvo que el usuario lo copie él mismo (ver `report.rs`, que además redacta datos personales).
//!
//! * Carpeta: `<carpeta de ajustes>/logs` (`%APPDATA%\cloakpad\logs` en Windows).
//! * Rotación: `cloakpad.log` + `cloakpad.1.log` … `cloakpad.4.log` (5 ficheros, ~512 KB cada uno).
//! * Formato: `2026-12-07 10:11:12.123Z INFO  mensaje` (UTC; una línea por evento).
//! * Antes de `init()` los mensajes se descartan: la CLI y los tests no escriben nada en disco.
//! * Qué NO se registra: pulsaciones ni valores de los sticks, títulos de ventanas. Los nombres de proceso/perfil
//!   solo aparecen entre marcas `[[proc:…]]` (ver [`proc_tag`]) para poder omitirlos al compartir un informe.
//!
//! Además: informe de cierre inesperado (`crash-*.txt`, escrito por el *panic hook*) y detección, en el arranque
//! siguiente, de que la sesión anterior terminó mal (fichero `running.flag`).
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering}, Mutex, MutexGuard, OnceLock, TryLockError},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_FILES: usize = 5;
pub const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_LINE_CHARS: usize = 2000;
const MAX_CRASH_FILES: usize = 5;
const FLAG: &str = "running.flag";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level { Info, Warn, Error }

impl Level {
    fn tag(self) -> &'static str {
        match self { Level::Info => "INFO ", Level::Warn => "WARN ", Level::Error => "ERROR" }
    }
}

/// Carpeta de los registros.
pub fn logs_dir() -> PathBuf { crate::platform::config_dir().join("logs") }

// ───────────────────────── escritor con rotación ─────────────────────────

/// Fichero de registro con rotación por tamaño. Abre en cada línea (así nada se pierde si el proceso muere).
pub struct LogFile {
    dir: PathBuf,
    max_bytes: u64,
    files: usize,
    size: u64,
}

impl LogFile {
    pub fn new(dir: &Path, max_bytes: u64, files: usize) -> std::io::Result<Self> {
        fs::create_dir_all(dir)?;
        let size = fs::metadata(dir.join("cloakpad.log")).map(|m| m.len()).unwrap_or(0);
        Ok(Self { dir: dir.to_path_buf(), max_bytes, files: files.max(1), size })
    }

    fn rotated(&self, i: usize) -> PathBuf { self.dir.join(format!("cloakpad.{i}.log")) }

    fn rotate(&mut self) {
        if self.files > 1 {
            let _ = fs::remove_file(self.rotated(self.files - 1));
            for i in (1..self.files - 1).rev() { let _ = fs::rename(self.rotated(i), self.rotated(i + 1)); }
            let _ = fs::rename(self.dir.join("cloakpad.log"), self.rotated(1));
        } else {
            let _ = fs::remove_file(self.dir.join("cloakpad.log"));
        }
        self.size = 0;
    }

    pub fn append(&mut self, line: &str) {
        let n = line.len() as u64 + 1;
        if self.size > 0 && self.size + n > self.max_bytes { self.rotate(); }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(self.dir.join("cloakpad.log")) {
            if writeln!(f, "{line}").is_ok() { self.size += n; }
        }
    }
}

static SINK: Mutex<Option<LogFile>> = Mutex::new(None);

fn sink() -> MutexGuard<'static, Option<LogFile>> { SINK.lock().unwrap_or_else(|e| e.into_inner()) }

/// Activa el registro en la carpeta estándar. Idempotente.
pub fn init() {
    let mut s = sink();
    if s.is_none() { *s = LogFile::new(&logs_dir(), MAX_FILE_BYTES, MAX_FILES).ok(); }
}

// ───────────────────────── formato ─────────────────────────

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    // Algoritmo de H. Hinnant (días desde 1970-01-01 → año, mes, día).
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + i64::from(m <= 2)), m, d)
}

/// `2026-12-07 10:11:12.123Z` (UTC).
pub fn fmt_ts(secs: u64, millis: u32) -> String {
    let (y, mo, d) = civil_from_days((secs / 86_400) as i64);
    let r = secs % 86_400;
    format!("{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}.{millis:03}Z", r / 3600, r % 3600 / 60, r % 60)
}

/// Marca de tiempo compacta para nombres de fichero: `20261207-101112`.
pub fn fmt_ts_file(secs: u64) -> String {
    let (y, mo, d) = civil_from_days((secs / 86_400) as i64);
    let r = secs % 86_400;
    format!("{y:04}{mo:02}{d:02}-{:02}{:02}{:02}", r / 3600, r % 3600 / 60, r % 60)
}

fn now() -> (u64, u32) {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_secs(), d.subsec_millis())
}

/// Una línea de registro lista para escribir (sin saltos de línea, longitud acotada).
pub fn format_line(secs: u64, millis: u32, level: Level, msg: &str) -> String {
    let mut m: String = msg.replace("\r\n", " | ").replace(['\n', '\r'], " | ");
    if m.chars().count() > MAX_LINE_CHARS {
        m = m.chars().take(MAX_LINE_CHARS).collect::<String>() + "…";
    }
    format!("{} {} {}", fmt_ts(secs, millis), level.tag(), m)
}

// ───────────────────────── API pública ─────────────────────────

pub fn log(level: Level, msg: impl AsRef<str>) {
    let (s, ms) = now();
    let line = format_line(s, ms, level, msg.as_ref());
    if let Some(f) = sink().as_mut() { f.append(&line); }
}

pub fn info(msg: impl AsRef<str>) { log(Level::Info, msg) }
pub fn warn(msg: impl AsRef<str>) { log(Level::Warn, msg) }
pub fn error(msg: impl AsRef<str>) { log(Level::Error, msg) }

/// Versión sin esperas para el *panic hook* (el pánico pudo ocurrir con el candado cogido).
fn error_nowait(msg: &str) {
    let (s, ms) = now();
    let line = format_line(s, ms, Level::Error, msg);
    match SINK.try_lock() {
        Ok(mut g) => { if let Some(f) = g.as_mut() { f.append(&line); } }
        Err(TryLockError::Poisoned(e)) => { if let Some(f) = e.into_inner().as_mut() { f.append(&line); } }
        Err(TryLockError::WouldBlock) => {}
    }
}

/// Marca un nombre de proceso/perfil dentro de un mensaje. [`strip_proc_tags`] lo quita o lo omite.
pub fn proc_tag(name: &str) -> String { format!("[[proc:{name}]]") }

/// Sustituye cada `[[proc:X]]` por `X` (`keep`) o por `<proceso omitido>`.
pub fn strip_proc_tags(text: &str, keep: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("[[proc:") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 7..];
        match after.find("]]") {
            Some(j) => {
                if keep { out.push_str(&after[..j]); } else { out.push_str("<proceso omitido>"); }
                rest = &after[j + 2..];
            }
            None => { out.push_str(&rest[i..]); rest = ""; }
        }
    }
    out.push_str(rest);
    out
}

/// Últimas `n` líneas del registro (de la más antigua a la más reciente), leyendo los ficheros rotados si hace falta.
pub fn tail_lines(n: usize) -> Vec<String> { tail_in(&logs_dir(), n) }

pub fn tail_in(dir: &Path, n: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // del más reciente (cloakpad.log) al más antiguo; se añade por delante
    let mut names = vec!["cloakpad.log".to_string()];
    names.extend((1..MAX_FILES).map(|i| format!("cloakpad.{i}.log")));
    for name in names {
        if out.len() >= n { break; }
        let Ok(bytes) = fs::read(dir.join(&name)) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        lines.extend(out);
        out = lines;
    }
    let skip = out.len().saturating_sub(n);
    out.split_off(skip)
}

// ───────────────────────── cierre inesperado ─────────────────────────

static CRASHED_THIS_SESSION: AtomicBool = AtomicBool::new(false);

/// Texto del informe de cierre inesperado (puro, para probarlo).
pub fn crash_report_text(version: &str, when: &str, thread: &str, message: &str, location: &str, backtrace: &str) -> String {
    format!(
        "Cloakpad - informe de cierre inesperado\nVersion: {version}\nFecha (UTC): {when}\nHilo: {thread}\nMensaje: {message}\nUbicacion: {location}\n\nBacktrace:\n{backtrace}\n"
    )
}

/// Instala el *panic hook*: escribe `crash-AAAAMMDD-HHMMSS.txt` en la carpeta de registros (mensaje, ubicación,
/// backtrace), lo anota en el registro y llama al hook anterior. Hay que llamar antes a `init()`.
pub fn install_panic_hook(version: &'static str) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        CRASHED_THIS_SESSION.store(true, Ordering::SeqCst);
        let message = match info.payload().downcast_ref::<&str>() {
            Some(s) => (*s).to_string(),
            None => info.payload().downcast_ref::<String>().cloned().unwrap_or_else(|| "(sin mensaje)".into()),
        };
        let location = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "(desconocida)".into());
        let thread = std::thread::current().name().unwrap_or("(sin nombre)").to_string();
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let (secs, ms) = now();
        let name = write_crash_report(&logs_dir(), version, &thread, &message, &location, &bt, secs, ms);
        error_nowait(&format!("PANIC en el hilo «{thread}» ({location}): {message} - informe: {}", name.as_deref().unwrap_or("(no se pudo escribir)")));
        prev(info);
    }));
}

/// Escribe `crash-AAAAMMDD-HHMMSS.txt` en `dir` (y poda los antiguos). Devuelve el nombre del fichero.
#[allow(clippy::too_many_arguments)]
pub fn write_crash_report(dir: &Path, version: &str, thread: &str, message: &str, location: &str, backtrace: &str, secs: u64, ms: u32) -> Option<String> {
    let text = crash_report_text(version, &fmt_ts(secs, ms), thread, message, location, backtrace);
    fs::create_dir_all(dir).ok()?;
    let name = format!("crash-{}.txt", fmt_ts_file(secs));
    fs::write(dir.join(&name), text).ok()?;
    prune_crashes(dir);
    Some(name)
}

fn crash_files(dir: &Path) -> Vec<(String, SystemTime)> {
    let mut v: Vec<(String, SystemTime)> = fs::read_dir(dir).into_iter().flatten().flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("crash-") && name.ends_with(".txt")) { return None; }
            Some((name, e.metadata().ok()?.modified().ok()?))
        })
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(&a.0))); // más reciente primero
    v
}

fn prune_crashes(dir: &Path) {
    for (name, _) in crash_files(dir).into_iter().skip(MAX_CRASH_FILES) { let _ = fs::remove_file(dir.join(name)); }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrevKind {
    /// Hubo un pánico (hay informe `crash-*.txt`).
    Panic,
    /// El proceso desapareció sin cerrar (matado, fallo nativo, corte de luz…) y no hay informe.
    Abrupt,
}

#[derive(Clone, Debug)]
pub struct PrevSession {
    pub kind: PrevKind,
    /// Nombre del informe `crash-*.txt`, si lo hay.
    pub crash_file: Option<String>,
    /// Contenido del informe (sin redactar; `report.rs` lo redacta al compartirlo).
    pub crash_text: Option<String>,
}

static PREVIOUS: OnceLock<Option<PrevSession>> = OnceLock::new();

/// Momento de arranque del sistema (segundos Unix), para no confundir un apagado/reinicio con un cierre brusco.
fn boot_unix() -> Option<u64> {
    #[cfg(windows)]
    {
        let ms = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
        return now().0.checked_sub(ms / 1000);
    }
    #[cfg(target_os = "linux")]
    {
        let up: f64 = fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()?;
        return now().0.checked_sub(up as u64);
    }
    #[allow(unreachable_code)]
    None
}

/// Lógica de `begin_session` sobre una carpeta concreta (para probarla).
pub fn begin_in(dir: &Path, boot: Option<u64>, version: &str) -> Option<PrevSession> {
    let _ = fs::create_dir_all(dir);
    let flag = dir.join(FLAG);
    let started = fs::metadata(&flag).ok().and_then(|m| m.modified().ok());
    let prev = started.and_then(|t0| {
        // ¿hay un informe de pánico de esa sesión (posterior a su arranque)?
        let crash = crash_files(dir).into_iter().find(|(_, t)| *t >= t0);
        if let Some((name, _)) = crash {
            let text = fs::read_to_string(dir.join(&name)).ok();
            return Some(PrevSession { kind: PrevKind::Panic, crash_file: Some(name), crash_text: text });
        }
        // sin informe: si el flag es anterior al último arranque del sistema, fue un apagado/reinicio normal
        let t0s = t0.duration_since(UNIX_EPOCH).ok()?.as_secs();
        if boot.is_some_and(|b| t0s + 2 < b) { return None; }
        Some(PrevSession { kind: PrevKind::Abrupt, crash_file: None, crash_text: None })
    });
    let _ = fs::write(&flag, format!("version={version}\npid={}\n", std::process::id()));
    prev
}

/// Cierre limpio: borra la marca de sesión (salvo que esta sesión haya tenido un pánico: así el aviso saldrá igual).
pub fn end_in(dir: &Path, crashed: bool) {
    if !crashed { let _ = fs::remove_file(dir.join(FLAG)); }
}

/// Al arrancar (con la instancia única ya obtenida): detecta si la sesión anterior terminó mal, lo anota en el
/// registro y deja la marca de esta sesión. Devuelve lo detectado (también disponible con [`previous_session`]).
pub fn begin_session(version: &str) -> Option<PrevSession> {
    init();
    let prev = begin_in(&logs_dir(), boot_unix(), version);
    match &prev {
        Some(p) if p.kind == PrevKind::Panic => warn(format!("Cierre inesperado detectado: la sesión anterior terminó con un pánico (informe {}).", p.crash_file.as_deref().unwrap_or("?"))),
        Some(_) => warn("Cierre inesperado detectado: la sesión anterior no terminó con normalidad y no dejó informe de pánico."),
        None => {}
    }
    let _ = PREVIOUS.set(prev.clone());
    prev
}

pub fn previous_session() -> Option<PrevSession> { PREVIOUS.get().cloned().flatten() }

/// Cierre normal de la aplicación.
pub fn end_session() {
    info("Cloakpad se cierra con normalidad.");
    end_in(&logs_dir(), CRASHED_THIS_SESSION.load(Ordering::SeqCst));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cloakpad-applog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn marca_de_tiempo() {
        assert_eq!(fmt_ts(0, 0), "1970-01-01 00:00:00.000Z");
        assert_eq!(fmt_ts(1_700_000_000, 42), "2023-11-14 22:13:20.042Z");
        assert_eq!(fmt_ts(951_782_400, 0), "2000-02-29 00:00:00.000Z"); // bisiesto
        assert_eq!(fmt_ts_file(1_700_000_000), "20231114-221320");
    }

    #[test]
    fn linea_sin_saltos_y_acotada() {
        let l = format_line(0, 0, Level::Warn, "a\nb\r\nc");
        assert_eq!(l, "1970-01-01 00:00:00.000Z WARN  a | b | c");
        let long = format_line(0, 0, Level::Info, &"x".repeat(5000));
        assert!(long.chars().count() < 2100 && long.ends_with('…'));
    }

    #[test]
    fn rotacion_maximo_cinco_ficheros() {
        let d = tmp("rot");
        let mut f = LogFile::new(&d, 200, 5).unwrap();
        for i in 0..200 { f.append(&format!("linea numero {i:04} con relleno para ocupar espacio")); }
        let n = fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("cloakpad")).count();
        assert_eq!(n, 5);
        for e in fs::read_dir(&d).unwrap().flatten() { assert!(e.metadata().unwrap().len() <= 200 + 80); }
        // lo más reciente se conserva y el orden es correcto
        let t = tail_in(&d, 3);
        assert_eq!(t.len(), 3);
        assert!(t[2].contains("0199") && t[0].contains("0197"), "{t:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn tail_cruza_ficheros_rotados() {
        let d = tmp("tail");
        let mut f = LogFile::new(&d, 100, 5).unwrap();
        for i in 0..12 { f.append(&format!("L{i:02} ................................")); }
        let all = tail_in(&d, 1000);
        assert!(all.len() > 5, "{all:?}");
        assert!(all.windows(2).all(|w| w[0] < w[1]), "orden cronológico: {all:?}");
        assert_eq!(all.last().unwrap()[..3], *"L11");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn escritura_desde_varios_hilos() {
        let d = tmp("hilos");
        let f = std::sync::Arc::new(Mutex::new(LogFile::new(&d, 1 << 20, 5).unwrap()));
        let hs: Vec<_> = (0..4).map(|t| {
            let f = f.clone();
            std::thread::spawn(move || for i in 0..50 { f.lock().unwrap().append(&format!("hilo {t} linea {i}")); })
        }).collect();
        for h in hs { h.join().unwrap(); }
        let lines = tail_in(&d, 1000);
        assert_eq!(lines.len(), 200);
        assert!(lines.iter().all(|l| l.starts_with("hilo ")));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn escribe_el_informe_de_cierre() {
        let d = tmp("crashw");
        let n = write_crash_report(&d, "9.9.9", "hilo-x", "mensaje", "src/a.rs:1:2", "frames", 1_700_000_000, 5).unwrap();
        assert_eq!(n, "crash-20231114-221320.txt");
        let t = fs::read_to_string(d.join(&n)).unwrap();
        assert!(t.contains("9.9.9") && t.contains("hilo-x") && t.contains("mensaje") && t.contains("src/a.rs:1:2") && t.contains("frames"));
        let _ = fs::remove_dir_all(&d);
    }

    /// De extremo a extremo con el hook real: `cargo test -p cloakpad-core panic_hook_e2e -- --ignored`
    /// (cambia APPDATA del proceso de prueba a una carpeta temporal; por eso no corre con los demás).
    #[test]
    #[ignore]
    fn panic_hook_e2e() {
        let d = tmp("e2e");
        std::env::set_var("APPDATA", &d);
        std::env::set_var("XDG_CONFIG_HOME", &d);
        init();
        assert!(begin_session("e2e").is_none());
        install_panic_hook("e2e");
        let r = std::thread::Builder::new().name("hilo-que-falla".into()).spawn(|| { info("antes del fallo"); panic!("fallo de prueba e2e"); }).unwrap().join();
        assert!(r.is_err());
        let dir = logs_dir();
        let crash = crash_files(&dir);
        assert_eq!(crash.len(), 1, "{crash:?}");
        let text = fs::read_to_string(dir.join(&crash[0].0)).unwrap();
        for s in ["fallo de prueba e2e", "hilo-que-falla", "applog.rs", "Backtrace:"] { assert!(text.contains(s), "{s}
{text}"); }
        let log = tail_lines(10).join("
");
        assert!(log.contains("antes del fallo") && log.contains("PANIC en el hilo"), "{log}");
        end_session(); // con pánico en la sesión, la marca se conserva
        assert!(dir.join(FLAG).exists());
        let p = begin_in(&dir, None, "e2e").unwrap();
        assert_eq!(p.kind, PrevKind::Panic);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn marcas_de_proceso() {
        let m = format!("Perfil {} activo; otro {}", proc_tag("eldenring.exe"), proc_tag("a b"));
        assert_eq!(strip_proc_tags(&m, true), "Perfil eldenring.exe activo; otro a b");
        assert_eq!(strip_proc_tags(&m, false), "Perfil <proceso omitido> activo; otro <proceso omitido>");
        assert_eq!(strip_proc_tags("sin marcas [[proc:abierta", false), "sin marcas [[proc:abierta");
    }

    #[test]
    fn informe_de_cierre() {
        let t = crash_report_text("0.1.0", "2026-01-01 00:00:00.000Z", "main", "boom", "a.rs:1:2", "bt");
        for s in ["0.1.0", "main", "boom", "a.rs:1:2", "Backtrace:\nbt"] { assert!(t.contains(s), "{s}"); }
    }

    #[test]
    fn deteccion_de_cierres_malos() {
        let d = tmp("sesion");
        // primer arranque: nada previo
        assert!(begin_in(&d, None, "t").is_none());
        // cierre limpio: la siguiente sesión no ve nada
        end_in(&d, false);
        assert!(begin_in(&d, None, "t").is_none());
        // sin cierre limpio y sin informe: cierre brusco
        let p = begin_in(&d, None, "t").unwrap();
        assert_eq!(p.kind, PrevKind::Abrupt);
        // ...salvo que el flag sea anterior al arranque del sistema (apagado/reinicio)
        let far = now().0 + 10_000;
        assert!(begin_in(&d, Some(far), "t").is_none());
        // con informe de pánico posterior al arranque de la sesión
        std::thread::sleep(std::time::Duration::from_millis(30));
        fs::write(d.join("crash-20990101-000000.txt"), "informe").unwrap();
        let p = begin_in(&d, None, "t").unwrap();
        assert_eq!(p.kind, PrevKind::Panic);
        assert_eq!(p.crash_file.as_deref(), Some("crash-20990101-000000.txt"));
        assert_eq!(p.crash_text.as_deref(), Some("informe"));
        // cierre «limpio» tras un pánico en la sesión: el flag se conserva
        end_in(&d, true);
        assert!(d.join(FLAG).exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn solo_se_guardan_cinco_informes() {
        let d = tmp("crashes");
        fs::create_dir_all(&d).unwrap();
        for i in 0..8 {
            fs::write(d.join(format!("crash-2026010{i}-000000.txt")), "x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        prune_crashes(&d);
        let left: Vec<_> = crash_files(&d).into_iter().map(|c| c.0).collect();
        assert_eq!(left.len(), MAX_CRASH_FILES);
        assert!(left.contains(&"crash-20260107-000000.txt".to_string()) && !left.contains(&"crash-20260100-000000.txt".to_string()));
        let _ = fs::remove_dir_all(&d);
    }
}
