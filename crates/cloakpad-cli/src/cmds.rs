//! Query commands for people and machines: `status`, `profiles list`, `library list|search|show`, `schema`, `diag`,
//! `ctl`. Each one honours `--json` (see `out.rs`).
use crate::{client, out::{self, exit}};
use cloakpad_core::{control::{self, schema, COMMANDS}, library};
use serde_json::{json, Value};

fn s<'a>(v: &'a Value, k: &str) -> &'a str { v.get(k).and_then(Value::as_str).unwrap_or("") }
fn yn(b: bool) -> &'static str { if b { "yes" } else { "no" } }

pub fn status() -> i32 {
    client::report(client::call("status", json!({})), |v| {
        if v["running"] == false {
            return format!("Cloakpad is not running with local control ({}).\nControllers detected: {}", s(v, "reason"), v["controllers_detected"]);
        }
        let c = &v["cloak"];
        format!(
            "Cloakpad {} ({}): Cloak {} · output {} · controller {}\nphysical controller hidden: {} · {} {} · {} {}\n{}",
            s(v, "version"), s(v, "host"),
            if c["enabled"] == true { "ON" } else { "off" }, s(&v["output"], "name"),
            if v["controller"].is_null() { "none".to_string() } else { s(&v["controller"], "name").to_string() },
            yn(c["physical_hidden"] == true),
            s(&v["components"]["hider"], "name"), if v["components"]["hider"]["ok"] == true { "ok" } else { "NOT available" },
            s(&v["components"]["virtual_pad"], "name"), if v["components"]["virtual_pad"]["ok"] == true { "ok" } else { "NOT available" },
            s(v, "message"),
        )
    })
}

pub fn profiles(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("list") | None => client::report(client::call("list_profiles", json!({})), |v| {
            let list = v["profiles"].as_array().cloned().unwrap_or_default();
            if list.is_empty() { return "No per-game profiles.".into(); }
            list.iter().map(|p| format!(
                "{}  {}  {}{}{}", s(p, "id"), s(p, "exe"), s(p, "name"),
                if p["enabled"] == false { "  [disabled]" } else { "" }, if p["passthrough"] == true { "  [direct controller]" } else { "" },
            )).collect::<Vec<_>>().join("\n")
        }),
        Some(o) => out::fail("usage", &format!("unknown profiles subcommand `{o}`; use: profiles list"), exit::USAGE),
    }
}

pub fn library(args: &[String]) -> i32 {
    let all = library::builtin();
    match args.first().map(String::as_str) {
        Some("list") | None => {
            let data = json!({ "count": all.len(), "entries": all.iter().map(|e| library::entry_json(e)).collect::<Vec<_>>() });
            out::ok(data, || all.iter().map(line).collect::<Vec<_>>().join("\n"))
        }
        Some("search") => {
            let verified = args.iter().any(|a| a == "--verified");
            let query = args[1..].iter().filter(|a| *a != "--verified").cloned().collect::<Vec<_>>().join(" ");
            let v = control::library_search_result(&query, verified, usize::MAX);
            out::ok(v.clone(), || {
                let hits: Vec<String> = library::search(all, &query, verified, usize::MAX).into_iter().map(line).collect();
                if hits.is_empty() { "No matching entries.".into() } else { hits.join("\n") }
            })
        }
        Some("show") => {
            let Some(id) = args.get(1) else { return out::fail("usage", "usage: library show <id>", exit::USAGE) };
            match library::find(id) {
                Some(e) => out::ok(library::entry_json(e), || serde_json::to_string_pretty(&library::entry_json(e)).unwrap_or_default()),
                None => out::fail("not_found", &format!("no library entry `{id}` (try: library search <text>)"), exit::NOT_FOUND),
            }
        }
        Some(o) => out::fail("usage", &format!("unknown library subcommand `{o}`; use: library list | search <text> [--verified] | show <id>"), exit::USAGE),
    }
}

fn line(e: &library::Entry) -> String {
    format!("{}  {}{}  — {}", e.id, e.name, if e.verified { "  [verified]" } else { "  [untested]" }, e.exes.join(", "))
}

/// Prints the bare JSON Schema document (pretty, or compact with `--json`).
pub fn schema(args: &[String]) -> i32 {
    let Some(name) = args.first() else { return out::fail("usage", &format!("usage: schema <{}>", schema::NAMES.join("|")), exit::USAGE) };
    match schema::by_name(name) {
        Some(v) => {
            println!("{}", if out::json_mode() { v.to_string() } else { serde_json::to_string_pretty(&v).unwrap_or_default() });
            exit::OK
        }
        None => out::fail("usage", &format!("unknown schema `{name}`; available: {}", schema::NAMES.join(", ")), exit::USAGE),
    }
}

pub fn diag() -> i32 {
    client::report(client::call("diagnose", json!({})), |v| {
        let mut o: Vec<String> = v["checks"].as_array().cloned().unwrap_or_default().iter()
            .map(|c| format!("[{}] {}: {}", s(c, "level").to_uppercase(), s(c, "title"), s(c, "detail"))).collect();
        if v["partial"] == true { o.push(s(v, "note").to_string()); }
        o.join("\n")
    })
}

/// `ctl <command> [json-args]`: any whitelisted command against the running instance (no offline fallback).
pub fn ctl(args: &[String]) -> i32 {
    let Some(cmd) = args.first() else { return out::fail("usage", &format!("usage: ctl <{}> [json-object | key=value ...]", COMMANDS.join("|")), exit::USAGE) };
    if !COMMANDS.contains(&cmd.as_str()) {
        return out::fail("unknown_command", &format!("unknown command `{cmd}`; allowed: {}", COMMANDS.join(", ")), exit::USAGE);
    }
    let a = match parse_ctl_args(&args[1..]) {
        Ok(v) => v,
        Err(m) => return out::fail("usage", &m, exit::USAGE),
    };
    match client::call_instance(cmd, a) {
        Ok(v) => out::ok(v.clone(), || client::pretty(&v)),
        Err(f) => out::fail(&f.code, &f.message, f.exit),
    }
}

/// Arguments of `ctl`: one JSON object (`'{"enabled":true}'`) or `key=value` pairs (`enabled=true limit=3 query=gyro`),
/// which avoid shell quoting problems (PowerShell strips the quotes of inline JSON). Values that parse as JSON
/// (true, 3, null, ["a.exe"]) are taken as such; anything else is a string.
fn parse_ctl_args(rest: &[String]) -> Result<Value, String> {
    if rest.is_empty() { return Ok(json!({})); }
    if rest.len() == 1 && rest[0].trim_start().starts_with('{') {
        return match serde_json::from_str(&rest[0]) { Ok(v @ Value::Object(_)) => Ok(v), _ => Err("the arguments are not a valid JSON object".into()) };
    }
    let mut m = serde_json::Map::new();
    for kv in rest {
        let Some((k, v)) = kv.split_once('=') else { return Err(format!("`{kv}` is not key=value (or pass a single JSON object)")) };
        let val = serde_json::from_str::<Value>(v).unwrap_or_else(|_| Value::String(v.to_string()));
        m.insert(k.to_string(), val);
    }
    Ok(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn a(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn ctl_arguments() {
        assert_eq!(parse_ctl_args(&[]).unwrap(), json!({}));
        assert_eq!(parse_ctl_args(&a(&[r#"{"enabled":true}"#])).unwrap(), json!({ "enabled": true }));
        assert_eq!(parse_ctl_args(&a(&["enabled=true", "limit=3", "query=gyro aiming", "exes=[\"a.exe\"]", "id=null"])).unwrap(),
            json!({ "enabled": true, "limit": 3, "query": "gyro aiming", "exes": ["a.exe"], "id": null }));
        assert!(parse_ctl_args(&a(&["not json"])).is_err());
        assert!(parse_ctl_args(&a(&["{broken"])).is_err());
        assert!(parse_ctl_args(&a(&["[1]"])).is_err());
    }
}
