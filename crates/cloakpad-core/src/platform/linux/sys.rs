//! Small safe wrappers over `libc` (ioctl and device opening).
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::RawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// `ioctl(fd, req, arg)` with an integer as the argument.
pub fn ioctl_int(fd: RawFd, req: u32, arg: libc::c_int) -> io::Result<()> {
    // SAFETY: `fd` is an open descriptor and the argument is an integer by value (no pointers).
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Opens a device non-blocking and with `O_CLOEXEC` (so child processes do not inherit it).
pub fn open(path: &Path, read: bool, write: bool) -> io::Result<File> {
    OpenOptions::new().read(read).write(write).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path)
}

pub fn is_busy(e: &io::Error) -> bool { e.raw_os_error() == Some(libc::EBUSY) }

/// Non-empty environment variable.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}
