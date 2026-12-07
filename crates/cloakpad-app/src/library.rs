//! Profile library commands (see `cloakpad_core::library` and `profiles/README.md`).
//! Its own module so it does not mix with the rest of `main.rs`; registered there with `mod library;`.
use cloakpad_core::{
    engine::Engine,
    library::{self, Entry, ImportResult},
    procs,
    redact::Redactor,
    report, share,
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
    let dto = import_dto(r);
    if dto.status == "done" {
        let (e2, x2) = (entry.clone(), exes.clone());
        // same operation on the real settings (the engine sanitizes and saves them)
        engine.update(move |s| { library::import_into(s, &e2, x2.as_deref(), replace); });
    }
    Ok(dto)
}

fn import_dto(r: ImportResult) -> ImportDto {
    let mut dto = ImportDto { status: "done", ids: vec![], replaced: 0, conflicts: vec![], bad: None };
    match r {
        ImportResult::Done { ids, replaced } => { dto.ids = ids; dto.replaced = replaced; }
        ImportResult::Conflicts(c) => {
            dto.status = "conflicts";
            dto.conflicts = c.into_iter().map(|c| ConflictDto { exe: c.exe, profile_id: c.profile_id, profile_name: c.profile_name }).collect();
        }
        ImportResult::NeedsExe => dto.status = "needs_exe",
        ImportResult::BadExe(b) => { dto.status = "bad_exe"; dto.bad = Some(b); }
    }
    dto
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
    /// Library-format JSON: the exact text of "Copy as text" and "Save as file" and of the preview.
    json: String,
    file_name: String,
    /// Prefilled `new_profile` issue (opened with `open_url`, which re-validates it).
    issue_url: String,
    /// `false`: the entry did not fit in the URL, so the UI copies `json` first and opens the form without it.
    issue_has_entry: bool,
    /// Form fields the URL carries (besides the JSON), for the preview.
    issue_fields: Vec<(String, String)>,
}

/// "Share this profile": one profile as a library entry with everything personal removed. `None` if the profile
/// uses the global settings (nothing of its own to share). Nothing is sent: the UI previews, copies, saves or opens a URL.
#[tauri::command]
pub fn share_profile(id: String, engine: State<Engine>) -> Result<Option<ShareDto>, String> {
    let s = engine.snapshot().settings;
    let p = s.profiles.into_iter().find(|p| p.id == id).ok_or("That profile does not exist.")?;
    let red = Redactor::from_env();
    let shared = share::export(&p, &red, env!("CARGO_PKG_VERSION"), &report::os_description())?;
    Ok(shared.map(|x| ShareDto { json: x.json, file_name: x.file_name, issue_url: x.issue_url, issue_has_entry: x.issue_has_entry, issue_fields: x.issue_fields }))
}

#[derive(Serialize)]
pub struct ImportPreview {
    name: String,
    description: String,
    notes: String,
    exes: Vec<String>,
    output: Option<String>,
    passthrough: bool,
    custom_tuning: bool,
    template: bool,
}

/// Validates a pasted or opened shared profile and says what it would add. Changes nothing.
#[tauri::command]
pub fn share_preview(text: String) -> Result<ImportPreview, String> {
    let e = share::parse(&text)?;
    Ok(ImportPreview {
        template: e.is_template(), name: e.name, description: e.description, notes: e.notes, exes: e.exes,
        output: e.output, passthrough: e.passthrough, custom_tuning: e.tuning.is_some(),
    })
}

/// Adds a shared profile as a new profile (same statuses as `library_import`).
#[tauri::command]
pub fn share_import(text: String, exes: Option<Vec<String>>, replace: bool, engine: State<Engine>) -> Result<ImportDto, String> {
    let mut probe = engine.snapshot().settings;
    let r = share::import(&mut probe, &text, exes.as_deref(), replace)?;
    let dto = import_dto(r);
    if dto.status == "done" {
        engine.update(move |s| { let _ = share::import(s, &text, exes.as_deref(), replace); });
    }
    Ok(dto)
}
