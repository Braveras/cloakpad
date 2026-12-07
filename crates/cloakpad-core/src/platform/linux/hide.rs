//! Ocultar el mando físico en Linux: se abren TODOS sus nodos evdev y se agarran en exclusiva con
//! `EVIOCGRAB`. Mientras dure el agarre, el kernel entrega los eventos solo a Cloakpad: los demás
//! procesos que lean `/dev/input/eventN` no reciben nada del mando físico.
//!
//! * Cloakpad sigue leyendo el mando por hidraw (hidapi), que el agarre de evdev no afecta.
//! * Restauración: soltar el agarre. No hay estado persistente que restaurar: si Cloakpad muere
//!   (incluso con `kill -9`), el kernel cierra sus descriptores y libera el agarre solo. Es una ventaja
//!   frente a HidHide, cuya configuración queda modificada tras un cierre brusco.
//! * LÍMITES (documentados en docs/PLATAFORMAS.md): el agarre no quita el dispositivo de la lista ni
//!   bloquea `/dev/hidraw*`; programas que lean el mando por hidraw (SDL con HIDAPI, Steam Input)
//!   pueden seguir viéndolo.
use super::abi::EVIOCGRAB;
use super::{ids, sys, udev};
use crate::platform::Hider;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

/// Mientras exista, el mando está agarrado. Al soltarla se libera.
pub struct HideGuard {
    grabs: Vec<(PathBuf, File)>,
}

impl Hider for HideGuard {
    fn hide(instance_id: &str) -> io::Result<Self> {
        let nodes = ids::event_nodes_of_hid(instance_id);
        if nodes.is_empty() {
            return Err(io::Error::other(
                "no se encontró ningún nodo /dev/input/event* de este mando (¿falta el driver del kernel hid-sony / hid-playstation / hid-nintendo?)",
            ));
        }
        let pads = ids::gamepad_event_nodes();
        let mut guard = HideGuard { grabs: Vec::new() };
        let mut fatal: Option<io::Error> = None;
        for node in nodes {
            // El nodo del mando en sí es imprescindible; los de sensores o panel táctil son opcionales
            // (suelen no llevar el permiso `uaccess` y no pasa nada si se quedan sin agarrar).
            let essential = pads.contains(&node);
            let r = sys::open(&node, true, false).and_then(|f| {
                sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 1).map(|_| f)
            });
            match r {
                Ok(f) => guard.grabs.push((node, f)),
                Err(e) if essential && fatal.is_none() => {
                    let why = if sys::is_busy(&e) { udev::GRAB_BUSY.to_string() } else { udev::evdev_advice(e.kind()) };
                    fatal = Some(io::Error::new(e.kind(), format!("{}: {why}", node.display())));
                }
                Err(_) => {}
            }
        }
        if let Some(e) = fatal { return Err(e); }
        if guard.grabs.is_empty() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, udev::evdev_advice(io::ErrorKind::PermissionDenied)));
        }
        Ok(guard)
    }
}

impl Drop for HideGuard {
    fn drop(&mut self) {
        for (_, f) in &self.grabs {
            let _ = sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 0); // explícito; cerrar el fd también lo libera
        }
    }
}

/// ¿Puede este usuario agarrar mandos? `true` si no hay ningún mando conectado (no hay nada que
/// comprobar todavía) o si al menos un nodo evdev de mando se puede abrir.
pub fn hider_ready() -> bool {
    let pads = ids::gamepad_event_nodes();
    pads.is_empty() || pads.iter().any(|n| sys::open(n, true, false).is_ok())
}

/// Para el diagnóstico: de los mandos conectados, cuántos nodos se pueden abrir y el primer error.
pub fn evdev_access() -> (usize, usize, Option<io::ErrorKind>) {
    let pads = ids::gamepad_event_nodes();
    let mut ok = 0;
    let mut err = None;
    for n in &pads {
        match sys::open(n, true, false) { Ok(_) => ok += 1, Err(e) => { err.get_or_insert(e.kind()); } }
    }
    (pads.len(), ok, err)
}

/// Estado del agarre de los nodos físicos con este VID:PID: `Some(true)` si todos están agarrados
/// (por Cloakpad), `Some(false)` si alguno se pudo agarrar (= nadie lo tenía), `None` si no se pudo comprobar.
/// Se prueba intentando agarrarlo: `EBUSY` significa que otro descriptor ya lo tiene.
pub fn grab_state(vid: u16, pid: u16) -> Option<bool> {
    let nodes = ids::event_nodes_by_usb_id(vid, pid);
    if nodes.is_empty() { return None; }
    let mut all_grabbed = true;
    let mut checked = 0;
    for n in nodes {
        let Ok(f) = sys::open(&n, true, false) else { continue };
        checked += 1;
        match sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 1) {
            Ok(()) => { let _ = sys::ioctl_int(f.as_raw_fd(), EVIOCGRAB, 0); all_grabbed = false; }
            Err(e) if sys::is_busy(&e) => {}
            Err(_) => return None,
        }
    }
    (checked > 0).then_some(all_grabbed)
}
