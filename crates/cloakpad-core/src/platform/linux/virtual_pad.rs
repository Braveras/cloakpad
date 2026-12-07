//! Mando virtual en Linux con uinput (`/dev/uinput`). Se crea con la interfaz clásica
//! (`uinput_user_dev` + `UI_DEV_CREATE`, válida en todos los kernels) con el VID/PID, nombre y
//! capacidades de un Xbox 360 o un DualShock 4 reales (ver `mapping.rs`). Se destruye al soltarlo
//! y también lo destruye el kernel si el proceso muere.
use super::abi::*;
use super::mapping::{self, Ev, Frame};
use super::{sys, udev};
use crate::output::OutputKind;
use crate::pad::PadState;
use crate::platform::VirtualGamepad;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

const UINPUT_PATHS: [&str; 2] = ["/dev/uinput", "/dev/input/uinput"];

fn open_uinput() -> io::Result<File> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for p in UINPUT_PATHS {
        match sys::open(Path::new(p), false, true) {
            Ok(f) => return Ok(f),
            // NotFound en la primera ruta: se prueba la siguiente; cualquier otro error es más informativo
            Err(e) if e.kind() == io::ErrorKind::NotFound => { last = e; }
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// ¿Se puede crear un mando virtual? Mensaje en español con la acción a realizar si no.
pub fn virtual_check() -> Result<(), String> {
    open_uinput().map(|_| ()).map_err(|e| udev::uinput_advice(e.kind()))
}

/// Diagnóstico: el motivo del fallo de `/dev/uinput`, si lo hay.
pub fn uinput_error() -> Option<io::ErrorKind> { open_uinput().err().map(|e| e.kind()) }

pub struct VirtualPad {
    file: Option<File>,
    kind: OutputKind,
    last: Option<Frame>,
}

fn create(kind: OutputKind) -> io::Result<File> {
    let spec = mapping::spec(kind);
    let file = open_uinput()?;
    let fd = file.as_raw_fd();
    sys::ioctl_int(fd, UI_SET_EVBIT, EV_KEY as i32)?;
    sys::ioctl_int(fd, UI_SET_EVBIT, EV_ABS as i32)?;
    for &k in spec.keys { sys::ioctl_int(fd, UI_SET_KEYBIT, k as i32)?; }
    let mut dev = UinputUserDev::zeroed();
    fill_name(&mut dev.name, spec.name);
    dev.id = InputId { bustype: spec.bustype, vendor: spec.vendor, product: spec.product, version: spec.version };
    for a in spec.abs {
        sys::ioctl_int(fd, UI_SET_ABSBIT, a.code as i32)?;
        let i = a.code as usize;
        dev.absmin[i] = a.min;
        dev.absmax[i] = a.max;
        dev.absfuzz[i] = a.fuzz;
        dev.absflat[i] = a.flat;
    }
    (&file).write_all(dev.as_bytes())?;
    sys::ioctl_int(fd, UI_DEV_CREATE, 0)?;
    Ok(file)
}

impl VirtualGamepad for VirtualPad {
    fn plug(kind: OutputKind) -> Result<Self, String> {
        match create(kind) {
            Ok(file) => Ok(Self { file: Some(file), kind, last: None }),
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied) => Err(udev::uinput_advice(e.kind())),
            Err(e) => Err(format!("No se pudo crear el mando virtual con uinput: {e}")),
        }
    }

    fn update(&mut self, p: &PadState) {
        let Some(file) = self.file.as_ref() else { return };
        let next = mapping::frame(self.kind, p);
        let events = mapping::diff(self.last.as_ref(), &next);
        if events.is_empty() { return; }
        // Un solo write con todos los eventos del paso (y su SYN_REPORT): los lectores ven un estado coherente.
        let mut buf = Vec::with_capacity(events.len() * std::mem::size_of::<InputEvent>());
        for (t, c, v) in events { buf.extend_from_slice(InputEvent::new(t, c, v).as_bytes()); }
        if (&*file).write_all(&buf).is_ok() { self.last = Some(next); }
    }

    /// XInput no existe en Linux.
    fn xinput_slot(&mut self) -> Option<u32> { None }

    fn unplug(&mut self) {
        if let Some(f) = self.file.take() {
            let _ = sys::ioctl_int(f.as_raw_fd(), UI_DEV_DESTROY, 0);
        }
    }
}

impl Drop for VirtualPad {
    fn drop(&mut self) { self.unplug(); }
}

/// Autoprueba (CLI `selftest`): crea el mando virtual, envía `p`, lee los eventos de vuelta por su
/// nodo evdev y los devuelve como `(tipo, código, valor)`. Sirve para comprobar de extremo a extremo
/// que el kernel ve lo que se escribió (VID/PID, capacidades y valores).
pub fn selftest_readback(kind: OutputKind, p: &PadState) -> Result<(Vec<Ev>, Vec<std::path::PathBuf>), String> {
    use std::io::Read;
    let spec = mapping::spec(kind);
    let mut vpad = <VirtualPad as VirtualGamepad>::plug(kind)?;
    // El nodo aparece de forma asíncrona (udev): se espera hasta 3 s. Se buscan los nodos VIRTUALES con
    // el VID:PID (los físicos del mismo modelo se descartan en `event_nodes_by_usb_id`).
    let mut nodes = Vec::new();
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        nodes = super::ids::virtual_event_nodes_by_usb_id(spec.vendor, spec.product);
        if !nodes.is_empty() { break; }
    }
    let Some(node) = nodes.first().cloned() else { return Err("el mando virtual no aparece en /sys/class/input".into()) };
    let mut rd = sys::open(&node, true, false).map_err(|e| format!("no se pudo abrir {}: {e}", node.display()))?;
    vpad.update(p);
    let mut got = Vec::new();
    let sz = std::mem::size_of::<InputEvent>();
    let mut buf = vec![0u8; sz * 64];
    let end = std::time::Instant::now() + std::time::Duration::from_millis(500);
    while std::time::Instant::now() < end {
        match rd.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => for c in buf[..n].chunks_exact(sz) {
                if let Some(e) = InputEvent::from_bytes(c) { got.push((e.kind, e.code, e.value)); }
            },
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(e) => return Err(e.to_string()),
        }
    }
    vpad.unplug();
    Ok((got, nodes))
}
