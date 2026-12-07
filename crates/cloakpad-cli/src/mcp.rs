//! `cloakpad-cli mcp`: a Model Context Protocol server over stdio (newline-delimited JSON-RPC 2.0), written by
//! hand on top of `serde_json` (no SDK, no async runtime).
//!
//! It is a thin adapter: every tool maps onto one command of the local control channel
//! (`cloakpad_core::control`) and is forwarded to the running instance (the app with "Allow local control"
//! switched on, or `cloakpad-cli daemon`). Tools that do not need the engine (library search, controllers,
//! profiles, a partial diagnosis, schemas, status) also work when nothing is running.
//!
//! Dual era: the current revision (2026-07-28, stateless: `server/discover` + per-request `_meta`) and the
//! handshake revisions (`initialize`, 2025-11-25 and 2025-06-18) are both served. Anything the server writes
//! to stdout is a valid JSON-RPC message; logging goes to stderr.
use crate::client::{self, Failure, Source};
use cloakpad_core::control::schema;
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};

/// Revisions this server speaks, newest first.
pub const SUPPORTED_VERSIONS: [&str; 3] = ["2026-07-28", "2025-11-25", "2025-06-18"];
const MODERN: &str = "2026-07-28";
const LEGACY_LATEST: &str = "2025-11-25";
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";
const MAX_LINE: usize = 1024 * 1024;

const INSTRUCTIONS: &str = "Cloakpad hides a physical game controller and presents a virtual Xbox 360 or DualShock 4 controller to games. \
Use cloakpad_status first. Controlling Cloak (cloakpad_enable, cloakpad_disable, cloakpad_library_import, cloakpad_restore_controller) needs a running Cloakpad \
with local control allowed: the Cloakpad app with Settings > Expert > \"Allow local control\" on, or `cloakpad-cli daemon`. Read-only tools (library search, controllers, \
profiles, diagnostics, schemas) also work without it. Enabling Cloak changes what running games see: confirm with the user before enabling or disabling it while a game is open. \
If a controller seems stuck hidden, cloakpad_restore_controller gives it back. Tool results contain a `message` field meant for people (it may not be in English); do not parse it.";

/// Where tool calls go. The real implementation talks to the control pipe; tests use a simulated one.
pub trait Upstream {
    fn call(&self, cmd: &str, args: Value) -> Result<(Value, Source), Failure>;
}

pub struct Live;

impl Upstream for Live {
    fn call(&self, cmd: &str, args: Value) -> Result<(Value, Source), Failure> { client::call(cmd, args) }
}

// ───────────────────────── tool catalogue ─────────────────────────

fn empty_input() -> Value { json!({ "type": "object", "additionalProperties": false }) }

fn tool(name: &str, title: &str, description: &str, input: Value, read_only: bool, destructive: bool, idempotent: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": input,
        "annotations": { "title": title, "readOnlyHint": read_only, "destructiveHint": destructive, "idempotentHint": idempotent, "openWorldHint": false },
    })
}

/// The tools, in a fixed order.
pub fn tools() -> Vec<Value> {
    vec![
        tool("cloakpad_status", "Cloakpad status",
            "Current state of Cloakpad: whether Cloak is on (the physical controller is hidden and a virtual one is presented to games), the output type (xbox360 or ds4), \
the controller in use, whether the required components (HidHide, ViGEmBus) are available, and the last status message. Works even when Cloakpad is not running: \
then `running` is false and `reason` says how to start it.",
            empty_input(), true, false, true),
        tool("cloakpad_list_controllers", "List controllers",
            "List the physical game controllers detected (id, name, VID:PID, connection bus, family, whether support is verified, whether it has gyro/motion). \
Use the `id` with the control channel if several are connected. Works without a running Cloakpad.",
            empty_input(), true, false, true),
        tool("cloakpad_enable", "Turn Cloak on",
            "Turn Cloak ON: hide the physical controller from games and present a virtual controller instead (same as the main button in the app). \
Optionally choose the virtual controller type first. Reversible with cloakpad_disable. Requires a running Cloakpad with local control allowed, and a connected controller to take effect. \
The result says whether it settled (`settled`) and includes the new status. Ask the user first if a game is running.",
            json!({ "type": "object", "properties": { "output": { "type": "string", "enum": ["xbox360", "ds4"], "description": "Virtual controller to present: xbox360 (default for most games) or ds4 (DualShock 4, for games that expect PlayStation). Omit to keep the current choice." } }, "additionalProperties": false }),
            false, false, true),
        tool("cloakpad_disable", "Turn Cloak off",
            "Turn Cloak OFF: the virtual controller disappears and the physical controller becomes visible to games again. A per-game profile may keep Cloak active while its game runs (see `status.cloak.by_profile`). \
Requires a running Cloakpad with local control allowed.",
            empty_input(), false, false, true),
        tool("cloakpad_list_profiles", "List game profiles",
            "List the per-game profiles the user has configured (id, name, process name, enabled, output override, whether it passes the controller through directly, whether it has custom button/stick tuning). \
Reads the live list from a running instance, or settings.json when nothing is running.",
            empty_input(), true, false, true),
        tool("cloakpad_library_search", "Search the profile library",
            "Search the built-in library of ready-made per-game profiles and templates (gyro aiming, steering, Nintendo labels, emulator passthrough...). \
Matches words against id, name, description, process names and tags. Entries with `verified: false` are untested templates. Works without a running Cloakpad.",
            json!({ "type": "object", "properties": {
                "query": { "type": "string", "maxLength": 200, "description": "Words to look for, e.g. \"gyro aiming\" or a game/process name. Empty = everything." },
                "verified_only": { "type": "boolean", "description": "Only entries that someone has really tested. Default false." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Maximum number of entries (default 20)." } }, "additionalProperties": false }),
            true, false, true),
        tool("cloakpad_library_import", "Add a library entry as a profile",
            "Add a library entry to the user's profiles. Generic templates (`template: true`) need `exes` with the game's process name(s) (e.g. \"eldenring.exe\"). \
If a profile already exists for a process the call reports `conflicts` and changes nothing, unless `replace` is true, which OVERWRITES that profile's settings. \
Requires a running Cloakpad with local control allowed.",
            json!({ "type": "object", "properties": {
                "id": { "type": "string", "minLength": 1, "maxLength": 64, "description": "Library entry id from cloakpad_library_search." },
                "exes": { "type": "array", "maxItems": 12, "items": { "type": "string", "minLength": 1, "maxLength": 128 }, "description": "Process name(s) to attach the profile to (file name only, e.g. game.exe). Required for templates." },
                "replace": { "type": "boolean", "description": "Overwrite existing profiles for those processes. Default false." } },
                "required": ["id"], "additionalProperties": false }),
            false, true, false),
        tool("cloakpad_diagnose", "Run diagnostics",
            "Run Cloakpad's diagnostics (HidHide / ViGEmBus availability, pending restores, conflicting programs such as DS4Windows or reWASD, Steam Input, whether the physical controller is really hidden...). \
Returns a list of checks with level ok/info/warn/error. With a running instance this is the full diagnosis; without one it is a partial diagnosis (`partial: true`).",
            empty_input(), true, false, true),
        tool("cloakpad_restore_controller", "Restore my controller",
            "Emergency fix: turn Cloak off and force the restoration of the HidHide settings from Cloakpad's backup so the physical controller is visible to every program again. \
Use it when a controller seems to have vanished. It interrupts any game currently using the virtual controller. Requires a running Cloakpad with local control allowed.",
            empty_input(), false, true, true),
        tool("cloakpad_generate_report", "Generate a support report",
            "Produce the redacted support report as text (version, system, controllers, settings summary, diagnostics and the last log lines; user name, computer name, user paths and e-mails are removed). \
Nothing is sent anywhere: show it to the user before they share it. Process and profile names are left out unless include_processes is true. Requires a running Cloakpad with local control allowed.",
            json!({ "type": "object", "properties": { "include_processes": { "type": "boolean", "description": "Include process/profile names (may reveal which games the user plays). Default false." } }, "additionalProperties": false }),
            true, false, true),
        tool("cloakpad_get_schema", "Get a JSON Schema",
            "Return the JSON Schema of a Cloakpad data format: `settings` (settings.json), `profile` (per-game profile), `library-entry` (profile library file) or `control` (local control protocol). Works without a running Cloakpad.",
            json!({ "type": "object", "properties": { "name": { "type": "string", "enum": schema::NAMES } }, "required": ["name"], "additionalProperties": false }),
            true, false, true),
    ]
}

// ───────────────────────── tool execution ─────────────────────────

struct ToolError { text: String }

fn reject_extra(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), ToolError> {
    match args.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(ToolError { text: format!("invalid_args: unknown argument `{k}`") }),
        None => Ok(()),
    }
}

fn failure_text(f: &Failure) -> String {
    let hint = match f.code.as_str() {
        "unavailable" => " Start the Cloakpad app and turn on Settings > Expert > \"Allow local control (CLI/MCP)\", or run `cloakpad-cli daemon`.",
        "access_denied" | "untrusted_server" => " The control channel only talks to the same Windows user.",
        _ => "",
    };
    format!("{}: {}{hint}", f.code, f.message)
}

fn up(u: &dyn Upstream, cmd: &str, args: Value) -> Result<Value, ToolError> {
    u.call(cmd, args).map(|(v, _)| v).map_err(|f| ToolError { text: failure_text(&f) })
}

fn run_tool(u: &dyn Upstream, name: &str, args: &Map<String, Value>) -> Result<Value, ToolError> {
    let pass = |cmd: &str| -> Result<Value, ToolError> { up(u, cmd, Value::Object(args.clone())) };
    match name {
        "cloakpad_status" => pass("status"),
        "cloakpad_list_controllers" => pass("list_pads"),
        "cloakpad_list_profiles" => pass("list_profiles"),
        "cloakpad_library_search" => pass("library_search"),
        "cloakpad_library_import" => pass("library_import"),
        "cloakpad_diagnose" => pass("diagnose"),
        "cloakpad_restore_controller" => pass("restore_controller"),
        "cloakpad_generate_report" => pass("create_report"),
        "cloakpad_disable" => { reject_extra(args, &[])?; up(u, "set_enabled", json!({ "enabled": false })) }
        "cloakpad_enable" => {
            reject_extra(args, &["output"])?;
            if let Some(o) = args.get("output") { up(u, "set_output", json!({ "output": o }))?; }
            let mut r = up(u, "set_enabled", json!({ "enabled": true }))?;
            if let (Some(o), Value::Object(m)) = (args.get("output"), &mut r) { m.insert("output_set".into(), o.clone()); }
            Ok(r)
        }
        "cloakpad_get_schema" => {
            reject_extra(args, &["name"])?;
            let n = args.get("name").and_then(Value::as_str).ok_or_else(|| ToolError { text: "invalid_args: `name` is required".into() })?;
            schema::by_name(n).ok_or_else(|| ToolError { text: format!("invalid_args: unknown schema `{n}`; available: {}", schema::NAMES.join(", ")) })
        }
        _ => Err(ToolError { text: "unknown tool".into() }),
    }
}

// ───────────────────────── JSON-RPC layer ─────────────────────────

fn rpc_err(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut e = json!({ "code": code, "message": message });
    if let Some(d) = data { e["data"] = d; }
    json!({ "jsonrpc": "2.0", "id": id, "error": e })
}

fn rpc_ok(id: Value, mut result: Value, modern: bool) -> Value {
    if modern { if let Value::Object(m) = &mut result { m.entry("resultType").or_insert_with(|| "complete".into()); } }
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn server_info() -> Value {
    json!({ "name": "cloakpad", "title": "Cloakpad", "version": env!("CARGO_PKG_VERSION") })
}

/// Handles one incoming JSON-RPC message; `None` = nothing to answer (notifications, client responses).
pub fn handle_message(u: &dyn Upstream, msg: &Value) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(rpc_err(Value::Null, -32600, "Invalid Request: batches and non-object messages are not supported", None));
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        if obj.contains_key("result") || obj.contains_key("error") { return None; } // a response from the client: we never send requests
        return Some(rpc_err(id.unwrap_or(Value::Null), -32600, "Invalid Request: `method` is required", None));
    };
    let id = id?; // no id = notification (initialized, cancelled, ...): never answered
    let empty = Map::new();
    let params = obj.get("params").and_then(Value::as_object).unwrap_or(&empty);

    let requested = params.get("_meta").and_then(|m| m.get(META_VERSION)).and_then(Value::as_str);
    if let Some(v) = requested {
        if !SUPPORTED_VERSIONS.contains(&v) {
            return Some(rpc_err(id, -32022, "Unsupported protocol version", Some(json!({ "supported": SUPPORTED_VERSIONS, "requested": v }))));
        }
    }
    let modern = requested.is_some_and(|v| v >= MODERN);

    Some(match method {
        "initialize" => {
            let want = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if want != MODERN && SUPPORTED_VERSIONS.contains(&want) { want } else { LEGACY_LATEST };
            rpc_ok(id, json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": server_info(),
                "instructions": INSTRUCTIONS,
            }), false)
        }
        "ping" => rpc_ok(id, json!({}), modern),
        "server/discover" => rpc_ok(id, json!({
            "supportedVersions": SUPPORTED_VERSIONS,
            "capabilities": { "tools": { "listChanged": false } },
            "_meta": { META_SERVER_INFO: server_info() },
            "instructions": INSTRUCTIONS,
            "ttlMs": 3_600_000, "cacheScope": "public",
        }), true),
        "tools/list" => {
            let mut r = json!({ "tools": tools() });
            if modern { r["ttlMs"] = 60_000.into(); r["cacheScope"] = "public".into(); }
            rpc_ok(id, r, modern)
        }
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else { return Some(rpc_err(id, -32602, "Invalid params: `name` is required", None)) };
            if !tools().iter().any(|t| t["name"] == name) { return Some(rpc_err(id, -32602, &format!("Unknown tool: {name}"), None)); }
            let args = match params.get("arguments") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(m)) => m.clone(),
                Some(_) => return Some(rpc_err(id, -32602, "Invalid params: `arguments` must be an object", None)),
            };
            match run_tool(u, name, &args) {
                Ok(v) => rpc_ok(id, json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }],
                    "structuredContent": v,
                    "isError": false,
                }), modern),
                Err(e) => rpc_ok(id, json!({ "content": [{ "type": "text", "text": e.text }], "isError": true }), modern),
            }
        }
        _ => rpc_err(id, -32601, &format!("Method not found: {method}"), None),
    })
}

/// Reads JSON-RPC messages (one per line) until EOF and answers them on `output`.
pub fn run<R: BufRead, W: Write>(u: &dyn Upstream, mut input: R, mut output: W) -> std::io::Result<()> {
    use cloakpad_core::control::{read_message, Message};
    loop {
        let reply = match read_message(&mut input, MAX_LINE)? {
            Message::Eof => return Ok(()),
            Message::TooLarge => Some(rpc_err(Value::Null, -32600, "Invalid Request: message too large", None)),
            Message::Line(l) if l.trim().is_empty() => None,
            Message::Line(l) => match serde_json::from_str::<Value>(&l) {
                Ok(v) => handle_message(u, &v),
                Err(e) => Some(rpc_err(Value::Null, -32700, &format!("Parse error: {e}"), None)),
            },
        };
        if let Some(r) = reply {
            output.write_all(r.to_string().as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

/// Entry point of `cloakpad-cli mcp`.
pub fn main() -> i32 {
    eprintln!("cloakpad MCP server {} on stdio (protocol {})", env!("CARGO_PKG_VERSION"), SUPPORTED_VERSIONS.join(", "));
    let stdin = std::io::stdin();
    match run(&Live, stdin.lock(), std::io::stdout().lock()) {
        Ok(()) => 0,
        Err(e) => { eprintln!("MCP server stopped: {e}"); 1 }
    }
}

#[cfg(test)]
mod tests;
