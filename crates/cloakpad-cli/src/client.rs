//! Talking to a running Cloakpad (the app with "Allow local control", or `cloakpad-cli daemon`) over the control
//! pipe, with an offline fallback for the commands that do not need the engine.
use crate::{local::OfflineBackend, out::{self, exit}};
use cloakpad_core::control::{self, pipe::{self, CallError}};
use serde_json::{json, Value};
use std::time::Duration;

/// Where an answer came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A running instance answered over the pipe.
    Instance,
    /// Computed locally, read-only, without an engine.
    Offline,
}

impl Source {
    pub fn id(self) -> &'static str { match self { Source::Instance => "instance", Source::Offline => "offline" } }
}

/// A failed call with its stable code and exit code.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
    pub exit: i32,
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>, exit: i32) -> Self { Self { code: code.into(), message: message.into(), exit } }
}

impl From<CallError> for Failure {
    fn from(e: CallError) -> Self {
        let (code, exit) = match &e {
            CallError::Unavailable(_) => ("unavailable", exit::UNAVAILABLE),
            CallError::AccessDenied(_) => ("access_denied", exit::ACCESS),
            CallError::Untrusted(_) => ("untrusted_server", exit::ACCESS),
            CallError::Timeout => ("timeout", exit::ERROR),
            CallError::Io(_) => ("io", exit::ERROR),
            CallError::Remote { code, .. } => return Self { code: code.clone(), message: e.message(), exit: out::exit_for_code(code) },
        };
        Self::new(code, e.message(), exit)
    }
}

/// Generous: `diagnose` and `restore_controller` can take up to 15 s inside the engine.
const TIMEOUT: Duration = Duration::from_secs(30);

fn tag(mut v: Value, source: Source) -> Value {
    if let Value::Object(m) = &mut v { m.insert("source".into(), source.id().into()); }
    v
}

/// Calls `cmd` on the running instance. When nobody is listening, commands that can be answered without the
/// engine (`status`, `list_pads`, `list_profiles`, `library_search`, `diagnose`) are answered offline instead.
pub fn call(cmd: &str, args: Value) -> Result<(Value, Source), Failure> {
    match pipe::request(&control::pipe_name(), cmd, args.clone(), TIMEOUT) {
        Ok(mut v) => {
            if cmd == "status" { if let Value::Object(m) = &mut v { m.insert("running".into(), true.into()); } }
            Ok((tag(v, Source::Instance), Source::Instance))
        }
        Err(CallError::Unavailable(msg)) => {
            let map = args.as_object().cloned().unwrap_or_default();
            match control::dispatch(&OfflineBackend { reason: msg }, cmd, &map) {
                Ok(v) => Ok((tag(v, Source::Offline), Source::Offline)),
                Err(e) => Err(Failure::new(e.code, e.message, out::exit_for_code(e.code))),
            }
        }
        Err(e) => Err(e.into()),
    }
}

/// Like [`call`] but never falls back: for commands that only make sense against a live engine.
pub fn call_instance(cmd: &str, args: Value) -> Result<Value, Failure> {
    pipe::request(&control::pipe_name(), cmd, args, TIMEOUT).map(|v| tag(v, Source::Instance)).map_err(Failure::from)
}

/// Prints the outcome of a call in the CLI conventions and returns the exit code.
pub fn report(r: Result<(Value, Source), Failure>, human: impl FnOnce(&Value) -> String) -> i32 {
    match r {
        Ok((v, _)) => out::ok(v.clone(), || human(&v)),
        Err(f) => out::fail(&f.code, &f.message, f.exit),
    }
}

/// Pretty text for results that have no dedicated formatter.
pub fn pretty(v: &Value) -> String { serde_json::to_string_pretty(v).unwrap_or_else(|_| json!(null).to_string()) }
