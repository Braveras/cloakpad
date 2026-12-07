//! "Allow local control (CLI/MCP)": starts and stops the local control pipe (see `cloakpad_core::control` for the
//! protocol and the security model). Off by default; the user switches it on in Settings > Expert. The setting
//! lives in `settings.json` (`control.enabled`) and can not be changed through the pipe or through "Import".
use cloakpad_core::{
    applog,
    control::{self, pipe::ControlServer, EngineBackend},
    engine::Engine,
};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

/// The engine managed by Tauri, reachable from the control threads through the app handle.
pub struct AppEngine(AppHandle);

impl std::ops::Deref for AppEngine {
    type Target = Engine;
    fn deref(&self) -> &Engine { self.0.state::<Engine>().inner() }
}

/// The running server (if any) and the last start error, for the interface.
#[derive(Default)]
pub struct ControlHost {
    server: Mutex<Option<ControlServer>>,
    error: Mutex<Option<String>>,
}

#[derive(Serialize)]
pub struct ControlInfo {
    /// The channel is open right now.
    running: bool,
    /// Pipe name (shown to the user so they can see what is exposed).
    pipe: String,
    /// Why it could not start, if it failed.
    error: Option<String>,
}

impl ControlHost {
    fn info(&self) -> ControlInfo {
        ControlInfo {
            running: self.server.lock().unwrap_or_else(|e| e.into_inner()).is_some(),
            pipe: control::pipe_name(),
            error: self.error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        }
    }

    /// Opens the pipe (idempotent).
    pub fn start(&self, app: &AppHandle) -> Result<(), String> {
        let mut g = self.server.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some() { return Ok(()); }
        let backend = Arc::new(EngineBackend::new(AppEngine(app.clone()), "app"));
        match ControlServer::start(&control::pipe_name(), backend) {
            Ok(s) => { *g = Some(s); *self.error.lock().unwrap_or_else(|e| e.into_inner()) = None; Ok(()) }
            Err(e) => {
                applog::error(format!("Control channel could not start: {e}"));
                *self.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.to_string());
                Err(e.to_string())
            }
        }
    }

    /// Closes the pipe (idempotent). Called when the user switches it off and when the app exits.
    pub fn stop(&self) {
        if let Some(mut s) = self.server.lock().unwrap_or_else(|e| e.into_inner()).take() { s.stop(); }
    }
}

/// Opens the channel at startup if the user turned it on in a previous session.
pub fn start_if_enabled(app: &AppHandle) {
    if app.state::<Engine>().snapshot().settings.control.enabled {
        let _ = app.state::<ControlHost>().start(app);
    }
}

/// State of the channel for the Settings screen.
#[tauri::command]
pub fn control_info(host: State<ControlHost>) -> ControlInfo { host.info() }

/// The "Allow local control" switch: saves the setting and opens or closes the pipe. If the pipe can not be
/// opened the setting goes back to off and the reason is returned.
#[tauri::command]
pub fn set_control_enabled(on: bool, engine: State<Engine>, host: State<ControlHost>, app: AppHandle) -> Result<ControlInfo, String> {
    applog::info(format!("Local control {} by the user (Settings > Expert).", if on { "turned ON" } else { "turned OFF" }));
    if on {
        engine.update(|s| s.control.enabled = true);
        if let Err(e) = host.start(&app) {
            engine.update(|s| s.control.enabled = false);
            return Err(e);
        }
    } else {
        engine.update(|s| s.control.enabled = false);
        host.stop();
        *host.error.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(host.info())
}
