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
    let Some(cmd) = args.first() else { return out::fail("usage", &format!("usage: ctl <{}> [json-args]", COMMANDS.join("|")), exit::USAGE) };
    if !COMMANDS.contains(&cmd.as_str()) {
        return out::fail("unknown_command", &format!("unknown command `{cmd}`; allowed: {}", COMMANDS.join(", ")), exit::USAGE);
    }
    let a: Value = match args.get(1) {
        None => json!({}),
        Some(t) => match serde_json::from_str(t) { Ok(v @ Value::Object(_)) => v, _ => return out::fail("usage", "the arguments must be a JSON object, e.g. '{\"enabled\":true}'", exit::USAGE) },
    };
    match client::call_instance(cmd, a) {
        Ok(v) => out::ok(v.clone(), || client::pretty(&v)),
        Err(f) => out::fail(&f.code, &f.message, f.exit),
    }
}
