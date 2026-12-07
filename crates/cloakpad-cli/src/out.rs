//! Output conventions shared by every command: `--json` mode and stable exit codes.
//!
//! In `--json` mode stdout carries exactly one JSON line per command: `{"ok":true,"data":...}` on success or
//! `{"ok":false,"error":{"code":"...","message":"...","exit_code":N}}` on failure (also on stdout, so a
//! script reads one stream). Human text goes to stderr only in the non-JSON mode.
use serde_json::{json, Value};
use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, Ordering};

/// Process exit codes (documented in docs/automation.md; they never change meaning).
pub mod exit {
    pub const OK: i32 = 0;
    /// Generic failure.
    pub const ERROR: i32 = 1;
    /// Wrong usage: unknown command, bad or missing argument.
    pub const USAGE: i32 = 2;
    /// Not found: no controller, unknown library entry or profile.
    pub const NOT_FOUND: i32 = 3;
    /// Access or security: the pipe belongs to another user or is served by another user.
    pub const ACCESS: i32 = 4;
    /// Busy: another Cloakpad instance holds the exclusive lock, or the control channel is full.
    pub const BUSY: i32 = 5;
    /// No running instance reachable (Cloakpad is not running, or local control is switched off).
    pub const UNAVAILABLE: i32 = 6;
}

static JSON: AtomicBool = AtomicBool::new(false);
static YES: AtomicBool = AtomicBool::new(false);

pub fn set_json(on: bool) { JSON.store(on, Ordering::SeqCst); }
pub fn json_mode() -> bool { JSON.load(Ordering::SeqCst) }
pub fn set_yes(on: bool) { YES.store(on, Ordering::SeqCst); }

/// May a command wait for the keyboard? Never with `--yes`, with `--json`, or when stdin is not a terminal.
pub fn interactive() -> bool {
    !YES.load(Ordering::SeqCst) && !json_mode() && std::io::stdin().is_terminal()
}

/// Success: JSON line in `--json` mode, otherwise the human text.
pub fn ok(data: Value, human: impl FnOnce() -> String) -> i32 {
    if json_mode() { println!("{}", json!({ "ok": true, "data": data })); } else { println!("{}", human()); }
    exit::OK
}

/// Failure with a stable machine code and exit code. Returns the exit code.
pub fn fail(code: &str, message: &str, exit_code: i32) -> i32 {
    if json_mode() {
        println!("{}", json!({ "ok": false, "error": { "code": code, "message": message, "exit_code": exit_code } }));
    } else {
        eprintln!("Error: {message}");
    }
    exit_code
}

/// Exit code for an error code of the control protocol.
pub fn exit_for_code(code: &str) -> i32 {
    match code {
        "not_found" => exit::NOT_FOUND,
        "invalid_args" | "bad_request" | "unknown_command" | "too_large" => exit::USAGE,
        "busy" => exit::BUSY,
        "unavailable" => exit::UNAVAILABLE,
        _ => exit::ERROR,
    }
}
