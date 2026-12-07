//! Profile library commands (see `cloakpad_core::library` and `profiles/README.md`).
//! Its own module so it does not mix with the rest of `main.rs`; registered there with `mod library;`.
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
    /// Generic template (no `match`): the process must be chosen when adding it.
    template: bool,
    /// The user already has a profile for one of its processes.
    added: bool,
}

/// Library embedded in the executable (no I/O).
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

/// Adds an entry as a new profile. `exes`: chosen processes (required for templates; `None` = those in `match`).
/// With an existing profile for that process nothing changes and `conflicts` is returned; repeat with `replace` to overwrite.
#[tauri::command]
pub fn library_import(id: String, exes: Option<Vec<String>>, replace: bool, engine: State<Engine>) -> Result<ImportDto, String> {
    let entry = library::find(&id).ok_or_else(|| format!("There is no entry \"{id}\" in the library."))?;
    let mut probe = engine.snapshot().settings;
    let r = library::import_into(&mut probe, entry, exes.as_deref(), replace);
    let mut dto = ImportDto { status: "done", ids: vec![], replaced: 0, conflicts: vec![], bad: None };
    match r {
        ImportResult::Done { ids, replaced } => {
            dto.ids = ids;
            dto.replaced = replaced;
            let (e2, x2) = (entry.clone(), exes.clone());
            // same operation on the real settings (the engine sanitizes and saves them)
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

/// Is there a running process that matches the library and has no profile? The UI only asks while the window is
/// visible (every few seconds), using the same process detection as the profile policy.
#[tauri::command]
pub fn library_suggest(engine: State<Engine>) -> Option<SuggestDto> {
    let s = engine.snapshot().settings;
    if !s.library_suggestions { return None; }
    let lib = library::builtin();
    // with no suggestible entry, processes are not enumerated
    if lib.iter().all(|e| e.exes.is_empty() || s.library_ignored.contains(&e.id)) { return None; }
    let running = procs::running_exes();
    library::suggestions(lib, &s, &running).into_iter().next().map(|(e, exe)| SuggestDto { id: e.id.clone(), name: e.name.clone(), exe })
}

/// Notice preferences: `ignore` = entry id not to suggest again; `suggestions` = global switch.
#[tauri::command]
pub fn library_pref(ignore: Option<String>, suggestions: Option<bool>, engine: State<Engine>) {
    engine.update(move |s| {
        if let Some(id) = ignore { if !s.library_ignored.contains(&id) { s.library_ignored.push(id); } }
        if let Some(on) = suggestions {
            s.library_suggestions = on;
            if on { s.library_ignored.clear(); } // turning it back on = start from scratch
        }
    });
}

#[derive(Serialize)]
pub struct ShareDto {
    /// Text compatible with "Import pasted" (same format as "Export"; note: that importer replaces
    /// the profile list).
    text: String,
    /// Entry in the library format, to save as `profiles/<id>.json` and open a PR.
    /// `None` if the profile has no settings of its own to share.
    library_json: Option<String>,
    file_name: Option<String>,
}

/// "Share this profile": a single profile as exportable text and as a library entry.
#[tauri::command]
pub fn share_profile(id: String, engine: State<Engine>) -> Result<ShareDto, String> {
    let s = engine.snapshot().settings;
    let p = s.profiles.into_iter().find(|p| p.id == id).ok_or("That profile does not exist.")?;
    let text = serde_json::to_string_pretty(&super::Shareable { output: None, tuning: None, profiles: Some(vec![p.clone()]) }).map_err(|e| e.to_string())?;
    let entry = library::entry_from_profile(&p);
    let library_json = entry.as_ref().map(|e| serde_json::to_string_pretty(e)).transpose().map_err(|e| e.to_string())?;
    Ok(ShareDto { text, library_json, file_name: entry.map(|e| format!("{}.json", e.id)) })
}
