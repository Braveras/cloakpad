use super::*;
use serde_json::{json, Value};
use std::io::Cursor;

/// Runs the given request lines through `serve` over in-memory streams and returns the parsed responses.
fn session(b: &dyn Backend, input: &str) -> Vec<Value> {
    let mut out = Vec::new();
    serve(b, Cursor::new(input.as_bytes().to_vec()), &mut out).unwrap();
    String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).expect("every response line is JSON")).collect()
}

fn one(b: &dyn Backend, req: Value) -> Value { session(b, &format!("{req}\n")).remove(0) }

#[test]
fn every_whitelisted_command_answers() {
    let b = SimBackend::new();
    for (i, cmd) in COMMANDS.iter().enumerate() {
        let args = match *cmd {
            "set_enabled" => json!({ "enabled": true }),
            "set_output" => json!({ "output": "ds4" }),
            "library_import" => json!({ "id": "template-precise-aiming", "exes": ["mygame.exe"] }),
            _ => json!({}),
        };
        let r = one(&b, json!({ "id": i, "cmd": cmd, "args": args }));
        assert_eq!(r["ok"], true, "{cmd}: {r}");
        assert_eq!(r["id"], i);
        assert!(r["result"].is_object(), "{cmd}");
    }
}

#[test]
fn set_enabled_and_status_roundtrip() {
    let b = SimBackend::new();
    let r = one(&b, json!({ "id": "a", "cmd": "set_enabled", "args": { "enabled": true } }));
    assert_eq!(r["id"], "a");
    assert_eq!(r["result"]["status"]["cloak"]["enabled"], true);
    assert_eq!(one(&b, json!({ "cmd": "status" }))["result"]["cloak"]["enabled"], true);
    one(&b, json!({ "cmd": "restore_controller" }));
    assert_eq!(one(&b, json!({ "cmd": "status" }))["result"]["cloak"]["enabled"], false);
    assert_eq!(b.actions(), ["set_enabled(true)", "restore_controller"]);
}

#[test]
fn several_requests_in_one_connection_keep_order() {
    let b = SimBackend::new();
    let rs = session(&b, "{\"id\":1,\"cmd\":\"status\"}\n\n{\"id\":2,\"cmd\":\"list_pads\"}\r\n{\"id\":3,\"cmd\":\"list_profiles\"}");
    assert_eq!(rs.iter().map(|r| r["id"].clone()).collect::<Vec<_>>(), [json!(1), json!(2), json!(3)]);
}

#[test]
fn unknown_commands_are_rejected_and_nothing_runs() {
    let b = SimBackend::new();
    for cmd in ["shell", "exec", "set_control_enabled", "read_file", "STATUS", "", "status ", "../status"] {
        let r = one(&b, json!({ "id": 7, "cmd": cmd }));
        assert_eq!(r["ok"], false, "{cmd}");
        assert_eq!(r["error"]["code"], code::UNKNOWN_COMMAND, "{cmd}");
        assert_eq!(r["id"], 7);
    }
    assert!(b.actions().is_empty());
}

#[test]
fn malformed_requests_get_bad_request() {
    let b = SimBackend::new();
    for line in ["not json", "[1,2]", "42", "\"status\"", "{}", "{\"cmd\":5}", "{\"cmd\":\"status\",\"id\":{}}", "{\"cmd\":\"status\",\"args\":[1]}", "{\"cmd\":\"status\",\"args\":5}"] {
        let r = &session(&b, &format!("{line}\n"))[0];
        assert_eq!(r["ok"], false, "{line}");
        assert_eq!(r["error"]["code"], code::BAD_REQUEST, "{line}");
    }
}

#[test]
fn invalid_arguments_are_rejected() {
    let b = SimBackend::new();
    let bad = [
        json!({ "cmd": "set_enabled" }),
        json!({ "cmd": "set_enabled", "args": { "enabled": "yes" } }),
        json!({ "cmd": "set_enabled", "args": { "enabled": true, "extra": 1 } }),
        json!({ "cmd": "set_output", "args": { "output": "ps5" } }),
        json!({ "cmd": "set_output", "args": {} }),
        json!({ "cmd": "status", "args": { "x": 1 } }),
        json!({ "cmd": "library_search", "args": { "limit": 0 } }),
        json!({ "cmd": "library_search", "args": { "limit": 51 } }),
        json!({ "cmd": "library_search", "args": { "query": "a\u{0}b" } }),
        json!({ "cmd": "library_import", "args": {} }),
        json!({ "cmd": "library_import", "args": { "id": "x", "exes": "a.exe" } }),
        json!({ "cmd": "library_import", "args": { "id": "x", "exes": [1] } }),
        json!({ "cmd": "library_import", "args": { "id": "x", "exes": vec!["a.exe"; 13] } }),
        json!({ "cmd": "create_report", "args": { "include_processes": 1 } }),
        json!({ "cmd": "select_device", "args": { "id": 5 } }),
    ];
    for req in bad {
        let r = one(&b, req.clone());
        assert_eq!(r["ok"], false, "{req}");
        assert_eq!(r["error"]["code"], code::INVALID_ARGS, "{req}: {r}");
    }
    assert!(b.actions().is_empty());
}

#[test]
fn not_found_errors() {
    let b = SimBackend::new();
    assert_eq!(one(&b, json!({ "cmd": "select_device", "args": { "id": "nope" } }))["error"]["code"], code::NOT_FOUND);
    assert_eq!(one(&b, json!({ "cmd": "library_import", "args": { "id": "nope" } }))["error"]["code"], code::NOT_FOUND);
    // null = automatic selection is valid
    assert_eq!(one(&b, json!({ "cmd": "select_device", "args": { "id": null } }))["ok"], true);
}

#[test]
fn oversized_request_is_refused_and_the_stream_recovers() {
    let b = SimBackend::new();
    let huge = format!("{{\"cmd\":\"status\",\"pad\":\"{}\"}}\n", "x".repeat(MAX_MESSAGE_BYTES + 10));
    let rs = session(&b, &format!("{huge}{{\"id\":9,\"cmd\":\"status\"}}\n"));
    assert_eq!(rs[0]["error"]["code"], code::TOO_LARGE);
    assert_eq!(rs[1]["ok"], true);
    assert_eq!(rs[1]["id"], 9);
    // exactly at the limit is fine; an unterminated huge line at EOF is also refused
    let rs = session(&b, &"y".repeat(MAX_MESSAGE_BYTES * 2));
    assert_eq!(rs[0]["error"]["code"], code::TOO_LARGE);
}

#[test]
fn read_message_never_buffers_more_than_the_limit() {
    let mut r = Cursor::new(vec![b'a'; 1000]);
    assert_eq!(read_message(&mut r, 100).unwrap(), Message::TooLarge);
    let mut r = Cursor::new(b"abc\r\nrest".to_vec());
    assert_eq!(read_message(&mut r, 100).unwrap(), Message::Line("abc".into()));
    assert_eq!(read_message(&mut r, 100).unwrap(), Message::Line("rest".into()));
    assert_eq!(read_message(&mut r, 100).unwrap(), Message::Eof);
}

#[test]
fn library_search_and_import_conflicts() {
    let b = SimBackend::new();
    let r = one(&b, json!({ "cmd": "library_search", "args": { "query": "gyro aiming" } }));
    let entries = r["result"]["entries"].as_array().unwrap();
    assert!(entries.iter().any(|e| e["id"] == "template-gyro-aiming-stick"), "{r}");
    assert_eq!(one(&b, json!({ "cmd": "library_search", "args": { "query": "zzzz-no-such-game" } }))["result"]["count"], 0);

    // templates need a process; a second import of the same process reports a conflict until replace=true
    assert_eq!(one(&b, json!({ "cmd": "library_import", "args": { "id": "template-precise-aiming" } }))["result"]["status"], "needs_exe");
    let imp = json!({ "cmd": "library_import", "args": { "id": "template-precise-aiming", "exes": ["Game.exe"] } });
    assert_eq!(one(&b, imp.clone())["result"]["status"], "done");
    assert_eq!(one(&b, imp)["result"]["status"], "conflicts");
    let rep = one(&b, json!({ "cmd": "library_import", "args": { "id": "template-precise-aiming", "exes": ["game.exe"], "replace": true } }));
    assert_eq!(rep["result"]["status"], "done");
    assert_eq!(rep["result"]["replaced"], 1);
    assert_eq!(one(&b, json!({ "cmd": "list_profiles" }))["result"]["profiles"].as_array().unwrap().len(), 1);
}

#[test]
fn import_never_accepts_paths_as_processes() {
    let b = SimBackend::new();
    // a path is reduced to its file name by normalize_exe; nothing outside the process-name space is reachable
    let r = one(&b, json!({ "cmd": "library_import", "args": { "id": "template-precise-aiming", "exes": ["C:/Windows/System32/cmd.exe"] } }));
    assert_eq!(r["result"]["status"], "done");
    assert_eq!(one(&b, json!({ "cmd": "list_profiles" }))["result"]["profiles"][0]["exe"], "cmd.exe");
}

#[test]
fn status_has_the_documented_shape() {
    let r = one(&SimBackend::new(), json!({ "cmd": "status" }));
    let s = &r["result"];
    for k in ["protocol", "host", "version", "cloak", "output", "controller", "controller_connected", "components", "crashed", "message", "profiles"] {
        assert!(s.get(k).is_some(), "missing {k}");
    }
    assert_eq!(s["protocol"], PROTOCOL_VERSION);
}

#[test]
fn pipe_name_is_sanitised() {
    let n = pipe_name();
    assert!(n.starts_with("\\\\.\\pipe\\cloakpad-control-"), "{n}");
    assert!(!n["\\\\.\\pipe\\".len()..].contains(['\\', '/', ':']));
}

#[test]
fn control_is_off_by_default_and_not_shareable() {
    assert!(!crate::settings::Settings::default().control.enabled);
    // a settings file from an older version (no `control`) loads with the channel off
    let s: crate::settings::Settings = serde_json::from_str("{\"output\":\"ds4\"}").unwrap();
    assert!(!s.control.enabled);
}

/// Real named pipe with the simulated backend: protocol over the wire, explicit DACL, limits.
#[cfg(windows)]
mod windows_pipe {
    use super::*;
    use crate::control::pipe::{request, CallError, ControlServer};
    use std::{io::{BufRead, BufReader, Write}, sync::Arc, time::Duration};

    fn test_name(tag: &str) -> String { format!("\\\\.\\pipe\\cloakpad-control-test-{tag}-{}", std::process::id()) }
    const T: Duration = Duration::from_secs(5);

    #[test]
    fn requests_over_the_real_pipe() {
        let name = test_name("rt");
        let backend = Arc::new(SimBackend::new());
        let mut server = ControlServer::start(&name, backend.clone()).unwrap();
        assert_eq!(request(&name, "status", json!({}), T).unwrap()["host"], "simulated");
        let r = request(&name, "set_enabled", json!({ "enabled": true }), T).unwrap();
        assert_eq!(r["status"]["cloak"]["enabled"], true);
        match request(&name, "set_output", json!({ "output": "nope" }), T) {
            Err(CallError::Remote { code, .. }) => assert_eq!(code, "invalid_args"),
            other => panic!("{other:?}"),
        }
        match request(&name, "format_c", json!({}), T) {
            Err(CallError::Remote { code, .. }) => assert_eq!(code, "unknown_command"),
            other => panic!("{other:?}"),
        }
        assert_eq!(backend.actions(), ["set_enabled(true)"]);
        server.stop();
        assert!(matches!(request(&name, "status", json!({}), T), Err(CallError::Unavailable(_))));
    }

    #[test]
    fn pipe_dacl_only_grants_the_current_user() {
        let name = test_name("acl");
        let mut server = ControlServer::start(&name, Arc::new(SimBackend::new())).unwrap();
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
        let sddl = crate::control::pipe::dacl_sddl(&f).unwrap();
        let sid = crate::control::pipe::current_user_sid().unwrap();
        // protected DACL, exactly one ACE, and it is ours: no Everyone (WD), Users (BU), Authenticated Users (AU), SYSTEM...
        assert!(sddl.starts_with("D:P"), "{sddl}");
        assert_eq!(sddl.matches('(').count(), 1, "{sddl}");
        // SDDL prints well-known SIDs as aliases: the built-in Administrator (RID 500, e.g. CI runners) shows as "LA"
        let alias_ok = sid.ends_with("-500") && sddl.contains(";LA)");
        assert!(sddl.contains(&format!(";{sid})")) || alias_ok, "{sddl} vs {sid}");
        for who in [";WD)", ";BU)", ";AU)", ";SY)", ";BA)", ";AN)", ";NU)"] { assert!(!sddl.contains(who), "{sddl}"); }
        drop(f);
        server.stop();
    }

    #[test]
    fn second_server_on_the_same_name_is_refused() {
        let name = test_name("dup");
        let mut a = ControlServer::start(&name, Arc::new(SimBackend::new())).unwrap();
        assert!(ControlServer::start(&name, Arc::new(SimBackend::new())).is_err());
        a.stop();
    }

    #[test]
    fn oversized_message_and_connection_limit_over_the_pipe() {
        let name = test_name("lim");
        let mut server = ControlServer::start(&name, Arc::new(SimBackend::new())).unwrap();
        let open = || std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
        // oversized request: refused, connection still usable
        let f = open();
        let mut w = f.try_clone().unwrap();
        let mut r = BufReader::new(f);
        let huge = format!("{}\n", "z".repeat(MAX_MESSAGE_BYTES + 100));
        w.write_all(huge.as_bytes()).unwrap();
        w.write_all(b"{\"id\":1,\"cmd\":\"status\"}\n").unwrap();
        let (mut l1, mut l2) = (String::new(), String::new());
        r.read_line(&mut l1).unwrap();
        r.read_line(&mut l2).unwrap();
        assert!(l1.contains("too_large"), "{l1}");
        assert!(l2.contains("\"ok\":true"), "{l2}");
        // more than MAX_CONNECTIONS simultaneous clients: the extra ones get `busy`
        let held: Vec<_> = (0..MAX_CONNECTIONS).map(|_| { let f = open(); let mut w = f.try_clone().unwrap(); w.write_all(b"{\"cmd\":\"status\"}\n").unwrap(); let mut r = BufReader::new(f); let mut l = String::new(); r.read_line(&mut l).unwrap(); (r, w) }).collect();
        let extra = open();
        let mut r2 = BufReader::new(extra);
        let mut l = String::new();
        r2.read_line(&mut l).unwrap();
        assert!(l.contains("busy"), "{l}");
        drop(held);
        drop(r);
        server.stop();
    }
    #[test]
    fn whitelist_has_no_update_or_install_command() {
        // the app's "Update" button (download + run an installer) must never become reachable from the control channel
        for c in COMMANDS { assert!(!c.contains("update") && !c.contains("install") && !c.contains("download"), "{c}"); }
    }
}
