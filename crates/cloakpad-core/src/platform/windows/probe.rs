//! Backend Windows: textos del diagnóstico, prueba de visibilidad y volcado de estado de HidHide.
use super::hidhide::HidHide;
use crate::diag::{Check, Facts, Level, EXIT_HIDDEN, EXIT_VISIBLE};

fn c(level: Level, title: &str, detail: impl Into<String>) -> Check {
    Check { level, title: title.into(), detail: detail.into(), fix: None }
}

/// Estado de HidHide y ViGEmBus.
pub fn backend_checks(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    match f.hider_ok {
        Some(true) => out.push(c(Level::Ok, "HidHide", "Instalado y accesible.")),
        Some(false) => out.push(c(Level::Error, "HidHide", "No se puede acceder. Instálalo o reinicia el equipo si acabas de instalarlo.")),
        None => out.push(c(Level::Ok, "HidHide", "En uso por Cloakpad ahora mismo.")),
    }
    if f.virtual_ok {
        out.push(c(Level::Ok, "ViGEmBus", "Instalado y accesible."));
    } else {
        out.push(c(Level::Error, "ViGEmBus", "No se puede conectar con el bus de mandos virtuales. Instala ViGEmBus."));
    }
    out
}

/// Resultado de la prueba «¿ve un programa ajeno el mando físico?» ya traducido a comprobaciones.
pub fn visibility_checks(vid: u16, pid: u16) -> Vec<Check> {
    vec![match probe_visible(vid, pid) {
        Ok(false) => c(Level::Ok, "Mando oculto", "Un programa cualquiera no ve el mando físico; solo el virtual."),
        Ok(true) => c(
            Level::Error,
            "El mando físico sigue visible",
            "Un programa ajeno a Cloakpad sigue viendo el mando físico, así que los juegos lo verán doble. \
             Comprueba que otro programa (antivirus, Steam, otro HidHide) no haya cambiado la lista de HidHide.",
        ),
        Err(e) => c(Level::Warn, "Prueba de visibilidad", format!("No se pudo comprobar: {e}")),
    }]
}

/// Lanza una copia de este ejecutable desde %TEMP% (su ruta NO está en la lista blanca de HidHide,
/// así que se comporta como cualquier juego) y pregunta si ve el mando físico.
pub fn probe_visible(vid: u16, pid: u16) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    use std::time::{Duration, Instant};
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = std::env::temp_dir().join("cloakpad-probe");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let copy = dir.join(format!("probe-{}.exe", std::process::id()));
    std::fs::copy(&me, &copy).map_err(|e| format!("no se pudo copiar el ejecutable: {e}"))?;
    let result = (|| {
        let mut child = std::process::Command::new(&copy)
            .arg("--probe-visible")
            .arg(format!("{vid:04x}:{pid:04x}"))
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .map_err(|e| format!("no se pudo lanzar la prueba: {e}"))?;
        let t0 = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(st)) => {
                    return match st.code() {
                        Some(EXIT_VISIBLE) => Ok(true),
                        Some(EXIT_HIDDEN) => Ok(false),
                        other => Err(format!("la prueba terminó con un código inesperado ({other:?})")),
                    }
                }
                Ok(None) if t0.elapsed() > Duration::from_secs(8) => {
                    let _ = child.kill();
                    return Err("la prueba tardó demasiado".into());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(e.to_string()),
            }
        }
    })();
    let _ = std::fs::remove_file(&copy); // si el antivirus la retiene, se limpia en la siguiente
    result
}

/// Volcado de las listas de HidHide (comando `hh-status` de la CLI).
pub fn status_report() -> Result<String, String> {
    let hh = HidHide::open().map_err(|e| format!("No se pudo abrir HidHide: {e}"))?;
    Ok(format!(
        "Cloak activo:      {:?}\nWhitelist inversa: {:?}\nWhitelist (apps con acceso): {:#?}\nBlacklist (dispositivos ocultos): {:#?}",
        hh.is_active(), hh.is_whitelist_inverse(), hh.whitelist(), hh.blacklist()
    ))
}
