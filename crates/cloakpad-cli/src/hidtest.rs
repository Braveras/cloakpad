//! Prueba de ocultación con copia de seguridad y restauración de las listas de HidHide.
use crate::{hidhide::{self, HidHide}, switch};
use hidapi::HidApi;
use std::{fs, path::PathBuf, process::Command, time::Duration};

fn backup_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("cloakpad").join("hidhide-backup.txt")
}

fn save_backup(hh: &HidHide) -> std::io::Result<()> {
    let p = backup_path();
    if p.exists() {
        return Err(std::io::Error::other("ya existe una copia de seguridad sin restaurar: ejecuta hh-restore primero"));
    }
    fs::create_dir_all(p.parent().unwrap())?;
    let mut s = format!("active={}\n", hh.is_active()?);
    for w in hh.whitelist()? { s.push_str(&format!("W {w}\n")); }
    for b in hh.blacklist()? { s.push_str(&format!("B {b}\n")); }
    fs::write(p, s)
}

pub fn restore() -> std::io::Result<()> {
    restore_with(&HidHide::open()?)
}

pub fn restore_with(hh: &HidHide) -> std::io::Result<()> {
    let p = backup_path();
    let text = match fs::read_to_string(&p) {
        Ok(t) => t,
        Err(_) => { println!("No hay copia de seguridad: nada que restaurar."); return Ok(()); }
    };
    let (mut w, mut b, mut active) = (vec![], vec![], true);
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("active=") { active = v == "true"; }
        else if let Some(v) = line.strip_prefix("W ") { w.push(v.to_string()); }
        else if let Some(v) = line.strip_prefix("B ") { b.push(v.to_string()); }
    }
    hh.set_whitelist(&w)?;
    hh.set_blacklist(&b)?;
    hh.set_active(active)?;
    fs::remove_file(p)?;
    println!("Listas de HidHide restauradas ({} permitidas, {} ocultas, activo={active}).", w.len(), b.len());
    Ok(())
}

/// Restaura al salir del ámbito, incluso con pánico.
pub struct HideGuard(HidHide);

impl HideGuard {
    /// Guarda backup, añade `instance_id` a la blacklist y este exe a la whitelist, y activa el cloak.
    pub fn hide(instance_id: &str) -> std::io::Result<Self> {
        let exe = std::env::current_exe()?;
        let nt = hidhide::to_nt_path(&exe.to_string_lossy()).ok_or_else(|| std::io::Error::other("ruta NT"))?;
        let hh = HidHide::open()?;
        save_backup(&hh)?;
        let guard = HideGuard(hh); // a partir de aquí, Drop restaura aunque algo falle
        let hh = &guard.0;
        let mut bl = hh.blacklist()?;
        if !bl.iter().any(|x| x.eq_ignore_ascii_case(instance_id)) { bl.push(instance_id.to_string()); }
        let mut wl = hh.whitelist()?;
        if !wl.iter().any(|x| x.eq_ignore_ascii_case(&nt)) { wl.push(nt); }
        hh.set_blacklist(&bl)?;
        hh.set_whitelist(&wl)?;
        hh.set_active(true)?;
        Ok(guard)
    }
}

impl Drop for HideGuard {
    fn drop(&mut self) {
        if let Err(e) = restore_with(&self.0) { eprintln!("ERROR restaurando: {e}. Ejecuta: cloakpad-cli hh-restore"); }
    }
}

struct RestoreGuard(HidHide);
impl Drop for RestoreGuard {
    fn drop(&mut self) {
        if let Err(e) = restore_with(&self.0) { eprintln!("ERROR restaurando: {e}. Ejecuta: cloakpad-cli hh-restore"); }
    }
}

pub fn pad_visible(api: &mut HidApi) -> bool {
    let _ = api.refresh_devices();
    api.device_list().any(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID)
}

pub fn run(secs: u64) {
    let mut api = HidApi::new().unwrap();
    let info = api.device_list().find(|d| d.vendor_id() == switch::VID && d.product_id() == switch::PID).expect("Pro Controller no encontrado (¿USB?)");
    let id = hidhide::instance_id_from_hid_path(&info.path().to_string_lossy()).expect("ruta HID inesperada");
    let exe = std::env::current_exe().unwrap();
    let nt = hidhide::to_nt_path(&exe.to_string_lossy()).expect("no se pudo convertir la ruta del exe a NT");
    println!("Instancia a ocultar: {id}\nEjecutable permitido: {nt}");

    let hh = HidHide::open().expect("no se pudo abrir HidHide");
    save_backup(&hh).expect("copia de seguridad");
    println!("Copia de seguridad guardada en {}", backup_path().display());
    let guard = RestoreGuard(hh);
    let hh = &guard.0;

    let mut bl = hh.blacklist().unwrap();
    if !bl.iter().any(|x| x.eq_ignore_ascii_case(&id)) { bl.push(id); }
    let mut wl = hh.whitelist().unwrap();
    if !wl.iter().any(|x| x.eq_ignore_ascii_case(&nt)) { wl.push(nt); }
    hh.set_blacklist(&bl).expect("set_blacklist");
    hh.set_whitelist(&wl).expect("set_whitelist");
    hh.set_active(true).expect("set_active");

    println!("Visible para Cloakpad (permitido): {}", pad_visible(&mut api));

    // Copia del ejecutable con otro nombre: NO está en la whitelist, no debería ver el mando.
    let other = std::env::temp_dir().join("cloakpad-sin-permiso.exe");
    fs::copy(&exe, &other).expect("copiar exe");
    let out = Command::new(&other).arg("visible").output().expect("lanzar copia");
    println!("Visible para un programa NO permitido: {}", String::from_utf8_lossy(&out.stdout).trim());
    let _ = fs::remove_file(&other);

    println!("\nOculto durante {secs}s. Abre joy.cpl (Win+R) y mira si el Pro Controller aparece.");
    std::thread::sleep(Duration::from_secs(secs));
}
