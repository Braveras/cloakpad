//! Núcleo de Cloakpad: lectura de cualquier mando, ocultación del físico y emulación de un mando virtual.
//! Lo que depende del sistema operativo está en [`platform`] (Windows: HidHide + ViGEmBus; Linux: evdev + uinput).
pub mod autostart;
pub mod cloak;
pub mod devices;
pub mod diag;
pub mod dualshock;
pub mod engine;
pub mod generic;
pub mod gyro;
pub mod gyrotest;
pub mod install;
pub mod launch;
pub mod library;
pub mod lock;
pub mod settings;
pub mod output;
pub mod pad;
pub mod platform;
pub mod procs;
pub mod rumble;
pub mod policy;
pub mod switch;
pub mod tuning;
