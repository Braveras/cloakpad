//! Backend Linux: evdev `EVIOCGRAB` (ocultar), uinput (mando virtual), `/proc` (procesos),
//! `.desktop` de autostart, `flock` (instancia única), `xdg-open` (lanzar).
//!
//! Los submódulos puros (`abi`, `mapping`, `ids`, `procinfo`, `desktop`, `udev`) se compilan en todos
//! los sistemas para poder probarlos; el resto (`backend`) solo en Linux, porque usa `libc`.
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
