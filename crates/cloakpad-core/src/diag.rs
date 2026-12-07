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
    /// ¿Funciona el mecanismo que oculta el mando (HidHide / evdev)? `None` = no se puede comprobar
    /// ahora (el motor lo tiene en uso por la emulación).
    pub hider_ok: Option<bool>,
    /// ¿Funciona el mecanismo que crea el mando virtual (ViGEmBus / uinput)?
    pub virtual_ok: bool,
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
    // Linux (los nombres se normalizan con ".exe", ver `settings::normalize_exe`)
    ("antimicrox.exe", "AntiMicroX"),
    ("sc-controller.exe", "SC Controller"),
    ("inputplumber.exe", "InputPlumber"),
    ("xboxdrv.exe", "xboxdrv"),
];

pub fn conflicts(running: &HashSet<String>) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = CONFLICTS.iter().filter(|(e, _)| running.contains(*e)).map(|(_, n)| *n).collect();
    v.dedup();
    v
}

pub fn run(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();

    out.extend(crate::platform::backend_checks(f));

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
        out.extend(crate::platform::visibility_checks(vid, pid));
    } else {
        out.push(c(Level::Info, "Prueba de mando oculto", "Activa Cloak para comprobar que el mando físico queda oculto."));
    }
    out
}

/// Código de salida del proceso de prueba.
pub const EXIT_VISIBLE: i32 = 10;
pub const EXIT_HIDDEN: i32 = 11;

/// Se ejecuta en el proceso de prueba (`--probe-visible vid:pid`, usado en Windows): ¿ve este proceso el mando?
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

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { hider_ok: Some(true), virtual_ok: true, pending_backup: false, emulating: None, pad_connected: true, running: HashSet::new() }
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
        f.virtual_ok = false;
        f.hider_ok = Some(false);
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
