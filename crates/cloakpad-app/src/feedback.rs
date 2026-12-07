//! "Help and feedback" commands: problem report, controller compatibility report and logs folder.
//! None of this sends data: a text is prepared that the interface shows IN FULL to the user; if they want, they copy it
//! and/or open a GitHub issues page in their browser (closed list in `cloakpad_core::issue`).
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
    /// Unexpected exit of the previous session (detected at startup), if there was one.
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
    /// Full text shown in the preview and copied to the clipboard.
    preview: String,
    /// GitHub page with a short summary already filled in (the full text goes through the clipboard).
    url: String,
}

fn line_of(d: &DeviceView) -> DeviceLine {
    DeviceLine { name: d.name.clone(), vid: d.vid, pid: d.pid, bus: d.bus.to_string(), family: d.family.to_string(), verified: d.verified, has_motion: d.has_motion }
}

/// `kind`: "bug" (problem report), "crash" (same, from the unexpected-exit notice) or "compat" (new controller).
/// Errors: "no-device" (compat without a connected controller) or an error text.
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
            let url = issue::new_issue_url("new_controller.yml", &c.title, &fields).ok_or("Could not prepare the issue address.")?;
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
            let mut summary = format!("Cloakpad {version}, {} controller(s), Cloak {}; diagnostics: {issues} error(s), {warns} warning(s).", devices.len(), if snap.enabled { "on" } else { "off" });
            if let Some(p) = &prev {
                summary = format!("Unexpected exit of the previous session ({}). {summary}", if p.kind == applog::PrevKind::Panic { "panic, report available" } else { "no report" });
            }
            let summary = format!("{summary}\n\nWhat happened (write it here): ");
            let pad = snap.input.as_ref().map(|d| format!("{} ({:04X}:{:04X}, {}) → {out_name}", d.name, d.vid, d.pid, report::bus_label(d.bus))).unwrap_or_default();
            let title = if kind == "crash" { format!("[App] Unexpected exit (Cloakpad {version})") } else { format!("[App] Problem with Cloakpad {version}") };
            let (summary, pad) = (red.apply(&summary), red.apply(&pad));
            let url = issue::new_issue_url("app_report.yml", &title, &[("what", &summary), ("version", version), ("os", &red.apply(&os)), ("controller", &pad)])
                .ok_or("Could not prepare the issue address.")?;
            Ok(Prepared { preview, url })
        }
        _ => Err("Unknown report type.".into()),
    }
}

/// "Open logs folder".
#[tauri::command]
pub fn open_logs_folder() -> Result<(), String> {
    launch::open_logs_folder()
}
