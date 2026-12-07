//! Backend Windows: instancia única con un mutex nombrado del sistema (ver `crate::lock`).
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, TRUE, BOOL, HWND};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

pub struct InstanceLock(HANDLE);

// El handle es un identificador del sistema; se puede mover entre hilos.
unsafe impl Send for InstanceLock {}
unsafe impl Sync for InstanceLock {}

impl InstanceLock {
    /// `None` si ya hay otra instancia en ejecución.
    pub fn acquire() -> Option<Self> {
        let bs = '\u{5c}';
        let name: Vec<u16> = format!("Local{bs}CloakpadSingleInstance").encode_utf16().chain([0]).collect();
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if h.is_null() { return None; }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(h) };
            return None;
        }
        let p = crate::lock::pid_file();
        if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(p, std::process::id().to_string());
        Some(Self(h))
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        crate::lock::clear_pid_file();
        unsafe { CloseHandle(self.0) };
    }
}

struct Find { pid: u32, title: &'static str, found: Option<HWND> }

unsafe extern "system" fn enum_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    let f = &mut *(lp as *mut Find);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != f.pid { return TRUE; }
    let mut buf = [0u16; 128];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == f.title {
        f.found = Some(hwnd);
        return 0; // detener
    }
    TRUE
}

/// Trae al frente la ventana de la instancia que ya está abierta (aunque esté oculta en la bandeja).
/// Se busca por PID para no confundirla con otras ventanas llamadas igual (p. ej. una carpeta).
pub fn focus_primary() -> bool {
    let Ok(text) = std::fs::read_to_string(crate::lock::pid_file()) else { return false };
    let Ok(pid) = text.trim().parse::<u32>() else { return false };
    let mut f = Find { pid, title: "Cloakpad", found: None };
    unsafe { EnumWindows(Some(enum_cb), &mut f as *mut Find as LPARAM) };
    match f.found {
        Some(h) => unsafe { ShowWindow(h, SW_SHOW); ShowWindow(h, SW_RESTORE); SetForegroundWindow(h); true },
        None => false,
    }
}
