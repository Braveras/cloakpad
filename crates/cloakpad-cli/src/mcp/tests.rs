use super::*;
use cloakpad_core::control::{self, SimBackend};
use std::io::Cursor;

/// Upstream that executes the commands on the simulated backend, through the real control dispatcher
/// (so argument validation is the real one).
struct Sim(SimBackend);

impl Upstream for Sim {
    fn call(&self, cmd: &str, args: Value) -> Result<(Value, Source), Failure> {
        control::dispatch(&self.0, cmd, args.as_object().unwrap_or(&Map::new()))
            .map(|v| (v, Source::Instance))
            .map_err(|e| Failure::new(e.code, e.message, crate::out::exit_for_code(e.code)))
    }
}

/// Nobody is listening.
struct Down;
impl Upstream for Down {
    fn call(&self, cmd: &str, _args: Value) -> Result<(Value, Source), Failure> {
        if cmd == "library_search" { return Ok((json!({ "count": 0, "entries": [] }), Source::Offline)); }
        Err(Failure::new("unavailable", "this needs a running Cloakpad", 6))
    }
}

fn rpc(u: &dyn Upstream, method: &str, params: Value) -> Value {
    handle_message(u, &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).expect("a request always gets an answer")
}

fn call(u: &dyn Upstream, name: &str, args: Value) -> Value { rpc(u, "tools/call", json!({ "name": name, "arguments": args })) }

#[test]
fn legacy_initialize_negotiates_and_notification_is_silent() {
    let u = Sim(SimBackend::new());
    for v in ["2025-06-18", "2025-11-25"] {
        let r = rpc(&u, "initialize", json!({ "protocolVersion": v, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }));
        assert_eq!(r["result"]["protocolVersion"], v);
        assert!(r["result"]["capabilities"]["tools"].is_object());
        assert_eq!(r["result"]["serverInfo"]["name"], "cloakpad");
        assert!(r["result"]["instructions"].as_str().unwrap().contains("Cloakpad"));
        assert!(r["result"].get("resultType").is_none());
    }
    // unknown (older or newer) client version: we answer with the one we support
    assert_eq!(rpc(&u, "initialize", json!({ "protocolVersion": "1999-01-01" }))["result"]["protocolVersion"], "2025-11-25");
    assert!(handle_message(&u, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    assert!(handle_message(&u, &json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 3 } })).is_none());
    assert!(handle_message(&u, &json!({ "jsonrpc": "2.0", "id": 5, "result": {} })).is_none());
}

#[test]
fn modern_discover_and_version_errors() {
    let u = Sim(SimBackend::new());
    let meta = json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { "name": "t", "version": "1" }, "io.modelcontextprotocol/clientCapabilities": {} } });
    let r = rpc(&u, "server/discover", meta.clone());
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(r["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "cloakpad");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    // modern tools/list carries resultType
    let l = rpc(&u, "tools/list", meta);
    assert_eq!(l["result"]["resultType"], "complete");
    // unsupported version
    let bad = rpc(&u, "tools/list", json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "1900-01-01" } }));
    assert_eq!(bad["error"]["code"], -32022);
    assert_eq!(bad["error"]["data"]["requested"], "1900-01-01");
    assert!(bad["error"]["data"]["supported"].as_array().unwrap().contains(&json!("2026-07-28")));
    // discover without _meta is tolerated
    assert!(rpc(&u, "server/discover", json!({}))["result"]["supportedVersions"].is_array());
}

#[test]
fn tools_list_is_complete_and_well_formed() {
    let r = rpc(&Sim(SimBackend::new()), "tools/list", json!({}));
    let list = r["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = list.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for want in ["cloakpad_status", "cloakpad_list_controllers", "cloakpad_enable", "cloakpad_disable", "cloakpad_list_profiles", "cloakpad_library_search",
                 "cloakpad_library_import", "cloakpad_diagnose", "cloakpad_restore_controller", "cloakpad_generate_report"] {
        assert!(names.contains(&want), "missing {want}");
    }
    let mut uniq = names.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), names.len());
    for t in list {
        let n = t["name"].as_str().unwrap();
        assert!(n.len() <= 128 && n.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)), "{n}");
        assert_eq!(t["inputSchema"]["type"], "object", "{n}");
        assert!(t["description"].as_str().unwrap().len() > 60, "{n}: description should help an LLM");
        let a = &t["annotations"];
        assert!(a["readOnlyHint"].is_boolean() && a["destructiveHint"].is_boolean(), "{n}");
        // a read-only tool is never destructive
        assert!(!(a["readOnlyHint"] == true && a["destructiveHint"] == true), "{n}");
    }
    let hint = |n: &str, k: &str| list.iter().find(|t| t["name"] == n).unwrap()["annotations"][k].clone();
    assert_eq!(hint("cloakpad_status", "readOnlyHint"), true);
    assert_eq!(hint("cloakpad_library_search", "readOnlyHint"), true);
    assert_eq!(hint("cloakpad_enable", "readOnlyHint"), false);
    assert_eq!(hint("cloakpad_restore_controller", "destructiveHint"), true);
    assert_eq!(hint("cloakpad_library_import", "destructiveHint"), true);
}

#[test]
fn every_input_schema_is_a_valid_json_schema() {
    for t in tools() {
        jsonschema::meta::validate(&t["inputSchema"]).unwrap_or_else(|e| panic!("{}: {e}", t["name"]));
    }
}

#[test]
fn status_and_enable_disable_flow() {
    let sim = Sim(SimBackend::new());
    let s = call(&sim, "cloakpad_status", json!({}));
    assert_eq!(s["result"]["isError"], false);
    assert_eq!(s["result"]["structuredContent"]["cloak"]["enabled"], false);
    assert!(s["result"]["content"][0]["text"].as_str().unwrap().contains("\"cloak\""));

    let e = call(&sim, "cloakpad_enable", json!({ "output": "ds4" }));
    assert_eq!(e["result"]["isError"], false, "{e}");
    assert_eq!(e["result"]["structuredContent"]["status"]["cloak"]["enabled"], true);
    assert_eq!(e["result"]["structuredContent"]["status"]["output"]["id"], "ds4");
    let d = call(&sim, "cloakpad_disable", json!({}));
    assert_eq!(d["result"]["structuredContent"]["status"]["cloak"]["enabled"], false);
    assert_eq!(sim.0.actions(), ["set_output(ds4)", "set_enabled(true)", "set_enabled(false)"]);
}

#[test]
fn invalid_tool_arguments_become_tool_errors_and_change_nothing() {
    let sim = Sim(SimBackend::new());
    for (name, args) in [
        ("cloakpad_enable", json!({ "output": "ps5" })),
        ("cloakpad_enable", json!({ "rm": "-rf" })),
        ("cloakpad_disable", json!({ "x": 1 })),
        ("cloakpad_status", json!({ "x": 1 })),
        ("cloakpad_library_search", json!({ "limit": 99 })),
        ("cloakpad_library_import", json!({})),
        ("cloakpad_get_schema", json!({ "name": "nope" })),
        ("cloakpad_get_schema", json!({})),
    ] {
        let r = call(&sim, name, args.clone());
        assert_eq!(r["result"]["isError"], true, "{name} {args}: {r}");
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().starts_with("invalid_args"), "{name}: {r}");
    }
    assert!(sim.0.actions().is_empty(), "{:?}", sim.0.actions());
}

#[test]
fn unknown_tool_and_bad_params_are_protocol_errors() {
    let sim = Sim(SimBackend::new());
    assert_eq!(rpc(&sim, "tools/call", json!({ "name": "cloakpad_format_disk" }))["error"]["code"], -32602);
    assert_eq!(rpc(&sim, "tools/call", json!({}))["error"]["code"], -32602);
    assert_eq!(rpc(&sim, "tools/call", json!({ "name": "cloakpad_status", "arguments": [1] }))["error"]["code"], -32602);
    assert_eq!(rpc(&sim, "no/such/method", json!({}))["error"]["code"], -32601);
    assert_eq!(rpc(&sim, "ping", json!({}))["result"], json!({}));
}

#[test]
fn library_tools_and_schema_work_without_an_instance() {
    let down = Down;
    let r = call(&down, "cloakpad_library_search", json!({ "query": "x" }));
    assert_eq!(r["result"]["isError"], false);
    let r = call(&down, "cloakpad_get_schema", json!({ "name": "control" }));
    assert_eq!(r["result"]["isError"], false);
    assert_eq!(r["result"]["structuredContent"]["title"], "Cloakpad local control protocol");
}

#[test]
fn unavailable_instance_gives_an_actionable_error() {
    let r = call(&Down, "cloakpad_enable", json!({}));
    assert_eq!(r["result"]["isError"], true);
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("unavailable"), "{text}");
    assert!(text.contains("Allow local control") && text.contains("cloakpad-cli daemon"), "{text}");
}

#[test]
fn run_loop_over_in_memory_stdio() {
    let sim = Sim(SimBackend::new());
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "",
        "this is not json",
        r#"[{"jsonrpc":"2.0","id":9,"method":"ping"}]"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"cloakpad_status","arguments":{}}}"#,
    ].join("\n");
    let mut out = Vec::new();
    run(&sim, Cursor::new(input.into_bytes()), &mut out).unwrap();
    let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    // initialize, parse error, batch refused, tools/list, tools/call; the notification and the blank line produce nothing
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[1]["error"]["code"], -32700);
    assert_eq!(lines[2]["error"]["code"], -32600);
    assert_eq!(lines[3]["result"]["tools"].as_array().unwrap().len(), tools().len());
    assert_eq!(lines[4]["result"]["structuredContent"]["host"], "simulated");
    // every stdout line is exactly one JSON value with the jsonrpc marker
    assert!(lines.iter().all(|l| l["jsonrpc"] == "2.0"));
}
