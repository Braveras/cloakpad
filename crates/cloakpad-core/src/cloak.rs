//! Ocultación del mando físico con HidHide: copia de seguridad de las listas del usuario,
//! modificación mínima (añadir el dispositivo y este ejecutable) y restauración exacta.
use crate::hidhide::{self, HidHide};
use std::{fs, io, path::PathBuf};

pub fn backup_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("cloakpad").join("hidhide-backup.txt")
}

/// ¿Quedó una copia sin restaurar (cierre brusco anterior)?
pub fn has_pending_backup() -> bool {
    backup_path().exists()
}

fn save_backup(hh: &HidHide) -> io::Result<()> {
    let p = backup_path();
    if p.exists() {
        return Err(io::Error::other("hay una copia de seguridad sin restaurar de una sesión anterior"));
    }
    fs::create_dir_all(p.parent().unwrap())?;
    let mut s = format!("active={}\ninverse={}\n", hh.is_active()?, hh.is_whitelist_inverse()?);
    for w in hh.whitelist()? { s.push_str(&format!("W {w}\n")); }
    for b in hh.blacklist()? { s.push_str(&format!("B {b}\n")); }
    s.push_str("END\n");
    // Atómico: un archivo a medias se confundiría con una copia válida y vaciaría las listas.
    let tmp = p.with_extension("txt.tmp");
    fs::write(&tmp, s)?;
    fs::rename(tmp, p)
}

/// Restaura las listas desde la copia (abre HidHide por su cuenta). No hace nada si no hay copia.
pub fn restore() -> io::Result<()> {
    if !has_pending_backup() { return Ok(()); }
    restore_with(&HidHide::open()?)
}

fn restore_with(hh: &HidHide) -> io::Result<()> {
    let p = backup_path();
    let text = match fs::read_to_string(&p) { Ok(t) => t, Err(_) => return Ok(()) };
    // Sin la marca final la copia está incompleta; como se escribe ANTES de tocar HidHide,
    // en ese caso HidHide sigue intacto y basta con descartarla.
    if !text.lines().any(|l| l == "END") { return fs::remove_file(p); }
    let (mut w, mut b, mut active, mut inverse) = (vec![], vec![], true, false);
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("active=") { active = v == "true"; }
        else if let Some(v) = line.strip_prefix("inverse=") { inverse = v == "true"; }
        else if let Some(v) = line.strip_prefix("W ") { w.push(v.to_string()); }
        else if let Some(v) = line.strip_prefix("B ") { b.push(v.to_string()); }
    }
    hh.set_whitelist(&w)?;
    hh.set_blacklist(&b)?;
    hh.set_whitelist_inverse(inverse)?;
    hh.set_active(active)?;
    fs::remove_file(p)
}

/// Mientras exista, el dispositivo está oculto. Al soltarla (Drop) se restauran las listas.
pub struct HideGuard(HidHide);

impl HideGuard {
    pub fn hide(instance_id: &str) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        let nt = hidhide::to_nt_path(&exe.to_string_lossy()).ok_or_else(|| io::Error::other("no se pudo convertir la ruta del ejecutable"))?;
        let hh = HidHide::open()?;
        save_backup(&hh)?;
        let guard = HideGuard(hh); // desde aquí Drop restaura aunque algo falle
        let hh = &guard.0;
        let mut bl = hh.blacklist()?;
        if !bl.iter().any(|x| x.eq_ignore_ascii_case(instance_id)) { bl.push(instance_id.to_string()); }
        let mut wl = hh.whitelist()?;
        if !wl.iter().any(|x| x.eq_ignore_ascii_case(&nt)) { wl.push(nt); }
        hh.set_blacklist(&bl)?;
        hh.set_whitelist(&wl)?;
        // Con la lista blanca "inversa" el efecto sería el contrario (el mando quedaría visible).
        hh.set_whitelist_inverse(false)?;
        hh.set_active(true)?;
        Ok(guard)
    }
}

impl Drop for HideGuard {
    fn drop(&mut self) {
        if let Err(e) = restore_with(&self.0) {
            // La copia de seguridad sigue en disco: el motor reintenta la restauración (engine.rs).
            eprintln!("ERROR restaurando HidHide: {e}");
        }
    }
}
