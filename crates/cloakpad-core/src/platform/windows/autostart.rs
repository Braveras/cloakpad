//! Windows backend: start with Windows. Value in HKCU\...\Run (does not require administrator).
//! It is started with `--minimized` so it lives in the tray.
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "Cloakpad";

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

pub fn autostart_is_enabled() -> bool {
    unsafe {
        let mut h: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), 0, KEY_READ, &mut h) != 0 { return false; }
        let r = RegQueryValueExW(h, wide(NAME).as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        RegCloseKey(h);
        r == 0
    }
}

pub fn autostart_set_enabled(on: bool) -> Result<(), String> {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    unsafe {
        let mut h: HKEY = std::ptr::null_mut();
        let r = RegOpenKeyExW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), 0, KEY_SET_VALUE, &mut h);
        if r != 0 { return Err(format!("no se pudo abrir el registro (error {r})")); }
        let r = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let v = wide(&crate::autostart::command_line(&exe.to_string_lossy()));
            RegSetValueExW(h, wide(NAME).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32)
        } else {
            match RegDeleteValueW(h, wide(NAME).as_ptr()) { ERROR_FILE_NOT_FOUND => 0, r => r }
        };
        RegCloseKey(h);
        if r == 0 { Ok(()) } else { Err(format!("error de registro {r}")) }
    }
}
