//! "Share this profile": turns one per-game profile into the library JSON format (and back).
//!
//! Nothing here sends anything. Export builds the exact text the user previews, copies, saves or pastes into a
//! prefilled GitHub issue; import validates a text somebody else shared (strictly bounded, ids regenerated, only
//! settings that belong to a profile). What leaves the machine is what the preview shows: the library entry (game
//! name, process name, output/tuning), plus the Cloakpad/Windows version in the issue form. No device serials, no
//! paths, no user or computer name (the [`Redactor`] runs over every free text).
use crate::{
    issue,
    library::{self, Entry, ImportResult},
    redact::Redactor,
    settings::{Profile, Settings, Tuning},
};

/// Everything a "Share" preview needs.
#[derive(Debug, Clone)]
pub struct Shared {
    pub entry: Entry,
    /// Pretty JSON: what "Copy as text" and "Save as file" give, and what the preview shows.
    pub json: String,
    /// `<id>.json`
    pub file_name: String,
    /// Prefilled `new_profile` issue. When the entry does not fit in the URL, it has no `entry` field and
    /// `issue_has_entry` is false: the UI then copies `json` to the clipboard before opening it.
    pub issue_url: String,
    pub issue_has_entry: bool,
    /// The fields the URL carries (`entry` excluded: it is the JSON above), for the preview.
    pub issue_fields: Vec<(String, String)>,
}

/// A game name for sharing: redacted, control characters removed, and any word that looks like a path or that
/// carried a user/computer name or an email address dropped (a name is a label, not a place to keep those).
fn clean_text(red: &Redactor, s: &str) -> String {
    let t: String = red.apply(s).chars().filter(|c| !c.is_control()).collect();
    let kept: Vec<&str> = t.split_whitespace()
        .filter(|w| !w.contains(['/', '\u{5c}', '%']) && !["<user>", "<computer>", "<email>"].iter().any(|r| w.contains(r)))
        .filter(|w| { let b = w.trim_start_matches(['(', '[', '"']).as_bytes(); !(b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') })
        .collect();
    kept.join(" ").trim_matches(|c: char| c == '(' || c == ')' || c.is_whitespace()).chars().take(80).collect()
}

/// Library entry of `p` with everything personal removed. `Ok(None)`: the profile changes nothing of its own
/// (global settings), so there is nothing to share.
pub fn export_entry(p: &Profile, red: &Redactor) -> Result<Option<Entry>, String> {
    let mut p = p.clone();
    p.name = clean_text(red, &p.name);
    p.tuning = p.tuning.map(Tuning::sanitized);
    let Some(mut e) = library::entry_from_profile(&p) else { return Ok(None) };
    // A process name is just a file name; anything else is not shared.
    e.exes = e.exes.iter().filter_map(|x| crate::settings::normalize_exe(x)).filter(|x| !x.contains(['/', '\u{5c}'])).collect();
    e.validate_shared().map_err(|m| format!("That profile can’t be shared: {m}"))?;
    Ok(Some(e))
}

/// Everything for the preview and the three actions. `version`/`os` only go to the issue form.
pub fn export(p: &Profile, red: &Redactor, version: &str, os: &str) -> Result<Option<Shared>, String> {
    let Some(entry) = export_entry(p, red)? else { return Ok(None) };
    let json = serde_json::to_string_pretty(&entry).map_err(|e| e.to_string())?;
    let compact = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
    let kind = if entry.passthrough { "Use the controller directly (no emulation)" }
        else if entry.tuning.is_some() { "Stick / button / gyroscope settings" }
        else { "Suggested output only (Xbox 360 or DualShock 4)" };
    let env = red.apply(&format!("Cloakpad {version} · {os}"));
    let mut fields: Vec<(String, String)> = vec![
        ("game".into(), entry.name.clone()),
        ("process".into(), entry.exes.first().cloned().unwrap_or_default()),
        ("type".into(), kind.into()),
        ("version".into(), env),
    ];
    let (issue_url, issue_has_entry) = issue_link(&format!("[Profile] {}", entry.name), &fields, &compact)?;
    fields.retain(|(_, v)| !v.is_empty());
    Ok(Some(Shared { file_name: format!("{}.json", entry.id), entry, json, issue_url, issue_has_entry, issue_fields: fields }))
}

/// The prefilled `new_profile` URL: with the entry when everything fits, else without it (`false`): the caller then
/// puts the full JSON on the clipboard and the user pastes it into the blank field.
fn issue_link(title: &str, fields: &[(String, String)], compact_entry: &str) -> Result<(String, bool), String> {
    let base: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut with_entry = base.clone();
    with_entry.push(("entry", compact_entry));
    if let Some(u) = issue::new_issue_url_exact("new_profile.yml", title, &with_entry) { return Ok((u, true)); }
    issue::new_issue_url("new_profile.yml", title, &base).map(|u| (u, false)).ok_or_else(|| "Could not prepare the issue address.".to_string())
}

/// Validates a shared text for the preview of an import. The error is a user-facing sentence.
pub fn parse(text: &str) -> Result<Entry, String> {
    library::parse_shared(text).map(|mut e| { e.verified = false; e }).map_err(|m| format!("That doesn’t look like a valid shared profile: {m}"))
}

/// Imports a shared text as a new profile (fresh id, never one from the text; replaces an existing profile for the
/// same process only with `replace`). Only the profile list changes: the entry format has no room for control,
/// update or any other setting.
pub fn import(s: &mut Settings, text: &str, exes: Option<&[String]>, replace: bool) -> Result<ImportResult, String> {
    let e = parse(text)?;
    Ok(library::import_into(s, &e, exes, replace))
}

#[cfg(test)]
mod tests {
    use super::*;
    
    fn red() -> Redactor {
        Redactor { user: Some("anaperez".into()), computer: Some("ANA-PC".into()), home_dirs: vec![r"C:\Users\anaperez".into()] }
    }
    fn profile() -> Profile {
        let mut t = Tuning::default();
        t.deadzone_left = 12;
        t.swap_ab = true;
        t.remap.insert("S".into(), "E".into());
        Profile { id: "p3".into(), name: "Elden Ring".into(), exe: "eldenring.exe".into(), tuning: Some(t), output: Some("ds4".into()), ..Default::default() }
    }
    fn fresh() -> Settings { Settings::default() }

    #[test]
    fn export_is_a_valid_entry_without_personal_data() {
        let mut p = profile();
        p.name = r"Elden Ring of anaperez (C:\Users\anaperez\Desktop\x) ana@mail.com ANA-PC".into();
        let s = export(&p, &red(), "0.1.0", "Windows 11 (anaperez)").unwrap().unwrap();
        for bad in ["anaperez", "ANA-PC", "ana@mail.com", r"C:\\Users", "Desktop"] {
            assert!(!s.json.contains(bad) && !s.issue_url.contains(bad) && !s.issue_fields.iter().any(|(_, v)| v.contains(bad)), "{bad} leaked: {}", s.json);
        }
        assert!(s.entry.name.starts_with("Elden Ring"));
        // round trip: what we export is what we accept
        let back = library::parse_shared(&s.json).unwrap();
        assert_eq!(back, s.entry);
        assert_eq!(s.file_name, format!("{}.json", s.entry.id));
        assert_eq!(s.entry.exes, vec!["eldenring.exe".to_string()]);
        assert!(!s.entry.verified);
        // the shared id/name are never the local profile id
        assert!(!s.json.contains("\"p3\""));
    }

    #[test]
    fn export_strips_control_characters_and_clips_the_name() {
        let mut p = profile();
        p.name = format!("A\u{0}B\nC{}", "x".repeat(200));
        let e = export_entry(&p, &Redactor::default()).unwrap().unwrap();
        assert!(e.name.chars().count() <= 80 && !e.name.chars().any(|c| c.is_control()));
        assert!(e.validate_shared().is_ok());
    }

    #[test]
    fn export_has_nothing_to_share_for_a_global_settings_profile() {
        let p = Profile { id: "p1".into(), name: "G".into(), exe: "g.exe".into(), ..Default::default() };
        assert!(export(&p, &red(), "0.1.0", "Windows").unwrap().is_none());
    }

    #[test]
    fn export_refuses_system_processes() {
        let mut p = profile();
        p.exe = "explorer.exe".into();
        assert!(export(&p, &red(), "0.1.0", "Windows").unwrap_err().starts_with("That profile can’t be shared"));
    }

    #[test]
    fn passthrough_export_drops_tuning_and_output() {
        let mut p = profile();
        p.passthrough = true;
        let s = export(&p, &red(), "0.1.0", "Windows").unwrap().unwrap();
        assert!(s.entry.tuning.is_none() && s.entry.output.is_none() && s.entry.passthrough);
        assert!(s.issue_fields.iter().any(|(k, v)| k == "type" && v.contains("directly")));
    }

    #[test]
    fn issue_url_carries_the_entry_when_it_fits_and_is_allowed() {
        let s = export(&profile(), &red(), "0.1.0", "Windows 11").unwrap().unwrap();
        assert!(s.issue_has_entry, "a typical entry must fit in the URL ({} bytes)", s.issue_url.len());
        assert!(issue::is_allowed(&s.issue_url) && s.issue_url.len() <= issue::MAX_URL_LEN);
        assert!(s.issue_url.starts_with("https://github.com/Braveras/cloakpad/issues/new?template=new_profile.yml&title="));
        assert!(s.issue_url.contains("&entry=") && s.issue_url.contains("&process=eldenring.exe") && s.issue_url.contains("&game=Elden%20Ring"));
        assert!(crate::launch::url_allowed(&s.issue_url));
    }

    #[test]
    fn issue_url_falls_back_to_a_short_form_when_the_entry_is_too_long() {
        let fields = vec![("game".to_string(), "Elden Ring".to_string()), ("process".to_string(), "eldenring.exe".to_string()), ("version".to_string(), "Cloakpad 0.1.0 · Windows 11".to_string())];
        let (u, has) = issue_link("[Profile] Elden Ring", &fields, &"{\"ñ\":1}".repeat(1200)).unwrap();
        assert!(!has && !u.contains("&entry=") && u.len() <= issue::MAX_URL_LEN && issue::is_allowed(&u), "{}", u.len());
        assert!(u.contains("&game=Elden%20Ring") && u.contains("&process=eldenring.exe"));
        let (u, has) = issue_link("[Profile] Elden Ring", &fields, "{}").unwrap();
        assert!(has && u.contains("&entry=%7B%7D"));
        // the full text is still what Copy/Save give, whatever the URL says
        let mut p = profile();
        let t = p.tuning.as_mut().unwrap();
        for b in crate::pad::btn::NAMES.iter().map(|n| n.0) { t.remap.insert(b.to_string(), "NONE".into()); t.shift_remap.insert(b.to_string(), "NONE".into()); }
        let s = export(&p, &red(), "0.1.0", "Windows 11").unwrap().unwrap();
        assert!(library::parse_shared(&s.json).is_ok() && s.issue_url.len() <= issue::MAX_URL_LEN);
    }

    #[test]
    fn exact_url_never_clips_and_refuses_oversize() {
        let v = "a".repeat(1000);
        let u = issue::new_issue_url_exact("new_profile.yml", "t", &[("entry", &v), ("nonexistent", "x")]).unwrap();
        assert!(u.contains(&v) && !u.contains("nonexistent") && issue::is_allowed(&u));
        assert!(issue::new_issue_url_exact("new_profile.yml", "t", &[("entry", &"a".repeat(issue::MAX_URL_LEN))]).is_none());
        assert!(issue::new_issue_url_exact("nope.yml", "t", &[]).is_none());
    }

    #[test]
    fn import_adds_a_profile_with_a_new_id() {
        let mut s = fresh();
        s.profiles.push(Profile { id: "p7".into(), name: "Other".into(), exe: "other.exe".into(), ..Default::default() });
        let shared = export(&profile(), &red(), "0.1.0", "Windows").unwrap().unwrap();
        let r = import(&mut s, &shared.json, None, false).unwrap();
        assert_eq!(r, ImportResult::Done { ids: vec!["p8".into()], replaced: 0 });
        let p = s.profiles.iter().find(|p| p.exe == "eldenring.exe").unwrap();
        assert_eq!(p.id, "p8");
        assert_eq!(p.tuning.as_ref().unwrap().deadzone_left, 12);
        assert_eq!(p.output.as_deref(), Some("ds4"));
        // same process again: conflict, nothing changes until the user says replace
        let again = import(&mut s, &shared.json, None, false).unwrap();
        assert!(matches!(again, ImportResult::Conflicts(_)));
        assert_eq!(s.profiles.len(), 2);
        assert_eq!(import(&mut s, &shared.json, None, true).unwrap(), ImportResult::Done { ids: vec!["p8".into()], replaced: 1 });
    }

    #[test]
    fn import_never_touches_other_settings() {
        let mut s = fresh();
        let before = Settings { profiles: vec![], ..s.clone() };
        let shared = export(&profile(), &red(), "0.1.0", "Windows").unwrap().unwrap();
        import(&mut s, &shared.json, None, false).unwrap();
        assert_eq!(Settings { profiles: vec![], ..s.clone() }, before);
        assert!(!s.control.enabled);
    }

    #[test]
    fn import_template_needs_a_process() {
        let mut s = fresh();
        let text = r#"{"schema":1,"id":"x","name":"Generic","description":"d","author":"a","notes":"untested","verified":false,"tuning":{"swap_ab":true}}"#;
        assert_eq!(import(&mut s, text, None, false).unwrap(), ImportResult::NeedsExe);
        assert!(matches!(import(&mut s, text, Some(&["a<b>.exe".to_string()]), false).unwrap(), ImportResult::BadExe(_)));
        assert!(matches!(import(&mut s, text, Some(&["mygame".to_string()]), false).unwrap(), ImportResult::Done { .. }));
        assert_eq!(s.profiles[0].exe, "mygame.exe");
    }

    #[test]
    fn hostile_inputs_are_rejected() {
        let ok = r#"{"schema":1,"id":"x","name":"G","description":"d","match":["g.exe"],"author":"a","notes":"untested","verified":false,"output":"ds4"}"#;
        assert!(parse(ok).is_ok());
        let cases: Vec<(&str, String)> = vec![
            ("not json", "hello".into()),
            ("empty", "".into()),
            ("array", "[1,2]".into()),
            ("whole settings file", r#"{"version":1,"control":{"enabled":true},"output":"ds4"}"#.into()),
            ("control smuggled", ok.replace("\"output\"", "\"control\":{\"enabled\":true},\"output\"")),
            ("updates smuggled", ok.replace("\"output\"", "\"updates\":{\"check\":true},\"output\"")),
            ("unknown tuning key", ok.replace("\"output\":\"ds4\"", "\"tuning\":{\"swap_ab\":true,\"control\":1}")),
            ("bad schema", ok.replace("\"schema\":1", "\"schema\":9")),
            ("path in match", ok.replace("g.exe", "C:\\\\Windows\\\\g.exe")),
            ("traversal in match", ok.replace("g.exe", "../g.exe")),
            ("not .exe", ok.replace("g.exe", "g.bat")),
            ("system process", ok.replace("g.exe", "explorer.exe")),
            ("bad output", ok.replace("ds4", "evil")),
            ("control chars in name", ok.replace("\"G\"", "\"G\\u0007\\u001b[31m\"")),
            ("giant name", ok.replace("\"G\"", &format!("\"{}\"", "x".repeat(500)))),
            ("out of range tuning", ok.replace("\"output\":\"ds4\"", "\"tuning\":{\"deadzone_left\":200}")),
            ("changes nothing", ok.replace(",\"output\":\"ds4\"", "")),
            ("too many matches", ok.replace("[\"g.exe\"]", &format!("[{}]", (0..13).map(|i| format!("\"g{i}.exe\"")).collect::<Vec<_>>().join(",")))),
            ("oversize", format!("{ok}{}", " ".repeat(library::MAX_SHARED_BYTES))),
            ("deep nesting", format!("{}1{}", "[".repeat(5000), "]".repeat(5000))),
            ("html in remap", ok.replace("\"output\":\"ds4\"", "\"tuning\":{\"remap\":{\"<script>\":\"A\"}}")),
        ];
        for (what, text) in cases {
            let e = parse(&text).expect_err(what);
            assert!(e.starts_with("That doesn’t look like a valid shared profile: "), "{what}: {e}");
        }
    }

    #[test]
    fn imported_names_cannot_inject_markup_into_ids_or_paths() {
        let mut s = fresh();
        let text = r#"{"schema":1,"id":"../../evil","name":"<img src=x onerror=1>","description":"d","match":["g.exe"],"author":"a","notes":"untested","verified":false,"output":"ds4"}"#;
        import(&mut s, text, None, false).unwrap();
        assert!(s.profiles[0].id.starts_with('p') && s.profiles[0].id[1..].chars().all(|c| c.is_ascii_digit()));
    }
}
