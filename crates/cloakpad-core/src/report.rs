//! «Paquete de informe»: un texto que el usuario revisa en pantalla y, si quiere, copia y pega en una incidencia.
//! Cloakpad NO lo envía a ningún sitio. Contiene: versión, Windows, mandos (VID:PID, conexión, modelo), un resumen de
//! ajustes (sin nombres de proceso salvo que el usuario lo marque), el diagnóstico y las últimas líneas del registro.
//! Todo el texto pasa por [`crate::redact::Redactor`] (usuario, equipo, rutas de usuario, correos).
use crate::{applog, diag::Check, redact::Redactor, settings::Settings};
use std::fmt::Write;

/// Un mando físico tal como se describe en el informe.
#[derive(Clone, Debug)]
pub struct DeviceLine {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    /// "usb" | "bluetooth" | "unknown"
    pub bus: String,
    /// Familia reconocida ("switch", "playstation", "generic"…), tal como la ve la interfaz.
    pub family: String,
    pub verified: bool,
    pub has_motion: bool,
}

pub struct ReportInput<'a> {
    pub version: &'a str,
    pub os: &'a str,
    pub devices: &'a [DeviceLine],
    /// Mando en uso (VID:PID), si hay uno.
    pub in_use: Option<(u16, u16)>,
    pub settings: &'a Settings,
    pub cloak_on: bool,
    pub hider_ok: bool,
    pub virtual_ok: bool,
    pub status_message: &'a str,
    pub diag: &'a [Check],
    pub log_tail: &'a [String],
    pub prev_crash: Option<&'a applog::PrevSession>,
    /// El usuario marcó la casilla de incluir nombres de proceso/perfil.
    pub include_processes: bool,
}

pub fn bus_label(bus: &str) -> &'static str {
    match bus { "usb" => "USB", "bluetooth" => "Bluetooth", _ => "desconocida" }
}

fn yn(b: bool) -> &'static str { if b { "sí" } else { "no" } }

/// Resumen de ajustes en líneas de texto. Sin nombres de proceso ni de perfil salvo `include_processes`.
pub fn settings_summary(s: &Settings, include_processes: bool) -> String {
    let t = &s.tuning;
    let mut o = String::new();
    let _ = writeln!(o, "Salida: {} · iniciar activo: {} · mantener en bandeja: {} · centrado automático: {}", s.output, yn(s.auto_enable_on_launch), yn(s.keep_in_tray_when_active), yn(s.auto_center));
    let _ = writeln!(o, "Vibración: {} ({} %)", yn(s.rumble_enabled), s.rumble_strength);
    let _ = writeln!(
        o, "Sticks: zona muerta {}/{} %, exterior {}/{} %, curvas {:?}/{:?}, cambiar sticks: {}",
        t.deadzone_left, t.deadzone_right, t.outer_left, t.outer_right, t.curve_left, t.curve_right, yn(t.swap_sticks)
    );
    let _ = writeln!(
        o, "Botones: {} remapeos, {} en capa Shift, {} con turbo ({} Hz, {:?})",
        t.remap.len(), t.shift_remap.len(), t.turbo_buttons.len(), t.turbo_hz, t.turbo_mode
    );
    let g = &t.gyro;
    let _ = writeln!(o, "Giroscopio: {:?}, ejes {:?}, sensibilidad {}, zona muerta {}, suavizado {} %", g.mode, g.axes, g.sensitivity, g.deadzone, g.smoothing);
    let passthrough = s.profiles.iter().filter(|p| p.passthrough).count();
    let enabled = s.profiles.iter().filter(|p| p.enabled).count();
    let _ = writeln!(o, "Perfiles por juego: {} ({} activos, {} «mando directo»)", s.profiles.len(), enabled, passthrough);
    if include_processes {
        for p in &s.profiles {
            let _ = writeln!(o, "  - {} ({}) salida={} activo={} mando-directo={} ajustes-propios={}", p.name, p.exe, p.output.as_deref().unwrap_or("global"), yn(p.enabled), yn(p.passthrough), yn(p.tuning.is_some()));
        }
    } else if !s.profiles.is_empty() {
        let _ = writeln!(o, "  (nombres de perfiles y procesos omitidos)");
    }
    o
}

fn level_label(l: crate::diag::Level) -> &'static str {
    use crate::diag::Level::*;
    match l { Ok => "OK", Info => "INFO", Warn => "AVISO", Error => "ERROR" }
}

/// Descripción corta de lo que detecta la app sobre un mando (para la plantilla de compatibilidad).
pub fn detection_summary(d: &DeviceLine) -> String {
    format!(
        "Cloakpad lo reconoce como «{}» (familia {}), {}{}.",
        d.name, d.family, if d.verified { "modelo verificado" } else { "modelo experimental o genérico" },
        if d.has_motion { ", con giroscopio" } else { "" }
    )
}

/// Informe de compatibilidad de un mando: texto de vista previa y campos para la plantilla `new_controller.yml`.
pub struct Compat {
    pub preview: String,
    pub title: String,
    /// (id de campo de la plantilla, valor), ya redactados.
    pub fields: Vec<(&'static str, String)>,
}

pub fn compat(d: &DeviceLine, out_name: &str, version: &str, os: &str, red: &Redactor) -> Compat {
    let vidpid = format!("{:04X}:{:04X}", d.vid, d.pid);
    // valores EXACTOS de las opciones del desplegable de la plantilla
    let conexion = match d.bus.as_str() { "usb" => Some("Direct USB cable"), "bluetooth" => Some("Bluetooth"), _ => None };
    let detect = detection_summary(d);
    let ver = format!("Cloakpad {version} · {os}");
    let mut preview = String::new();
    let _ = writeln!(preview, "=== Informe de compatibilidad de mando ===");
    let _ = writeln!(preview, "(Generado en tu equipo y NO enviado a ningún sitio. Se usará para rellenar la plantilla «New / tested controller» de GitHub.)
");
    let _ = writeln!(preview, "Modelo del mando: {}
VID:PID: {vidpid}
Conexión: {}
Salida virtual: {out_name}
Versión de Cloakpad y de Windows: {ver}
Qué detecta Cloakpad: {detect}", d.name, conexion.unwrap_or("desconocida (indícala tú)"));
    let _ = writeln!(preview, "
En GitHub tendrás que completar: qué funciona y qué no, la captura del Monitor en vivo y la del diagnóstico.");
    let mut fields: Vec<(&'static str, String)> = vec![
        ("model", d.name.clone()),
        ("vidpid", vidpid),
        ("version", ver),
        ("output", out_name.to_string()),
        ("works", format!("Lo que detecta Cloakpad: {detect}

Funciona: …
No funciona o está mal: …")),
    ];
    if let Some(c) = conexion { fields.push(("connection", c.to_string())); }
    Compat { preview: red.apply(&preview), title: red.apply(&format!("[Mando] {}", d.name)), fields: fields.into_iter().map(|(k, v)| (k, red.apply(&v))).collect() }
}

pub fn build(i: &ReportInput, red: &Redactor) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "=== Informe de Cloakpad ===");
    let _ = writeln!(o, "(Generado en tu equipo y NO enviado a ningún sitio. Revisa el texto antes de compartirlo.)\n");
    let _ = writeln!(o, "Versión de Cloakpad: {}", i.version);
    let _ = writeln!(o, "Sistema: {}", i.os);
    let _ = writeln!(o, "Cloak activo: {} · {}: {} · mando virtual: {}", yn(i.cloak_on), crate::platform::HIDER_NAME, yn(i.hider_ok), yn(i.virtual_ok));
    if !i.status_message.trim().is_empty() { let _ = writeln!(o, "Último mensaje de estado: {}", i.status_message.trim()); }

    let _ = writeln!(o, "\n--- Mandos detectados ({}) ---", i.devices.len());
    if i.devices.is_empty() { let _ = writeln!(o, "(ninguno)"); }
    for d in i.devices {
        let use_ = if i.in_use == Some((d.vid, d.pid)) { " [en uso]" } else { "" };
        let _ = writeln!(o, "- {:04X}:{:04X} · {} · conexión {} · {}{}", d.vid, d.pid, d.name, bus_label(&d.bus), if d.verified { "verificado" } else { "experimental" }, use_);
    }

    let _ = writeln!(o, "\n--- Ajustes (resumen) ---\n{}", settings_summary(i.settings, i.include_processes).trim_end());

    let _ = writeln!(o, "\n--- Diagnóstico ---");
    if i.diag.is_empty() { let _ = writeln!(o, "(no ejecutado)"); }
    for c in i.diag { let _ = writeln!(o, "[{}] {}: {}", level_label(c.level), c.title, c.detail); }

    if let Some(p) = i.prev_crash {
        let _ = writeln!(o, "\n--- Cierre inesperado de la sesión anterior ---");
        match (&p.crash_file, &p.crash_text) {
            (Some(f), Some(t)) => { let _ = writeln!(o, "Informe {f}:\n{}", t.trim_end()); }
            _ => { let _ = writeln!(o, "La sesión anterior terminó sin cerrarse con normalidad (sin informe de pánico)."); }
        }
    }

    let _ = writeln!(o, "\n--- Registro (últimas {} líneas) ---", i.log_tail.len());
    if i.log_tail.is_empty() { let _ = writeln!(o, "(vacío)"); }
    for l in i.log_tail { let _ = writeln!(o, "{l}"); }

    // Orden importante: primero las marcas de proceso (según la casilla), luego la redacción de datos personales.
    red.apply(&applog::strip_proc_tags(&o, i.include_processes))
}

// ───────────────────────── sistema operativo ─────────────────────────

/// Descripción del sistema operativo («Windows 11 Pro N 24H2 (build 26100.1234)»).
pub fn os_description() -> String {
    #[cfg(windows)]
    { windows_os().unwrap_or_else(|| "Windows (versión desconocida)".into()) }
    #[cfg(not(windows))]
    {
        let pretty = std::fs::read_to_string("/etc/os-release").ok().and_then(|t| {
            t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        });
        pretty.unwrap_or_else(|| std::env::consts::OS.to_string())
    }
}

#[cfg(windows)]
fn windows_os() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    unsafe {
        let mut h: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").as_ptr(), 0, KEY_READ, &mut h) != 0 { return None; }
        let get = |name: &str| -> Option<(u32, Vec<u8>)> {
            let (mut ty, mut len) = (0u32, 0u32);
            let n = wide(name);
            if RegQueryValueExW(h, n.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut len) != 0 { return None; }
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(h, n.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr(), &mut len) != 0 { return None; }
            buf.truncate(len as usize);
            Some((ty, buf))
        };
        let s = |name: &str| get(name).map(|(_, b)| {
            let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            String::from_utf16_lossy(&w)
        });
        let ubr = get("UBR").and_then(|(_, b)| b.get(..4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])));
        let (product, display, build) = (s("ProductName"), s("DisplayVersion"), s("CurrentBuild"));
        RegCloseKey(h);
        let build_n: u32 = build.as_deref().and_then(|b| b.parse().ok()).unwrap_or(0);
        // ProductName sigue diciendo «Windows 10» en Windows 11: se corrige por el número de compilación
        let mut name = product.unwrap_or_else(|| "Windows".into());
        if build_n >= 22000 { name = name.replacen("Windows 10", "Windows 11", 1); }
        let mut out = name;
        if let Some(d) = display.filter(|d| !d.is_empty()) { out.push(' '); out.push_str(&d); }
        if let Some(b) = build.filter(|b| !b.is_empty()) {
            out.push_str(&format!(" (build {b}{})", ubr.map(|u| format!(".{u}")).unwrap_or_default()));
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Level;

    fn dev() -> DeviceLine {
        DeviceLine { name: "DualSense".into(), vid: 0x054C, pid: 0x0CE6, bus: "usb".into(), family: "playstation".into(), verified: true, has_motion: false }
    }

    fn input<'a>(s: &'a Settings, devs: &'a [DeviceLine], diag: &'a [Check], log: &'a [String], inc: bool) -> ReportInput<'a> {
        ReportInput {
            version: "0.1.0", os: "Windows 11 Pro", devices: devs, in_use: Some((0x054C, 0x0CE6)), settings: s, cloak_on: false,
            hider_ok: true, virtual_ok: true, status_message: "", diag, log_tail: log, prev_crash: None, include_processes: inc,
        }
    }

    fn settings_con_perfil() -> Settings {
        let mut s = Settings::default();
        s.profiles.push(crate::settings::Profile { id: "p1".into(), name: "Mi juego secreto".into(), exe: "secreto.exe".into(), ..Default::default() });
        s
    }

    #[test]
    fn el_informe_no_trae_procesos_salvo_casilla() {
        let s = settings_con_perfil();
        let log = vec![format!("2026-12-07 10:00:00.000Z INFO  Perfil {} activo", applog::proc_tag("secreto.exe"))];
        let red = Redactor::default();
        let sin = build(&input(&s, &[dev()], &[], &log, false), &red);
        assert!(!sin.contains("secreto") && !sin.contains("Mi juego"), "{sin}");
        assert!(sin.contains("<proceso omitido>") && sin.contains("omitidos"));
        let con = build(&input(&s, &[dev()], &[], &log, true), &red);
        assert!(con.contains("secreto.exe") && con.contains("Mi juego secreto"));
        assert!(!con.contains("[[proc:"));
    }

    #[test]
    fn el_informe_trae_lo_pedido_y_redacta() {
        let s = Settings::default();
        let diag = vec![Check { level: Level::Warn, title: "Steam abierto".into(), detail: r"mira C:\Users\Ana\x o ana@correo.es en MIPC".into(), fix: None }];
        let log = vec!["linea 1".to_string()];
        let red = Redactor { user: Some("Ana".into()), computer: Some("MIPC".into()), home_dirs: vec![r"C:\Users\Ana".into()] };
        let r = build(&input(&s, &[dev()], &diag, &log, false), &red);
        for want in ["0.1.0", "Windows 11 Pro", "054C:0CE6", "USB", "DualSense", "[en uso]", "[AVISO] Steam abierto", "linea 1", "Salida: xbox360"] {
            assert!(r.contains(want), "falta «{want}»\n{r}");
        }
        for bad in ["Ana", "MIPC", "correo.es"] { assert!(!r.contains(bad), "quedó «{bad}»\n{r}"); }
        assert!(r.contains("%USERPROFILE%") && r.contains("<correo>") && r.contains("<equipo>"));
    }

    #[test]
    fn cierre_inesperado_en_el_informe() {
        let s = Settings::default();
        let p = applog::PrevSession { kind: applog::PrevKind::Panic, crash_file: Some("crash-1.txt".into()), crash_text: Some("Mensaje: boom en C:\\Users\\Zed\\a.rs".into()) };
        let mut i = input(&s, &[], &[], &[], false);
        i.prev_crash = Some(&p);
        let r = build(&i, &Redactor { home_dirs: vec![r"C:\Users\Zed".into()], ..Default::default() });
        assert!(r.contains("crash-1.txt") && r.contains("boom") && !r.contains("Zed"), "{r}");
    }

    #[test]
    fn deteccion_para_la_plantilla_de_mando() {
        let t = detection_summary(&dev());
        assert!(t.contains("DualSense") && t.contains("verificado"));
        let mut g = dev(); g.verified = false; g.has_motion = true;
        assert!(detection_summary(&g).contains("experimental") && detection_summary(&g).contains("giroscopio"));
    }

    #[test]
    fn plantilla_de_compatibilidad() {
        let c = compat(&dev(), "Xbox 360", "0.1.0", "Windows 11 Pro", &Redactor::default());
        let f: Vec<(&str, &str)> = c.fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let get = |k: &str| f.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        assert_eq!(get("vidpid"), Some("054C:0CE6"));
        assert_eq!(get("connection"), Some("Direct USB cable")); // texto exacto de la opción de new_controller.yml
        assert_eq!(get("output"), Some("Xbox 360"));
        assert_eq!(get("model"), Some("DualSense"));
        assert!(get("version").unwrap().contains("Windows 11 Pro") && get("works").unwrap().contains("DualSense"));
        assert!(c.preview.contains("054C:0CE6") && c.preview.contains("Direct USB cable"));
        let url = crate::issue::new_issue_url("new_controller.yml", &c.title, &f).unwrap();
        assert!(crate::issue::is_allowed(&url) && url.contains("vidpid=054C%3A0CE6") && url.contains("connection=Direct%20USB%20cable"), "{url}");
        let mut bt = dev(); bt.bus = "bluetooth".into();
        assert_eq!(compat(&bt, "DualShock 4", "0.1.0", "W", &Redactor::default()).fields.iter().find(|(k, _)| *k == "connection").map(|x| x.1.as_str()), Some("Bluetooth"));
        let mut unk = dev(); unk.bus = "unknown".into();
        assert!(!compat(&unk, "Xbox 360", "0.1.0", "W", &Redactor::default()).fields.iter().any(|(k, _)| *k == "connection"));
    }

    #[test]
    fn descripcion_del_sistema() {
        assert!(!os_description().trim().is_empty());
    }
}
