//! Diagnóstico: comprueba por qué un juego podría ver el mando dos veces (o no verlo)
//! y propone arreglos. Se ejecuta dentro del hilo del motor (HidHide solo admite un handle).
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level { Ok, Info, Warn, Error }

#[derive(Serialize, Clone, Debug)]
pub struct Check {
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// Acción que la interfaz puede ofrecer para arreglarlo: "restore" | "recalibrate" | …
    pub fix: Option<&'static str>,
}

fn c(level: Level, title: &str, detail: impl Into<String>) -> Check {
    Check { level, title: title.into(), detail: detail.into(), fix: None }
}

/// Qué sabe el motor en el momento de diagnosticar.
pub struct Facts {
    /// `None` = no se puede comprobar ahora (el motor tiene el handle abierto por la emulación).
    pub hidhide_open: Option<bool>,
    pub vigem_ok: bool,
    pub pending_backup: bool,
    /// Mando físico que se está ocultando ahora (vid, pid), si hay emulación.
    pub emulating: Option<(u16, u16)>,
    pub pad_connected: bool,
    pub running: HashSet<String>,
}

/// Programas que también capturan o remapean mandos y pueden causar entradas duplicadas.
pub const CONFLICTS: &[(&str, &str)] = &[
    ("ds4windows.exe", "DS4Windows"),
    ("rewasd.exe", "reWASD"),
    ("rewasdservice.exe", "reWASD"),
    ("betterjoyforcemu.exe", "BetterJoy"),
    ("inputmapper.exe", "InputMapper"),
    ("joytokey.exe", "JoyToKey"),
    ("x360ce.exe", "x360ce"),
    ("vjoyconf.exe", "vJoy"),
    ("hidguardian.exe", "HidGuardian"),
];

pub fn conflicts(running: &HashSet<String>) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = CONFLICTS.iter().filter(|(e, _)| running.contains(*e)).map(|(_, n)| *n).collect();
    v.dedup();
    v
}

pub fn run(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();

    match f.hidhide_open {
        Some(true) => out.push(c(Level::Ok, "HidHide", "Instalado y accesible.")),
        Some(false) => out.push(c(Level::Error, "HidHide", "No se puede acceder. Instálalo o reinicia el equipo si acabas de instalarlo.")),
        None => out.push(c(Level::Ok, "HidHide", "En uso por Cloakpad ahora mismo.")),
    }
    if f.vigem_ok {
        out.push(c(Level::Ok, "ViGEmBus", "Instalado y accesible."));
    } else {
        out.push(c(Level::Error, "ViGEmBus", "No se puede conectar con el bus de mandos virtuales. Instala ViGEmBus."));
    }

    if f.pending_backup && f.emulating.is_none() {
        let mut ch = c(Level::Warn, "Configuración de HidHide pendiente", "Quedó sin restaurar de una sesión anterior (cierre brusco).");
        ch.fix = Some("restore");
        out.push(ch);
    }

    let found = conflicts(&f.running);
    if !found.is_empty() {
        out.push(c(
            Level::Warn,
            "Otro programa de mandos en marcha",
            format!("{} puede crear entradas duplicadas. Ciérralo mientras usas Cloakpad.", found.join(", ")),
        ));
    }
    if f.running.contains("steam.exe") {
        out.push(c(
            Level::Info,
            "Steam abierto",
            "Steam Input puede reasignar mandos por su cuenta. Si ves el mando doble solo en Steam, desactiva Steam Input para ese juego.",
        ));
    }

    if !f.pad_connected {
        out.push(c(Level::Info, "Mando", "No hay ningún mando físico conectado."));
    } else if let Some((vid, pid)) = f.emulating {
        match probe_visible(vid, pid) {
            Ok(false) => out.push(c(Level::Ok, "Mando oculto", "Un programa cualquiera no ve el mando físico; solo el virtual.")),
            Ok(true) => out.push(c(
                Level::Error,
                "El mando físico sigue visible",
                "Un programa ajeno a Cloakpad sigue viendo el mando físico, así que los juegos lo verán doble. \
                 Comprueba que otro programa (antivirus, Steam, otro HidHide) no haya cambiado la lista de HidHide.",
            )),
            Err(e) => out.push(c(Level::Warn, "Prueba de visibilidad", format!("No se pudo comprobar: {e}"))),
        }
    } else {
        out.push(c(Level::Info, "Prueba de mando oculto", "Activa Cloak para comprobar que el mando físico queda oculto."));
    }
    out
}

/// Código de salida del proceso de prueba.
pub const EXIT_VISIBLE: i32 = 10;
pub const EXIT_HIDDEN: i32 = 11;

/// Se ejecuta en el proceso de prueba (`--probe-visible vid:pid`): ¿ve este proceso el mando?
pub fn probe_main(arg: &str) -> i32 {
    let Some((v, p)) = arg.split_once(':') else { return 2 };
    let (Ok(vid), Ok(pid)) = (u16::from_str_radix(v, 16), u16::from_str_radix(p, 16)) else { return 2 };
    match hidapi::HidApi::new() {
        Ok(api) => {
            if api.device_list().any(|d| d.vendor_id() == vid && d.product_id() == pid) { EXIT_VISIBLE } else { EXIT_HIDDEN }
        }
        Err(_) => 3,
    }
}

/// Lanza una copia de este ejecutable desde %TEMP% (su ruta NO está en la lista blanca de HidHide,
/// así que se comporta como cualquier juego) y pregunta si ve el mando físico.
#[cfg(windows)]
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

#[cfg(not(windows))]
pub fn probe_visible(_: u16, _: u16) -> Result<bool, String> { Err("solo Windows".into()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { hidhide_open: Some(true), vigem_ok: true, pending_backup: false, emulating: None, pad_connected: true, running: HashSet::new() }
    }

    #[test]
    fn detecta_programas_conflictivos_sin_repetir() {
        let r: HashSet<String> = ["ds4windows.exe", "rewasd.exe", "rewasdservice.exe", "notepad.exe"].iter().map(|s| s.to_string()).collect();
        assert_eq!(conflicts(&r), vec!["DS4Windows", "reWASD"]);
        assert!(conflicts(&HashSet::new()).is_empty());
    }

    #[test]
    fn copia_pendiente_ofrece_arreglo_solo_si_no_se_emula() {
        let mut f = facts();
        f.pending_backup = true;
        assert!(run(&f).iter().any(|c| c.fix == Some("restore")));
        f.emulating = Some((0x057E, 0x2009)); // con emulación la copia es normal
        // (no ejecutamos la prueba real aquí: solo comprobamos que no se ofrece restaurar)
        let no_pad = Facts { pad_connected: false, ..f };
        assert!(!run(&no_pad).iter().any(|c| c.fix == Some("restore")));
    }

    #[test]
    fn errores_de_drivers_se_reportan() {
        let mut f = facts();
        f.vigem_ok = false;
        f.hidhide_open = Some(false);
        let r = run(&f);
        assert_eq!(r.iter().filter(|c| c.level == Level::Error).count(), 2);
    }

    #[test]
    fn argumentos_de_prueba_invalidos() {
        assert_eq!(probe_main("basura"), 2);
        assert_eq!(probe_main("zz:zz"), 2);
    }

    #[test]
    fn prueba_de_mando_inexistente_dice_oculto() {
        // 0000:0000 no existe en ningún equipo
        assert_eq!(probe_main("0000:0000"), EXIT_HIDDEN);
    }
}
