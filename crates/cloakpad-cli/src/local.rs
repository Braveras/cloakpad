//! Read-only answers that do not need a running engine. Used when no instance is listening on the control pipe.
//! Nothing here changes the system: HID enumeration, reading `settings.json`, the embedded library and a partial
//! diagnostic.
use cloakpad_core::{
    cloak, devices,
    control::{backend::{checks_json, device_json, profiles_json}, code, Backend, CtlError},
    diag,
    engine::DeviceView,
    lock::InstanceLock,
    platform, procs,
    settings::Settings,
};
use hidapi::HidApi;
use serde_json::{json, Value};

/// Connected physical controllers, straight from HID.
pub fn controllers() -> Result<Vec<DeviceView>, String> {
    let api = HidApi::new().map_err(|e| format!("cannot start HID access: {e}"))?;
    Ok(devices::list(&api).iter().map(DeviceView::from).collect())
}

/// Diagnostics without the engine. If no other Cloakpad is running we take the instance lock for the duration
/// of the check and also test the hider; otherwise the hider check is skipped (`hider_checked: false`) because
/// the running instance owns it (HidHide allows a single open handle).
pub fn diagnose() -> Result<Value, CtlError> {
    let pads = controllers().map_err(|e| CtlError::new(code::FAILED, e))?;
    let lock = InstanceLock::acquire();
    let hider_checked = lock.is_some();
    let facts = diag::Facts {
        hider_ok: if hider_checked { Some(platform::hider_ready()) } else { None },
        virtual_ok: platform::virtual_ready(),
        pending_backup: cloak::has_pending_backup(),
        emulating: None,
        pad_connected: !pads.is_empty(),
        running: procs::running_exes(),
    };
    let checks = diag::run(&facts);
    drop(lock);
    let mut v = checks_json(&checks);
    if let Value::Object(m) = &mut v {
        m.insert("partial".into(), true.into());
        m.insert("hider_checked".into(), hider_checked.into());
        m.insert("note".into(), "Partial diagnostic without a running engine: the mutual-visibility test and live controller state are skipped.".into());
    }
    Ok(v)
}

/// The backend used when nobody is listening: queries work offline, anything that acts needs an instance.
pub struct OfflineBackend {
    pub reason: String,
}

impl OfflineBackend {
    fn unavailable(&self) -> CtlError {
        CtlError::new(code::UNAVAILABLE, format!("this needs a running Cloakpad: {}", self.reason))
    }
}

impl Backend for OfflineBackend {
    fn host(&self) -> &'static str { "offline" }

    fn status(&self) -> Value {
        json!({
            "protocol": cloakpad_core::control::PROTOCOL_VERSION,
            "running": false,
            "host": null,
            "version": env!("CARGO_PKG_VERSION"),
            "reason": self.reason,
            "controllers_detected": controllers().map(|c| c.len()).ok(),
        })
    }

    fn list_pads(&self) -> Result<Value, CtlError> {
        let pads = controllers().map_err(|e| CtlError::new(code::FAILED, e))?;
        Ok(json!({ "in_use": null, "selected_model": null, "controllers": pads.iter().map(device_json).collect::<Vec<_>>() }))
    }

    fn list_profiles(&self) -> Result<Value, CtlError> {
        Settings::read_only().map(|s| profiles_json(&s)).map_err(|e| CtlError::new(code::FAILED, e))
    }

    fn diagnose(&self) -> Result<Value, CtlError> { diagnose() }

    fn set_enabled(&self, _on: bool) -> Result<Value, CtlError> { Err(self.unavailable()) }
    fn set_output(&self, _id: &str) -> Result<Value, CtlError> { Err(self.unavailable()) }
    fn select_device(&self, _id: Option<&str>) -> Result<Value, CtlError> { Err(self.unavailable()) }
    fn library_import(&self, _id: &str, _exes: Option<Vec<String>>, _replace: bool) -> Result<Value, CtlError> { Err(self.unavailable()) }
    fn restore_controller(&self) -> Result<Value, CtlError> { Err(self.unavailable()) }
    fn create_report(&self, _include_processes: bool) -> Result<Value, CtlError> { Err(self.unavailable()) }
}
