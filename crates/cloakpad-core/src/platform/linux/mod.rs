//! Linux backend: evdev `EVIOCGRAB` (hiding), uinput (virtual controller), `/proc` (processes),
//! autostart `.desktop`, `flock` (single instance), `xdg-open` (launching).
//!
//! The pure submodules (`abi`, `mapping`, `ids`, `procinfo`, `desktop`, `udev`) compile on all
//! systems so they can be tested; the rest (`backend`) only on Linux, because it uses `libc`.
pub mod abi;
pub mod desktop;
pub mod ids;
pub mod mapping;
pub mod procinfo;
pub mod udev;

#[cfg(target_os = "linux")]
pub mod backend;
#[cfg(target_os = "linux")]
mod hide;
#[cfg(target_os = "linux")]
mod sys;
#[cfg(target_os = "linux")]
mod system;
#[cfg(target_os = "linux")]
mod virtual_pad;
