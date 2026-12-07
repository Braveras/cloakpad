//! Pequeños envoltorios seguros sobre `libc` (ioctl y apertura de dispositivos).
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::RawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// `ioctl(fd, req, arg)` con un entero como argumento.
pub fn ioctl_int(fd: RawFd, req: u32, arg: libc::c_int) -> io::Result<()> {
    // SAFETY: `fd` es un descriptor abierto y el argumento es un entero por valor (no hay punteros).
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Abre un dispositivo en no bloqueante y con `O_CLOEXEC` (que no lo hereden los procesos hijos).
pub fn open(path: &Path, read: bool, write: bool) -> io::Result<File> {
    OpenOptions::new().read(read).write(write).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path)
}

pub fn is_busy(e: &io::Error) -> bool { e.raw_os_error() == Some(libc::EBUSY) }

/// Variable de entorno no vacía.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}
