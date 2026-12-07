//! JSON Schemas: the committed files in `docs/schema/` must equal what the real types generate, and the real data
//! (library files, default settings, protocol messages) must validate against them.
//! Regenerate the files with `UPDATE_SCHEMAS=1 cargo test -p cloakpad-cli --test schemas`.
use cloakpad_core::{
    control::{self, schema, Backend, SimBackend},
    library,
    settings::{Profile, Settings, Tuning},
};
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..") }

fn pretty(v: &Value) -> String { format!("{}\n", serde_json::to_string_pretty(v).unwrap()) }

fn validator(schema: &Value) -> jsonschema::Validator {
    jsonschema::validator_for(schema).unwrap_or_else(|e| panic!("schema does not compile: {e}"))
}

fn assert_valid(v: &jsonschema::Validator, instance: &Value, what: &str) {
    let errs: Vec<String> = v.iter_errors(instance).map(|e| format!("{e} at {}", e.instance_path)).collect();
    assert!(errs.is_empty(), "{what} does not validate: {errs:?}\n{instance}");
}

#[test]
fn committed_schema_files_match_the_real_types() {
    let dir = root().join("docs").join("schema");
    for name in schema::NAMES {
        let generated = pretty(&schema::by_name(name).unwrap());
        let path = dir.join(format!("{name}.json"));
        if std::env::var("UPDATE_SCHEMAS").is_ok_and(|v| v == "1") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &generated).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing {path:?}; run with UPDATE_SCHEMAS=1")).replace("\r\n", "\n");
        assert_eq!(committed, generated, "docs/schema/{name}.json is stale: run `UPDATE_SCHEMAS=1 cargo test -p cloakpad-cli --test schemas`");
    }
}

#[test]
fn every_schema_is_a_valid_json_schema() {
    for name in schema::NAMES { jsonschema::meta::validate(&schema::by_name(name).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}")); }
}

#[test]
fn all_library_files_validate_against_the_library_entry_schema() {
    let v = validator(&schema::library_entry_schema());
    let dir = root().join("profiles");
    let mut n = 0;
    for f in std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let text = std::fs::read_to_string(&f).unwrap();
        let inst: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        assert_valid(&v, &inst, &format!("{f:?}"));
        n += 1;
    }
    assert!(n >= 8, "the library has {n} files");
    // the schema is not vacuous: it rejects an unknown field and a wrong type
    let e = &library::builtin()[0];
    let mut bad = serde_json::to_value(e).unwrap();
    bad["surprise"] = json!(1);
    assert!(!v.is_valid(&bad));
    let mut bad = serde_json::to_value(e).unwrap();
    bad["verified"] = json!("yes");
    assert!(!v.is_valid(&bad));
}

#[test]
fn settings_and_profiles_validate() {
    let sv = validator(&schema::settings_schema());
    let pv = validator(&schema::profile_schema());
    let mut s = Settings::default();
    s.output = "ds4".into();
    s.control.enabled = true;
    s.tuning.remap.insert("S".into(), "E".into());
    s.tuning.turbo_buttons.insert("W".into());
    let p = Profile { id: "p1".into(), name: "Game".into(), exe: "game.exe".into(), tuning: Some(Tuning::default()), output: Some("xbox360".into()), ..Default::default() };
    s.profiles.push(p.clone());
    assert_valid(&sv, &serde_json::to_value(&s).unwrap(), "Settings");
    assert_valid(&pv, &serde_json::to_value(&p).unwrap(), "Profile");
    // every library entry's tuning is a valid Tuning for the settings schema too (profile.tuning)
    for e in library::builtin() {
        if let Some(t) = &e.tuning {
            let prof = Profile { id: "p1".into(), name: e.name.clone(), exe: "x.exe".into(), tuning: Some(t.clone()), ..Default::default() };
            assert_valid(&pv, &serde_json::to_value(&prof).unwrap(), &e.id);
        }
    }
    // not vacuous
    assert!(!sv.is_valid(&json!({ "output": 5 })));
    assert!(!sv.is_valid(&json!({ "control": { "enabled": "yes" } })));
    assert!(!pv.is_valid(&json!({ "id": 1 })));
    // `control.enabled` is part of the settings schema, default false
    assert_eq!(schema::settings_schema()["$defs"]["ControlSettings"]["properties"]["enabled"]["type"], "boolean");
}

fn control_validators() -> (jsonschema::Validator, jsonschema::Validator) {
    let s = schema::control_schema();
    let part = |name: &str| validator(&json!({ "$schema": s["$schema"], "$ref": format!("#/$defs/{name}"), "$defs": s["$defs"] }));
    (part("request"), part("response"))
}

#[test]
fn control_protocol_messages_validate() {
    let (req, resp) = control_validators();
    let b = SimBackend::new();
    let examples = [
        json!({ "cmd": "status" }),
        json!({ "id": 1, "cmd": "list_pads", "args": {} }),
        json!({ "id": "x", "cmd": "set_enabled", "args": { "enabled": true } }),
        json!({ "id": null, "cmd": "set_output", "args": { "output": "ds4" } }),
        json!({ "cmd": "select_device", "args": { "id": null } }),
        json!({ "cmd": "select_device", "args": { "id": "SIM\\PAD0" } }),
        json!({ "cmd": "list_profiles" }),
        json!({ "cmd": "library_search", "args": { "query": "gyro", "verified_only": false, "limit": 5 } }),
        json!({ "cmd": "library_import", "args": { "id": "template-precise-aiming", "exes": ["game.exe"], "replace": false } }),
        json!({ "cmd": "diagnose" }),
        json!({ "cmd": "restore_controller" }),
        json!({ "cmd": "create_report", "args": { "include_processes": false } }),
    ];
    for c in control::COMMANDS { assert!(examples.iter().any(|e| e["cmd"] == *c), "no example for {c}"); }
    for r in &examples {
        assert_valid(&req, r, "request");
        // the real server answers it with a valid response envelope
        let line = control::handle_line(&b, &r.to_string());
        assert_valid(&resp, &serde_json::from_str(&line).unwrap(), "response");
    }
    // and error responses too
    for bad in [json!({ "cmd": "nope" }), json!({ "cmd": "set_output", "args": { "output": "x" } }), json!({ "oops": 1 })] {
        let line: Value = serde_json::from_str(&control::handle_line(&b, &bad.to_string())).unwrap();
        assert_eq!(line["ok"], false);
        assert_valid(&resp, &line, "error response");
    }
    // the request schema rejects what the server rejects
    for bad in [
        json!({ "cmd": "shell" }), json!({ "cmd": "set_enabled" }), json!({ "cmd": "set_enabled", "args": { "enabled": 1 } }),
        json!({ "cmd": "set_output", "args": { "output": "ps5" } }), json!({ "cmd": "status", "args": { "x": 1 } }),
        json!({ "cmd": "library_search", "args": { "limit": 99 } }), json!({ "cmd": "library_import", "args": {} }),
    ] {
        assert!(!req.is_valid(&bad), "{bad} should be invalid");
    }
    // the command list in the schema is exactly the whitelist
    let in_schema: Vec<&str> = schema::control_schema()["$defs"]["request"]["oneOf"].as_array().unwrap().iter().map(|r| r["properties"]["cmd"]["const"].as_str().unwrap().to_string()).map(|s| &*Box::leak(s.into_boxed_str())).collect();
    assert_eq!(in_schema, control::COMMANDS);
    let _ = b.host();
}

#[test]
fn shared_profile_export_validates_against_the_library_entry_and_profile_schemas() {
    use cloakpad_core::{redact::Redactor, share};
    let v = validator(&schema::library_entry_schema());
    let mut t = Tuning::default();
    t.deadzone_left = 10;
    t.remap.insert("S".into(), "E".into());
    for p in [
        Profile { id: "p1".into(), name: "Elden Ring".into(), exe: "eldenring.exe".into(), tuning: Some(t.clone()), output: Some("ds4".into()), ..Default::default() },
        Profile { id: "p2".into(), name: "Dolphin".into(), exe: "dolphin.exe".into(), passthrough: true, ..Default::default() },
        Profile { id: "p3".into(), name: "Out only".into(), exe: "x.exe".into(), output: Some("xbox360".into()), ..Default::default() },
    ] {
        let shared = share::export(&p, &Redactor::default(), "0.1.0", "Windows 11").unwrap().unwrap();
        assert_valid(&v, &serde_json::from_str::<Value>(&shared.json).unwrap(), &format!("export of {}", p.name));
        // what the preview shows is what is parsed back
        assert_eq!(library::parse_shared(&shared.json).unwrap(), shared.entry);
    }
}
