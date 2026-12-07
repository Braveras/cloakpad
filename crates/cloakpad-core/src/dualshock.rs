//! DualShock 4 y DualSense por USB (reporte de entrada 0x01).
//! ⚠ Escritos según la documentación pública del formato; probados con reportes sintéticos
//! pero SIN mando real: se consideran experimentales hasta verificarlos con hardware.
use crate::pad::{axis_u8, btn, hat_to_dpad, Battery, PadModel, PadState};
use hidapi::{HidDevice, HidResult};

/// Botones comunes de las dos filas de bits: caras + hat (byte A) y hombros/menú (byte B).
fn face_and_hat(a: u8) -> u32 {
    let mut b = hat_to_dpad(a);
    if a & 0x10 != 0 { b |= btn::WEST; } // □
    if a & 0x20 != 0 { b |= btn::SOUTH; } // ✕
    if a & 0x40 != 0 { b |= btn::EAST; } // ○
    if a & 0x80 != 0 { b |= btn::NORTH; } // △
    b
}

fn shoulders_and_menu(b: u8) -> u32 {
    let mut o = 0;
    if b & 0x01 != 0 { o |= btn::LB; }
    if b & 0x02 != 0 { o |= btn::RB; }
    if b & 0x04 != 0 { o |= btn::LT; }
    if b & 0x08 != 0 { o |= btn::RT; }
    if b & 0x10 != 0 { o |= btn::BACK; } // Share / Create
    if b & 0x20 != 0 { o |= btn::START; } // Options
    if b & 0x40 != 0 { o |= btn::LSTICK; }
    if b & 0x80 != 0 { o |= btn::RSTICK; }
    o
}

/// Reporte 0x01 del DualShock 4 (USB, o Bluetooth en modo simple): ≥ 10 bytes.
pub fn parse_ds4(r: &[u8]) -> Option<PadState> {
    if r.len() < 10 || r[0] != 0x01 { return None; }
    let mut buttons = face_and_hat(r[5]) | shoulders_and_menu(r[6]);
    if r[7] & 0x01 != 0 { buttons |= btn::GUIDE; }
    if r[7] & 0x02 != 0 { buttons |= btn::TOUCH; }
    Some(PadState {
        buttons,
        lt: r[8],
        rt: r[9],
        left: (axis_u8(r[1], false), axis_u8(r[2], true)),
        right: (axis_u8(r[3], false), axis_u8(r[4], true)),
    })
}

/// Reporte 0x01 del DualSense por USB: 64 bytes.
pub fn parse_dualsense(r: &[u8]) -> Option<PadState> {
    if r.len() < 11 || r[0] != 0x01 { return None; }
    let mut buttons = face_and_hat(r[8]) | shoulders_and_menu(r[9]);
    if r[10] & 0x01 != 0 { buttons |= btn::GUIDE; }
    if r[10] & 0x02 != 0 { buttons |= btn::TOUCH; }
    if r[10] & 0x04 != 0 { buttons |= btn::MISC; } // botón de silencio
    Some(PadState {
        buttons,
        lt: r[5],
        rt: r[6],
        left: (axis_u8(r[1], false), axis_u8(r[2], true)),
        right: (axis_u8(r[3], false), axis_u8(r[4], true)),
    })
}

/// Batería del DualShock 4. Fuente: driver hid-playstation de Linux (`dualshock4_parse_report`):
/// `status[0]` = nibble bajo nivel (0..10, de 10 en 10 %; punto medio `n*10+5`), bit 4 = cable
/// conectado; con cable, 10 = 100 % cargando y 11 = lleno; 14/15 = error. `status[0]` está en el
/// índice 30 del informe USB 0x01 (64 bytes) y en el 32 del Bluetooth 0x11 (78 bytes).
/// Los informes de otro tamaño (p. ej. el 0x01 corto de Bluetooth, 10 bytes) no traen batería.
pub fn ds4_battery(r: &[u8]) -> Option<Battery> {
    let status = match (r.first()?, r.len()) {
        (0x01, 64) => r[30],
        (0x11, 78) => r[32],
        _ => return None,
    };
    let level = status & 0x0F;
    if status & 0x10 != 0 {
        match level {
            0..=9 => Some(Battery { percent: level * 10 + 5, charging: true }),
            10 => Some(Battery { percent: 100, charging: true }),
            11 => Some(Battery { percent: 100, charging: false }), // lleno, aún con cable
            _ => None,
        }
    } else {
        Some(Battery { percent: (level * 10 + 5).min(100), charging: false })
    }
}

/// Batería del DualSense. Fuente: hid-playstation (`dualsense_parse_report`): `status[0]` =
/// nibble bajo nivel (0..10, `n*10+5`, máx. 100) y nibble alto estado de carga (0 descargando,
/// 1 cargando, 2 lleno; 0xA/0xB/0xF = error de tensión/temperatura/carga). Está en el índice 53
/// del informe USB 0x01 (64 bytes) y en el 54 del Bluetooth 0x31 (78 bytes).
pub fn dualsense_battery(r: &[u8]) -> Option<Battery> {
    let status = match (r.first()?, r.len()) {
        (0x01, 64) => r[53],
        (0x31, 78) => r[54],
        _ => return None,
    };
    let level = status & 0x0F;
    let p = (level * 10 + 5).min(100);
    match status >> 4 {
        0x0 => Some(Battery { percent: p, charging: false }),
        0x1 => Some(Battery { percent: p, charging: true }),
        0x2 => Some(Battery { percent: 100, charging: false }),
        _ => None,
    }
}

/// Mando PlayStation abierto por HID.
pub struct HidPad {
    dev: HidDevice,
    pub model: PadModel,
    battery: std::cell::Cell<Option<Battery>>,
}

impl HidPad {
    pub fn new(dev: HidDevice, model: PadModel) -> Self { Self { dev, model, battery: Default::default() } }

    /// Última batería leída (None hasta el primer informe que la traiga).
    pub fn battery(&self) -> Option<Battery> { self.battery.get() }

    /// Informe de salida (vibración experimental, ver `rumble`).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> { self.dev.write(data).map(|_| ()) }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        let mut r = [0u8; 96];
        let n = self.dev.read_timeout(&mut r, 100)?;
        if n == 0 { return Ok(None); }
        let b = match self.model {
            PadModel::DualShock4 => ds4_battery(&r[..n]),
            PadModel::DualSense => dualsense_battery(&r[..n]),
            _ => None,
        };
        if b.is_some() { self.battery.set(b); } // los informes sin batería no la borran
        Ok(match self.model {
            PadModel::DualShock4 => parse_ds4(&r[..n]),
            PadModel::DualSense => parse_dualsense(&r[..n]),
            PadModel::SwitchPro | PadModel::Generic => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds4(a: u8, b: u8, c: u8) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0x01; r[1] = 128; r[2] = 128; r[3] = 128; r[4] = 128;
        r[5] = a; r[6] = b; r[7] = c; r[8] = 0; r[9] = 0;
        r
    }

    #[test]
    fn ds4_reposo() {
        let s = parse_ds4(&ds4(0x08, 0, 0)).unwrap(); // hat 8 = sin cruceta
        assert_eq!((s.buttons, s.lt, s.rt, s.left, s.right), (0, 0, 0, (0, 0), (0, 0)));
    }

    #[test]
    fn ds4_caras_posicionales() {
        // ✕ = sur, ○ = este, □ = oeste, △ = norte
        assert_eq!(parse_ds4(&ds4(0x28, 0, 0)).unwrap().buttons, btn::SOUTH);
        assert_eq!(parse_ds4(&ds4(0x48, 0, 0)).unwrap().buttons, btn::EAST);
        assert_eq!(parse_ds4(&ds4(0x18, 0, 0)).unwrap().buttons, btn::WEST);
        assert_eq!(parse_ds4(&ds4(0x88, 0, 0)).unwrap().buttons, btn::NORTH);
    }

    #[test]
    fn ds4_hat_hombros_menu() {
        assert_eq!(parse_ds4(&ds4(0x02, 0, 0)).unwrap().buttons, btn::RIGHT);
        let s = parse_ds4(&ds4(0x08, 0x01 | 0x02 | 0x10 | 0x20 | 0x40 | 0x80, 0x03)).unwrap();
        for b in [btn::LB, btn::RB, btn::BACK, btn::START, btn::LSTICK, btn::RSTICK, btn::GUIDE, btn::TOUCH] {
            assert!(s.buttons & b != 0, "falta {b:#x}");
        }
    }

    #[test]
    fn ds4_gatillos_y_sticks() {
        let mut r = ds4(0x08, 0, 0);
        r[8] = 200; r[9] = 90; r[1] = 255; r[2] = 0; // stick izq: derecha y ARRIBA (PS: y=0 es arriba)
        let s = parse_ds4(&r).unwrap();
        assert_eq!((s.lt, s.rt), (200, 90));
        assert!(s.left.0 > 32000 && s.left.1 > 32000);
    }

    #[test]
    fn ds4_rechaza_basura() {
        assert!(parse_ds4(&[0x01, 0, 0]).is_none());
        assert!(parse_ds4(&[0x11; 64]).is_none());
    }

    fn bat(p: u8, c: bool) -> Option<Battery> { Some(Battery { percent: p, charging: c }) }

    #[test]
    fn ds4_bateria_usb_y_bt() {
        let mut r = ds4(0x08, 0, 0);
        r[30] = 0x08; // sin cable, nivel 8 → 85 %
        assert_eq!(ds4_battery(&r), bat(85, false));
        r[30] = 0x10 | 0x03; // cable, nivel 3 → 35 % cargando
        assert_eq!(ds4_battery(&r), bat(35, true));
        r[30] = 0x10 | 0x0A; // cable, 10 → 100 % cargando
        assert_eq!(ds4_battery(&r), bat(100, true));
        r[30] = 0x10 | 0x0B; // lleno
        assert_eq!(ds4_battery(&r), bat(100, false));
        r[30] = 0x10 | 0x0E; // error de tensión/temperatura
        assert_eq!(ds4_battery(&r), None);
        r[30] = 0x0A; // sin cable, 10 → 100 %
        assert_eq!(ds4_battery(&r), bat(100, false));
        // Bluetooth 0x11 (78 bytes): status[0] en el índice 32
        let mut b = [0u8; 78];
        b[0] = 0x11; b[32] = 0x04;
        assert_eq!(ds4_battery(&b), bat(45, false));
        // informes sin batería: el 0x01 corto de BT, basura, vacío
        assert_eq!(ds4_battery(&[0x01; 10]), None);
        assert_eq!(ds4_battery(&[0x30; 64]), None);
        assert_eq!(ds4_battery(&[]), None);
    }

    #[test]
    fn dualsense_bateria_usb_y_bt() {
        let mut r = [0u8; 64];
        r[0] = 0x01;
        r[53] = 0x07; // descargando, nivel 7 → 75 %
        assert_eq!(dualsense_battery(&r), bat(75, false));
        r[53] = 0x19; // cargando, nivel 9 → 95 %
        assert_eq!(dualsense_battery(&r), bat(95, true));
        r[53] = 0x1A; // cargando, nivel 10 → tope 100 %
        assert_eq!(dualsense_battery(&r), bat(100, true));
        r[53] = 0x2A; // lleno
        assert_eq!(dualsense_battery(&r), bat(100, false));
        r[53] = 0xAA; // error de tensión/temperatura
        assert_eq!(dualsense_battery(&r), None);
        r[53] = 0xF0; // error de carga
        assert_eq!(dualsense_battery(&r), None);
        let mut b = [0u8; 78];
        b[0] = 0x31; b[54] = 0x02;
        assert_eq!(dualsense_battery(&b), bat(25, false));
        assert_eq!(dualsense_battery(&[0x01; 10]), None); // informe corto de BT
        assert_eq!(dualsense_battery(&[]), None);
    }

    #[test]
    fn dualsense_campos() {
        let mut r = [0u8; 64];
        r[0] = 0x01; r[1] = 128; r[2] = 128; r[3] = 128; r[4] = 128;
        r[5] = 255; r[6] = 10; // gatillos analógicos
        r[8] = 0x28; // ✕ sin cruceta (hat 8)
        r[9] = 0x10; // Create
        r[10] = 0x05; // PS + mute
        let s = parse_dualsense(&r).unwrap();
        assert_eq!((s.lt, s.rt), (255, 10));
        assert_eq!(s.buttons, btn::SOUTH | btn::BACK | btn::GUIDE | btn::MISC);
    }
}
