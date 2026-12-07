//! DualShock 4 y DualSense por USB (reporte de entrada 0x01).
//! ⚠ Escritos según la documentación pública del formato; probados con reportes sintéticos
//! pero SIN mando real: se consideran experimentales hasta verificarlos con hardware.
use crate::pad::{axis_u8, btn, hat_to_dpad, PadModel, PadState};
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

/// Mando PlayStation abierto por HID.
pub struct HidPad {
    dev: HidDevice,
    pub model: PadModel,
}

impl HidPad {
    pub fn new(dev: HidDevice, model: PadModel) -> Self { Self { dev, model } }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        let mut r = [0u8; 96];
        let n = self.dev.read_timeout(&mut r, 100)?;
        if n == 0 { return Ok(None); }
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
