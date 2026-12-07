//! Inicio con Windows: valor en HKCU\...\Run (no requiere administrador).
//! Se arranca con `--minimized` para que viva en la bandeja.

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "Cloakpad";

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// Línea de comando que se registra: ruta del exe entre comillas + `--minimized`.
pub fn command_line(exe: &str) -> String { format!("\"{exe}\" --minimized") }

#[cfg(windows)]
pub fn is_enabled() -> bool {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ};
    unsafe {
        let mut h: windows_sys::Win32::System::Registry::HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), 0, KEY_READ, &mut h) != 0 { return false; }
        let r = RegQueryValueExW(h, wide(NAME).as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        RegCloseKey(h);
        r == 0
    }
}

#[cfg(windows)]
pub fn set_enabled(on: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
    };
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    unsafe {
        let mut h: windows_sys::Win32::System::Registry::HKEY = std::ptr::null_mut();
        let r = RegOpenKeyExW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), 0, KEY_SET_VALUE, &mut h);
        if r != 0 { return Err(format!("no se pudo abrir el registro (error {r})")); }
        let r = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let v = wide(&command_line(&exe.to_string_lossy()));
            RegSetValueExW(h, wide(NAME).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32)
        } else {
            match RegDeleteValueW(h, wide(NAME).as_ptr()) { ERROR_FILE_NOT_FOUND => 0, r => r }
        };
        RegCloseKey(h);
        if r == 0 { Ok(()) } else { Err(format!("error de registro {r}")) }
    }
}

#[cfg(not(windows))]
pub fn is_enabled() -> bool { false }
#[cfg(not(windows))]
pub fn set_enabled(_: bool) -> Result<(), String> { Err("solo Windows".into()) }

#[cfg(test)]
mod tests {
    #[test]
    fn linea_de_comando_con_comillas() {
        assert_eq!(super::command_line("C:/Program Files/x/cloakpad.exe"), "\"C:/Program Files/x/cloakpad.exe\" --minimized");
    }
}
