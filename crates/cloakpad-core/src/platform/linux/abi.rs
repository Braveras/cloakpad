//! ABI del kernel de Linux para evdev/uinput: constantes, números de ioctl y estructuras `repr(C)`.
//! Es código puro (sin llamadas al sistema), así que se compila y se prueba en cualquier sistema.
//! Los números de ioctl siguen la codificación genérica (`asm-generic/ioctl.h`: x86, x86-64, arm,
//! arm64, riscv…), que es la de las plataformas donde se usan mandos.
use std::ffi::c_long;

// ── codificación _IOC ──
const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = 8;
const IOC_SIZESHIFT: u32 = 16;
const IOC_DIRSHIFT: u32 = 30;
const IOC_NONE: u32 = 0;
const IOC_WRITE: u32 = 1;

const fn ioc(dir: u32, ty: u8, nr: u8, size: u32) -> u32 {
    (dir << IOC_DIRSHIFT) | ((ty as u32) << IOC_TYPESHIFT) | ((nr as u32) << IOC_NRSHIFT) | (size << IOC_SIZESHIFT)
}

/// `_IOW(ty, nr, int)`
const fn iow_int(ty: u8, nr: u8) -> u32 { ioc(IOC_WRITE, ty, nr, 4) }

pub const EVIOCGRAB: u32 = iow_int(b'E', 0x90);
pub const UI_DEV_CREATE: u32 = ioc(IOC_NONE, b'U', 1, 0);
pub const UI_DEV_DESTROY: u32 = ioc(IOC_NONE, b'U', 2, 0);
pub const UI_SET_EVBIT: u32 = iow_int(b'U', 100);
pub const UI_SET_KEYBIT: u32 = iow_int(b'U', 101);
pub const UI_SET_ABSBIT: u32 = iow_int(b'U', 103);

// ── tipos de evento y códigos (linux/input-event-codes.h) ──
pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_ABS: u16 = 0x03;
pub const SYN_REPORT: u16 = 0;

pub const ABS_X: u16 = 0x00;
pub const ABS_Y: u16 = 0x01;
pub const ABS_Z: u16 = 0x02;
pub const ABS_RX: u16 = 0x03;
pub const ABS_RY: u16 = 0x04;
pub const ABS_RZ: u16 = 0x05;
pub const ABS_HAT0X: u16 = 0x10;
pub const ABS_HAT0Y: u16 = 0x11;
pub const ABS_CNT: usize = 0x40;

pub const BTN_SOUTH: u16 = 0x130; // = BTN_A
pub const BTN_EAST: u16 = 0x131; // = BTN_B
pub const BTN_NORTH: u16 = 0x133; // = BTN_X  (¡OJO!: en evdev BTN_X es el de ARRIBA en nomenclatura geográfica)
pub const BTN_WEST: u16 = 0x134; // = BTN_Y
pub const BTN_TL: u16 = 0x136;
pub const BTN_TR: u16 = 0x137;
pub const BTN_TL2: u16 = 0x138;
pub const BTN_TR2: u16 = 0x139;
pub const BTN_SELECT: u16 = 0x13a;
pub const BTN_START: u16 = 0x13b;
pub const BTN_MODE: u16 = 0x13c;
pub const BTN_THUMBL: u16 = 0x13d;
pub const BTN_THUMBR: u16 = 0x13e;
pub const BTN_TOUCH: u16 = 0x14a;
/// Primer código de la zona de botones de mando (`BTN_GAMEPAD` = `BTN_SOUTH`).
pub const BTN_GAMEPAD: u16 = 0x130;

pub const BUS_USB: u16 = 0x03;

/// `struct input_id`
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InputId {
    pub bustype: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
}

/// `struct uinput_user_dev` (interfaz clásica de uinput: se escribe entera en el fd antes de `UI_DEV_CREATE`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UinputUserDev {
    pub name: [u8; 80],
    pub id: InputId,
    pub ff_effects_max: u32,
    pub absmax: [i32; ABS_CNT],
    pub absmin: [i32; ABS_CNT],
    pub absfuzz: [i32; ABS_CNT],
    pub absflat: [i32; ABS_CNT],
}

impl UinputUserDev {
    pub fn zeroed() -> Self {
        Self { name: [0; 80], id: InputId::default(), ff_effects_max: 0, absmax: [0; ABS_CNT], absmin: [0; ABS_CNT], absfuzz: [0; ABS_CNT], absflat: [0; ABS_CNT] }
    }

    /// Los bytes tal cual se escriben en `/dev/uinput`.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: estructura `repr(C)` formada solo por enteros, sin relleno interno
        // (80 + 4×u16 + u32 + 4×64×i32; todos los campos están alineados sin huecos).
        unsafe { std::slice::from_raw_parts(self as *const Self as *const u8, std::mem::size_of::<Self>()) }
    }
}

/// `struct input_event`. El campo de tiempo son dos `long` (en uinput se ignora: el kernel pone el suyo).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct InputEvent {
    pub sec: c_long,
    pub usec: c_long,
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

impl InputEvent {
    pub fn new(kind: u16, code: u16, value: i32) -> Self { Self { sec: 0, usec: 0, kind, code, value } }

    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `repr(C)` solo de enteros; sin relleno en los ABI de Linux (long, long, u16, u16, i32).
        unsafe { std::slice::from_raw_parts(self as *const Self as *const u8, std::mem::size_of::<Self>()) }
    }

    /// Lee un evento de un buffer del tamaño exacto (lo que devuelve `read` sobre un evdev).
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() != std::mem::size_of::<Self>() { return None; }
        // SAFETY: tamaño comprobado; lectura no alineada porque el buffer es un [u8].
        Some(unsafe { std::ptr::read_unaligned(b.as_ptr() as *const Self) })
    }
}

/// Copia `name` en un campo de 80 bytes terminado en NUL (recorta si hace falta).
pub fn fill_name(dst: &mut [u8; 80], name: &str) {
    let n = name.len().min(79);
    dst[..n].copy_from_slice(&name.as_bytes()[..n]);
    dst[n..].fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeros_de_ioctl_son_los_del_kernel() {
        assert_eq!(EVIOCGRAB, 0x4004_4590);
        assert_eq!(UI_DEV_CREATE, 0x5501);
        assert_eq!(UI_DEV_DESTROY, 0x5502);
        assert_eq!(UI_SET_EVBIT, 0x4004_5564);
        assert_eq!(UI_SET_KEYBIT, 0x4004_5565);
        assert_eq!(UI_SET_ABSBIT, 0x4004_5567);
    }

    #[test]
    fn tamano_de_uinput_user_dev() {
        // 80 (nombre) + 8 (input_id) + 4 (ff_effects_max) + 4 × 64 × 4 (ejes) = 1116
        assert_eq!(std::mem::size_of::<UinputUserDev>(), 1116);
        assert_eq!(UinputUserDev::zeroed().as_bytes().len(), 1116);
    }

    #[test]
    fn nombre_se_recorta_y_termina_en_nul() {
        let mut n = [0xFFu8; 80];
        fill_name(&mut n, "Microsoft X-Box 360 pad");
        assert_eq!(&n[..23], b"Microsoft X-Box 360 pad");
        assert!(n[23..].iter().all(|&b| b == 0));
        fill_name(&mut n, &"x".repeat(200));
        assert_eq!(n[79], 0);
        assert_eq!(n[78], b'x');
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tamano_de_input_event_en_linux() {
        // 64 bits: 8 + 8 + 2 + 2 + 4 = 24; 32 bits: 4 + 4 + 8 = 16
        assert_eq!(std::mem::size_of::<InputEvent>(), 2 * std::mem::size_of::<c_long>() + 8);
        let e = InputEvent::new(EV_KEY, BTN_SOUTH, 1);
        let back = InputEvent::from_bytes(e.as_bytes()).unwrap();
        assert_eq!((back.kind, back.code, back.value), (EV_KEY, BTN_SOUTH, 1));
    }
}
