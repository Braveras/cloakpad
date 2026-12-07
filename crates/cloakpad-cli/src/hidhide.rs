//! Control del driver HidHide (Nefarius, MIT) vía IOCTL sobre \.\HidHide.
//! Códigos según HidHide/Shared/HidHideIoctlContract.h.
use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;

const fn ctl(func: u32) -> u32 {
    // CTL_CODE(32769, func, METHOD_BUFFERED=0, FILE_READ_DATA=1)
    (32769 << 16) | (1 << 14) | (func << 2)
}
const GET_WHITELIST: u32 = ctl(2048);
const GET_BLACKLIST: u32 = ctl(2050);
const GET_ACTIVE: u32 = ctl(2052);
const GET_WLINVERSE: u32 = ctl(2054);
const ADD_SESSION_BLACKLIST: u32 = ctl(2056);
const CLR_SESSION_BLACKLIST: u32 = ctl(2057);

pub struct HidHide(HANDLE);

impl HidHide {
    pub fn open() -> io::Result<Self> {
        let bs = '\u{5c}';
        let name: Vec<u16> = format!("{bs}{bs}.{bs}HidHide").encode_utf16().chain([0]).collect();
        let h = unsafe {
            CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, null_mut(), OPEN_EXISTING, 0, null_mut())
        };
        if h == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Self(h)) }
    }

    fn ioctl(&self, code: u32, input: &[u8], out_cap: usize) -> io::Result<Vec<u8>> {
        let mut out = vec![0u8; out_cap];
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.0, code,
                if input.is_empty() { null_mut() } else { input.as_ptr() as *mut _ }, input.len() as u32,
                if out_cap == 0 { null_mut() } else { out.as_mut_ptr() as *mut _ }, out_cap as u32,
                &mut ret, null_mut(),
            )
        };
        if ok == 0 { return Err(io::Error::last_os_error()); }
        out.truncate(ret as usize);
        Ok(out)
    }

    fn get_bool(&self, code: u32) -> io::Result<bool> {
        Ok(self.ioctl(code, &[], 1)?.first().copied().unwrap_or(0) != 0)
    }

    /// Lee una lista MULTI_SZ: primero se pregunta el tamaño (salida vacía → tamaño requerido).
    fn get_list(&self, code: u32) -> io::Result<Vec<String>> {
        let mut ret = 0u32;
        unsafe { DeviceIoControl(self.0, code, null_mut(), 0, null_mut(), 0, &mut ret, null_mut()) };
        if ret == 0 { return Ok(vec![]); }
        let raw = self.ioctl(code, &[], ret as usize)?;
        let wide: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Ok(wide.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect())
    }

    pub fn is_active(&self) -> io::Result<bool> { self.get_bool(GET_ACTIVE) }
    pub fn is_whitelist_inverse(&self) -> io::Result<bool> { self.get_bool(GET_WLINVERSE) }
    pub fn whitelist(&self) -> io::Result<Vec<String>> { self.get_list(GET_WHITELIST) }
    pub fn blacklist(&self) -> io::Result<Vec<String>> { self.get_list(GET_BLACKLIST) }

    /// Oculta dispositivos solo mientras viva este proceso (no toca la configuración persistente).
    pub fn add_session_blacklist(&self, instance_ids: &[String]) -> io::Result<()> {
        let mut buf: Vec<u8> = Vec::new();
        for id in instance_ids {
            for u in id.encode_utf16().chain([0]) { buf.extend_from_slice(&u.to_le_bytes()); }
        }
        buf.extend_from_slice(&[0, 0]); // terminador doble
        self.ioctl(ADD_SESSION_BLACKLIST, &buf, 0).map(|_| ())
    }

    pub fn clear_session_blacklist(&self) -> io::Result<()> {
        self.ioctl(CLR_SESSION_BLACKLIST, &[], 0).map(|_| ())
    }
}

impl Drop for HidHide {
    fn drop(&mut self) { unsafe { CloseHandle(self.0) }; }
}

/// `\?\HID#VID_057E&PID_2009#8&35c399e5&0&0000#{guid}` → `HID\VID_057E&PID_2009\8&35C399E5&0&0000`
pub fn instance_id_from_hid_path(path: &str) -> Option<String> {
    let bs = '\u{5c}';
    let rest = path.strip_prefix(format!("{bs}{bs}?{bs}").as_str())?;
    let mut p = rest.split('#');
    let (a, b, c) = (p.next()?, p.next()?, p.next()?);
    Some([a, b, c].join("\u{5c}").to_uppercase())
}
