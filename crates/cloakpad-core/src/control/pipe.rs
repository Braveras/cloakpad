//! Named-pipe transport of the control channel (Windows only; other systems get a stub that reports "unsupported").
//!
//! Hardening, in short:
//! * explicit security descriptor `D:P(A;;GA;;;<current user SID>)`: protected DACL (nothing inherited), only the
//!   current user. The default DACL of a pipe grants read access to Everyone, which is NOT acceptable here;
//! * `PIPE_REJECT_REMOTE_CLIENTS`: no access over SMB;
//! * `FILE_FLAG_FIRST_PIPE_INSTANCE`: if somebody already owns the name, we refuse to start instead of sharing it;
//! * the client connects with `SECURITY_IDENTIFICATION` (the server can not impersonate it) and, when Windows lets
//!   it, checks that the server process belongs to the same user.
use super::Backend;
use serde_json::Value;
use std::{io, sync::Arc, time::Duration};

/// Why a request to a running instance failed.
#[derive(Debug, Clone, PartialEq)]
pub enum CallError {
    /// Nobody is listening (Cloakpad is not running, or local control is off).
    Unavailable(String),
    /// The pipe exists but this user may not open it.
    AccessDenied(String),
    /// The pipe is served by a process of another user.
    Untrusted(String),
    Timeout,
    Io(String),
    /// The instance answered with an error.
    Remote { code: String, message: String },
}

impl CallError {
    pub fn message(&self) -> String {
        match self {
            Self::Unavailable(m) | Self::AccessDenied(m) | Self::Untrusted(m) | Self::Io(m) => m.clone(),
            Self::Timeout => "timed out waiting for Cloakpad".into(),
            Self::Remote { message, .. } => message.clone(),
        }
    }
}

#[cfg(windows)]
pub use win::*;
#[cfg(not(windows))]
pub use other::*;

#[cfg(not(windows))]
mod other {
    use super::*;

    /// Not available on this platform.
    pub struct ControlServer;

    impl ControlServer {
        pub fn start(_name: &str, _backend: Arc<dyn Backend>) -> io::Result<Self> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "the local control channel is only available on Windows"))
        }
        pub fn stop(&mut self) {}
    }

    pub fn request(_name: &str, _cmd: &str, _args: Value, _timeout: Duration) -> Result<Value, CallError> {
        Err(CallError::Unavailable("the local control channel is only available on Windows".into()))
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::{applog, control::{read_message, serve, Message, IDLE_TIMEOUT_SECS, MAX_CONNECTIONS}};
    use serde_json::json;
    use std::{
        ffi::c_void,
        fs::{File, OpenOptions},
        io::{BufReader, Read, Write},
        os::windows::{fs::OpenOptionsExt, io::{AsRawHandle, FromRawHandle}},
        ptr::null_mut,
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        thread::JoinHandle,
        time::Instant,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE},
        Security::{
            Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW},
            GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        },
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::{
            Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PeekNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT},
            Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };

    const SDDL_REVISION_1: u32 = 1;
    const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    /// Largest response the client accepts.
    const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

    unsafe fn pwstr_to_string(p: *const u16) -> String {
        let mut n = 0;
        while *p.add(n) != 0 { n += 1; }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    fn token_user_sid(token: HANDLE) -> Option<String> {
        unsafe {
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
            if len == 0 { return None; }
            let mut buf = vec![0u64; (len as usize).div_ceil(8)]; // 8-byte aligned for TOKEN_USER
            if GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut c_void, len, &mut len) == 0 { return None; }
            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut p: *mut u16 = null_mut();
            if ConvertSidToStringSidW(tu.User.Sid, &mut p) == 0 { return None; }
            let s = pwstr_to_string(p);
            LocalFree(p as *mut c_void);
            Some(s)
        }
    }

    /// SID (`S-1-5-21-…`) of the user running this process.
    pub fn current_user_sid() -> Option<String> {
        unsafe {
            let mut tok: HANDLE = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 { return None; }
            let s = token_user_sid(tok);
            CloseHandle(tok);
            s
        }
    }

    /// The SDDL of the pipe: protected DACL with a single ACE for the current user.
    pub fn pipe_sddl(sid: &str) -> String { format!("D:P(A;;GA;;;{sid})") }

    /// Owns the self-relative security descriptor (allocated by Windows) for the lifetime of the server.
    struct Sd(*mut c_void);
    unsafe impl Send for Sd {}
    unsafe impl Sync for Sd {}
    impl Drop for Sd { fn drop(&mut self) { unsafe { LocalFree(self.0) }; } }

    impl Sd {
        fn for_current_user() -> io::Result<Self> {
            let sid = current_user_sid().ok_or_else(|| io::Error::other("cannot determine the current user SID"))?;
            let sddl = wide(&pipe_sddl(&sid));
            let mut psd: *mut c_void = null_mut();
            if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut psd, null_mut()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(psd))
        }
        fn attrs(&self) -> SECURITY_ATTRIBUTES {
            SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0, bInheritHandle: 0 }
        }
    }

    fn create_instance(name: &[u16], sd: &Sd, first: bool) -> io::Result<File> {
        let sa = sd.attrs();
        let mut open = PIPE_ACCESS_DUPLEX;
        if first { open |= FILE_FLAG_FIRST_PIPE_INSTANCE; }
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(), open,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES, 64 * 1024, 64 * 1024, 0, &sa,
            )
        };
        if h == INVALID_HANDLE_VALUE {
            let e = io::Error::last_os_error();
            return Err(if first && matches!(e.raw_os_error(), Some(c) if c as u32 == ERROR_ACCESS_DENIED || c as u32 == ERROR_PIPE_BUSY) {
                io::Error::new(io::ErrorKind::AlreadyExists, "the control pipe name is already in use (another Cloakpad instance or another program)")
            } else { e });
        }
        Ok(unsafe { File::from_raw_handle(h as _) })
    }

    /// `Read` over a pipe handle that never blocks for long: it polls `PeekNamedPipe`, so it can notice a stop
    /// request, an idle timeout or a deadline. EOF (`Ok(0)`) = peer closed, stop requested or idle.
    struct PipeIo {
        file: File,
        stop: Option<Arc<AtomicBool>>,
        idle: Option<Duration>,
        deadline: Option<Instant>,
        last: Instant,
    }

    impl Read for PipeIo {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            loop {
                let mut avail = 0u32;
                let ok = unsafe { PeekNamedPipe(self.file.as_raw_handle() as HANDLE, null_mut(), 0, null_mut(), &mut avail, null_mut()) };
                if ok == 0 {
                    let code = unsafe { GetLastError() };
                    return if code == ERROR_BROKEN_PIPE { Ok(0) } else { Err(io::Error::from_raw_os_error(code as i32)) };
                }
                if avail > 0 { return self.file.read(buf); }
                if self.stop.as_ref().is_some_and(|s| s.load(Ordering::SeqCst)) { return Ok(0); }
                if self.idle.is_some_and(|d| self.last.elapsed() >= d) { return Ok(0); }
                if self.deadline.is_some_and(|d| Instant::now() >= d) { return Err(io::Error::new(io::ErrorKind::TimedOut, "timeout")); }
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }

    /// A running control server. Dropping it (or `stop`) closes the pipe.
    pub struct ControlServer {
        stop: Arc<AtomicBool>,
        name: String,
        thread: Option<JoinHandle<()>>,
    }

    impl ControlServer {
        /// Creates the pipe (failing if the name is taken) and serves it on background threads.
        pub fn start(name: &str, backend: Arc<dyn Backend>) -> io::Result<Self> {
            let sd = Arc::new(Sd::for_current_user()?);
            let wname = wide(name);
            let first = create_instance(&wname, &sd, true)?;
            let stop = Arc::new(AtomicBool::new(false));
            let (s2, active) = (stop.clone(), Arc::new(AtomicUsize::new(0)));
            let thread = std::thread::Builder::new().name("cloakpad-control".into()).spawn(move || accept_loop(wname, sd, first, s2, backend, active))?;
            applog::info(format!("Control channel listening on {name} (current user only)."));
            Ok(Self { stop, name: name.to_string(), thread: Some(thread) })
        }

        pub fn stop(&mut self) {
            if let Some(t) = self.thread.take() {
                self.stop.store(true, Ordering::SeqCst);
                // wake the blocking ConnectNamedPipe with a throw-away connection
                let _ = OpenOptions::new().read(true).write(true).open(&self.name);
                let _ = t.join();
                applog::info("Control channel closed.");
            }
        }
    }

    impl Drop for ControlServer {
        fn drop(&mut self) { self.stop(); }
    }

    fn accept_loop(name: Vec<u16>, sd: Arc<Sd>, first: File, stop: Arc<AtomicBool>, backend: Arc<dyn Backend>, active: Arc<AtomicUsize>) {
        let mut inst = first;
        while !stop.load(Ordering::SeqCst) {
            let ok = unsafe { ConnectNamedPipe(inst.as_raw_handle() as HANDLE, null_mut()) };
            if stop.load(Ordering::SeqCst) { break; }
            if ok == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
                applog::warn(format!("Control channel: ConnectNamedPipe failed ({})", io::Error::last_os_error()));
                std::thread::sleep(Duration::from_millis(200));
                match create_instance(&name, &sd, false) { Ok(f) => inst = f, Err(_) => {} }
                continue;
            }
            // `inst` now holds a connected client: hand it over and prepare the next listening instance
            let conn = loop {
                match create_instance(&name, &sd, false) {
                    Ok(next) => break std::mem::replace(&mut inst, next),
                    Err(e) => {
                        if stop.load(Ordering::SeqCst) { return; }
                        applog::error(format!("Control channel: cannot create a pipe instance: {e}"));
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
            };
            let (b, s, a) = (backend.clone(), stop.clone(), active.clone());
            let _ = std::thread::Builder::new().name("cloakpad-control-conn".into()).spawn(move || connection(conn, b, s, a));
        }
    }

    fn connection(file: File, backend: Arc<dyn Backend>, stop: Arc<AtomicBool>, active: Arc<AtomicUsize>) {
        struct Count(Arc<AtomicUsize>);
        impl Drop for Count { fn drop(&mut self) { self.0.fetch_sub(1, Ordering::SeqCst); } }
        let n = active.fetch_add(1, Ordering::SeqCst) + 1;
        let _count = Count(active);
        let Ok(mut w) = file.try_clone() else { return };
        if n > MAX_CONNECTIONS {
            applog::warn("Control channel: connection refused (too many clients).");
            let _ = writeln!(w, r#"{{"id":null,"ok":false,"error":{{"code":"busy","message":"too many simultaneous connections"}}}}"#);
            return;
        }
        let r = BufReader::new(PipeIo { file, stop: Some(stop), idle: Some(Duration::from_secs(IDLE_TIMEOUT_SECS)), deadline: None, last: Instant::now() });
        let _ = serve(&*backend, r, &mut w);
    }

    // ───────────────────────── client ─────────────────────────

    fn connect(name: &str, deadline: Instant) -> Result<File, CallError> {
        loop {
            let r = OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).open(name);
            match r {
                Ok(f) => return Ok(f),
                Err(e) => match e.raw_os_error().map(|c| c as u32) {
                    Some(ERROR_FILE_NOT_FOUND) => return Err(CallError::Unavailable(
                        "no Cloakpad instance with local control found (start `cloakpad-cli daemon`, or turn on \"Allow local control\" in Cloakpad > Settings > Expert)".into())),
                    Some(ERROR_ACCESS_DENIED) => return Err(CallError::AccessDenied("access to the Cloakpad control pipe was denied (it belongs to another user)".into())),
                    Some(ERROR_PIPE_BUSY) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(30)),
                    Some(ERROR_PIPE_BUSY) => return Err(CallError::Timeout),
                    _ => return Err(CallError::Io(e.to_string())),
                },
            }
        }
    }

    /// Refuses a server that provably runs as another user. If Windows does not let us look (for example an
    /// elevated server seen from a normal process), the DACL on the pipe is what protects us.
    fn verify_server(file: &File) -> Result<(), CallError> {
        let mut pid = 0u32;
        if unsafe { GetNamedPipeServerProcessId(file.as_raw_handle() as HANDLE, &mut pid) } == 0 { return Ok(()); }
        let Some(mine) = current_user_sid() else { return Ok(()) };
        unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if p.is_null() { return Ok(()); }
            let mut tok: HANDLE = null_mut();
            let theirs = if OpenProcessToken(p, TOKEN_QUERY, &mut tok) != 0 { let s = token_user_sid(tok); CloseHandle(tok); s } else { None };
            CloseHandle(p);
            match theirs {
                Some(t) if t != mine => Err(CallError::Untrusted("the control pipe is served by a process of another user; refusing to talk to it".into())),
                _ => Ok(()),
            }
        }
    }

    /// Sends one command to the running instance listening on `name` and returns its `result`.
    pub fn request(name: &str, cmd: &str, args: Value, timeout: Duration) -> Result<Value, CallError> {
        let deadline = Instant::now() + timeout;
        let file = connect(name, deadline)?;
        verify_server(&file)?;
        let line = json!({ "id": 1, "cmd": cmd, "args": args }).to_string();
        let mut w = file.try_clone().map_err(|e| CallError::Io(e.to_string()))?;
        w.write_all(line.as_bytes()).and_then(|_| w.write_all(b"\n")).and_then(|_| w.flush()).map_err(|e| CallError::Io(e.to_string()))?;
        let mut r = BufReader::new(PipeIo { file, stop: None, idle: None, deadline: Some(deadline), last: Instant::now() });
        let text = match read_message(&mut r, MAX_RESPONSE_BYTES) {
            Ok(Message::Line(l)) => l,
            Ok(Message::TooLarge) => return Err(CallError::Io("response too large".into())),
            Ok(Message::Eof) => return Err(CallError::Io("Cloakpad closed the connection without answering".into())),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => return Err(CallError::Timeout),
            Err(e) => return Err(CallError::Io(e.to_string())),
        };
        let v: Value = serde_json::from_str(&text).map_err(|e| CallError::Io(format!("invalid response: {e}")))?;
        if v.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(v.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let e = v.get("error");
            let s = |k: &str| e.and_then(|e| e.get(k)).and_then(Value::as_str).unwrap_or("").to_string();
            Err(CallError::Remote { code: s("code"), message: s("message") })
        }
    }

    /// DACL of an open pipe handle as SDDL (used by the security test).
    #[cfg(test)]
    pub(crate) fn dacl_sddl(file: &File) -> io::Result<String> {
        use windows_sys::Win32::Security::{Authorization::{ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT}, DACL_SECURITY_INFORMATION};
        unsafe {
            let mut psd: *mut c_void = null_mut();
            let r = GetSecurityInfo(file.as_raw_handle() as HANDLE, SE_KERNEL_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), null_mut(), null_mut(), &mut psd);
            if r != 0 { return Err(io::Error::from_raw_os_error(r as i32)); }
            let mut p: *mut u16 = null_mut();
            let ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(psd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut p, null_mut());
            let res = if ok == 0 { Err(io::Error::last_os_error()) } else { let s = pwstr_to_string(p); LocalFree(p as *mut c_void); Ok(s) };
            LocalFree(psd);
            res
        }
    }

}
