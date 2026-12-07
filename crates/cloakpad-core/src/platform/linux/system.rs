//! Resto de integraciones de Linux: procesos, autoarranque, instancia única, lanzar programas,
//! diagnóstico y rutas.
use super::{desktop, hide, ids, procinfo, sys, udev, virtual_pad};
use crate::diag::{Check, Facts, Level};
use crate::procs::App;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ── rutas ──

/// `$XDG_CONFIG_HOME/cloakpad` o `~/.config/cloakpad`.
pub fn config_dir() -> PathBuf {
    crate::platform::paths::config_dir_xdg(sys::env("XDG_CONFIG_HOME").as_deref(), sys::env("HOME").as_deref())
}

// ── procesos ──

pub fn running_exes() -> HashSet<String> {
    procinfo::running_exes_in(Path::new("/proc"))
}

pub fn visible_apps() -> Vec<App> {
    let me = std::env::current_exe().ok().and_then(|p| crate::settings::normalize_exe(&p.to_string_lossy()));
    procinfo::visible_apps_in(Path::new("/proc"), me.as_deref())
}

// ── autoarranque ──

fn autostart_file() -> PathBuf {
    desktop::entry_path(&desktop::autostart_dir(sys::env("XDG_CONFIG_HOME").as_deref(), sys::env("HOME").as_deref()))
}

pub fn autostart_is_enabled() -> bool { autostart_file().exists() }

pub fn autostart_set_enabled(on: bool) -> Result<(), String> {
    let path = autostart_file();
    if !on {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("no se pudo borrar {}: {e}", path.display())),
        };
    }
    // En un AppImage `current_exe` apunta a un montaje temporal: lo estable es $APPIMAGE.
    let exe = match sys::env("APPIMAGE") {
        Some(a) => a,
        None => std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned(),
    };
    let dir = path.parent().ok_or("ruta de autoarranque inválida")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    let tmp = path.with_extension("desktop.tmp");
    std::fs::write(&tmp, desktop::entry(&exe)).map_err(|e| format!("no se pudo escribir {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("no se pudo crear {}: {e}", path.display()))
}

// ── instancia única ──

/// Bloqueo de archivo (`flock`) exclusivo y no bloqueante. El kernel lo libera solo al morir el proceso.
pub struct InstanceLock { _file: File }

fn lock_file_path() -> PathBuf {
    match sys::env("XDG_RUNTIME_DIR").filter(|d| d.starts_with('/') && Path::new(d).is_dir()) {
        Some(d) => PathBuf::from(d).join("cloakpad.lock"),
        None => config_dir().join("instance.lock"),
    }
}

impl InstanceLock {
    /// `None` si ya hay otra instancia en ejecución.
    pub fn acquire() -> Option<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let p = lock_file_path();
        if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
        let file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).mode(0o600).custom_flags(libc::O_CLOEXEC).open(&p).ok()?;
        // SAFETY: descriptor válido y propio; `flock` no toca memoria.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 { return None; }
        let pid = crate::lock::pid_file();
        if let Some(dir) = pid.parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(pid, std::process::id().to_string());
        Some(Self { _file: file })
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) { crate::lock::clear_pid_file(); }
}

/// En Linux no hay una forma portable de traer al frente la ventana de otra instancia (Wayland no
/// lo permite a un proceso ajeno): se devuelve `false` y la segunda instancia simplemente termina.
pub fn focus_primary() -> bool { false }

// ── lanzar programas ──

/// Lanza el programa sin shell, sin heredar la terminal, y recoge su estado en un hilo (sin zombis).
fn spawn_detached(cmd: &mut Command) -> io::Result<()> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

/// `xdg-open <url>`: la URL ya pasó la lista cerrada (`launch::url_allowed`) y va como un único argumento.
pub fn open_url_unchecked(url: &str) -> Result<(), String> {
    spawn_detached(Command::new("xdg-open").arg(url))
        .map_err(|e| format!("No se pudo abrir el navegador con xdg-open: {e}"))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file()))
}

/// Linux no tiene un «joy.cpl»: se abre `jstest-gtk` si está instalado.
pub fn open_game_controllers() -> Result<(), String> {
    match find_in_path("jstest-gtk") {
        Some(p) => spawn_detached(&mut Command::new(p)).map_err(|e| format!("No se pudo abrir jstest-gtk: {e}")),
        None => Err("En Linux no hay un panel de mandos estándar. Instala jstest-gtk (sudo apt install jstest-gtk, \
                     sudo dnf install jstest-gtk, sudo pacman -S jstest-gtk) o usa «evtest» en una terminal.".into()),
    }
}

// ── diagnóstico ──

fn c(level: Level, title: &str, detail: impl Into<String>) -> Check {
    Check { level, title: title.into(), detail: detail.into(), fix: None }
}

/// Estado del ocultador (evdev), del mando virtual (uinput) y de los permisos de hidraw.
pub fn backend_checks(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    match f.hider_ok {
        None => out.push(c(Level::Ok, "Acceso a evdev", "En uso por Cloakpad ahora mismo.")),
        Some(true) => out.push(c(Level::Ok, "Acceso a evdev", "Cloakpad puede agarrar los mandos en /dev/input (EVIOCGRAB).")),
        Some(false) => {
            let (_, _, err) = hide::evdev_access();
            let detail = udev::evdev_advice(err.unwrap_or(io::ErrorKind::PermissionDenied));
            out.push(c(Level::Error, "Acceso a evdev", detail));
        }
    }
    if f.virtual_ok {
        out.push(c(Level::Ok, "Acceso a /dev/uinput", "Cloakpad puede crear el mando virtual."));
    } else {
        let detail = virtual_pad::uinput_error().map(udev::uinput_advice).unwrap_or_else(|| {
            format!("No se puede crear el mando virtual con uinput. {}", udev::RULES_HOWTO)
        });
        out.push(c(Level::Error, "Acceso a /dev/uinput", detail));
    }
    out.push(hidraw_check());
    out
}

/// ¿Puede el usuario abrir los `/dev/hidraw*`? (Cloakpad lee los mandos por ahí.) Solo avisa (Warn):
/// puede que simplemente no haya mandos, o que los de tu mando se abran bien aunque otros no.
fn hidraw_check() -> Check {
    let nodes: Vec<PathBuf> = std::fs::read_dir("/dev")
        .map(|rd| rd.flatten().filter(|e| ids::hidraw_name(&e.path().to_string_lossy()).is_some()).map(|e| e.path()).collect())
        .unwrap_or_default();
    if nodes.is_empty() { return c(Level::Info, "Acceso a hidraw", "No hay dispositivos /dev/hidraw*."); }
    let mut ok = 0;
    let mut err = None;
    for n in &nodes {
        match sys::open(n, true, true) { Ok(_) => ok += 1, Err(e) => { err.get_or_insert(e.kind()); } }
    }
    if ok > 0 {
        c(Level::Ok, "Acceso a hidraw", format!("Cloakpad puede leer {ok} de {} dispositivos /dev/hidraw*.", nodes.len()))
    } else {
        c(Level::Warn, "Acceso a hidraw", udev::hidraw_advice(err.unwrap_or(io::ErrorKind::PermissionDenied)))
    }
}

/// Comprueba si el mando físico sigue visible para otros programas: a nivel evdev se prueba intentando
/// agarrarlo (`EBUSY` = lo tiene agarrado Cloakpad). También avisa de lo que el agarre NO cubre (hidraw).
pub fn visibility_checks(vid: u16, pid: u16) -> Vec<Check> {
    let mut out = Vec::new();
    match hide::grab_state(vid, pid) {
        Some(true) => out.push(c(
            Level::Ok,
            "Mando agarrado (evdev)",
            "Cloakpad tiene el mando en exclusiva: los programas que lo lean por /dev/input no reciben sus eventos; solo ven el virtual.",
        )),
        Some(false) => out.push(c(
            Level::Error,
            "El mando físico NO está agarrado",
            "Se pudo agarrar el mando desde la prueba, así que Cloakpad no lo tenía en exclusiva. Desactiva y vuelve a activar Cloak.",
        )),
        None => out.push(c(Level::Warn, "Prueba de visibilidad", "No se pudo comprobar el agarre del mando (¿permisos de /dev/input?).")),
    }
    out.push(c(
        Level::Info,
        "Limitación en Linux: hidraw",
        format!(
            "El agarre solo oculta los eventos de /dev/input. Programas que lean el mando por hidraw (SDL con HIDAPI, Steam Input) \
             pueden seguir viéndolo y los juegos lo verían doble. Si pasa: desactiva Steam Input para ese juego, o lanza el juego con \
             SDL_JOYSTICK_HIDAPI=0 o SDL_GAMECONTROLLER_IGNORE_DEVICES=0x{vid:04x}/0x{pid:04x}."
        ),
    ));
    out
}

/// Volcado de estado para `cloakpad-cli hh-status`.
pub fn status_report() -> Result<String, String> {
    let pads = ids::gamepad_event_nodes();
    let (total, ok, _) = hide::evdev_access();
    let mut s = String::new();
    s.push_str(&format!("Backend: Linux (evdev EVIOCGRAB + uinput)\nNodos evdev de mandos: {total} (abribles: {ok})\n"));
    for n in &pads { s.push_str(&format!("  {}\n", n.display())); }
    s.push_str(&match virtual_pad::virtual_check() { Ok(()) => "/dev/uinput: accesible\n".to_string(), Err(e) => format!("/dev/uinput: {e}\n") });
    s.push_str("Estado a restaurar: ninguno (el agarre se libera al soltarlo o al terminar el proceso)");
    Ok(s)
}
