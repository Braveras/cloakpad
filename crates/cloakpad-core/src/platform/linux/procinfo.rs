//! Procesos en Linux leyendo `/proc`. El análisis de cada proceso es puro (se prueba en cualquier
//! sistema); solo `scan` toca el sistema de archivos.
//!
//! Nombres normalizados igual que en Windows (`settings::normalize_exe`: minúsculas y `.exe`), de modo
//! que un perfil `eldenring.exe` funciona con el juego nativo y con el de Windows bajo Wine/Proton.
//!
//! Wine/Proton: el proceso de un juego de Windows tiene como `exe` el cargador de Wine
//! (`wine64-preloader`, `wine-preloader`…) y el `.exe` real aparece en `/proc/<pid>/cmdline`, p. ej.
//! `Z:\home\u\.steam\steamapps\common\ELDEN RING\Game\eldenring.exe` (con o sin barras de Windows).
//! `/proc/<pid>/comm` se trunca a 15 caracteres, así que solo se usa como último recurso.
use crate::procs::App;
use crate::settings::normalize_exe;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Cargadores de Wine: su propio nombre no identifica ningún juego.
const WINE_LOADERS: &[&str] = &[
    "wine", "wine64", "wine-preloader", "wine64-preloader", "wine-stable", "wine-staging", "wine64-stable", "wine64-staging",
    "wineserver", "proton", "reaper", "pv-bwrap", "bwrap", "pressure-vessel-wrap", "srt-bwrap",
];

/// Lo que se lee de `/proc/<pid>`.
#[derive(Debug, Default, Clone)]
pub struct RawProc {
    /// Destino de `/proc/<pid>/exe` (puede no ser legible).
    pub exe: Option<String>,
    /// Contenido de `/proc/<pid>/comm` sin el salto de línea.
    pub comm: Option<String>,
    /// Contenido de `/proc/<pid>/cmdline` (argumentos separados por NUL).
    pub cmdline: Vec<u8>,
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\u{5c}']).next().unwrap_or(path)
}

fn is_wine_loader(base: &str) -> bool {
    let b = base.to_lowercase();
    WINE_LOADERS.contains(&b.as_str())
}

/// Argumentos de `cmdline` (sin vacíos), como texto.
pub fn split_cmdline(raw: &[u8]) -> Vec<String> {
    raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
}

/// Rutas de `.exe` de Windows que aparecen entre los argumentos (juegos bajo Wine/Proton).
fn windows_exes(args: &[String]) -> Vec<&str> {
    args.iter()
        .map(String::as_str)
        .filter(|a| a.len() > 4 && a.to_ascii_lowercase().ends_with(".exe"))
        .collect()
}

/// Nombres de ejecutable (normalizados, sin repetir) que identifican este proceso.
pub fn exes_of(p: &RawProc) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    fn add(out: &mut Vec<String>, name: &str) {
        if let Some(n) = normalize_exe(name) { if !out.contains(&n) { out.push(n); } }
    }
    let args = split_cmdline(&p.cmdline);
    let exe_base = p.exe.as_deref().map(|e| base_name(e.trim_end_matches(" (deleted)")).to_string());

    // 1. `.exe` de Windows en la línea de comandos: Wine/Proton, o un lanzador que los pasa como argumento.
    //    Solo se acepta si el proceso ES un cargador de Wine o su argv[0] ya es un `.exe`, para no
    //    confundir `bash -c "... foo.exe"` o un editor abriendo un `.exe` con el propio juego.
    let loader = exe_base.as_deref().is_some_and(is_wine_loader)
        || args.first().is_some_and(|a| is_wine_loader(base_name(a)))
        || args.first().is_some_and(|a| a.to_ascii_lowercase().ends_with(".exe"));
    if loader {
        for w in windows_exes(&args) { add(&mut out, base_name(w)); }
    }
    // 2. El ejecutable real del proceso (si no es un cargador de Wine).
    if let Some(b) = exe_base.as_deref() {
        if !b.is_empty() && !is_wine_loader(b) { add(&mut out, b); }
    }
    // 3. Sin `exe` legible (proceso de otro usuario): argv[0].
    if out.is_empty() {
        if let Some(a0) = args.first() {
            let b = base_name(a0);
            if !is_wine_loader(b) { add(&mut out, b); }
        }
    }
    // 4. Último recurso: `comm` (truncado a 15 caracteres, por eso va el último).
    if out.is_empty() {
        if let Some(c) = p.comm.as_deref() { if !is_wine_loader(c) { add(&mut out, c); } }
    }
    out
}

/// Ruta completa de lo que se ve como "la aplicación" (para el título en la lista de perfiles).
fn display_of(p: &RawProc) -> String {
    let args = split_cmdline(&p.cmdline);
    windows_exes(&args).first().map(|s| s.to_string())
        .or_else(|| p.exe.clone())
        .or_else(|| args.first().cloned())
        .unwrap_or_default()
}

/// ¿Parece un juego o una aplicación que el usuario querría vincular a un perfil?
/// En Linux no hay una forma portable de enumerar ventanas (X11/Wayland), así que se usan
/// los procesos de Wine/Proton y los que cuelgan de una biblioteca de Steam/Heroic/Lutris/GOG.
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

/// Todos los procesos legibles de `/proc`.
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

/// Servicios internos de un prefijo de Wine y utilidades de Steam: nunca son "el juego".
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
        // comm truncado a 15: "reallylongnamegam"; el nombre bueno está en el cmdline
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
