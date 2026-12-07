//! Procesos en marcha: para detectar juegos (perfiles) y para ofrecer una lista al usuario.
use std::collections::{BTreeMap, HashSet};

/// Nombres de ejecutable (en minúsculas) de todos los procesos en marcha.
#[cfg(windows)]
pub fn running_exes() -> HashSet<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = HashSet::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return out; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.insert(String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase());
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn running_exes() -> HashSet<String> { HashSet::new() }

/// Procesos del sistema con ventana que nunca son un juego: se ocultan de la lista de perfiles.
const SYSTEM_NOISE: &[&str] = &[
    "applicationframehost.exe", "textinputhost.exe", "openwith.exe", "systemsettings.exe", "explorer.exe",
    "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "lockapp.exe", "widgets.exe",
    "taskmgr.exe", "windowsterminal.exe", "cmd.exe", "powershell.exe", "conhost.exe",
];

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Ejecutable en minúsculas ("eldenring.exe").
    pub exe: String,
    /// Título de una de sus ventanas (para que el usuario lo reconozca).
    pub title: String,
}

/// Aplicaciones con ventana visible (lo que el usuario "ve abierto"), sin repetidos y sin el propio Cloakpad.
#[cfg(windows)]
pub fn visible_apps() -> Vec<App> {
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, MAX_PATH};
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
        GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
    };

    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let map = &mut *(lp as *mut BTreeMap<String, String>);
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() { return 1; }
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW != 0 { return 1; }
        let tl = GetWindowTextLengthW(hwnd);
        if tl <= 0 { return 1; }
        let mut tbuf = vec![0u16; tl as usize + 1];
        let n = GetWindowTextW(hwnd, tbuf.as_mut_ptr(), tbuf.len() as i32);
        if n <= 0 { return 1; }
        let title = String::from_utf16_lossy(&tbuf[..n as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 { return 1; }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return 1; } // procesos elevados/protegidos: no se pueden leer, se omiten
        let mut buf = [0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 { return 1; }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        if let Some(name) = crate::settings::normalize_exe(&path) {
            map.entry(name).or_insert(title);
        }
        1
    }

    let mut map: BTreeMap<String, String> = BTreeMap::new();
    unsafe { EnumWindows(Some(cb), &mut map as *mut _ as LPARAM); }
    let me = std::env::current_exe().ok().and_then(|p| crate::settings::normalize_exe(&p.to_string_lossy()));
    map.into_iter()
        .filter(|(exe, _)| Some(exe) != me.as_ref() && !SYSTEM_NOISE.contains(&exe.as_str()))
        .map(|(exe, title)| App { exe, title })
        .collect()
}

#[cfg(not(windows))]
pub fn visible_apps() -> Vec<App> { Vec::new() }
