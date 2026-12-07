//! Redacción automática de datos personales en los textos que el usuario puede compartir (paquete de informe).
//! Sin dependencias: recorrido manual sobre caracteres. Lo que se quita:
//! * la carpeta de usuario (`%USERPROFILE%`, `$HOME`) → `%USERPROFILE%`;
//! * cualquier `Users\<nombre>`, `/home/<nombre>`, `/Users/<nombre>` → `<usuario>`;
//! * el nombre de usuario y el del equipo, como palabra completa (≥ 3 caracteres) → `<usuario>` / `<equipo>`;
//! * direcciones de correo → `<correo>`.

#[derive(Clone, Debug, Default)]
pub struct Redactor {
    pub user: Option<String>,
    pub computer: Option<String>,
    /// Carpetas de usuario completas (p. ej. `C:\Users\ana`).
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
            // variantes: tal cual, con / y con \\ (las rutas dentro de textos escapados, p. ej. salida de {:?})
            let fwd = h.replace('\\', "/");
            let dbl = h.replace('\\', "\\\\");
            for v in [dbl.as_str(), h, fwd.as_str()] { s = replace_ci(&s, v, "%USERPROFILE%", false); }
        }
        s = redact_user_dirs(&s);
        s = redact_emails(&s); // antes que usuario/equipo: un correo puede contener el nombre de usuario
        if let Some(c) = self.computer.as_deref().filter(|c| c.chars().count() >= 3) { s = replace_ci(&s, c, "<equipo>", true); }
        if let Some(u) = self.user.as_deref().filter(|u| u.chars().count() >= 3) { s = replace_ci(&s, u, "<usuario>", true); }
        s
    }
}

fn same(a: char, b: char) -> bool { a == b || a.to_lowercase().eq(b.to_lowercase()) }
fn word(c: char) -> bool { c.is_alphanumeric() || c == '_' }

/// Sustituye `needle` por `repl` sin distinguir mayúsculas; con `whole`, solo si no está pegado a letras/dígitos.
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

/// `Users\<nombre>` / `Users/<nombre>` / `Users\\<nombre>` (Windows, macOS) y `/home/<nombre>` (Linux).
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
                    // nombre = hasta el separador; si no hay separador, solo la primera palabra (hasta un espacio)
                    let end = sep.unwrap_or_else(|| { let mut k = start; while k < t.len() && !t[k].is_whitespace() && !matches!(t[k], '"' | '\'' | '<' | '>' | '|' | ',' | ';' | ')') { k += 1; } k });
                    let name: String = t[start..end].iter().collect();
                    let generic = ["public", "default", "all users", "defaultuser0", "<usuario>"];
                    out.extend(&t[i..start]);
                    if name.is_empty() || generic.contains(&name.to_lowercase().as_str()) { out.push_str(&name); } else { out.push_str("<usuario>"); }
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
                // lo ya escrito de la parte local se descarta
                let keep = out.chars().count() - (i - a);
                out = out.chars().take(keep).collect();
                out.push_str("<correo>");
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
    fn carpeta_de_usuario() {
        let o = r().apply(r"No se pudo abrir C:\Users\Alejandro\AppData\Roaming\cloakpad\settings.json");
        assert_eq!(o, r"No se pudo abrir %USERPROFILE%\AppData\Roaming\cloakpad\settings.json");
        // otra mayúscula, barras normales y barras escapadas
        assert!(r().apply("c:/users/alejandro/x").starts_with("%USERPROFILE%/x"));
        assert_eq!(r().apply(r"C:\\Users\\Alejandro\\x"), r"%USERPROFILE%\\x");
    }

    #[test]
    fn otras_carpetas_de_usuario_aunque_no_coincidan_con_el_entorno() {
        let o = r().apply(r"C:\Users\Maria Lopez\Desktop\x.exe y /home/pepe/.config/cloakpad y C:\Users\Public\Docs");
        assert!(!o.contains("Maria") && !o.contains("pepe"), "{o}");
        assert!(o.contains(r"C:\Users\<usuario>\Desktop") && o.contains("/home/<usuario>/.config") && o.contains(r"Users\Public\Docs"), "{o}");
    }

    #[test]
    fn nombre_de_usuario_y_equipo_como_palabra() {
        let o = r().apply("Hola alejandro desde DESKTOP-9xk2: alejandro_pc no cambia; ALEJANDRO.");
        assert_eq!(o, "Hola <usuario> desde <equipo>: alejandro_pc no cambia; <usuario>.");
    }

    #[test]
    fn nombres_cortos_no_se_tocan() {
        let r = Redactor { user: Some("al".into()), computer: Some("PC".into()), home_dirs: vec![] };
        assert_eq!(r.apply("al PC y alfa"), "al PC y alfa");
    }

    #[test]
    fn correos() {
        let o = Redactor::default().apply("Escribe a ana.lopez+gh@correo.example.com, o a b@c.es. No: @usuario, a@b, x @ y.");
        assert_eq!(o, "Escribe a <correo>, o a <correo>. No: @usuario, a@b, x @ y.");
        assert_eq!(Redactor::default().apply("ñandú@dominio.org"), "<correo>");
    }

    #[test]
    fn no_rompe_texto_normal_ni_unicode() {
        let s = "2026-12-07 10:11:12.123Z INFO  Mando detectado: DualSense 054C:0CE6 (usb) · «Perfil» ✓";
        assert_eq!(r().apply(s), s);
        assert_eq!(r().apply(""), "");
    }

    #[test]
    fn identifica_el_entorno_real_sin_panico() {
        let _ = Redactor::from_env().apply("texto cualquiera");
    }
}
