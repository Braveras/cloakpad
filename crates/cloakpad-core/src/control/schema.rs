//! JSON Schemas published in `docs/schema/` and printed by `cloakpad-cli schema <name>`.
//!
//! * `settings`, `profile`, `library-entry` are generated from the real Rust types with `schemars`
//!   (feature `schema`), so they cannot drift from the code; a CLI test compares them with the committed files.
//! * `control` describes the pipe protocol and is written by hand here.
use serde_json::{json, Map, Value};

const DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

/// Names accepted by `cloakpad-cli schema`.
pub const NAMES: &[&str] = &["settings", "profile", "library-entry", "control"];

/// Removes the per-field `description` annotations (the types' doc comments are developer notes, not API docs; stripping them keeps the schemas compact and stable) and sets title/description.
#[cfg(feature = "schema")]
fn finish(mut v: Value, id: &str, title: &str, description: &str) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => {
                // `properties` maps names to schemas: a property literally called "description" must survive
                if let Some(Value::Object(p)) = m.get_mut("properties") { for x in p.values_mut() { strip(x); } }
                m.remove("description");
                for (k, x) in m.iter_mut() { if k != "properties" { strip(x); } }
            }
            Value::Array(a) => for x in a { strip(x); },
            _ => {}
        }
    }
    strip(&mut v);
    if let Value::Object(m) = &mut v {
        m.insert("$schema".into(), DRAFT.into());
        m.insert("$id".into(), format!("https://github.com/Braveras/cloakpad/schema/{id}.json").into());
        m.insert("title".into(), title.into());
        m.insert("description".into(), description.into());
    }
    v
}

#[cfg(feature = "schema")]
pub fn settings_schema() -> Value {
    finish(serde_json::to_value(schemars::schema_for!(crate::settings::Settings)).unwrap_or_default(), "settings", "Cloakpad settings.json",
        "Persistent settings file (%APPDATA%/cloakpad/settings.json). Every field is optional: missing fields take their defaults and out-of-range values are clamped on load.")
}

#[cfg(feature = "schema")]
pub fn profile_schema() -> Value {
    finish(serde_json::to_value(schemars::schema_for!(crate::settings::Profile)).unwrap_or_default(), "profile", "Cloakpad per-game profile",
        "A per-game profile as stored in settings.json (`profiles[]`) and in the shareable export.")
}

#[cfg(feature = "schema")]
pub fn library_entry_schema() -> Value {
    finish(serde_json::to_value(schemars::schema_for!(crate::library::Entry)).unwrap_or_default(), "library-entry", "Cloakpad profile library entry",
        "One file of the built-in profile library (profiles/<id>.json). Unknown fields are rejected. Semantic rules (verified/notes consistency, process names, ranges) are enforced by cloakpad_core::library::parse.")
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

/// Hand-written schema of the control protocol: every request (one variant per command) and the response envelope.
pub fn control_schema() -> Value {
    let id = json!({ "type": ["number", "string", "null"], "description": "Echoed back in the response." });
    let req = |cmd: &str, desc: &str, args: Value| {
        let mut p = Map::new();
        p.insert("id".into(), json!({ "$ref": "#/$defs/id" }));
        p.insert("cmd".into(), json!({ "const": cmd }));
        let needs_args = args["required"].as_array().is_some_and(|r| !r.is_empty());
        p.insert("args".into(), args);
        let mut o = obj(Value::Object(p), if needs_args { &["cmd", "args"] } else { &["cmd"] });
        o["description"] = desc.into();
        o
    };
    let none = json!({ "type": "object", "additionalProperties": false, "maxProperties": 0 });
    json!({
        "$schema": DRAFT,
        "$id": "https://github.com/Braveras/cloakpad/schema/control.json",
        "title": "Cloakpad local control protocol",
        "description": "JSON Lines over the named pipe \\\\.\\pipe\\cloakpad-control-<user>: one JSON object per line, request in, response out. Messages are limited to 65536 bytes. Validate a request against #/$defs/request and a response against #/$defs/response.",
        "oneOf": [{ "$ref": "#/$defs/request" }, { "$ref": "#/$defs/response" }],
        "$defs": {
            "id": id,
            "request": { "oneOf": [
                req("status", "Current state of Cloak, controller and components.", none.clone()),
                req("list_pads", "Detected physical controllers.", none.clone()),
                req("set_enabled", "Turn Cloak on or off (same as the main button; restores the physical controller when turned off or when the process ends).",
                    obj(json!({ "enabled": { "type": "boolean" } }), &["enabled"])),
                req("set_output", "Choose the virtual controller type.",
                    obj(json!({ "output": { "enum": ["xbox360", "ds4"] } }), &["output"])),
                req("select_device", "Choose the input controller by id (from list_pads); null = automatic.",
                    obj(json!({ "id": { "type": ["string", "null"], "maxLength": 512 } }), &[])),
                req("list_profiles", "Per-game profiles configured by the user.", none.clone()),
                req("library_search", "Search the built-in profile library.",
                    obj(json!({ "query": { "type": "string", "maxLength": 200 }, "verified_only": { "type": "boolean" }, "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }), &[])),
                req("library_import", "Add a library entry as a profile. Conflicts are reported, not overwritten, unless replace=true.",
                    obj(json!({ "id": { "type": "string", "minLength": 1, "maxLength": 64 },
                                "exes": { "type": "array", "maxItems": 12, "items": { "type": "string", "minLength": 1, "maxLength": 128 } },
                                "replace": { "type": "boolean" } }), &["id"])),
                req("diagnose", "Run the diagnostics.", none.clone()),
                req("restore_controller", "Turn Cloak off and force the restoration of the hider settings so the physical controller is visible again.", none.clone()),
                req("create_report", "Redacted support report as text (nothing is sent anywhere).",
                    obj(json!({ "include_processes": { "type": "boolean" } }), &[])),
            ] },
            "response": { "oneOf": [
                obj(json!({ "id": { "$ref": "#/$defs/id" }, "ok": { "const": true }, "result": {} }), &["id", "ok", "result"]),
                obj(json!({ "id": { "$ref": "#/$defs/id" }, "ok": { "const": false }, "error": obj(json!({
                    "code": { "enum": ["bad_request", "unknown_command", "invalid_args", "not_found", "failed", "too_large", "busy", "engine_crashed"] },
                    "message": { "type": "string" } }), &["code", "message"]) }), &["id", "ok", "error"]),
            ] },
        },
    })
}

/// Schema by name (`None` for an unknown name).
pub fn by_name(name: &str) -> Option<Value> {
    match name {
        #[cfg(feature = "schema")]
        "settings" => Some(settings_schema()),
        #[cfg(feature = "schema")]
        "profile" => Some(profile_schema()),
        #[cfg(feature = "schema")]
        "library-entry" => Some(library_entry_schema()),
        "control" => Some(control_schema()),
        _ => None,
    }
}
