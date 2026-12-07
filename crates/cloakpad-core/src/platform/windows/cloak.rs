//! Backend Windows: ocultación del mando físico con HidHide: copia de seguridad de las listas del usuario,
//! modificación mínima (añadir el dispositivo y este ejecutable) y restauración exacta.
use super::hidhide::{self, HidHide};
use crate::platform::Hider;
use std::{fs, io, path::PathBuf};

pub fn backup_path() -> PathBuf {
    crate::platform::config_dir().join("hidhide-backup.txt")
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

/// Restauración forzada y con reintentos (botón «Restaurar mi mando», bandeja). Devuelve
/// `Ok(true)` si había una copia y se aplicó, `Ok(false)` si no había nada que restaurar
/// (HidHide ya está como lo dejó el usuario). Reutiliza `restore`; solo añade los reintentos,
/// porque HidHide puede estar ocupado un instante justo después de soltar la emulación.
pub fn restore_forced(attempts: u32, pause: std::time::Duration) -> io::Result<bool> {
    if !has_pending_backup() { return Ok(false); }
    let mut last = io::Error::other("sin intentos");
    for i in 0..attempts.max(1) {
        if i > 0 { std::thread::sleep(pause); }
        match restore() {
            Ok(()) => return Ok(true),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Contenido de una copia de seguridad completa.
#[derive(Debug, PartialEq)]
struct Backup { whitelist: Vec<String>, blacklist: Vec<String>, active: bool, inverse: bool }

/// `None` = copia incompleta (sin la marca final).
fn parse_backup(text: &str) -> Option<Backup> {
    if !text.lines().any(|l| l == "END") { return None; }
    let mut bk = Backup { whitelist: vec![], blacklist: vec![], active: true, inverse: false };
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("active=") { bk.active = v == "true"; }
        else if let Some(v) = line.strip_prefix("inverse=") { bk.inverse = v == "true"; }
        else if let Some(v) = line.strip_prefix("W ") { bk.whitelist.push(v.to_string()); }
        else if let Some(v) = line.strip_prefix("B ") { bk.blacklist.push(v.to_string()); }
    }
    Some(bk)
}

fn restore_with(hh: &HidHide) -> io::Result<()> {
    let p = backup_path();
    let text = match fs::read_to_string(&p) { Ok(t) => t, Err(_) => return Ok(()) };
    // Sin la marca final la copia está incompleta; como se escribe ANTES de tocar HidHide,
    // en ese caso HidHide sigue intacto y basta con descartarla.
    let Some(bk) = parse_backup(&text) else { return fs::remove_file(p) };
    hh.set_whitelist(&bk.whitelist)?;
    hh.set_blacklist(&bk.blacklist)?;
    hh.set_whitelist_inverse(bk.inverse)?;
    hh.set_active(bk.active)?;
    fs::remove_file(p)
}

/// Mientras exista, el dispositivo está oculto. Al soltarla (Drop) se restauran las listas.
pub struct HideGuard(HidHide);

impl Hider for HideGuard {
    fn hide(instance_id: &str) -> io::Result<Self> { Self::hide_all(&[instance_id.to_string()]) }

    fn hide_all(instance_ids: &[String]) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        let nt = hidhide::to_nt_path(&exe.to_string_lossy()).ok_or_else(|| io::Error::other("no se pudo convertir la ruta del ejecutable"))?;
        let hh = HidHide::open()?;
        save_backup(&hh)?;
        let guard = HideGuard(hh); // desde aquí Drop restaura aunque algo falle
        let hh = &guard.0;
        let mut bl = hh.blacklist()?;
        for instance_id in instance_ids {
            if !bl.iter().any(|x| x.eq_ignore_ascii_case(instance_id)) { bl.push(instance_id.clone()); }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copia_completa_se_interpreta() {
        let t = "active=false\ninverse=true\nW \\Device\\A\nW \\Device\\B\nB HID\\X\nEND\n";
        let b = parse_backup(t).unwrap();
        assert_eq!(b, Backup { whitelist: vec!["\\Device\\A".into(), "\\Device\\B".into()], blacklist: vec!["HID\\X".into()], active: false, inverse: true });
    }

    #[test]
    fn copia_vacia_pero_completa_es_valida() {
        // listas vacías son legítimas (el usuario no tenía nada): restaurar = dejarlas vacías
        let b = parse_backup("active=true\ninverse=false\nEND\n").unwrap();
        assert!(b.whitelist.is_empty() && b.blacklist.is_empty() && b.active && !b.inverse);
    }

    #[test]
    fn copia_incompleta_se_detecta() {
        assert!(parse_backup("active=true\ninverse=false\nW \\Device\\A\n").is_none());
        assert!(parse_backup("").is_none());
    }
}
