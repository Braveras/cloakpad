//! URLs «Nueva incidencia» de GitHub con campos rellenados. Es la ÚNICA ruta dinámica que la interfaz puede abrir
//! en el navegador, y solo hacia `github.com/Braveras/cloakpad/issues/new?template=…`: plantilla y nombres de campo
//! de una lista cerrada (los `id` de `.github/ISSUE_TEMPLATE/*.yml`) y valores solo con `%XX` (nada de caracteres
//! sueltos). Cloakpad no envía nada: el navegador del usuario abre la página y es él quien pulsa «Enviar».

pub const REPO_ISSUES: &str = "https://github.com/Braveras/cloakpad/issues";
const NEW_PREFIX: &str = "https://github.com/Braveras/cloakpad/issues/new?";
/// Límite de longitud de la URL completa (los navegadores/GitHub rechazan URLs enormes).
pub const MAX_URL_LEN: usize = 7000;

/// (plantilla, campos que se pueden rellenar por URL; `title` siempre se admite).
pub const TEMPLATES: &[(&str, &[&str])] = &[
    ("informe_app.yml", &["que", "pasos", "version", "windows", "mando"]),
    ("mando_nuevo.yml", &["modelo", "vidpid", "conexion", "version", "salida", "funciona", "diagnostico"]),
    ("bug.yml", &["que", "pasos", "version", "windows", "mando", "diag"]),
];

/// Codificación porcentual: solo se dejan sin tocar `A-Z a-z 0-9 - . _ ~`.
pub fn percent_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') { o.push(b as char); } else { o.push_str(&format!("%{b:02X}")); }
    }
    o
}

/// Acorta por caracteres (no por bytes) añadiendo «…».
pub fn clip(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars { s.to_string() } else { s.chars().take(max_chars.saturating_sub(1)).collect::<String>() + "…" }
}

/// Construye la URL. Los campos que no estén en la lista de la plantilla se descartan; los valores se acortan a
/// 400 caracteres y, si aun así la URL se pasa de longitud, se van quitando campos por el final.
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

/// ¿Es una URL que la interfaz puede abrir? (`open_url` la consulta además de su lista fija.)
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
    fn codifica_y_acorta() {
        assert_eq!(percent_encode("a b&c=ñ/"), "a%20b%26c%3D%C3%B1%2F");
        assert_eq!(clip("áéíóú", 3), "áé…");
        assert_eq!(clip("abc", 3), "abc");
    }

    #[test]
    fn la_url_generada_siempre_esta_permitida() {
        let u = new_issue_url("informe_app.yml", "[App] Cierre inesperado & más", &[("que", "Línea 1\nlínea 2 #1 ?&="), ("version", "0.1.0"), ("windows", "Windows 11")]).unwrap();
        assert!(u.starts_with("https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title="), "{u}");
        assert!(is_allowed(&u), "{u}");
        assert!(u.contains("&que=") && u.contains("&version=0.1.0") && !u.contains(' ') && !u.contains('\n'));
        let m = new_issue_url("mando_nuevo.yml", "[Mando] DualSense", &[("modelo", "DualSense"), ("vidpid", "054C:0CE6"), ("conexion", "Bluetooth"), ("noexiste", "x")]).unwrap();
        assert!(is_allowed(&m) && !m.contains("noexiste") && m.contains("vidpid=054C%3A0CE6"), "{m}");
    }

    #[test]
    fn los_campos_coinciden_con_las_plantillas_de_github() {
        // Los `id` de cada plantilla (lista cerrada) deben existir de verdad en .github/ISSUE_TEMPLATE/<plantilla>.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/ISSUE_TEMPLATE");
        for (t, fields) in TEMPLATES {
            let text = std::fs::read_to_string(root.join(t)).unwrap_or_else(|e| panic!("{t}: {e}"));
            for f in *fields { assert!(text.lines().any(|l| l.trim() == format!("id: {f}")), "{t} no tiene un campo con id «{f}»"); }
        }
    }

    #[test]
    fn rechaza_lo_demas() {
        let ok = "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=Hola";
        assert!(is_allowed(ok));
        for bad in [
            "", "https://github.com/Braveras/cloakpad/issues/new", "https://github.com/Braveras/cloakpad/issues/new?",
            "https://github.com/Braveras/cloakpad/issues/new?title=x&template=informe_app.yml",       // la plantilla va primero
            "https://github.com/Braveras/cloakpad/issues/new?template=otra.yml",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&campo=x",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=a b",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=a&title=b",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=%zz",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=%4",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=a#frag",
            "http://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml",
            "https://github.com/Braveras/cloakpad2/issues/new?template=informe_app.yml",
            "https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml&title=a\"&calc",
            "https://evil.example/https://github.com/Braveras/cloakpad/issues/new?template=informe_app.yml",
        ] { assert!(!is_allowed(bad), "{bad}"); }
        assert!(!is_allowed(&format!("{ok}{}", "a".repeat(MAX_URL_LEN))));
        assert!(is_allowed(REPO_ISSUES));
    }

    #[test]
    fn urls_largas_se_recortan_sin_pasarse() {
        let big = "ñ".repeat(400);
        let f: Vec<(&str, &str)> = vec![("que", &big), ("pasos", &big), ("version", &big), ("windows", &big), ("mando", &big)];
        let u = new_issue_url("informe_app.yml", &big, &f).unwrap();
        assert!(u.len() <= MAX_URL_LEN && is_allowed(&u));
    }
}
