//! What the control channel can do: the [`Backend`] trait, the real implementation over the [`Engine`]
//! ([`EngineBackend`], used by the app and the daemon) and a simulated one ([`SimBackend`], used by tests and by
//! `cloakpad-cli daemon --simulate`; it never touches HidHide, ViGEmBus or any controller).
use super::{code, CtlError};
use crate::{
    applog,
    diag::{self, Level},
    engine::{DeviceView, Engine, Snapshot},
    library::{self, ImportResult},
    output::OutputKind,
    platform,
    redact::Redactor,
    report::{self, DeviceLine, ReportInput},
    settings::Settings,
};
use serde_json::{json, Value};
use std::{ops::Deref, sync::Mutex, time::{Duration, Instant}};

/// The operations behind the whitelisted commands. Implementations must be safe to call from several threads.
pub trait Backend: Send + Sync {
    /// Who is serving: `"app"`, `"daemon"` or `"simulated"`.
    fn host(&self) -> &'static str;
    fn status(&self) -> Value;
    fn list_pads(&self) -> Result<Value, CtlError>;
    /// Same flow as the main button of the interface (`Engine::set_manual`).
    fn set_enabled(&self, on: bool) -> Result<Value, CtlError>;
    fn set_output(&self, id: &str) -> Result<Value, CtlError>;
    /// `None` = automatic selection.
    fn select_device(&self, id: Option<&str>) -> Result<Value, CtlError>;
    fn list_profiles(&self) -> Result<Value, CtlError>;
    fn library_import(&self, id: &str, exes: Option<Vec<String>>, replace: bool) -> Result<Value, CtlError>;
    fn diagnose(&self) -> Result<Value, CtlError>;
    fn restore_controller(&self) -> Result<Value, CtlError>;
    fn create_report(&self, include_processes: bool) -> Result<Value, CtlError>;
}

// ───────────────────────── JSON views ─────────────────────────

pub fn device_json(d: &DeviceView) -> Value {
    json!({
        "id": d.id, "name": d.name, "vid_pid": format!("{:04X}:{:04X}", d.vid, d.pid), "family": d.family,
        "verified": d.verified, "has_motion": d.has_motion, "bus": d.bus,
    })
}

/// Stable machine-readable status (see `docs/automation.md`). `message` is free text meant for people
/// (it is the same text the UI shows, currently in Spanish) and must not be parsed.
pub fn status_json(s: &Snapshot, host: &str) -> Value {
    json!({
        "protocol": super::PROTOCOL_VERSION,
        "host": host,
        "version": env!("CARGO_PKG_VERSION"),
        "cloak": {
            "enabled": s.enabled, "requested": s.manual, "by_profile": s.auto, "profile": s.profile, "paused_by": s.paused_by,
            "physical_hidden": s.hidden, "virtual_connected": s.virtual_connected, "xinput_slot": s.xinput_slot,
        },
        "output": { "id": s.output.id(), "name": s.output.name() },
        "controller": s.input.as_ref().map(device_json),
        "controller_connected": s.pad_connected,
        "components": {
            "hider": { "name": platform::HIDER_NAME, "ok": s.hidhide_ok },
            "virtual_pad": { "name": platform::VIRTUAL_NAME, "ok": s.vigem_ok },
        },
        "poll_hz": (s.hz * 10.0).round() / 10.0,
        "crashed": s.crashed,
        "recovery": s.recovery.as_ref().map(|r| json!({ "ok": r.ok, "text": r.text })),
        "message": s.message,
        "profiles": s.settings.profiles.len(),
    })
}

pub fn profiles_json(s: &Settings) -> Value {
    json!({
        "global_output": s.output,
        "profiles": s.profiles.iter().map(|p| json!({
            "id": p.id, "name": p.name, "exe": p.exe, "enabled": p.enabled, "output": p.output,
            "passthrough": p.passthrough, "custom_tuning": p.tuning.is_some(),
        })).collect::<Vec<_>>(),
    })
}

/// Diagnostic checks as JSON (same data as the Diagnostics screen).
pub fn checks_json(checks: &[diag::Check]) -> Value {
    let n = |l: Level| checks.iter().filter(|c| c.level == l).count();
    json!({
        "ok": n(Level::Error) == 0,
        "errors": n(Level::Error), "warnings": n(Level::Warn),
        "checks": checks,
    })
}

fn import_json(r: ImportResult) -> Value {
    match r {
        ImportResult::Done { ids, replaced } => json!({ "status": "done", "profile_ids": ids, "replaced": replaced }),
        ImportResult::Conflicts(c) => json!({
            "status": "conflicts",
            "conflicts": c.iter().map(|c| json!({ "exe": c.exe, "profile_id": c.profile_id, "profile_name": c.profile_name })).collect::<Vec<_>>(),
            "hint": "a profile already exists for these processes; call again with replace=true to overwrite them",
        }),
        ImportResult::NeedsExe => json!({ "status": "needs_exe", "hint": "this entry is a generic template: pass `exes` with the process name(s) of the game" }),
        ImportResult::BadExe(b) => json!({ "status": "bad_exe", "bad": b }),
    }
}

// ───────────────────────── real engine ─────────────────────────

/// Backend over the real [`Engine`]. `E` is anything that derefs to the engine (`Arc<Engine>` in the daemon,
/// a handle to the Tauri-managed engine in the app).
pub struct EngineBackend<E> {
    engine: E,
    host: &'static str,
}

impl<E: Deref<Target = Engine> + Send + Sync> EngineBackend<E> {
    pub fn new(engine: E, host: &'static str) -> Self { Self { engine, host } }

    fn wait_for(&self, ms: u64, pred: impl Fn(&Snapshot) -> bool) -> (Snapshot, bool) {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            let s = self.engine.snapshot();
            if pred(&s) { return (s, true); }
            if Instant::now() >= end { return (s, false); }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    fn guard(&self) -> Result<Snapshot, CtlError> {
        let s = self.engine.snapshot();
        if s.crashed { Err(CtlError::new(code::ENGINE_CRASHED, "the engine stopped after an internal error; restart Cloakpad")) } else { Ok(s) }
    }
}

impl<E: Deref<Target = Engine> + Send + Sync> Backend for EngineBackend<E> {
    fn host(&self) -> &'static str { self.host }

    fn status(&self) -> Value { status_json(&self.engine.snapshot(), self.host) }

    fn list_pads(&self) -> Result<Value, CtlError> {
        let s = self.engine.snapshot();
        Ok(json!({
            "in_use": s.input.as_ref().map(|d| d.id.clone()),
            "selected_model": s.settings.device_model,
            "controllers": s.devices.iter().map(device_json).collect::<Vec<_>>(),
        }))
    }

    fn set_enabled(&self, on: bool) -> Result<Value, CtlError> {
        let before = self.guard()?;
        self.engine.set_manual(on);
        // The button only records the wish; the engine thread acts on it within a few ms. Wait briefly so the
        // answer says what really happened (without a connected pad nothing can be hidden yet).
        let waits_for_hide = on && before.pad_connected;
        let (s, settled) = self.wait_for(if waits_for_hide { 2500 } else { 800 }, |s| s.manual == on && (!waits_for_hide || s.hidden || s.crashed));
        Ok(json!({ "requested": on, "settled": settled && (s.hidden == on || !before.pad_connected), "status": status_json(&s, self.host) }))
    }

    fn set_output(&self, id: &str) -> Result<Value, CtlError> {
        let kind = OutputKind::from_id(id).ok_or_else(|| CtlError::invalid(format!("unknown output `{id}`; use xbox360 or ds4")))?;
        self.guard()?;
        let id = kind.id().to_string();
        let want = id.clone();
        self.engine.update(move |s| s.output = want);
        let (s, _) = self.wait_for(1000, |s| s.settings.output == id);
        Ok(json!({ "output": s.settings.output, "status": status_json(&s, self.host) }))
    }

    fn select_device(&self, id: Option<&str>) -> Result<Value, CtlError> {
        let s = self.guard()?;
        if let Some(i) = id {
            if !s.devices.iter().any(|d| d.id == i) { return Err(CtlError::new(code::NOT_FOUND, format!("no connected controller with id `{i}` (see list_pads)"))); }
        }
        self.engine.select_device(id.map(str::to_string));
        Ok(json!({ "selected": id, "automatic": id.is_none() }))
    }

    fn list_profiles(&self) -> Result<Value, CtlError> { Ok(profiles_json(&self.engine.snapshot().settings)) }

    fn library_import(&self, id: &str, exes: Option<Vec<String>>, replace: bool) -> Result<Value, CtlError> {
        self.guard()?;
        let entry = library::find(id).ok_or_else(|| CtlError::new(code::NOT_FOUND, format!("no library entry `{id}` (see library_search)")))?;
        // Decide on a copy first, exactly like the interface does, then apply the same operation inside the engine.
        let mut probe = self.engine.snapshot().settings;
        let r = library::import_into(&mut probe, entry, exes.as_deref(), replace);
        if matches!(r, ImportResult::Done { .. }) {
            let (e2, x2) = (entry.clone(), exes);
            self.engine.update(move |s| { library::import_into(s, &e2, x2.as_deref(), replace); });
        }
        Ok(import_json(r))
    }

    fn diagnose(&self) -> Result<Value, CtlError> { Ok(checks_json(&self.engine.diagnose())) }

    fn restore_controller(&self) -> Result<Value, CtlError> {
        self.engine.restore_now()
            .map(|m| json!({ "restored": true, "message": m }))
            .map_err(|m| CtlError::new(code::FAILED, m))
    }

    fn create_report(&self, include_processes: bool) -> Result<Value, CtlError> {
        let snap = self.engine.snapshot();
        let diag = self.engine.diagnose();
        let red = Redactor::from_env();
        let os = report::os_description();
        let devices: Vec<DeviceLine> = snap.devices.iter().map(|d| DeviceLine {
            name: d.name.clone(), vid: d.vid, pid: d.pid, bus: d.bus.to_string(), family: d.family.to_string(), verified: d.verified, has_motion: d.has_motion,
        }).collect();
        let log = applog::tail_lines(150);
        let prev = applog::previous_session();
        let input = ReportInput {
            version: env!("CARGO_PKG_VERSION"), os: &os, devices: &devices, in_use: snap.input.as_ref().map(|d| (d.vid, d.pid)),
            settings: &snap.settings, cloak_on: snap.enabled, hider_ok: snap.hidhide_ok, virtual_ok: snap.vigem_ok,
            status_message: &snap.message, diag: &diag, log_tail: &log, prev_crash: prev.as_ref(), include_processes,
        };
        let text = report::build(&input, &red);
        Ok(json!({ "include_processes": include_processes, "redacted": true, "text": text }))
    }
}

// ───────────────────────── simulated ─────────────────────────

#[derive(Debug)]
struct SimState {
    enabled: bool,
    output: String,
    selected: Option<String>,
    profiles: Vec<(String, String)>,
    /// Every state-changing call, in order (for assertions in tests).
    actions: Vec<String>,
}

/// In-memory backend with one fake controller. Nothing here touches the system.
pub struct SimBackend {
    state: Mutex<SimState>,
}

impl Default for SimBackend {
    fn default() -> Self {
        Self { state: Mutex::new(SimState { enabled: false, output: "xbox360".into(), selected: None, profiles: vec![], actions: vec![] }) }
    }
}

impl SimBackend {
    pub fn new() -> Self { Self::default() }
    /// State-changing calls received so far.
    pub fn actions(&self) -> Vec<String> { self.lock().actions.clone() }
    fn lock(&self) -> std::sync::MutexGuard<'_, SimState> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
    const PAD_ID: &'static str = "SIM\\PAD0";
}

impl Backend for SimBackend {
    fn host(&self) -> &'static str { "simulated" }

    fn status(&self) -> Value {
        let s = self.lock();
        let kind = OutputKind::from_id(&s.output).unwrap_or(OutputKind::Xbox360);
        json!({
            "protocol": super::PROTOCOL_VERSION, "host": "simulated", "version": env!("CARGO_PKG_VERSION"),
            "cloak": { "enabled": s.enabled, "requested": s.enabled, "by_profile": false, "profile": null, "paused_by": null,
                       "physical_hidden": s.enabled, "virtual_connected": s.enabled, "xinput_slot": if s.enabled { json!(0) } else { Value::Null } },
            "output": { "id": kind.id(), "name": kind.name() },
            "controller": { "id": Self::PAD_ID, "name": "Simulated Pad", "vid_pid": "0000:0000", "family": "generic", "verified": false, "has_motion": false, "bus": "unknown" },
            "controller_connected": true,
            "components": { "hider": { "name": "simulated", "ok": true }, "virtual_pad": { "name": "simulated", "ok": true } },
            "poll_hz": 0.0, "crashed": false, "recovery": null, "message": "Simulated backend: no real controller is touched.", "profiles": s.profiles.len(),
        })
    }

    fn list_pads(&self) -> Result<Value, CtlError> {
        let s = self.lock();
        Ok(json!({ "in_use": s.selected.clone().unwrap_or_else(|| Self::PAD_ID.into()), "selected_model": null, "controllers": [
            { "id": Self::PAD_ID, "name": "Simulated Pad", "vid_pid": "0000:0000", "family": "generic", "verified": false, "has_motion": false, "bus": "unknown" } ] }))
    }

    fn set_enabled(&self, on: bool) -> Result<Value, CtlError> {
        { let mut s = self.lock(); s.enabled = on; s.actions.push(format!("set_enabled({on})")); }
        Ok(json!({ "requested": on, "settled": true, "status": self.status() }))
    }

    fn set_output(&self, id: &str) -> Result<Value, CtlError> {
        let kind = OutputKind::from_id(id).ok_or_else(|| CtlError::invalid(format!("unknown output `{id}`; use xbox360 or ds4")))?;
        { let mut s = self.lock(); s.output = kind.id().into(); s.actions.push(format!("set_output({})", kind.id())); }
        Ok(json!({ "output": kind.id(), "status": self.status() }))
    }

    fn select_device(&self, id: Option<&str>) -> Result<Value, CtlError> {
        if let Some(i) = id { if i != Self::PAD_ID { return Err(CtlError::new(code::NOT_FOUND, format!("no connected controller with id `{i}` (see list_pads)"))); } }
        { let mut s = self.lock(); s.selected = id.map(str::to_string); s.actions.push(format!("select_device({id:?})")); }
        Ok(json!({ "selected": id, "automatic": id.is_none() }))
    }

    fn list_profiles(&self) -> Result<Value, CtlError> {
        let s = self.lock();
        Ok(json!({ "global_output": s.output, "profiles": s.profiles.iter().enumerate().map(|(i, (name, exe))| json!({
            "id": format!("p{}", i + 1), "name": name, "exe": exe, "enabled": true, "output": null, "passthrough": false, "custom_tuning": true })).collect::<Vec<_>>() }))
    }

    fn library_import(&self, id: &str, exes: Option<Vec<String>>, replace: bool) -> Result<Value, CtlError> {
        let entry = library::find(id).ok_or_else(|| CtlError::new(code::NOT_FOUND, format!("no library entry `{id}` (see library_search)")))?;
        let mut probe = Settings::default();
        {
            let s = self.lock();
            for (i, (name, exe)) in s.profiles.iter().enumerate() {
                probe.profiles.push(crate::settings::Profile { id: format!("p{}", i + 1), name: name.clone(), exe: exe.clone(), ..Default::default() });
            }
        }
        let r = library::import_into(&mut probe, entry, exes.as_deref(), replace);
        if matches!(r, ImportResult::Done { .. }) {
            let mut s = self.lock();
            s.profiles = probe.profiles.iter().map(|p| (p.name.clone(), p.exe.clone())).collect();
            s.actions.push(format!("library_import({id})"));
        }
        Ok(import_json(r))
    }

    fn diagnose(&self) -> Result<Value, CtlError> {
        Ok(checks_json(&[diag::Check { level: Level::Ok, title: "Simulated backend".into(), detail: "Nothing real was checked.".into(), fix: None }]))
    }

    fn restore_controller(&self) -> Result<Value, CtlError> {
        { let mut s = self.lock(); s.enabled = false; s.actions.push("restore_controller".into()); }
        Ok(json!({ "restored": true, "message": "Simulated restore." }))
    }

    fn create_report(&self, include_processes: bool) -> Result<Value, CtlError> {
        Ok(json!({ "include_processes": include_processes, "redacted": true, "text": "=== Simulated Cloakpad report ===\n" }))
    }
}
