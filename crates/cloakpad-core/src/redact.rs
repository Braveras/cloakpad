//! Automatic redaction of personal data in the texts the user may share (report bundle).
//! No dependencies: manual walk over characters. What is removed:
//! * the user folder (`%USERPROFILE%`, `$HOME`) → `%USERPROFILE%`;
//! * any `Users\<name>`, `/home/<name>`, `/Users/<name>` → `<user>`;
//! * the user name and the computer name, as a whole word (≥ 3 characters) → `<user>` / `<computer>`;
//! * email addresses → `<email>`.

#[derive(Clone, Debug, Default)]
pub struct Redactor {
    pub user: Option<String>,
    pub computer: Option<String>,
    /// Complete user folders (e.g. `C:\Users\ana`).
    pub home_dirs: Vec<String>,
}

fn env(k: &str) -> Option<String> { std::env::var(k).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) }

impl Redactor {
    pub fn from_env() -> Self {
        let mut home_dirs: Vec<String> = ["USERPROFILE", "HOME"].iter().filter_map(|k| env(k)).collect();
        home_dirs.dedup();
        Self { user: env("USERNAME").or_else(|| env("USER")), computer: env("COMPUTERNAME").or_else(|| env("HOSTNAME")), home_dirs }
    }

    pub fn apply(&self, text: &str) -> String {
        let mut s = text.to_string();
        for h in &self.home_dirs {
            let h = h.trim_end_matches(['\\', '/']);
            if h.len() < 4 { continue; }
            // variants: as is, with / and with \\ (paths inside escaped texts, e.g. {:?} output)
            let fwd = h.replace('\\', "/");
            let dbl = h.replace('\\', "\\\\");
            for v in [dbl.as_str(), h, fwd.as_str()] { s = replace_ci(&s, v, "%USERPROFILE%", false); }
        }
        s = redact_user_dirs(&s);
        s = redact_emails(&s); // before user/computer: an email may contain the user name
        if let Some(c) = self.computer.as_deref().filter(|c| c.chars().count() >= 3) { s = replace_ci(&s, c, "<computer>", true); }
        if let Some(u) = self.user.as_deref().filter(|u| u.chars().count() >= 3) { s = replace_ci(&s, u, "<user>", true); }
        s
    }
}

fn same(a: char, b: char) -> bool { a == b || a.to_lowercase().eq(b.to_lowercase()) }
fn word(c: char) -> bool { c.is_alphanumeric() || c == '_' }

/// Replaces `needle` with `repl` case-insensitively; with `whole`, only if it is not attached to letters/digits.
fn replace_ci(text: &str, needle: &str, repl: &str, whole: bool) -> String {
    let t: Vec<char> = text.chars().collect();
    let n: Vec<char> = needle.chars().collect();
    if n.is_empty() { return text.to_string(); }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < t.len() {
        let hit = i + n.len() <= t.len()
            && t[i..i + n.len()].iter().zip(&n).all(|(a, b)| same(*a, *b))
            && (!whole || ((i == 0 || !word(t[i - 1])) && (i + n.len() == t.len() || !word(t[i + n.len()]))));
        if hit { out.push_str(repl); i += n.len(); } else { out.push(t[i]); i += 1; }
    }
    out
}

/// `Users\<name>` / `Users/<name>` / `Users\\<name>` (Windows, macOS) and `/home/<name>` (Linux).
fn redact_user_dirs(text: &str) -> String {
    const MARKS: [&str; 5] = ["users\\\\", "users\\", "users/", "/home/", "\\\\home\\\\"];
    let t: Vec<char> = text.chars().collect();
    let low: Vec<char> = t.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < t.len() {
        if i == 0 || !word(t[i - 1]) || t[i - 1] == '/' {
            for m in MARKS {
                let mc: Vec<char> = m.chars().collect();
                if i + mc.len() <= t.len() && low[i..i + mc.len()] == mc[..] {
                    let start = i + mc.len();
                    let mut j = start;
                    let mut sep = None;
                    while j < t.len() && j - start < 64 && !matches!(t[j], '\n' | '\r' | '"' | '\'' | '<' | '>' | '|' | '*' | '?' | ':') {
                        if matches!(t[j], '\\' | '/') { sep = Some(j); break; }
                        j += 1;
                    }
                    // name = up to the separator; if there is no separator, only the first word (up to a space)
                    let end = sep.unwrap_or_else(|| { let mut k = start; while k < t.len() && !t[k].is_whitespace() && !matches!(t[k], '"' | '\'' | '<' | '>' | '|' | ',' | ';' | ')') { k += 1; } k });
                    let name: String = t[start..end].iter().collect();
                    let generic = ["public", "default", "all users", "defaultuser0", "<user>"];
                    out.extend(&t[i..start]);
                    if name.is_empty() || generic.contains(&name.to_lowercase().as_str()) { out.push_str(&name); } else { out.push_str("<user>"); }
                    i = end;
                    continue 'outer;
                }
            }
        }
        out.push(t[i]);
        i += 1;
    }
    out
}

fn redact_emails(text: &str) -> String {
    let t: Vec<char> = text.chars().collect();
    let local = |c: char| c.is_alphanumeric() || "._%+-".contains(c);
    let dom = |c: char| c.is_alphanumeric() || ".-".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < t.len() {
        if t[i] == '@' {
            let mut a = i;
            while a > 0 && local(t[a - 1]) { a -= 1; }
            let mut b = i + 1;
            while b < t.len() && dom(t[b]) { b += 1; }
            while b > i + 1 && matches!(t[b - 1], '.' | '-') { b -= 1; }
            let domain: String = t[i + 1..b].iter().collect();
            let tld_ok = domain.rsplit('.').next().is_some_and(|l| l.chars().count() >= 2 && l.chars().all(char::is_alphabetic));
            if a < i && domain.contains('.') && tld_ok {
                // what was already written of the local part is discarded
                let keep = out.chars().count() - (i - a);
                out = out.chars().take(keep).collect();
                out.push_str("<email>");
                i = b;
                continue;
            }
        }
        out.push(t[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Redactor {
        Redactor { user: Some("Alejandro".into()), computer: Some("DESKTOP-9XK2".into()), home_dirs: vec![r"C:\Users\Alejandro".into()] }
    }

    #[test]
    fn user_folder() {
        let o = r().apply(r"Could not open C:\Users\Alejandro\AppData\Roaming\cloakpad\settings.json");
        assert_eq!(o, r"Could not open %USERPROFILE%\AppData\Roaming\cloakpad\settings.json");
        // other capitalization, forward slashes and escaped backslashes
        assert!(r().apply("c:/users/alejandro/x").starts_with("%USERPROFILE%/x"));
        assert_eq!(r().apply(r"C:\\Users\\Alejandro\\x"), r"%USERPROFILE%\\x");
    }

    #[test]
    fn other_user_folders_even_if_they_do_not_match_the_environment() {
        let o = r().apply(r"C:\Users\Maria Lopez\Desktop\x.exe and /home/pepe/.config/cloakpad and C:\Users\Public\Docs");
        assert!(!o.contains("Maria") && !o.contains("pepe"), "{o}");
        assert!(o.contains(r"C:\Users\<user>\Desktop") && o.contains("/home/<user>/.config") && o.contains(r"Users\Public\Docs"), "{o}");
    }

    #[test]
    fn user_and_computer_name_as_whole_word() {
        let o = r().apply("Hello alejandro from DESKTOP-9xk2: alejandro_pc is unchanged; ALEJANDRO.");
        assert_eq!(o, "Hello <user> from <computer>: alejandro_pc is unchanged; <user>.");
    }

    #[test]
    fn short_names_are_left_alone() {
        let r = Redactor { user: Some("al".into()), computer: Some("PC".into()), home_dirs: vec![] };
        assert_eq!(r.apply("al PC and alfa"), "al PC and alfa");
    }

    #[test]
    fn emails() {
        let o = Redactor::default().apply("Write to ana.lopez+gh@mail.example.com, or to b@c.es. No: @user, a@b, x @ y.");
        assert_eq!(o, "Write to <email>, or to <email>. No: @user, a@b, x @ y.");
        assert_eq!(Redactor::default().apply("ñandú@example.org"), "<email>");
    }

    #[test]
    fn does_not_break_normal_text_or_unicode() {
        let s = "2026-12-07 10:11:12.123Z INFO  Controller detected: DualSense 054C:0CE6 (usb) · «Profile» ✓";
        assert_eq!(r().apply(s), s);
        assert_eq!(r().apply(""), "");
    }

    #[test]
    fn identifies_the_real_environment_without_panicking() {
        let _ = Redactor::from_env().apply("any text");
    }
}
