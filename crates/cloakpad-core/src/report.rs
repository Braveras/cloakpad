//! "Report bundle": a text the user reviews on screen and, if they want, copies and pastes into an issue.
//! Cloakpad does NOT send it anywhere. It contains: version, Windows, controllers (VID:PID, connection, model), a
//! settings summary (no process names unless the user ticks the box), the diagnostics and the last log lines.
//! All the text goes through [`crate::redact::Redactor`] (user, computer, user paths, emails).
use crate::{applog, diag::Check, redact::Redactor, settings::Settings};
use std::fmt::Write;

/// A physical controller as described in the report.
#[derive(Clone, Debug)]
pub struct DeviceLine {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    /// "usb" | "bluetooth" | "unknown"
    pub bus: String,
    /// Recognised family ("switch", "playstation", "generic"…), as the UI sees it.
    pub family: String,
    pub verified: bool,
    pub has_motion: bool,
}

pub struct ReportInput<'a> {
    pub version: &'a str,
    pub os: &'a str,
    pub devices: &'a [DeviceLine],
    /// Controller in use (VID:PID), if any.
    pub in_use: Option<(u16, u16)>,
    pub settings: &'a Settings,
    pub cloak_on: bool,
    pub hider_ok: bool,
    pub virtual_ok: bool,
    pub status_message: &'a str,
    pub diag: &'a [Check],
    pub log_tail: &'a [String],
    pub prev_crash: Option<&'a applog::PrevSession>,
    /// The user ticked the box to include process/profile names.
    pub include_processes: bool,
}

pub fn bus_label(bus: &str) -> &'static str {
    match bus { "usb" => "USB", "bluetooth" => "Bluetooth", _ => "unknown" }
}

fn yn(b: bool) -> &'static str { if b { "yes" } else { "no" } }

/// Settings summary as lines of text. No process or profile names unless `include_processes`.
pub fn settings_summary(s: &Settings, include_processes: bool) -> String {
    let t = &s.tuning;
    let mut o = String::new();
    let _ = writeln!(o, "Output: {} · start active: {} · keep in tray: {} · auto-centre: {}", s.output, yn(s.auto_enable_on_launch), yn(s.keep_in_tray_when_active), yn(s.auto_center));
    let _ = writeln!(o, "Rumble: {} ({} %)", yn(s.rumble_enabled), s.rumble_strength);
    let _ = writeln!(
        o, "Sticks: deadzone {}/{} %, outer {}/{} %, curves {:?}/{:?}, swap sticks: {}",
        t.deadzone_left, t.deadzone_right, t.outer_left, t.outer_right, t.curve_left, t.curve_right, yn(t.swap_sticks)
    );
    let _ = writeln!(
        o, "Buttons: {} remaps, {} on the Shift layer, {} with turbo ({} Hz, {:?})",
        t.remap.len(), t.shift_remap.len(), t.turbo_buttons.len(), t.turbo_hz, t.turbo_mode
    );
    let g = &t.gyro;
    let _ = writeln!(o, "Gyroscope: {:?}, axes {:?}, sensitivity {}, deadzone {}, smoothing {} %", g.mode, g.axes, g.sensitivity, g.deadzone, g.smoothing);
    let passthrough = s.profiles.iter().filter(|p| p.passthrough).count();
    let enabled = s.profiles.iter().filter(|p| p.enabled).count();
    let _ = writeln!(o, "Per-game profiles: {} ({} enabled, {} \"passthrough\")", s.profiles.len(), enabled, passthrough);
    if include_processes {
        for p in &s.profiles {
            let _ = writeln!(o, "  - {} ({}) output={} enabled={} passthrough={} own-tuning={}", p.name, p.exe, p.output.as_deref().unwrap_or("global"), yn(p.enabled), yn(p.passthrough), yn(p.tuning.is_some()));
        }
    } else if !s.profiles.is_empty() {
        let _ = writeln!(o, "  (profile and process names omitted)");
    }
    o
}

fn level_label(l: crate::diag::Level) -> &'static str {
    use crate::diag::Level::*;
    match l { Ok => "OK", Info => "INFO", Warn => "WARN", Error => "ERROR" }
}

/// Short description of what the app detects about a controller (for the compatibility template).
pub fn detection_summary(d: &DeviceLine) -> String {
    format!(
        "Cloakpad recognises it as \"{}\" (family {}), {}{}.",
        d.name, d.family, if d.verified { "verified model" } else { "experimental or generic model" },
        if d.has_motion { ", with gyroscope" } else { "" }
    )
}

/// Compatibility report for a controller: preview text and fields for the `new_controller.yml` template.
pub struct Compat {
    pub preview: String,
    pub title: String,
    /// (template field id, value), already redacted.
    pub fields: Vec<(&'static str, String)>,
}

pub fn compat(d: &DeviceLine, out_name: &str, version: &str, os: &str, red: &Redactor) -> Compat {
    let vidpid = format!("{:04X}:{:04X}", d.vid, d.pid);
    // EXACT values of the template's dropdown options
    let conexion = match d.bus.as_str() { "usb" => Some("Direct USB cable"), "bluetooth" => Some("Bluetooth"), _ => None };
    let detect = detection_summary(d);
    let ver = format!("Cloakpad {version} · {os}");
    let mut preview = String::new();
    let _ = writeln!(preview, "=== Controller compatibility report ===");
    let _ = writeln!(preview, "(Generated on your computer and NOT sent anywhere. It will be used to fill in the GitHub \"New / tested controller\" template.)
");
    let _ = writeln!(preview, "Controller model: {}
VID:PID: {vidpid}
Connection: {}
Virtual output: {out_name}
Cloakpad and Windows version: {ver}
What Cloakpad detects: {detect}", d.name, conexion.unwrap_or("unknown (please state it)"));
    let _ = writeln!(preview, "
On GitHub you will need to fill in: what works and what does not, the Live monitor screenshot and the diagnostics one.");
    let mut fields: Vec<(&'static str, String)> = vec![
        ("model", d.name.clone()),
        ("vidpid", vidpid),
        ("version", ver),
        ("output", out_name.to_string()),
        ("works", format!("What Cloakpad detects: {detect}

Works: …
Does not work or is wrong: …")),
    ];
    if let Some(c) = conexion { fields.push(("connection", c.to_string())); }
    Compat { preview: red.apply(&preview), title: red.apply(&format!("[Controller] {}", d.name)), fields: fields.into_iter().map(|(k, v)| (k, red.apply(&v))).collect() }
}

pub fn build(i: &ReportInput, red: &Redactor) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "=== Cloakpad report ===");
    let _ = writeln!(o, "(Generated on your computer and NOT sent anywhere. Review the text before sharing it.)\n");
    let _ = writeln!(o, "Cloakpad version: {}", i.version);
    let _ = writeln!(o, "System: {}", i.os);
    let _ = writeln!(o, "Cloak active: {} · {}: {} · virtual controller: {}", yn(i.cloak_on), crate::platform::HIDER_NAME, yn(i.hider_ok), yn(i.virtual_ok));
    if !i.status_message.trim().is_empty() { let _ = writeln!(o, "Last status message: {}", i.status_message.trim()); }

    let _ = writeln!(o, "\n--- Detected controllers ({}) ---", i.devices.len());
    if i.devices.is_empty() { let _ = writeln!(o, "(none)"); }
    for d in i.devices {
        let use_ = if i.in_use == Some((d.vid, d.pid)) { " [in use]" } else { "" };
        let _ = writeln!(o, "- {:04X}:{:04X} · {} · connection {} · {}{}", d.vid, d.pid, d.name, bus_label(&d.bus), if d.verified { "verified" } else { "experimental" }, use_);
    }

    let _ = writeln!(o, "\n--- Settings (summary) ---\n{}", settings_summary(i.settings, i.include_processes).trim_end());

    let _ = writeln!(o, "\n--- Diagnostics ---");
    if i.diag.is_empty() { let _ = writeln!(o, "(not run)"); }
    for c in i.diag { let _ = writeln!(o, "[{}] {}: {}", level_label(c.level), c.title, c.detail); }

    if let Some(p) = i.prev_crash {
        let _ = writeln!(o, "\n--- Unexpected close of the previous session ---");
        match (&p.crash_file, &p.crash_text) {
            (Some(f), Some(t)) => { let _ = writeln!(o, "Report {f}:\n{}", t.trim_end()); }
            _ => { let _ = writeln!(o, "The previous session did not end normally (no panic report)."); }
        }
    }

    let _ = writeln!(o, "\n--- Log (last {} lines) ---", i.log_tail.len());
    if i.log_tail.is_empty() { let _ = writeln!(o, "(empty)"); }
    for l in i.log_tail { let _ = writeln!(o, "{l}"); }

    // Order matters: first the process tags (according to the checkbox), then the redaction of personal data.
    red.apply(&applog::strip_proc_tags(&o, i.include_processes))
}

// ───────────────────────── operating system ─────────────────────────

/// Operating system description ("Windows 11 Pro N 24H2 (build 26100.1234)").
pub fn os_description() -> String {
    #[cfg(windows)]
    { windows_os().unwrap_or_else(|| "Windows (unknown version)".into()) }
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
        // ProductName still says "Windows 10" on Windows 11: corrected using the build number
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

    fn settings_with_profile() -> Settings {
        let mut s = Settings::default();
        s.profiles.push(crate::settings::Profile { id: "p1".into(), name: "My secret game".into(), exe: "secret.exe".into(), ..Default::default() });
        s
    }

    #[test]
    fn report_has_no_processes_unless_ticked() {
        let s = settings_with_profile();
        let log = vec![format!("2026-12-07 10:00:00.000Z INFO  Profile {} active", applog::proc_tag("secret.exe"))];
        let red = Redactor::default();
        let without_procs = build(&input(&s, &[dev()], &[], &log, false), &red);
        assert!(!without_procs.contains("secret") && !without_procs.contains("My game"), "{without_procs}");
        assert!(without_procs.contains("<process omitted>") && without_procs.contains("omitted"));
        let with_procs = build(&input(&s, &[dev()], &[], &log, true), &red);
        assert!(with_procs.contains("secret.exe") && with_procs.contains("My secret game"));
        assert!(!with_procs.contains("[[proc:"));
    }

    #[test]
    fn report_has_what_was_asked_and_redacts() {
        let s = Settings::default();
        let diag = vec![Check { level: Level::Warn, title: "Steam open".into(), detail: r"look at C:\Users\Ana\x or ana@correo.es on MIPC".into(), fix: None }];
        let log = vec!["line 1".to_string()];
        let red = Redactor { user: Some("Ana".into()), computer: Some("MIPC".into()), home_dirs: vec![r"C:\Users\Ana".into()] };
        let r = build(&input(&s, &[dev()], &diag, &log, false), &red);
        for want in ["0.1.0", "Windows 11 Pro", "054C:0CE6", "USB", "DualSense", "[in use]", "[WARN] Steam open", "line 1", "Output: xbox360"] {
            assert!(r.contains(want), "missing \"{want}\"\n{r}");
        }
        for bad in ["Ana", "MIPC", "correo.es"] { assert!(!r.contains(bad), "left over \"{bad}\"\n{r}"); }
        assert!(r.contains("%USERPROFILE%") && r.contains("<email>") && r.contains("<computer>"));
    }

    #[test]
    fn unexpected_close_in_the_report() {
        let s = Settings::default();
        let p = applog::PrevSession { kind: applog::PrevKind::Panic, crash_file: Some("crash-1.txt".into()), crash_text: Some("Message: boom at C:\\Users\\Zed\\a.rs".into()) };
        let mut i = input(&s, &[], &[], &[], false);
        i.prev_crash = Some(&p);
        let r = build(&i, &Redactor { home_dirs: vec![r"C:\Users\Zed".into()], ..Default::default() });
        assert!(r.contains("crash-1.txt") && r.contains("boom") && !r.contains("Zed"), "{r}");
    }

    #[test]
    fn detection_for_the_controller_template() {
        let t = detection_summary(&dev());
        assert!(t.contains("DualSense") && t.contains("verified"));
        let mut g = dev(); g.verified = false; g.has_motion = true;
        assert!(detection_summary(&g).contains("experimental") && detection_summary(&g).contains("gyroscope"));
    }

    #[test]
    fn compatibility_template() {
        let c = compat(&dev(), "Xbox 360", "0.1.0", "Windows 11 Pro", &Redactor::default());
        let f: Vec<(&str, &str)> = c.fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let get = |k: &str| f.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        assert_eq!(get("vidpid"), Some("054C:0CE6"));
        assert_eq!(get("connection"), Some("Direct USB cable")); // exact text of the new_controller.yml option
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
    fn system_description() {
        assert!(!os_description().trim().is_empty());
    }
}
