//! Black-box tests of the CLI binary: `--json` output, exit codes, no prompting, and (Windows) the whole stack
//! `daemon --simulate` <-> control pipe <-> `ctl` / `mcp`. Nothing here touches HidHide, ViGEmBus or a real
//! controller: no test runs `hh-restore`, `run` or the real daemon engine, and every process gets a private
//! APPDATA and a private pipe id.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicU32, Ordering},
};

static N: AtomicU32 = AtomicU32::new(0);

struct Env { appdata: PathBuf, id: String }

impl Env {
    fn new() -> Self {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let id = format!("clitest-{}-{n}", std::process::id());
        let appdata = std::env::temp_dir().join(format!("cloakpad-clitest-appdata-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&appdata).unwrap();
        Self { appdata, id }
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cloakpad-cli"));
        c.args(args).env("APPDATA", &self.appdata).env("CLOAKPAD_CONTROL_ID", &self.id).stdin(Stdio::null());
        c
    }
    fn run(&self, args: &[&str]) -> (i32, Value, Output) {
        let o = self.cmd(args).output().unwrap();
        let code = o.status.code().unwrap();
        let text = String::from_utf8_lossy(&o.stdout).to_string();
        let v = serde_json::from_str(text.lines().last().unwrap_or("null")).unwrap_or(Value::Null);
        (code, v, o)
    }
}

impl Drop for Env { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.appdata); } }

#[test]
fn json_output_is_a_single_line_with_a_stable_envelope() {
    let e = Env::new();
    for args in [&["--json", "library", "list"][..], &["--json", "library", "search", "gyro"], &["--json", "profiles", "list"], &["--json", "status"]] {
        let (code, v, o) = e.run(args);
        assert_eq!(code, 0, "{args:?}");
        assert_eq!(String::from_utf8_lossy(&o.stdout).lines().count(), 1, "{args:?} must print exactly one line");
        assert_eq!(v["ok"], true, "{args:?}");
        assert!(v["data"].is_object());
    }
    let (_, v, _) = e.run(&["--json", "library", "show", "cemu-passthrough"]);
    assert_eq!(v["data"]["id"], "cemu-passthrough");
    let (_, v, _) = e.run(&["--json", "status"]);
    assert_eq!(v["data"]["running"], false);
    assert_eq!(v["data"]["source"], "offline");
    // flags can go anywhere
    let (code, v, _) = e.run(&["library", "list", "--json"]);
    assert_eq!((code, &v["ok"]), (0, &json!(true)));
}

#[test]
fn exit_codes_are_stable() {
    let e = Env::new();
    let check = |args: &[&str], want: i32, code: &str| {
        let (got, v, _) = e.run(args);
        assert_eq!(got, want, "{args:?}: {v}");
        assert_eq!(v["ok"], false, "{args:?}");
        assert_eq!(v["error"]["code"], code, "{args:?}");
        assert_eq!(v["error"]["exit_code"], want);
    };
    check(&["--json", "frobnicate"], 2, "usage");
    check(&["--json", "schema"], 2, "usage");
    check(&["--json", "schema", "nope"], 2, "usage");
    check(&["--json", "library", "show"], 2, "usage");
    check(&["--json", "library", "show", "no-such-entry"], 3, "not_found");
    check(&["--json", "profiles", "frob"], 2, "usage");
    check(&["--json", "ctl", "shell"], 2, "unknown_command");
    check(&["--json", "ctl", "set_enabled", "not json"], 2, "usage");
    check(&["--json", "ctl", "status"], 6, "unavailable"); // nobody listens on this private pipe
    check(&["--json", "install-check", "bogus"], 2, "usage");
    // success is 0
    assert_eq!(e.run(&["--json", "library", "show", "cemu-passthrough"]).0, 0);
    assert_eq!(e.run(&["help"]).0, 0);
}

#[test]
fn schema_prints_the_bare_document() {
    let e = Env::new();
    for name in ["settings", "profile", "library-entry", "control"] {
        let (code, v, o) = e.run(&["schema", name]);
        assert_eq!(code, 0);
        assert!(v.is_null(), "pretty output is multi-line; parse it whole");
        let doc: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(doc["$schema"], "https://json-schema.org/draft/2020-12/schema", "{name}");
        let (_, c, _) = e.run(&["--json", "schema", name]);
        assert_eq!(c, doc, "compact and pretty forms are the same document");
    }
}

#[test]
fn never_waits_for_input() {
    // stdin is /dev/null (not a TTY): every command must finish by itself
    let e = Env::new();
    let t = std::time::Instant::now();
    let _ = e.run(&["--json", "--yes", "status"]);
    let _ = e.run(&["--json", "profiles", "list"]);
    assert!(t.elapsed().as_secs() < 60);
}

#[cfg(windows)]
mod stack {
    use super::*;

    /// A simulated daemon on a private pipe; killed on drop (it has no engine, so nothing to restore).
    struct Daemon { child: Child }

    impl Daemon {
        fn start(e: &Env) -> Self {
            let mut child = e.cmd(&["--json", "daemon", "--simulate", "--seconds", "120"]).stdout(Stdio::piped()).spawn().unwrap();
            let mut line = String::new();
            BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
            let v: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("daemon said: {line:?}"));
            assert_eq!(v["data"]["event"], "listening");
            assert_eq!(v["data"]["simulated"], true);
            Self { child }
        }
    }

    impl Drop for Daemon { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }

    #[test]
    fn ctl_status_and_enable_against_the_simulated_daemon() {
        let e = Env::new();
        let _d = Daemon::start(&e);
        let (code, v, _) = e.run(&["--json", "status"]);
        assert_eq!(code, 0);
        assert_eq!(v["data"]["running"], true);
        assert_eq!(v["data"]["host"], "simulated");
        assert_eq!(v["data"]["source"], "instance");
        let (code, v, _) = e.run(&["--json", "ctl", "set_enabled", r#"{"enabled":true}"#]);
        assert_eq!(code, 0, "{v}");
        assert_eq!(v["data"]["status"]["cloak"]["enabled"], true);
        let (_, v, _) = e.run(&["--json", "status"]);
        assert_eq!(v["data"]["cloak"]["enabled"], true);
        // key=value shorthand (no shell quoting needed)
        let (code, v, _) = e.run(&["--json", "ctl", "set_output", "output=ds4"]);
        assert_eq!(code, 0, "{v}");
        assert_eq!(v["data"]["status"]["output"]["id"], "ds4");
        let (code, v, _) = e.run(&["--json", "ctl", "select_device", r#"{"id":"missing"}"#]);
        assert_eq!((code, v["error"]["code"].clone()), (3, json!("not_found")));
        let (code, v, _) = e.run(&["--json", "ctl", "set_output", r#"{"output":"nope"}"#]);
        assert_eq!((code, v["error"]["code"].clone()), (2, json!("invalid_args")));
        let (code, v, _) = e.run(&["--json", "ctl", "restore_controller"]);
        assert_eq!(code, 0, "{v}");
        let (_, v, _) = e.run(&["--json", "status"]);
        assert_eq!(v["data"]["cloak"]["enabled"], false);
    }

    struct Mcp { child: Child, out: BufReader<std::process::ChildStdout>, next: i64 }

    impl Mcp {
        fn start(e: &Env) -> Self {
            let mut child = e.cmd(&["mcp"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
            let out = BufReader::new(child.stdout.take().unwrap());
            Self { child, out, next: 1 }
        }
        fn send(&mut self, v: Value) { let i = self.child.stdin.as_mut().unwrap(); writeln!(i, "{v}").unwrap(); i.flush().unwrap(); }
        fn rpc(&mut self, method: &str, params: Value) -> Value {
            let id = self.next;
            self.next += 1;
            self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            let mut l = String::new();
            self.out.read_line(&mut l).unwrap();
            let v: Value = serde_json::from_str(&l).unwrap_or_else(|_| panic!("not JSON on stdout: {l:?}"));
            assert_eq!(v["id"], id);
            v
        }
        fn tool(&mut self, name: &str, args: Value) -> Value { self.rpc("tools/call", json!({ "name": name, "arguments": args })) }
    }

    impl Drop for Mcp {
        fn drop(&mut self) { drop(self.child.stdin.take()); let _ = self.child.wait(); } // closing stdin = graceful shutdown
    }

    #[test]
    fn mcp_server_talks_to_the_simulated_daemon_over_the_pipe() {
        let e = Env::new();
        let mut m = Mcp::start(&e);
        let init = m.rpc("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } }));
        assert_eq!(init["result"]["serverInfo"]["name"], "cloakpad");
        m.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        let list = m.rpc("tools/list", json!({}));
        assert!(list["result"]["tools"].as_array().unwrap().len() >= 10);

        // no instance yet: read-only tools work offline, acting tools explain how to start one
        let s = m.tool("cloakpad_status", json!({}));
        assert_eq!(s["result"]["structuredContent"]["running"], false);
        assert_eq!(m.tool("cloakpad_library_search", json!({ "query": "gyro" }))["result"]["isError"], false);
        let off = m.tool("cloakpad_enable", json!({}));
        assert_eq!(off["result"]["isError"], true);
        assert!(off["result"]["content"][0]["text"].as_str().unwrap().contains("Allow local control"));

        // start the simulated daemon and drive it through MCP
        let _d = Daemon::start(&e);
        let s = m.tool("cloakpad_status", json!({}));
        assert_eq!(s["result"]["structuredContent"]["running"], true);
        assert_eq!(s["result"]["structuredContent"]["host"], "simulated");
        let on = m.tool("cloakpad_enable", json!({ "output": "ds4" }));
        assert_eq!(on["result"]["isError"], false, "{on}");
        assert_eq!(on["result"]["structuredContent"]["status"]["cloak"]["enabled"], true);
        assert_eq!(on["result"]["structuredContent"]["status"]["output"]["id"], "ds4");
        let pads = m.tool("cloakpad_list_controllers", json!({}));
        assert_eq!(pads["result"]["structuredContent"]["controllers"][0]["name"], "Simulated Pad");
        let imp = m.tool("cloakpad_library_import", json!({ "id": "template-precise-aiming", "exes": ["mygame.exe"] }));
        assert_eq!(imp["result"]["structuredContent"]["status"], "done");
        let again = m.tool("cloakpad_library_import", json!({ "id": "template-precise-aiming", "exes": ["mygame.exe"] }));
        assert_eq!(again["result"]["structuredContent"]["status"], "conflicts");
        let off = m.tool("cloakpad_disable", json!({}));
        assert_eq!(off["result"]["structuredContent"]["status"]["cloak"]["enabled"], false);
        let bad = m.tool("cloakpad_enable", json!({ "output": "ps5" }));
        assert_eq!(bad["result"]["isError"], true);
        assert!(m.tool("cloakpad_diagnose", json!({}))["result"]["structuredContent"]["checks"].is_array());
        assert!(m.tool("cloakpad_generate_report", json!({}))["result"]["structuredContent"]["text"].is_string());
        assert_eq!(m.tool("cloakpad_restore_controller", json!({}))["result"]["structuredContent"]["restored"], true);
        assert_eq!(m.rpc("tools/call", json!({ "name": "cloakpad_nope" }))["error"]["code"], -32602);
    }

    #[test]
    fn mcp_modern_revision_handshake_free() {
        let e = Env::new();
        let mut m = Mcp::start(&e);
        let meta = json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { "name": "t", "version": "0" }, "io.modelcontextprotocol/clientCapabilities": {} } });
        let d = m.rpc("server/discover", meta.clone());
        assert_eq!(d["result"]["supportedVersions"][0], "2026-07-28");
        let mut p = meta;
        p["name"] = json!("cloakpad_get_schema");
        p["arguments"] = json!({ "name": "control" });
        let r = m.rpc("tools/call", p);
        assert_eq!(r["result"]["resultType"], "complete");
        assert_eq!(r["result"]["structuredContent"]["title"], "Cloakpad local control protocol");
    }
}

// ── profiles export / import (share) ──

fn write_settings(e: &Env, profiles: Value) {
    let dir = e.appdata.join("cloakpad");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), json!({ "profiles": profiles, "onboarded": true }).to_string()).unwrap();
}

#[test]
fn profiles_export_prints_a_valid_redacted_library_entry() {
    let e = Env::new();
    write_settings(&e, json!([
        { "id": "p1", "name": "Elden Ring", "exe": "eldenring.exe", "output": "ds4", "tuning": { "swap_ab": true, "deadzone_left": 9 } },
        { "id": "p2", "name": "Global one", "exe": "g.exe" },
    ]));
    let (code, v, _) = e.run(&["--json", "profiles", "export", "p1"]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["file_name"], "elden-ring.json");
    assert_eq!(v["data"]["entry"]["match"], json!(["eldenring.exe"]));
    assert_eq!(v["data"]["entry"]["tuning"]["deadzone_left"], 9);
    assert!(v["data"]["issue_url"].as_str().unwrap().starts_with("https://github.com/Braveras/cloakpad/issues/new?template=new_profile.yml&title="));
    assert!(v["data"]["json"].as_str().unwrap().contains("\"schema\": 1"));
    // human mode prints just the JSON text
    let o = e.cmd(&["profiles", "export", "p1"]).output().unwrap();
    assert!(serde_json::from_slice::<Value>(&o.stdout).is_ok());
    let (code, v, _) = e.run(&["--json", "profiles", "export", "p2"]);
    assert_eq!((code, &v["error"]["code"]), (2, &json!("nothing_to_share")));
    let (code, v, _) = e.run(&["--json", "profiles", "export", "nope"]);
    assert_eq!((code, &v["error"]["code"]), (3, &json!("not_found")));
    let (code, _, _) = e.run(&["--json", "profiles", "export"]);
    assert_eq!(code, 2);
}

/// Like `Env::run`, but waits while another test (or process) briefly holds the global instance lock (exit code 5).
fn run_when_free(e: &Env, args: &[&str]) -> (i32, Value, Output) {
    for _ in 0..60 {
        let r = e.run(args);
        if r.0 != 5 { return r; }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    e.run(args)
}

#[test]
fn profiles_import_validates_and_adds_a_profile() {
    let e = Env::new();
    write_settings(&e, json!([{ "id": "p1", "name": "Mine", "exe": "mine.exe", "output": "xbox360" }]));
    let entry = r#"{"schema":1,"id":"x","name":"Shared Game","description":"d","match":["shared.exe"],"author":"a","notes":"untested","verified":false,"output":"ds4"}"#;
    let f = e.appdata.join("shared.json");
    std::fs::write(&f, entry).unwrap();
    let (code, v, _) = run_when_free(&e, &["--json", "profiles", "import", f.to_str().unwrap()]);
    if code == 5 { eprintln!("skipped: a real Cloakpad holds the instance lock"); return; }
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["ids"], json!(["p2"]));
    let (_, v, _) = e.run(&["--json", "profiles", "list"]);
    assert!(v["data"]["profiles"].as_array().unwrap().iter().any(|p| p["exe"] == "shared.exe" && p["id"] == "p2"));
    // again: conflict, nothing changes; --replace overwrites
    let (code, v, _) = run_when_free(&e, &["--json", "profiles", "import", f.to_str().unwrap()]);
    assert_eq!((code, &v["error"]["code"]), (1, &json!("conflict")));
    let (code, v, _) = run_when_free(&e, &["--json", "profiles", "import", f.to_str().unwrap(), "--replace"]);
    assert_eq!((code, &v["data"]["replaced"]), (0, &json!(1)));
}

#[test]
fn profiles_import_refuses_hostile_input_and_changes_nothing() {
    let e = Env::new();
    write_settings(&e, json!([]));
    let settings_path = e.appdata.join("cloakpad").join("settings.json");
    let before = std::fs::read_to_string(&settings_path).unwrap();
    let ok = r#"{"schema":1,"id":"x","name":"G","description":"d","match":["g.exe"],"author":"a","notes":"untested","verified":false,"output":"ds4"}"#;
    let big = format!("{ok}{}", " ".repeat(70_000));
    let bad = [
        ("garbage", "not json".to_string()),
        ("control", ok.replace("\"output\"", "\"control\":{\"enabled\":true},\"output\"")),
        ("updates", ok.replace("\"output\"", "\"updates\":{\"check\":true},\"output\"")),
        ("system exe", ok.replace("g.exe", "explorer.exe")),
        ("oversize", big),
    ];
    for (what, text) in bad {
        let f = e.appdata.join("bad.json");
        std::fs::write(&f, &text).unwrap();
        let (code, v, _) = e.run(&["--json", "profiles", "import", f.to_str().unwrap()]);
        assert_eq!((code, &v["error"]["code"]), (2, &json!("invalid_args")), "{what}: {v}");
    }
    let (code, v, _) = e.run(&["--json", "profiles", "import", "no-such-file.json"]);
    assert_eq!((code, &v["error"]["code"]), (2, &json!("invalid_args")));
    // stdin, valid: reaches the lock check (0, or 5 if a real Cloakpad runs)
    let mut c = e.cmd(&["--json", "profiles", "import", "-"]);
    c.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut ch = c.spawn().unwrap();
    ch.stdin.take().unwrap().write_all(ok.as_bytes()).unwrap();
    let o = ch.wait_with_output().unwrap();
    assert!(matches!(o.status.code(), Some(0) | Some(5)), "{o:?}");
    if o.status.code() == Some(5) { assert_eq!(std::fs::read_to_string(&settings_path).unwrap(), before); }
    // the settings file never gained control/updates
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert!(after.get("control").is_none_or(|c| c["enabled"] != true));
}

/// Serves `body` once on a loopback port and returns the URL.
#[cfg(windows)]
fn serve_once(status: &'static str, body: &'static str) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/releases", l.local_addr().unwrap().port());
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = l.accept() {
            let mut buf = [0u8; 2048];
            let _ = std::io::Read::read(&mut s, &mut buf);
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    url
}

#[cfg(windows)]
#[test]
fn update_check_reports_through_a_local_fake_server() {
    // the test override exists in debug builds only (loopback http); nothing real is contacted
    let e = Env::new();
    let run = |url: &str| { let o = e.cmd(&["--json", "update-check"]).env("CLOAKPAD_UPDATE_URL", url).output().unwrap(); (o.status.code().unwrap(), serde_json::from_str::<Value>(String::from_utf8_lossy(&o.stdout).lines().last().unwrap_or("")).unwrap_or(Value::Null)) };
    let (code, v) = run(&serve_once("200 OK", r#"[{"tag_name":"v99.0.0","prerelease":false},{"tag_name":"v0.0.1","draft":true},{"tag_name":"junk"}]"#));
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["update_available"], true);
    assert_eq!(v["data"]["latest"], "99.0.0");
    assert_eq!(v["data"]["url"], "https://github.com/Braveras/cloakpad/releases/tag/v99.0.0");
    assert_eq!(v["data"]["current"], env!("CARGO_PKG_VERSION"));
    let (code, v) = run(&serve_once("200 OK", r#"[{"tag_name":"v0.0.1"}]"#));
    assert_eq!((code, &v["data"]["update_available"], &v["data"]["url"]), (0, &json!(false), &Value::Null));
    let (code, v) = run(&serve_once("200 OK", "<html>not json</html>"));
    assert_eq!((code, &v["error"]["code"]), (1, &json!("parse")));
    let (code, v) = run(&serve_once("500 Oops", "{}"));
    assert_eq!((code, &v["error"]["code"]), (1, &json!("network")));
    // it changed nothing on disk
    assert!(!e.appdata.join("cloakpad").join("settings.json").exists());
}
