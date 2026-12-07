//! Remaining Linux integrations: processes, autostart, single instance, launching programs,
//! diagnostics and paths.
use super::{desktop, hide, ids, procinfo, sys, udev, virtual_pad};
use crate::diag::{Check, Facts, Level};
use crate::procs::App;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ── paths ──

/// `$XDG_CONFIG_HOME/cloakpad` or `~/.config/cloakpad`.
pub fn config_dir() -> PathBuf {
    crate::platform::paths::config_dir_xdg(sys::env("XDG_CONFIG_HOME").as_deref(), sys::env("HOME").as_deref())
}

// ── processes ──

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
            Err(e) => Err(format!("could not delete {}: {e}", path.display())),
        };
    }
    // In an AppImage `current_exe` points to a temporary mount: the stable one is $APPIMAGE.
    let exe = match sys::env("APPIMAGE") {
        Some(a) => a,
        None => std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned(),
    };
    let dir = path.parent().ok_or("invalid autostart path")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let tmp = path.with_extension("desktop.tmp");
    std::fs::write(&tmp, desktop::entry(&exe)).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("could not create {}: {e}", path.display()))
}

// ── single instance ──

/// Exclusive, non-blocking file lock (`flock`). The kernel releases it on its own when the process dies.
pub struct InstanceLock { _file: File }

fn lock_file_path() -> PathBuf {
    match sys::env("XDG_RUNTIME_DIR").filter(|d| d.starts_with('/') && Path::new(d).is_dir()) {
        Some(d) => PathBuf::from(d).join("cloakpad.lock"),
        None => config_dir().join("instance.lock"),
    }
}

impl InstanceLock {
    /// `None` if another instance is already running.
    pub fn acquire() -> Option<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let p = lock_file_path();
        if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
        let file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).mode(0o600).custom_flags(libc::O_CLOEXEC).open(&p).ok()?;
        // SAFETY: valid, owned descriptor; `flock` does not touch memory.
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

/// On Linux there is no portable way to bring another instance's window to the front (Wayland does not
/// allow it for a foreign process): `false` is returned and the second instance simply exits.
pub fn focus_primary() -> bool { false }

// ── lanzar programas ──

/// Launches the program without a shell, without inheriting the terminal, and collects its status on a thread (no zombies).
fn spawn_detached(cmd: &mut Command) -> io::Result<()> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

/// `xdg-open <url>`: the URL already passed the closed list (`launch::url_allowed`) and goes as a single argument.
pub fn open_url_unchecked(url: &str) -> Result<(), String> {
    spawn_detached(Command::new("xdg-open").arg(url))
        .map_err(|e| format!("Could not open the browser with xdg-open: {e}"))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file()))
}

/// Linux has no "joy.cpl": `jstest-gtk` is opened if installed.
pub fn open_game_controllers() -> Result<(), String> {
    match find_in_path("jstest-gtk") {
        Some(p) => spawn_detached(&mut Command::new(p)).map_err(|e| format!("Could not open jstest-gtk: {e}")),
        None => Err("There is no standard gamepad panel on Linux. Install jstest-gtk (sudo apt install jstest-gtk, \
                     sudo dnf install jstest-gtk, sudo pacman -S jstest-gtk) or use `evtest` in a terminal.".into()),
    }
}

// ── diagnostics ──

fn c(level: Level, title: &str, detail: impl Into<String>) -> Check {
    Check { level, title: title.into(), detail: detail.into(), fix: None }
}

/// State of the hider (evdev), the virtual controller (uinput) and hidraw permissions.
pub fn backend_checks(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    match f.hider_ok {
        None => out.push(c(Level::Ok, "evdev access", "En uso por Cloakpad ahora mismo.")),
        Some(true) => out.push(c(Level::Ok, "evdev access", "Cloakpad can grab controllers in /dev/input (EVIOCGRAB).")),
        Some(false) => {
            let (_, _, err) = hide::evdev_access();
            let detail = udev::evdev_advice(err.unwrap_or(io::ErrorKind::PermissionDenied));
            out.push(c(Level::Error, "evdev access", detail));
        }
    }
    if f.virtual_ok {
        out.push(c(Level::Ok, "/dev/uinput access", "Cloakpad can create the virtual controller."));
    } else {
        let detail = virtual_pad::uinput_error().map(udev::uinput_advice).unwrap_or_else(|| {
            format!("Cannot create the virtual controller with uinput. {}", udev::RULES_HOWTO)
        });
        out.push(c(Level::Error, "/dev/uinput access", detail));
    }
    out.push(hidraw_check());
    out
}

/// Can the user open `/dev/hidraw*`? (Cloakpad reads controllers through them.) Only warns (Warn):
/// maybe there are simply no controllers, or those of your controller open fine even if others do not.
fn hidraw_check() -> Check {
    let nodes: Vec<PathBuf> = std::fs::read_dir("/dev")
        .map(|rd| rd.flatten().filter(|e| ids::hidraw_name(&e.path().to_string_lossy()).is_some()).map(|e| e.path()).collect())
        .unwrap_or_default();
    if nodes.is_empty() { return c(Level::Info, "hidraw access", "There are no /dev/hidraw* devices."); }
    let mut ok = 0;
    let mut err = None;
    for n in &nodes {
        match sys::open(n, true, true) { Ok(_) => ok += 1, Err(e) => { err.get_or_insert(e.kind()); } }
    }
    if ok > 0 {
        c(Level::Ok, "hidraw access", format!("Cloakpad can read {ok} of {} /dev/hidraw* devices.", nodes.len()))
    } else {
        c(Level::Warn, "hidraw access", udev::hidraw_advice(err.unwrap_or(io::ErrorKind::PermissionDenied)))
    }
}

/// Checks whether the physical controller is still visible to other programs: at evdev level it is tested by trying
/// to grab it (`EBUSY` = Cloakpad holds the grab). It also warns about what the grab does NOT cover (hidraw).
pub fn visibility_checks(vid: u16, pid: u16) -> Vec<Check> {
    let mut out = Vec::new();
    match hide::grab_state(vid, pid) {
        Some(true) => out.push(c(
            Level::Ok,
            "Mando agarrado (evdev)",
            "Cloakpad holds the controller exclusively: programs that read it through /dev/input do not receive its events; they only see the virtual one.",
        )),
        Some(false) => out.push(c(
            Level::Error,
            "The physical controller is NOT grabbed",
            "The test could grab the controller, so Cloakpad did not hold it exclusively. Turn Cloak off and on again.",
        )),
        None => out.push(c(Level::Warn, "Prueba de visibilidad", "Could not check the controller grab (/dev/input permissions?).")),
    }
    out.push(c(
        Level::Info,
        "Linux limitation: hidraw",
        format!(
            "The grab only hides /dev/input events. Programs that read the controller through hidraw (SDL with HIDAPI, Steam Input) \
             may still see it and games would see it twice. If that happens: disable Steam Input for that game, or launch the game with \
             SDL_JOYSTICK_HIDAPI=0 or SDL_GAMECONTROLLER_IGNORE_DEVICES=0x{vid:04x}/0x{pid:04x}."
        ),
    ));
    out
}

/// State dump for `cloakpad-cli hh-status`.
pub fn status_report() -> Result<String, String> {
    let pads = ids::gamepad_event_nodes();
    let (total, ok, _) = hide::evdev_access();
    let mut s = String::new();
    s.push_str(&format!("Backend: Linux (evdev EVIOCGRAB + uinput)\nController evdev nodes: {total} (openable: {ok})\n"));
    for n in &pads { s.push_str(&format!("  {}\n", n.display())); }
    s.push_str(&match virtual_pad::virtual_check() { Ok(()) => "/dev/uinput: accesible\n".to_string(), Err(e) => format!("/dev/uinput: {e}\n") });
    s.push_str("State to restore: none (the grab is released when dropped or when the process ends)");
    Ok(s)
}
