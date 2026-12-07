//! Comandos de la biblioteca de perfiles (ver `cloakpad_core::library` y `profiles/README.md`).
//! Módulo propio para no mezclarse con el resto de `main.rs`; se registra allí con `mod library;`.
use cloakpad_core::{
    engine::Engine,
    library::{self, Entry, ImportResult},
    procs,
};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct EntryDto<'a> {
    #[serde(flatten)]
    entry: &'a Entry,
    /// Plantilla genérica (sin `match`): al añadirla hay que elegir el proceso.
    template: bool,
    /// El usuario ya tiene un perfil para alguno de sus procesos.
    added: bool,
}

/// Biblioteca incrustada en el ejecutable (sin E/S).
#[tauri::command]
pub fn library_list(engine: State<Engine>) -> Vec<serde_json::Value> {
    let s = engine.snapshot().settings;
    library::builtin()
        .iter()
        .filter_map(|e| {
            let added = e.exes.iter().any(|x| s.profiles.iter().any(|p| &p.exe == x));
            serde_json::to_value(EntryDto { entry: e, template: e.is_template(), added }).ok()
        })
        .collect()
}

#[derive(Serialize)]
pub struct ConflictDto {
    exe: String,
    profile_id: String,
    profile_name: String,
}

#[derive(Serialize)]
pub struct ImportDto {
    /// "done" | "conflicts" | "needs_exe" | "bad_exe"
    status: &'static str,
    ids: Vec<String>,
    replaced: usize,
    conflicts: Vec<ConflictDto>,
    bad: Option<String>,
}

/// Añade una entrada como perfil nuevo. `exes`: procesos elegidos (obligatorio en plantillas; `None` = los de `match`).
/// Con un perfil ya existente para ese proceso no cambia nada y devuelve `conflicts`; se repite con `replace` para sustituir.
#[tauri::command]
pub fn library_import(id: String, exes: Option<Vec<String>>, replace: bool, engine: State<Engine>) -> Result<ImportDto, String> {
    let entry = library::find(&id).ok_or_else(|| format!("No existe la entrada «{id}» en la biblioteca."))?;
    let mut probe = engine.snapshot().settings;
    let r = library::import_into(&mut probe, entry, exes.as_deref(), replace);
    let mut dto = ImportDto { status: "done", ids: vec![], replaced: 0, conflicts: vec![], bad: None };
    match r {
        ImportResult::Done { ids, replaced } => {
            dto.ids = ids;
            dto.replaced = replaced;
            let (e2, x2) = (entry.clone(), exes.clone());
            // misma operación sobre los ajustes reales (el motor los sanea y guarda)
            engine.update(move |s| { library::import_into(s, &e2, x2.as_deref(), replace); });
        }
        ImportResult::Conflicts(c) => {
            dto.status = "conflicts";
            dto.conflicts = c.into_iter().map(|c| ConflictDto { exe: c.exe, profile_id: c.profile_id, profile_name: c.profile_name }).collect();
        }
        ImportResult::NeedsExe => dto.status = "needs_exe",
        ImportResult::BadExe(b) => { dto.status = "bad_exe"; dto.bad = Some(b); }
    }
    Ok(dto)
}

#[derive(Serialize)]
pub struct SuggestDto {
    id: String,
    name: String,
    exe: String,
}

/// ¿Hay un proceso en marcha que coincida con la biblioteca y no tenga perfil? La UI lo consulta solo con la ventana
/// visible (cada pocos segundos), con la misma detección de procesos que usa la política de perfiles.
#[tauri::command]
pub fn library_suggest(engine: State<Engine>) -> Option<SuggestDto> {
    let s = engine.snapshot().settings;
    if !s.library_suggestions { return None; }
    let lib = library::builtin();
    // sin ninguna entrada sugerible no se enumeran procesos
    if lib.iter().all(|e| e.exes.is_empty() || s.library_ignored.contains(&e.id)) { return None; }
    let running = procs::running_exes();
    library::suggestions(lib, &s, &running).into_iter().next().map(|(e, exe)| SuggestDto { id: e.id.clone(), name: e.name.clone(), exe })
}

/// Preferencias del aviso: `ignore` = id de entrada a no volver a sugerir; `suggestions` = interruptor general.
#[tauri::command]
pub fn library_pref(ignore: Option<String>, suggestions: Option<bool>, engine: State<Engine>) {
    engine.update(move |s| {
        if let Some(id) = ignore { if !s.library_ignored.contains(&id) { s.library_ignored.push(id); } }
        if let Some(on) = suggestions {
            s.library_suggestions = on;
            if on { s.library_ignored.clear(); } // volver a activarlo = empezar de cero
        }
    });
}

#[derive(Serialize)]
pub struct ShareDto {
    /// Texto compatible con «Importar lo pegado» (mismo formato que «Exportar»; ojo: ese importador sustituye
    /// la lista de perfiles).
    text: String,
    /// Entrada con el formato de la biblioteca, para guardarla como `profiles/<id>.json` y abrir un PR.
    /// `None` si el perfil no tiene ajustes propios que compartir.
    library_json: Option<String>,
    file_name: Option<String>,
}

/// «Compartir este perfil»: un solo perfil como texto exportable y como entrada de la biblioteca.
#[tauri::command]
pub fn share_profile(id: String, engine: State<Engine>) -> Result<ShareDto, String> {
    let s = engine.snapshot().settings;
    let p = s.profiles.into_iter().find(|p| p.id == id).ok_or("No existe ese perfil.")?;
    let text = serde_json::to_string_pretty(&super::Shareable { output: None, tuning: None, profiles: Some(vec![p.clone()]) }).map_err(|e| e.to_string())?;
    let entry = library::entry_from_profile(&p);
    let library_json = entry.as_ref().map(|e| serde_json::to_string_pretty(e)).transpose().map_err(|e| e.to_string())?;
    Ok(ShareDto { text, library_json, file_name: entry.map(|e| format!("{}.json", e.id)) })
}
