//! Comandos de «Ayuda y comentarios»: informe de problema, informe de compatibilidad de mando y carpeta de registros.
//! Nada de esto envía datos: se prepara un texto que la interfaz muestra COMPLETO al usuario; si él quiere, lo copia
//! y/o abre en su navegador una página de incidencias de GitHub (lista cerrada en `cloakpad_core::issue`).
use cloakpad_core::{
    applog, issue, launch,
    engine::{DeviceView, Engine},
    redact::Redactor,
    report::{self, DeviceLine, ReportInput},
};
use serde::Serialize;
use tauri::State;

const LOG_LINES: usize = 150;

#[derive(Serialize)]
pub struct CrashDto {
    /// "panic" | "abrupt"
    kind: &'static str,
    file: Option<String>,
}

#[derive(Serialize)]
pub struct FeedbackState {
    version: &'static str,
    /// Cierre inesperado de la sesión anterior (detectado al arrancar), si lo hubo.
    crash: Option<CrashDto>,
}

#[tauri::command]
pub fn feedback_state() -> FeedbackState {
    let crash = applog::previous_session().map(|p| CrashDto {
        kind: if p.kind == applog::PrevKind::Panic { "panic" } else { "abrupt" },
        file: p.crash_file,
    });
    FeedbackState { version: env!("CARGO_PKG_VERSION"), crash }
}

#[derive(Serialize)]
pub struct Prepared {
    /// Texto completo que se mostrará en la vista previa y se copiará al portapapeles.
    preview: String,
    /// Página de GitHub con un resumen corto ya rellenado (el texto completo va por portapapeles).
    url: String,
}

fn line_of(d: &DeviceView) -> DeviceLine {
    DeviceLine { name: d.name.clone(), vid: d.vid, pid: d.pid, bus: d.bus.to_string(), family: d.family.to_string(), verified: d.verified, has_motion: d.has_motion }
}

/// `kind`: "bug" (informe de problema), "crash" (igual, desde el aviso de cierre inesperado) o "compat" (mando nuevo).
/// Errores: "no-device" (compat sin mando conectado) o un texto de error.
#[tauri::command]
pub async fn feedback_prepare(kind: String, include_processes: bool, engine: State<'_, Engine>) -> Result<Prepared, String> {
    let red = Redactor::from_env();
    let os = report::os_description();
    let version = env!("CARGO_PKG_VERSION");
    let snap = engine.snapshot();
    let devices: Vec<DeviceLine> = snap.devices.iter().map(line_of).collect();
    let in_use = snap.input.as_ref().map(|d| (d.vid, d.pid));
    let out_name = snap.output.name();
    match kind.as_str() {
        "compat" => {
            let d = snap.input.as_ref().or(snap.devices.first()).ok_or("no-device")?;
            let c = report::compat(&line_of(d), out_name, version, &os, &red);
            let fields: Vec<(&str, &str)> = c.fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let url = issue::new_issue_url("new_controller.yml", &c.title, &fields).ok_or("No se pudo preparar la dirección de la incidencia.")?;
            Ok(Prepared { preview: c.preview, url })
        }
        "bug" | "crash" => {
            let diag = engine.diagnose();
            let prev = applog::previous_session();
            let log = applog::tail_lines(LOG_LINES);
            let input = ReportInput {
                version, os: &os, devices: &devices, in_use, settings: &snap.settings, cloak_on: snap.enabled,
                hider_ok: snap.hidhide_ok, virtual_ok: snap.vigem_ok, status_message: &snap.message, diag: &diag,
                log_tail: &log, prev_crash: prev.as_ref(), include_processes,
            };
            let preview = report::build(&input, &red);
            let issues = diag.iter().filter(|c| c.level == cloakpad_core::diag::Level::Error).count();
            let warns = diag.iter().filter(|c| c.level == cloakpad_core::diag::Level::Warn).count();
            let mut resumen = format!("Cloakpad {version}, {} mando(s), Cloak {}; diagnóstico: {issues} error(es), {warns} aviso(s).", devices.len(), if snap.enabled { "activo" } else { "apagado" });
            if let Some(p) = &prev {
                resumen = format!("Cierre inesperado de la sesión anterior ({}). {resumen}", if p.kind == applog::PrevKind::Panic { "pánico, hay informe" } else { "sin informe" });
            }
            let resumen = format!("{resumen}\n\nQué ha pasado (escríbelo aquí): ");
            let mando = snap.input.as_ref().map(|d| format!("{} ({:04X}:{:04X}, {}) → {out_name}", d.name, d.vid, d.pid, report::bus_label(d.bus))).unwrap_or_default();
            let title = if kind == "crash" { format!("[App] Cierre inesperado (Cloakpad {version})") } else { format!("[App] Problema con Cloakpad {version}") };
            let (resumen, mando) = (red.apply(&resumen), red.apply(&mando));
            let url = issue::new_issue_url("app_report.yml", &title, &[("what", &resumen), ("version", version), ("os", &red.apply(&os)), ("controller", &mando)])
                .ok_or("No se pudo preparar la dirección de la incidencia.")?;
            Ok(Prepared { preview, url })
        }
        _ => Err("Tipo de informe desconocido.".into()),
    }
}

/// «Abrir carpeta de registros».
#[tauri::command]
pub fn open_logs_folder() -> Result<(), String> {
    launch::open_logs_folder()
}
