//! GitHub "New issue" URLs with pre-filled fields. This is the ONLY dynamic route the UI can open in the browser,
//! and only towards `github.com/Braveras/cloakpad/issues/new?template=…`: template and field names come from a closed
//! list (the `id`s of `.github/ISSUE_TEMPLATE/*.yml`) and values use only `%XX` (no loose characters). Cloakpad sends
//! nothing: the user's browser opens the page and the user is the one who presses "Submit".

pub const REPO_ISSUES: &str = "https://github.com/Braveras/cloakpad/issues";
const NEW_PREFIX: &str = "https://github.com/Braveras/cloakpad/issues/new?";
/// Length limit of the full URL (browsers/GitHub reject huge URLs).
pub const MAX_URL_LEN: usize = 7000;

/// (template, fields that can be filled in via the URL; `title` is always accepted).
pub const TEMPLATES: &[(&str, &[&str])] = &[
    ("app_report.yml", &["what", "steps", "version", "os", "controller"]),
    ("new_controller.yml", &["model", "vidpid", "connection", "version", "output", "works", "diagnostics"]),
    ("new_profile.yml", &["game", "process", "type", "entry", "controller", "notes", "version"]),
    ("bug.yml", &["what", "steps", "version", "os", "controller", "diagnostics"]),
];

/// Percent-encoding: only the following are left untouched: `A-Z a-z 0-9 - . _ ~`.
pub fn percent_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') { o.push(b as char); } else { o.push_str(&format!("%{b:02X}")); }
    }
    o
}

/// Truncates by characters (not bytes), appending "…".
pub fn clip(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_string() } else { s.chars().take(max_chars.saturating_sub(1)).collect::<String>() + "…" }
}

/// Builds the URL. Fields not in the template's list are dropped; values are shortened to 400 characters and, if the
/// URL is still too long, fields are removed from the end.
pub fn new_issue_url(template: &str, title: &str, fields: &[(&str, &str)]) -> Option<String> {
    let allowed = TEMPLATES.iter().find(|(t, _)| *t == template)?.1;
    let mut pairs: Vec<(String, String)> = vec![("title".into(), clip(title, 120))];
    for (k, v) in fields {
        if allowed.contains(k) && !v.trim().is_empty() { pairs.push(((*k).into(), clip(v.trim(), 400))); }
    }
    loop {
        let q: String = pairs.iter().map(|(k, v)| format!("&{k}={}", percent_encode(v))).collect();
        let url = format!("{NEW_PREFIX}template={}{q}", percent_encode(template));
        if url.len() <= MAX_URL_LEN { return Some(url); }
        if pairs.len() <= 1 { return None; }
        pairs.pop();
    }
}

/// Like [`new_issue_url`] but nothing is clipped or dropped: values (and so a JSON document) arrive whole, or `None`
/// if the URL would exceed [`MAX_URL_LEN`]. The caller falls back to a shorter form.
pub fn new_issue_url_exact(template: &str, title: &str, fields: &[(&str, &str)]) -> Option<String> {
    let allowed = TEMPLATES.iter().find(|(t, _)| *t == template)?.1;
    let mut url = format!("{NEW_PREFIX}template={}&title={}", percent_encode(template), percent_encode(&clip(title, 120)));
    for (k, v) in fields {
        if allowed.contains(k) && !v.trim().is_empty() { url.push_str(&format!("&{k}={}", percent_encode(v.trim()))); }
    }
    (url.len() <= MAX_URL_LEN).then_some(url)
}

/// Is this a URL the UI may open? (`open_url` consults it in addition to its fixed list.)
pub fn is_allowed(url: &str) -> bool {
    if url == REPO_ISSUES || url == "https://github.com/Braveras/cloakpad/issues/new/choose" { return true; }
    let Some(q) = url.strip_prefix(NEW_PREFIX) else { return false };
    if url.len() > MAX_URL_LEN { return false; }
    let mut seen: Vec<&str> = Vec::new();
    let mut allowed: Option<&[&str]> = None;
    for (n, part) in q.split('&').enumerate() {
        let Some((k, v)) = part.split_once('=') else { return false };
        if !valid_value(v) || seen.contains(&k) { return false; }
        seen.push(k);
        if n == 0 {
            if k != "template" { return false; }
            match TEMPLATES.iter().find(|(t, _)| *t == v) { Some((_, f)) => allowed = Some(f), None => return false }
        } else if k != "title" && !allowed.is_some_and(|f| f.contains(&k)) {
            return false;
        }
    }
    allowed.is_some()
}

fn valid_value(v: &str) -> bool {
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            c if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~') => i += 1,
            b'%' if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => i += 3,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_clips() {
        assert_eq!(percent_encode("a b&c=ñ/"), "a%20b%26c%3D%C3%B1%2F");
        assert_eq!(clip("áéíóú", 3), "áé…");
        assert_eq!(clip("abc", 3), "abc");
    }

    #[test]
    fn generated_url_is_always_allowed() {
        let u = new_issue_url("app_report.yml", "[App] Unexpected close & more", &[("what", "Line 1\nline 2 #1 ?&="), ("version", "0.1.0"), ("os", "Windows 11")]).unwrap();
        assert!(u.starts_with("https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title="), "{u}");
        assert!(is_allowed(&u), "{u}");
        assert!(u.contains("&what=") && u.contains("&version=0.1.0") && !u.contains(' ') && !u.contains('\n'));
        let m = new_issue_url("new_controller.yml", "[Controller] DualSense", &[("model", "DualSense"), ("vidpid", "054C:0CE6"), ("connection", "Bluetooth"), ("nonexistent", "x")]).unwrap();
        assert!(is_allowed(&m) && !m.contains("nonexistent") && m.contains("vidpid=054C%3A0CE6"), "{m}");
    }

    #[test]
    fn fields_match_the_github_templates() {
        // The `id`s of each template (closed list) must really exist in .github/ISSUE_TEMPLATE/<template>.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/ISSUE_TEMPLATE");
        for (t, fields) in TEMPLATES {
            let text = std::fs::read_to_string(root.join(t)).unwrap_or_else(|e| panic!("{t}: {e}"));
            for f in *fields { assert!(text.lines().any(|l| l.trim() == format!("id: {f}")), "{t} has no field with id \"{f}\""); }
        }
    }

    #[test]
    fn rejects_everything_else() {
        let ok = "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=Hello";
        assert!(is_allowed(ok));
        for bad in [
            "", "https://github.com/Braveras/cloakpad/issues/new", "https://github.com/Braveras/cloakpad/issues/new?",
            "https://github.com/Braveras/cloakpad/issues/new?title=x&template=app_report.yml",       // the template goes first
            "https://github.com/Braveras/cloakpad/issues/new?template=other.yml",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&field=x",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=a b",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=a&title=b",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=%zz",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=%4",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=a#frag",
            "http://github.com/Braveras/cloakpad/issues/new?template=app_report.yml",
            "https://github.com/Braveras/cloakpad2/issues/new?template=app_report.yml",
            "https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=a\"&calc",
            "https://evil.example/https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml",
        ] { assert!(!is_allowed(bad), "{bad}"); }
        assert!(!is_allowed(&format!("{ok}{}", "a".repeat(MAX_URL_LEN))));
        assert!(is_allowed(REPO_ISSUES));
    }

    #[test]
    fn long_urls_are_trimmed_without_overflowing() {
        let big = "ñ".repeat(400);
        let f: Vec<(&str, &str)> = vec![("what", &big), ("steps", &big), ("version", &big), ("os", &big), ("controller", &big)];
        let u = new_issue_url("app_report.yml", &big, &f).unwrap();
        assert!(u.len() <= MAX_URL_LEN && is_allowed(&u));
    }
}
