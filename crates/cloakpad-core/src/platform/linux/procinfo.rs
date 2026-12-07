//! Processes on Linux by reading `/proc`. The analysis of each process is pure (tested on any
//! system); only `scan` touches the file system.
//!
//! Names are normalized the same way as on Windows (`settings::normalize_exe`: lowercase and `.exe`), so
//! that an `eldenring.exe` profile works with both the native game and the Windows one under Wine/Proton.
//!
//! Wine/Proton: the process of a Windows game has the Wine loader as its `exe`
//! (`wine64-preloader`, `wine-preloader`…) and the real `.exe` shows up in `/proc/<pid>/cmdline`, e.g.
//! `Z:\home\u\.steam\steamapps\common\ELDEN RING\Game\eldenring.exe` (with or without Windows slashes).
//! `/proc/<pid>/comm` is truncated to 15 characters, so it is only used as a last resort.
use crate::procs::App;
use crate::settings::normalize_exe;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Wine loaders: their own name does not identify any game.
const WINE_LOADERS: &[&str] = &[
    "wine", "wine64", "wine-preloader", "wine64-preloader", "wine-stable", "wine-staging", "wine64-stable", "wine64-staging",
    "wineserver", "proton", "reaper", "pv-bwrap", "bwrap", "pressure-vessel-wrap", "srt-bwrap",
];

/// What is read from `/proc/<pid>`.
#[derive(Debug, Default, Clone)]
pub struct RawProc {
    /// Target of `/proc/<pid>/exe` (may not be readable).
    pub exe: Option<String>,
    /// Contents of `/proc/<pid>/comm` without the trailing newline.
    pub comm: Option<String>,
    /// Contents of `/proc/<pid>/cmdline` (NUL-separated arguments).
    pub cmdline: Vec<u8>,
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\u{5c}']).next().unwrap_or(path)
}

fn is_wine_loader(base: &str) -> bool {
    let b = base.to_lowercase();
    WINE_LOADERS.contains(&b.as_str())
}

/// `cmdline` arguments (without empty ones), as text.
pub fn split_cmdline(raw: &[u8]) -> Vec<String> {
    raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
}

/// Windows `.exe` paths that appear among the arguments (games under Wine/Proton).
fn windows_exes(args: &[String]) -> Vec<&str> {
    args.iter()
        .map(String::as_str)
        .filter(|a| a.len() > 4 && a.to_ascii_lowercase().ends_with(".exe"))
        .collect()
}

/// Executable names (normalized, deduplicated) that identify this process.
pub fn exes_of(p: &RawProc) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    fn add(out: &mut Vec<String>, name: &str) {
        if let Some(n) = normalize_exe(name) { if !out.contains(&n) { out.push(n); } }
    }
    let args = split_cmdline(&p.cmdline);
    let exe_base = p.exe.as_deref().map(|e| base_name(e.trim_end_matches(" (deleted)")).to_string());

    // 1. Windows `.exe` on the command line: Wine/Proton, or a launcher that passes them as an argument.
    //    Only accepted if the process IS a Wine loader or its argv[0] is already an `.exe`, so as not to
    //    confuse `bash -c "... foo.exe"` or an editor opening an `.exe` with the game itself.
    let loader = exe_base.as_deref().is_some_and(is_wine_loader)
        || args.first().is_some_and(|a| is_wine_loader(base_name(a)))
        || args.first().is_some_and(|a| a.to_ascii_lowercase().ends_with(".exe"));
    if loader {
        for w in windows_exes(&args) { add(&mut out, base_name(w)); }
    }
    // 2. The process's real executable (if it is not a Wine loader).
    if let Some(b) = exe_base.as_deref() {
        if !b.is_empty() && !is_wine_loader(b) { add(&mut out, b); }
    }
    // 3. No readable `exe` (another user's process): argv[0].
    if out.is_empty() {
        if let Some(a0) = args.first() {
            let b = base_name(a0);
            if !is_wine_loader(b) { add(&mut out, b); }
        }
    }
    // 4. Last resort: `comm` (truncated to 15 characters, which is why it goes last).
    if out.is_empty() {
        if let Some(c) = p.comm.as_deref() { if !is_wine_loader(c) { add(&mut out, c); } }
    }
    out
}

/// Full path of what is seen as "the application" (for the title in the profile list).
fn display_of(p: &RawProc) -> String {
    let args = split_cmdline(&p.cmdline);
    windows_exes(&args).first().map(|s| s.to_string())
        .or_else(|| p.exe.clone())
        .or_else(|| args.first().cloned())
        .unwrap_or_default()
}

/// Does it look like a game or an application the user would want to link to a profile?
/// On Linux there is no portable way to enumerate windows (X11/Wayland), so we use
/// Wine/Proton processes and those hanging under a Steam/Heroic/Lutris/GOG library.
pub fn looks_like_game(p: &RawProc) -> bool {
    let args = split_cmdline(&p.cmdline);
    let wine = !windows_exes(&args).is_empty()
        && (p.exe.as_deref().is_some_and(|e| is_wine_loader(base_name(e))) || args.first().is_some_and(|a| a.to_ascii_lowercase().ends_with(".exe")));
    let in_library = p.exe.as_deref().is_some_and(|e| {
        let e = e.to_lowercase();
        ["/steamapps/common/", "/games/", "/heroic/", "/lutris/", "/gog games/"].iter().any(|d| e.contains(d))
    });
    wine || in_library
}

/// All readable processes in `/proc`.
fn read_all(proc_root: &Path) -> Vec<RawProc> {
    let Ok(dir) = std::fs::read_dir(proc_root) else { return vec![] };
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .map(|e| {
            let d = e.path();
            RawProc {
                exe: std::fs::read_link(d.join("exe")).ok().map(|p| p.to_string_lossy().into_owned()),
                comm: std::fs::read_to_string(d.join("comm")).ok().map(|s| s.trim_end().to_string()),
                cmdline: std::fs::read(d.join("cmdline")).unwrap_or_default(),
            }
        })
        .collect()
}

pub fn running_exes_in(proc_root: &Path) -> HashSet<String> {
    read_all(proc_root).iter().flat_map(exes_of).collect()
}

pub fn visible_apps_in(proc_root: &Path, me: Option<&str>) -> Vec<App> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for p in read_all(proc_root).iter().filter(|p| looks_like_game(p)) {
        for exe in exes_of(p) {
            map.entry(exe).or_insert_with(|| display_of(p));
        }
    }
    map.into_iter()
        .filter(|(exe, _)| Some(exe.as_str()) != me && !crate::procs::is_noise(exe) && !NOISE.contains(&exe.as_str()))
        .map(|(exe, title)| App { exe, title })
        .collect()
}

/// Internal services of a Wine prefix and Steam utilities: never "the game".
const NOISE: &[&str] = &[
    "services.exe", "winedevice.exe", "plugplay.exe", "svchost.exe", "rpcss.exe", "wineboot.exe", "explorer.exe",
    "steam.exe", "steamwebhelper.exe", "gamescope.exe", "gamemoded.exe", "crashhandler.exe", "crashhandler64.exe",
    "start.exe", "conhost.exe", "winedbg.exe", "tabtip.exe",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(exe: Option<&str>, comm: Option<&str>, args: &[&str]) -> RawProc {
        let mut cmdline = Vec::new();
        for a in args { cmdline.extend_from_slice(a.as_bytes()); cmdline.push(0); }
        RawProc { exe: exe.map(String::from), comm: comm.map(String::from), cmdline }
    }

    #[test]
    fn proceso_nativo_usa_el_nombre_del_exe() {
        let p = raw(Some("/usr/bin/Firefox"), Some("firefox"), &["/usr/bin/firefox", "--new-tab"]);
        assert_eq!(exes_of(&p), vec!["firefox.exe"]);
    }

    #[test]
    fn exe_borrado_pierde_el_sufijo() {
        let p = raw(Some("/opt/juego/game (deleted)"), None, &["/opt/juego/game"]);
        assert_eq!(exes_of(&p), vec!["game.exe"]);
    }

    #[test]
    fn juego_de_windows_bajo_proton_se_ve_por_su_cmdline() {
        let p = raw(
            Some("/home/u/.steam/steamapps/common/Proton 9.0/files/bin/wine64-preloader"),
            Some("eldenring.exe"),
            &["Z:\\home\\u\\.steam\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe"],
        );
        assert_eq!(exes_of(&p), vec!["eldenring.exe"]);
        assert!(looks_like_game(&p));
    }

    #[test]
    fn wine_con_ruta_unix_y_nombre_largo_no_depende_de_comm() {
        // comm truncated to 15: "reallylongnamegam"; the good name is in the cmdline
        let p = raw(Some("/usr/bin/wine-preloader"), Some("reallylongnameg"), &["/usr/bin/wine-preloader", "/games/ReallyLongNameGame.exe", "-windowed"]);
        assert_eq!(exes_of(&p), vec!["reallylongnamegame.exe"]);
    }

    #[test]
    fn un_exe_pasado_como_argumento_a_un_programa_normal_no_cuenta() {
        let p = raw(Some("/usr/bin/vim"), Some("vim"), &["vim", "setup.exe"]);
        assert_eq!(exes_of(&p), vec!["vim.exe"]);
        let sh = raw(Some("/usr/bin/bash"), Some("bash"), &["bash", "-c", "wine foo.exe"]);
        assert_eq!(exes_of(&sh), vec!["bash.exe"]);
        assert!(!looks_like_game(&p));
    }

    #[test]
    fn cargador_de_wine_sin_exe_no_aporta_nombre() {
        let p = raw(Some("/usr/bin/wineserver"), Some("wineserver"), &["wineserver", "-p"]);
        assert!(exes_of(&p).is_empty());
    }

    #[test]
    fn sin_exe_legible_cae_a_argv0_y_luego_a_comm() {
        assert_eq!(exes_of(&raw(None, Some("zsh"), &["-zsh"])), vec!["-zsh.exe"]);
        assert_eq!(exes_of(&raw(None, Some("kworker"), &[])), vec!["kworker.exe"]);
        assert!(exes_of(&raw(None, None, &[])).is_empty());
    }

    #[test]
    fn juegos_de_biblioteca_nativos_se_ofrecen() {
        let p = raw(Some("/home/u/.steam/steamapps/common/Hades/Hades"), Some("Hades"), &["/home/u/.steam/steamapps/common/Hades/Hades"]);
        assert!(looks_like_game(&p));
        assert_eq!(exes_of(&p), vec!["hades.exe"]);
    }

    #[test]
    fn cmdline_se_divide_por_nul() {
        assert_eq!(split_cmdline(b"a\0b c\0\0d\0"), vec!["a", "b c", "d"]);
        assert!(split_cmdline(b"").is_empty());
    }
}
