//! Capa de plataforma. TODO lo que depende del sistema operativo vive aquí; el motor
//! (`engine`) y la lógica pura (`policy`, `tuning`, `settings`, `pad`, parsers de mandos)
//! solo hablan con este módulo.
//!
//! Hay un backend por sistema, elegido en compilación:
//!
//! | Backend       | cfg                          | Ocultar mando         | Mando virtual |
//! |---------------|------------------------------|-----------------------|---------------|
//! | `windows`     | `windows`                    | HidHide (IOCTL)       | ViGEmBus      |
//! | `linux`       | `target_os = "linux"`        | evdev `EVIOCGRAB`     | uinput        |
//! | `unsupported` | cualquier otro (p. ej. macOS)| errores claros        | errores claros|
//!
//! Contrato que cumple cada backend (mismas firmas; lo comprueba el compilador):
//!
//! * [`Hider`] / [`HideGuard`]: ocultar el mando físico a los demás procesos; al soltar el guard se restaura.
//! * [`VirtualGamepad`] / [`VirtualPad`]: crear y actualizar el mando virtual (Xbox 360 / DualShock 4);
//!   opcionalmente `vibration()` entrega la vibración que piden los juegos.
//! * [`hider_ready`], [`virtual_check`]/[`virtual_ready`]: ¿están disponibles las dos piezas anteriores?
//! * [`has_pending_backup`], [`restore`], [`restore_forced`]: recuperar lo que un cierre brusco dejó sin restaurar.
//! * [`running_exes`], [`visible_apps`]: procesos para los perfiles por juego.
//! * [`autostart_is_enabled`], [`autostart_set_enabled`]: iniciar con la sesión (`crate::autostart` las envuelve).
//! * [`InstanceLock`], [`focus_primary`]: instancia única.
//! * [`open_url_unchecked`], [`open_game_controllers`]: abrir la web / la herramienta de prueba de mandos.
//! * [`mouse_supported`], [`mouse_move`]: ratón relativo para el giroscopio (solo Windows por ahora).
//! * [`config_dir`]: carpeta de ajustes.
//! * [`backend_checks`], [`visibility_checks`]: textos y comprobaciones del diagnóstico.
//! * [`instance_id_from_hid_path`], [`device_key`], [`is_virtual`]: identidad de los dispositivos HID.
//! * [`status_report`]: volcado de estado para la CLI (`hh-status`).
//!
//! El código de `linux::*` que solo usa la biblioteca estándar (mapeo a evdev, lectura de /proc,
//! reglas udev, rutas…) se compila en TODOS los sistemas para poder probarlo también en Windows;
//! solo lo que llama a `libc` está bajo `#[cfg(target_os = "linux")]`.
use crate::{pad::PadState, output::OutputKind};
use std::io;

pub mod paths;
pub mod linux;
#[cfg(any(not(any(windows, target_os = "linux")), cloakpad_force_unsupported))]
mod unsupported;
#[cfg(all(windows, not(cloakpad_force_unsupported)))]
pub mod windows;

#[cfg(all(windows, not(cloakpad_force_unsupported)))]
use windows as backend;
#[cfg(all(target_os = "linux", not(cloakpad_force_unsupported)))]
use linux::backend;
#[cfg(any(not(any(windows, target_os = "linux")), cloakpad_force_unsupported))]
use unsupported as backend;

pub use backend::*;

/// Oculta el mando físico mientras el guard exista (el `Drop` restaura).
pub trait Hider: Sized {
    /// `instance_id` es el `DeviceInfo::id` del mando (formato propio de cada plataforma).
    fn hide(instance_id: &str) -> io::Result<Self>;
    /// Oculta todas las colecciones HID de un mismo mando (`DeviceInfo::all_ids`; los mandos Bluetooth suelen exponer varias).
    /// Por defecto solo oculta la primera: el backend de Windows las oculta todas.
    fn hide_all(instance_ids: &[String]) -> io::Result<Self> {
        Self::hide(instance_ids.first().map_or("", String::as_str))
    }
}

/// Mando virtual que ven los juegos.
pub trait VirtualGamepad: Sized {
    fn plug(kind: OutputKind) -> Result<Self, String>;
    fn update(&mut self, state: &PadState);
    /// Slot de XInput (solo Windows + Xbox 360).
    fn xinput_slot(&mut self) -> Option<u32>;
    fn unplug(&mut self);
    /// Canal por el que llega la vibración que los juegos piden al mando virtual (motores grande y pequeño).
    /// Se pide una vez tras `plug`; el canal se cierra al desconectar el mando. `None` = este backend o
    /// esta salida no notifica vibración (Windows solo con la salida Xbox 360: `vigem-client` 0.1.4 no expone
    /// las notificaciones del DualShock 4; Linux y el backend sin soporte, todavía no).
    fn vibration(&mut self) -> Option<std::sync::mpsc::Receiver<crate::rumble::Vibration>> { None }
}

// Comprobación en compilación de que el backend activo cumple el contrato.
const _: fn() = || {
    fn needs_hider<T: Hider>() {}
    fn needs_virtual<T: VirtualGamepad>() {}
    needs_hider::<HideGuard>();
    needs_virtual::<VirtualPad>();
};
