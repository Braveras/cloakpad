//! Windows backend: hiding the physical controller with HidHide: backup of the user's lists,
//! minimal modification (add the device and this executable) and exact restoration.
use super::hidhide::{self, HidHide};
use crate::platform::Hider;
use std::{fs, io, path::PathBuf};

pub fn backup_path() -> PathBuf {
    crate::platform::config_dir().join("hidhide-backup.txt")
}

/// Was a backup left unrestored (previous abrupt exit)?
pub fn has_pending_backup() -> bool {
    backup_path().exists()
}

fn save_backup(hh: &HidHide) -> io::Result<()> {
    let p = backup_path();
    if p.exists() {
        return Err(io::Error::other("there is an unrestored backup from a previous session"));
    }
    fs::create_dir_all(p.parent().unwrap())?;
    let mut s = format!("active={}\ninverse={}\n", hh.is_active()?, hh.is_whitelist_inverse()?);
    for w in hh.whitelist()? { s.push_str(&format!("W {w}\n")); }
    for b in hh.blacklist()? { s.push_str(&format!("B {b}\n")); }
    s.push_str("END\n");
    // Atomic: a half-written file would be mistaken for a valid backup and would empty the lists.
    let tmp = p.with_extension("txt.tmp");
    fs::write(&tmp, s)?;
    fs::rename(tmp, p)
}

/// Restores the lists from the backup (opens HidHide on its own). Does nothing if there is no backup.
pub fn restore() -> io::Result<()> {
    if !has_pending_backup() { return Ok(()); }
    restore_with(&HidHide::open()?)
}

/// Forced restore with retries ("Restore my controller" button, tray). Returns
/// `Ok(true)` if there was a backup and it was applied, `Ok(false)` if there was nothing to restore
/// (HidHide is already as the user left it). Reuses `restore`; it only adds the retries,
/// because HidHide may be busy for a moment right after the emulation is dropped.
pub fn restore_forced(attempts: u32, pause: std::time::Duration) -> io::Result<bool> {
    if !has_pending_backup() { return Ok(false); }
    let mut last = io::Error::other("no attempts");
    for i in 0..attempts.max(1) {
        if i > 0 { std::thread::sleep(pause); }
        match restore() {
            Ok(()) => return Ok(true),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Contents of a complete backup.
#[derive(Debug, PartialEq)]
struct Backup { whitelist: Vec<String>, blacklist: Vec<String>, active: bool, inverse: bool }

/// `None` = incomplete backup (missing the final marker).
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
    // Without the final marker the backup is incomplete; since it is written BEFORE touching HidHide,
    // in that case HidHide is still intact and it is enough to discard it.
    let Some(bk) = parse_backup(&text) else { return fs::remove_file(p) };
    hh.set_whitelist(&bk.whitelist)?;
    hh.set_blacklist(&bk.blacklist)?;
    hh.set_whitelist_inverse(bk.inverse)?;
    hh.set_active(bk.active)?;
    fs::remove_file(p)
}

/// While it exists, the device is hidden. Dropping it (Drop) restores the lists.
pub struct HideGuard(HidHide);

impl Hider for HideGuard {
    fn hide(instance_id: &str) -> io::Result<Self> { Self::hide_all(&[instance_id.to_string()]) }

    fn hide_all(instance_ids: &[String]) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        let nt = hidhide::to_nt_path(&exe.to_string_lossy()).ok_or_else(|| io::Error::other("could not convert the executable path"))?;
        let hh = HidHide::open()?;
        save_backup(&hh)?;
        let guard = HideGuard(hh); // from here on Drop restores even if something fails
        let hh = &guard.0;
        let mut bl = hh.blacklist()?;
        for instance_id in instance_ids {
            if !bl.iter().any(|x| x.eq_ignore_ascii_case(instance_id)) { bl.push(instance_id.clone()); }
        }
        let mut wl = hh.whitelist()?;
        if !wl.iter().any(|x| x.eq_ignore_ascii_case(&nt)) { wl.push(nt); }
        hh.set_blacklist(&bl)?;
        hh.set_whitelist(&wl)?;
        // With the "inverse" whitelist the effect would be the opposite (the controller would stay visible).
        hh.set_whitelist_inverse(false)?;
        hh.set_active(true)?;
        Ok(guard)
    }
}

impl Drop for HideGuard {
    fn drop(&mut self) {
        if let Err(e) = restore_with(&self.0) {
            // The backup is still on disk: the engine retries the restore (engine.rs).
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
        // empty lists are legitimate (the user had nothing): restoring = leaving them empty
        let b = parse_backup("active=true\ninverse=false\nEND\n").unwrap();
        assert!(b.whitelist.is_empty() && b.blacklist.is_empty() && b.active && !b.inverse);
    }

    #[test]
    fn copia_incompleta_se_detecta() {
        assert!(parse_backup("active=true\ninverse=false\nW \\Device\\A\n").is_none());
        assert!(parse_backup("").is_none());
    }
}
