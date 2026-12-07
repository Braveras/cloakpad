//! Biblioteca de perfiles por juego: entradas `profiles/*.json` del repositorio, incrustadas en la compilación
//! (`build.rs` + `include_str!`: sin E/S ni red en tiempo de ejecución). Formato y guía: `profiles/README.md`.
//!
//! Los ajustes de cada entrada usan EXACTAMENTE la serialización de [`Tuning`] (y los nombres `output` y
//! `passthrough` de [`Profile`]); aquí solo se añaden los metadatos (nombre, descripción, `match`, autor…).
//! La validación es estricta (campos desconocidos, rangos, nombres de proceso) para que un PR con un JSON
//! malo falle en CI (`cargo test`).
use crate::settings::{normalize_exe, Profile, Settings, Tuning};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

/// Versión del esquema de las entradas.
pub const SCHEMA: u32 = 1;
/// Texto de relleno que genera «Compartir»: una entrada que lo contenga no pasa la validación hasta que se rellene.
pub const PLACEHOLDER: &str = "TODO";

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/library_files.rs"));
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Versión del esquema (ahora 1).
    pub schema: u32,
    /// Identificador estable, también nombre del archivo (`<id>.json`): minúsculas, números y guiones.
    pub id: String,
    /// Nombre del juego o aplicación.
    pub name: String,
    pub description: String,
    /// Nombres de proceso (`.exe` en minúsculas). Vacío = plantilla genérica: el usuario elige el proceso al añadirla.
    #[serde(rename = "match", default)]
    pub exes: Vec<String>,
    pub author: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// `true` solo si alguien lo ha probado de verdad; `notes` dice qué y con qué mando.
    pub verified: bool,
    pub notes: String,
    /// Salida sugerida (`xbox360` | `ds4`), como `Profile.output`.
    #[serde(default)]
    pub output: Option<String>,
    /// «Usar el mando directamente», como `Profile.passthrough`.
    #[serde(default)]
    pub passthrough: bool,
    /// Ajustes de botones/sticks/giroscopio, con la serialización de [`Tuning`] (los campos que falten valen lo de siempre).
    #[serde(default)]
    pub tuning: Option<Tuning>,
}

fn is_slug(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.starts_with('-') && !s.ends_with('-') && !s.contains("--")
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn text_ok(label: &str, s: &str, max: usize) -> Result<(), String> {
    if s.trim().is_empty() { return Err(format!("`{label}` está vacío")); }
    if s.chars().count() > max { return Err(format!("`{label}` supera {max} caracteres")); }
    if s.chars().any(|c| c.is_control()) { return Err(format!("`{label}` contiene caracteres de control")); }
    if s.contains(PLACEHOLDER) { return Err(format!("`{label}` aún contiene el texto de relleno «{PLACEHOLDER}»")); }
    Ok(())
}

/// Campos presentes en `v` que no existen en la plantilla `tpl` (la serialización por defecto de `Tuning`).
fn unknown_keys(v: &serde_json::Value, tpl: &serde_json::Value, path: &str, out: &mut Vec<String>) {
    let (serde_json::Value::Object(vo), serde_json::Value::Object(to)) = (v, tpl) else { return };
    if to.is_empty() { return; } // mapas libres (remap, shift_remap)
    for (k, x) in vo {
        match to.get(k) {
            None => out.push(format!("{path}{k}")),
            Some(t) => unknown_keys(x, t, &format!("{path}{k}."), out),
        }
    }
}

/// Rutas donde `a` y `b` difieren (para decir qué valor de `tuning` está fuera de rango).
fn diff_paths(a: &serde_json::Value, b: &serde_json::Value, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
            for (k, v) in x { diff_paths(v, y.get(k).unwrap_or(&serde_json::Value::Null), &format!("{path}{k}."), out); }
        }
        _ if a != b => out.push(path.trim_end_matches('.').to_string()),
        _ => {}
    }
}

impl Entry {
    /// Validación estricta (la usan `parse` y el test de CI sobre `profiles/`).
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA { return Err(format!("`schema` debe ser {SCHEMA} (es {})", self.schema)); }
        if !is_slug(&self.id, 48) { return Err("`id` debe ser minúsculas, números y guiones (máx. 48), sin guiones al inicio/fin ni dobles".into()); }
        text_ok("name", &self.name, 80)?;
        text_ok("description", &self.description, 400)?;
        text_ok("author", &self.author, 60)?;
        text_ok("notes", &self.notes, 600)?;
        if self.tags.len() > 8 { return Err("`tags`: máximo 8".into()); }
        let mut seen = BTreeSet::new();
        for t in &self.tags {
            if !is_slug(t, 24) { return Err(format!("etiqueta no válida «{t}» (minúsculas, números y guiones; máx. 24)")); }
            if !seen.insert(t) { return Err(format!("etiqueta repetida «{t}»")); }
        }
        if self.exes.len() > 12 { return Err("`match`: máximo 12 procesos".into()); }
        let mut seen = BTreeSet::new();
        for e in &self.exes {
            if normalize_exe(e).as_deref() != Some(e.as_str()) || e.contains('/') || e.contains('\u{5c}') {
                return Err(format!("`match`: «{e}» debe ser solo el nombre del proceso, en minúsculas y acabado en .exe"));
            }
            if crate::procs::is_noise(e) { return Err(format!("`match`: «{e}» es un proceso del sistema, no un juego")); }
            if !seen.insert(e) { return Err(format!("`match`: «{e}» repetido")); }
        }
        if let Some(o) = &self.output {
            if crate::output::OutputKind::from_id(o).is_none() { return Err(format!("`output` «{o}» no es válido (xbox360 | ds4)")); }
        }
        if self.passthrough {
            if self.output.is_some() || self.tuning.is_some() { return Err("con `passthrough` no puede haber `output` ni `tuning` (sin emulación no se aplican)".into()); }
            if self.exes.is_empty() { return Err("un perfil `passthrough` necesita `match` (¿qué proceso deja en paz a Cloak?)".into()); }
        } else if self.output.is_none() && self.tuning.is_none() {
            return Err("la entrada no cambia nada: falta `tuning`, `output` o `passthrough`".into());
        }
        if let Some(t) = &self.tuning {
            let a = serde_json::to_value(t).map_err(|e| e.to_string())?;
            let b = serde_json::to_value(t.clone().sanitized()).map_err(|e| e.to_string())?;
            let mut bad = vec![];
            diff_paths(&a, &b, "", &mut bad);
            if !bad.is_empty() { return Err(format!("`tuning` con valores fuera de rango o no válidos: {}", bad.join(", "))); }
        }
        // `verified` y `notes` deben ser coherentes: nada de «probado» sin probar
        let untested = self.notes.to_lowercase().contains("untested");
        if self.verified && untested { return Err("`verified` es true pero `notes` dice «untested»".into()); }
        if !self.verified && !untested { return Err("con `verified: false`, `notes` debe empezar diciendo «Untested template» (o explicar qué falta por probar con «untested»)".into()); }
        if self.verified && self.notes.chars().count() < 40 { return Err("con `verified: true`, `notes` debe explicar qué se probó y con qué mando".into()); }
        Ok(())
    }

    /// Entrada genérica (sin `match`): el usuario elige el proceso al añadirla.
    pub fn is_template(&self) -> bool { self.exes.is_empty() }
}

/// Lee una entrada desde texto JSON y la valida (campos desconocidos, también dentro de `tuning`).
pub fn parse(text: &str) -> Result<Entry, String> {
    let text = text.trim().trim_start_matches('\u{feff}');
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("JSON no válido: {e}"))?;
    if let Some(t) = v.get("tuning").filter(|t| t.is_object()) {
        let tpl = serde_json::to_value(Tuning::default()).map_err(|e| e.to_string())?;
        let mut bad = vec![];
        unknown_keys(t, &tpl, "tuning.", &mut bad);
        if !bad.is_empty() { return Err(format!("campos desconocidos en `tuning`: {}", bad.join(", "))); }
    }
    let e: Entry = serde_json::from_value(v).map_err(|e| e.to_string())?;
    e.validate()?;
    Ok(e)
}

/// Valida un conjunto de archivos `(nombre_de_archivo, contenido)`: cada entrada, el nombre `<id>.json`,
/// ids únicos y que un mismo proceso no esté en dos entradas. Devuelve las válidas y los errores.
pub fn load_files(files: &[(&str, &str)]) -> (Vec<Entry>, Vec<String>) {
    let (mut ok, mut errs) = (Vec::new(), Vec::new());
    let (mut ids, mut exes) = (HashSet::new(), std::collections::HashMap::new());
    for (name, text) in files {
        let e = match parse(text) {
            Ok(e) => e,
            Err(m) => { errs.push(format!("{name}: {m}")); continue; }
        };
        if *name != format!("{}.json", e.id) { errs.push(format!("{name}: el archivo debe llamarse {}.json", e.id)); continue; }
        if !ids.insert(e.id.clone()) { errs.push(format!("{name}: id repetido «{}»", e.id)); continue; }
        if let Some(x) = e.exes.iter().find_map(|x| exes.get(x).map(|o: &String| (x.clone(), o.clone()))) {
            errs.push(format!("{name}: el proceso «{}» ya está en «{}»", x.0, x.1));
            continue;
        }
        for x in &e.exes { exes.insert(x.clone(), e.id.clone()); }
        ok.push(e);
    }
    ok.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    (ok, errs)
}

/// Archivos incrustados `(nombre, contenido)`.
pub fn embedded_files() -> &'static [(&'static str, &'static str)] { embedded::FILES }

/// La biblioteca incrustada (solo entradas válidas; el test de CI garantiza que son todas).
pub fn builtin() -> &'static [Entry] {
    static LIB: OnceLock<Vec<Entry>> = OnceLock::new();
    LIB.get_or_init(|| load_files(embedded_files()).0)
}

/// Case-insensitive search: every whitespace-separated token of `query` must appear in the entry's id, name,
/// description, process names or tags. An empty query matches everything. At most `limit` results.
pub fn search<'a>(entries: &'a [Entry], query: &str, verified_only: bool, limit: usize) -> Vec<&'a Entry> {
    let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    entries.iter()
        .filter(|e| !verified_only || e.verified)
        .filter(|e| {
            let hay = format!("{} {} {} {} {}", e.id, e.name, e.description, e.exes.join(" "), e.tags.join(" ")).to_lowercase();
            tokens.iter().all(|t| hay.contains(t.as_str()))
        })
        .take(limit)
        .collect()
}

/// JSON view of an entry for machine consumers (the entry itself plus `template`).
pub fn entry_json(e: &Entry) -> serde_json::Value {
    let mut v = serde_json::to_value(e).unwrap_or(serde_json::Value::Null);
    if let Some(o) = v.as_object_mut() { o.insert("template".into(), e.is_template().into()); }
    v
}

pub fn find(id: &str) -> Option<&'static Entry> { builtin().iter().find(|e| e.id == id) }

/// Qué ha pasado al importar.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportResult {
    /// Perfiles creados (ids) y cuántos de ellos sustituyeron a uno existente.
    Done { ids: Vec<String>, replaced: usize },
    /// Ya hay perfil para estos procesos: no se ha tocado nada hasta que el usuario elija sustituir.
    Conflicts(Vec<Conflict>),
    /// Plantilla sin `match`: hay que indicar el proceso.
    NeedsExe,
    /// Nombre de proceso no válido.
    BadExe(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub exe: String,
    pub profile_id: String,
    pub profile_name: String,
}

fn next_id(s: &Settings) -> String {
    let n = s.profiles.iter().filter_map(|p| p.id.strip_prefix('p').and_then(|n| n.parse::<u32>().ok())).max().unwrap_or(0) + 1;
    format!("p{n}")
}

/// Añade la entrada a los ajustes como perfil nuevo (id nuevo; nunca pisa uno existente salvo `replace`).
/// `exes` = procesos elegidos (`None` = los de `match`). Con conflictos y sin `replace` no cambia nada.
/// Pura: la usa el comando de la app tanto para decidir como para aplicar.
pub fn import_into(s: &mut Settings, e: &Entry, exes: Option<&[String]>, replace: bool) -> ImportResult {
    let raw: Vec<String> = exes.map(|x| x.to_vec()).unwrap_or_else(|| e.exes.clone());
    if raw.is_empty() { return ImportResult::NeedsExe; }
    let mut list: Vec<String> = Vec::new();
    for r in &raw {
        let Some(x) = normalize_exe(r) else { return ImportResult::BadExe(r.clone()) };
        if !list.contains(&x) { list.push(x); }
    }
    let conflicts: Vec<Conflict> = list.iter()
        .filter_map(|x| s.profiles.iter().find(|p| &p.exe == x).map(|p| Conflict { exe: x.clone(), profile_id: p.id.clone(), profile_name: p.name.clone() }))
        .collect();
    if !conflicts.is_empty() && !replace { return ImportResult::Conflicts(conflicts); }
    let (mut ids, mut replaced) = (Vec::new(), 0);
    for x in list {
        let name = if e.is_template() { format!("{} · {}", e.name, x.trim_end_matches(".exe")) } else { e.name.clone() };
        if let Some(p) = s.profiles.iter_mut().find(|p| p.exe == x) {
            p.output = e.output.clone();
            p.tuning = e.tuning.clone();
            p.passthrough = e.passthrough;
            p.enabled = true;
            ids.push(p.id.clone());
            replaced += 1;
        } else {
            let id = next_id(s);
            s.profiles.push(Profile { id: id.clone(), name, exe: x, enabled: true, output: e.output.clone(), tuning: e.tuning.clone(), passthrough: e.passthrough });
            ids.push(id);
        }
    }
    ImportResult::Done { ids, replaced }
}

/// Entradas con `match` cuyo proceso está en marcha y para las que el usuario no tiene perfil (de ningún
/// proceso de la entrada), sin las ignoradas. Devuelve cada entrada con el proceso detectado.
pub fn suggestions<'a>(entries: &'a [Entry], s: &Settings, running: &HashSet<String>) -> Vec<(&'a Entry, String)> {
    if !s.library_suggestions { return vec![]; }
    entries.iter()
        .filter(|e| !s.library_ignored.contains(&e.id))
        .filter(|e| !e.exes.iter().any(|x| s.profiles.iter().any(|p| &p.exe == x)))
        .filter_map(|e| e.exes.iter().find(|x| running.contains(*x)).map(|x| (e, x.clone())))
        .collect()
}

/// Identificador legible a partir de un nombre («Elden Ring!» → «elden-ring»).
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() { out.push(c); } else if !out.ends_with('-') { out.push('-'); }
    }
    let t: String = out.trim_matches('-').chars().take(48).collect();
    let t = t.trim_end_matches('-').to_string();
    if t.is_empty() { "profile".into() } else { t }
}

/// Entrada de biblioteca a partir de un perfil del usuario, lista para editar y abrir un PR. Los textos que
/// debe escribir una persona (descripción, autor, notas) llevan «TODO»: no pasan la validación hasta rellenarlos.
/// `None` si el perfil no cambia nada (sin ajustes propios, sin salida y sin `passthrough`).
pub fn entry_from_profile(p: &Profile) -> Option<Entry> {
    if !p.passthrough && p.output.is_none() && p.tuning.is_none() { return None; }
    let stem = p.exe.trim_end_matches(".exe");
    let name: String = if p.name.trim().is_empty() { stem.to_string() } else { p.name.trim().chars().take(80).collect() };
    Some(Entry {
        schema: SCHEMA,
        id: slug(&name),
        name,
        description: format!("{PLACEHOLDER}: say what this profile is for and why these settings."),
        exes: vec![p.exe.clone()],
        author: format!("{PLACEHOLDER}: your GitHub username"),
        tags: vec!["community".into()],
        verified: false,
        notes: format!("{PLACEHOLDER}: untested until you write what you tried and with which controller; then set verified to true and drop the word untested."),
        output: if p.passthrough { None } else { p.output.clone() },
        passthrough: p.passthrough,
        tuning: if p.passthrough { None } else { p.tuning.clone() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Corre en CI: cualquier `profiles/*.json` que no parsee o sea inválido rompe el build.
    #[test]
    fn todos_los_perfiles_de_la_biblioteca_son_validos() {
        let files = embedded_files();
        assert!(files.len() >= 6, "la biblioteca debe tener al menos 6 entradas ({} encontradas)", files.len());
        let (ok, errs) = load_files(files);
        assert!(errs.is_empty(), "perfiles de la biblioteca no válidos:\n{}", errs.join("\n"));
        assert_eq!(ok.len(), files.len());
        // lo incrustado = lo que hay en disco (el build.rs recoge todo `profiles/*.json`)
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles");
        let on_disk = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().extension().is_some_and(|x| x == "json")).count();
        assert_eq!(on_disk, files.len());
    }

    #[test]
    fn la_biblioteca_inicial_es_honesta() {
        let lib = builtin();
        assert!(lib.iter().any(|e| e.is_template()));
        assert!(lib.iter().any(|e| e.passthrough && e.exes.contains(&"dolphin.exe".to_string())));
        // ninguna entrada inicial afirma haber sido probada: se prueba de verdad antes de marcarla
        assert!(lib.iter().all(|e| !e.verified), "una entrada inicial está marcada como verified");
    }

    fn sample() -> String {
        r#"{"schema":1,"id":"juego-x","name":"Juego X","description":"d","match":["juegox.exe"],"author":"a","tags":["fps"],
            "verified":false,"notes":"Untested template.","tuning":{"deadzone_left":5}}"#.into()
    }

    #[test]
    fn valida_y_rechaza() {
        assert!(parse(&sample()).is_ok());
        let bad = |from: &str, to: &str| parse(&sample().replace(from, to)).unwrap_err();
        assert!(bad("\"schema\":1", "\"schema\":2").contains("schema"));
        assert!(bad("juego-x", "Juego X").contains("id"));
        assert!(bad("juegox.exe", "JuegoX.exe").contains("match"));
        assert!(bad("juegox.exe", "C:/a/juegox.exe").contains("match"));
        assert!(bad("juegox.exe", "explorer.exe").contains("sistema"));
        assert!(bad("deadzone_left\":5", "deadzone_left\":99").contains("deadzone_left"));
        assert!(bad("deadzone_left", "deadzone_izq").contains("desconocidos"));
        assert!(bad("\"tags\":[\"fps\"]", "\"tags\":[\"FPS\"]").contains("etiqueta"));
        assert!(bad("\"author\":\"a\"", "\"author\":\"TODO\"").contains("TODO"));
        assert!(bad("\"a\"", "\"a\",\"extra\":1").contains("extra"));
        assert!(bad("\"verified\":false", "\"verified\":true").contains("untested"));
        assert!(bad("Untested template.", "Tested.").contains("untested"));
        assert!(bad("\"tuning\":{\"deadzone_left\":5}", "\"output\":\"nope\"").contains("output"));
        assert!(bad(",\"tuning\":{\"deadzone_left\":5}", "").contains("no cambia nada"));
        assert!(bad("\"tuning\":{\"deadzone_left\":5}", "\"passthrough\":true,\"tuning\":{}").contains("passthrough"));
        assert!(bad("\"tuning\":{\"deadzone_left\":5}", "\"tuning\":{\"remap\":{\"S\":\"ZZ\"}}").contains("remap"));
    }

    #[test]
    fn ids_y_procesos_unicos_y_nombre_de_archivo() {
        let a = sample();
        let b = sample().replace("juego-x", "juego-y");
        let (ok, errs) = load_files(&[("juego-x.json", &a), ("juego-y.json", &b)]);
        assert_eq!((ok.len(), errs.len()), (1, 1)); // mismo proceso en dos entradas
        assert!(errs[0].contains("ya está"));
        let (_, errs) = load_files(&[("otro.json", &a)]);
        assert!(errs[0].contains("llamarse"));
        let (_, errs) = load_files(&[("juego-x.json", "{")]);
        assert!(errs[0].contains("JSON"));
    }

    #[test]
    fn importar_no_pisa_y_avisa() {
        let e = parse(&sample()).unwrap();
        let mut s = Settings::default();
        s.profiles.push(Profile { id: "p7".into(), name: "Mío".into(), exe: "juegox.exe".into(), ..Default::default() });
        let before = s.clone();
        let r = import_into(&mut s, &e, None, false);
        assert!(matches!(&r, ImportResult::Conflicts(c) if c.len() == 1 && c[0].profile_id == "p7"));
        assert_eq!(s, before); // nada cambia sin elegir
        let r = import_into(&mut s, &e, None, true);
        assert_eq!(r, ImportResult::Done { ids: vec!["p7".into()], replaced: 1 });
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profiles[0].tuning.as_ref().unwrap().deadzone_left, 5);
        assert_eq!(s.profiles[0].name, "Mío");
        // sin conflicto: perfil nuevo con id nuevo
        let mut s = Settings::default();
        s.profiles.push(Profile { id: "p3".into(), exe: "otro.exe".into(), ..Default::default() });
        let r = import_into(&mut s, &e, None, false);
        assert_eq!(r, ImportResult::Done { ids: vec!["p4".into()], replaced: 0 });
        assert_eq!(s.clone().sanitized().profiles.len(), 2);
    }

    #[test]
    fn plantilla_pide_proceso() {
        let e = builtin().iter().find(|e| e.is_template()).unwrap();
        let mut s = Settings::default();
        assert_eq!(import_into(&mut s, e, None, false), ImportResult::NeedsExe);
        assert_eq!(import_into(&mut s, e, Some(&["a|b".to_string()]), false), ImportResult::BadExe("a|b".into()));
        let r = import_into(&mut s, e, Some(&["MiJuego".to_string()]), false);
        assert!(matches!(r, ImportResult::Done { .. }));
        assert_eq!(s.profiles[0].exe, "mijuego.exe");
        assert!(s.profiles[0].name.contains("mijuego"));
    }

    #[test]
    fn passthrough_importa_como_perfil_passthrough() {
        let e = find("dolphin-passthrough").unwrap();
        let mut s = Settings::default();
        import_into(&mut s, e, None, false);
        let s = s.sanitized();
        assert!(s.profiles[0].passthrough && s.profiles[0].exe == "dolphin.exe");
    }

    #[test]
    fn sugerencias() {
        let lib = builtin();
        let run = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        let mut s = Settings::default();
        let got = suggestions(lib, &s, &run(&["dolphin.exe", "chrome.exe"]));
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].0.id.as_str(), got[0].1.as_str()), ("dolphin-passthrough", "dolphin.exe"));
        assert!(suggestions(lib, &s, &run(&["chrome.exe"])).is_empty());
        // ya tiene perfil para ese proceso
        s.profiles.push(Profile { id: "p1".into(), exe: "dolphin.exe".into(), ..Default::default() });
        assert!(suggestions(lib, &s, &run(&["dolphin.exe"])).is_empty());
        // ignorada / desactivadas
        let mut s = Settings::default();
        s.library_ignored.push("dolphin-passthrough".into());
        assert!(suggestions(lib, &s, &run(&["dolphin.exe"])).is_empty());
        let s = Settings { library_suggestions: false, ..Default::default() };
        assert!(suggestions(lib, &s, &run(&["dolphin.exe"])).is_empty());
    }

    #[test]
    fn compartir_genera_entrada_que_exige_rellenar() {
        let p = Profile { id: "p1".into(), name: "Elden Ring!".into(), exe: "eldenring.exe".into(),
            tuning: Some(Tuning { deadzone_right: 9, ..Default::default() }), ..Default::default() };
        let e = entry_from_profile(&p).unwrap();
        assert_eq!(e.id, "elden-ring");
        let text = serde_json::to_string_pretty(&e).unwrap();
        // estructura correcta, pero no pasa hasta que una persona escriba descripción, autor y notas
        assert!(parse(&text).unwrap_err().contains(PLACEHOLDER));
        let filled = text.replace(&e.description, "d").replace(&e.author, "a").replace(&e.notes, "Untested.");
        let back = parse(&filled).unwrap();
        assert_eq!(back.tuning, p.tuning);
        assert_eq!(back.exes, vec!["eldenring.exe".to_string()]);
        // un perfil sin nada propio no se puede compartir a la biblioteca
        assert!(entry_from_profile(&Profile { exe: "x.exe".into(), ..Default::default() }).is_none());
        assert_eq!(slug("¡¡¡"), "profile");
    }
}
