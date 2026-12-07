//! Salidas: mandos virtuales que ve el sistema. Aquí vive lo independiente de la plataforma:
//! los tipos de salida y los informes Xbox 360 / DualShock 4 (formato de ViGEmBus en Windows) que
//! se generan desde `PadState`. El mando virtual en sí (`VirtualPad`) es de cada plataforma: ViGEmBus
//! en Windows, uinput en Linux (que usa su propio mapeo a evdev en `platform::linux::mapping`).
use crate::pad::{btn, Family, PadState};

pub use crate::platform::VirtualPad;

/// Bits del campo `buttons` de XInput (`XINPUT_GAMEPAD_*`).
pub mod xbtn {
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LTHUMB: u16 = 0x0040;
    pub const RTHUMB: u16 = 0x0080;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const GUIDE: u16 = 0x0400;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// Informe de un mando Xbox 360 (mismos campos que `XINPUT_GAMEPAD`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XboxReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

/// Informe de un DualShock 4 (formato del informe HID de entrada 0x01).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ds4Report {
    pub thumb_lx: u8,
    pub thumb_ly: u8,
    pub thumb_rx: u8,
    pub thumb_ry: u8,
    pub buttons: u16,
    pub special: u8,
    pub trigger_l: u8,
    pub trigger_r: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    Xbox360,
    DualShock4,
}

impl OutputKind {
    pub fn id(self) -> &'static str {
        match self { OutputKind::Xbox360 => "xbox360", OutputKind::DualShock4 => "ds4" }
    }
    pub fn from_id(s: &str) -> Option<Self> {
        match s { "xbox360" => Some(OutputKind::Xbox360), "ds4" => Some(OutputKind::DualShock4), _ => None }
    }
    pub fn name(self) -> &'static str {
        match self { OutputKind::Xbox360 => "Xbox 360", OutputKind::DualShock4 => "DualShock 4" }
    }
    pub fn family(self) -> Family {
        match self { OutputKind::Xbox360 => Family::Xbox, OutputKind::DualShock4 => Family::PlayStation }
    }
}

/// Valor del gatillo: analógico si lo hay; si solo hay botón digital, a tope.
fn trigger(analog: u8, digital: bool) -> u8 {
    if analog == 0 && digital { 255 } else { analog }
}

pub fn to_xbox(p: &PadState) -> XboxReport {
    const MAP: [(u32, u16); 15] = [
        (btn::SOUTH, xbtn::A), (btn::EAST, xbtn::B), (btn::WEST, xbtn::X), (btn::NORTH, xbtn::Y),
        (btn::LB, xbtn::LB), (btn::RB, xbtn::RB), (btn::LSTICK, xbtn::LTHUMB), (btn::RSTICK, xbtn::RTHUMB),
        (btn::BACK, xbtn::BACK), (btn::START, xbtn::START), (btn::GUIDE, xbtn::GUIDE),
        (btn::UP, xbtn::UP), (btn::DOWN, xbtn::DOWN), (btn::LEFT, xbtn::LEFT), (btn::RIGHT, xbtn::RIGHT),
    ];
    let raw = MAP.iter().filter(|(c, _)| p.buttons & c != 0).fold(0u16, |a, (_, x)| a | x);
    XboxReport {
        buttons: raw,
        left_trigger: trigger(p.lt, p.buttons & btn::LT != 0),
        right_trigger: trigger(p.rt, p.buttons & btn::RT != 0),
        thumb_lx: p.left.0,
        thumb_ly: p.left.1,
        thumb_rx: p.right.0,
        thumb_ry: p.right.1,
    }
}

fn dpad_to_hat(b: u32) -> u16 {
    let (u, d, l, r) = (b & btn::UP != 0, b & btn::DOWN != 0, b & btn::LEFT != 0, b & btn::RIGHT != 0);
    match (u, r, d, l) {
        (true, true, false, false) => 1,
        (false, true, true, false) => 3,
        (false, false, true, true) => 5,
        (true, false, false, true) => 7,
        (true, _, false, _) => 0,
        (_, true, _, false) => 2,
        (false, _, true, _) => 4,
        (_, false, _, true) => 6,
        _ => 8,
    }
}

fn axis_to_u8(v: i16, invert: bool) -> u8 {
    let u = ((v as i32 + 32768) / 257).clamp(0, 255) as u8;
    if invert { 255 - u } else { u }
}

pub fn to_ds4(p: &PadState) -> Ds4Report {
    let lt = trigger(p.lt, p.buttons & btn::LT != 0);
    let rt = trigger(p.rt, p.buttons & btn::RT != 0);
    let mut buttons = dpad_to_hat(p.buttons);
    for (c, m) in [
        (btn::WEST, 0x0010u16), (btn::SOUTH, 0x0020), (btn::EAST, 0x0040), (btn::NORTH, 0x0080),
        (btn::LB, 0x0100), (btn::RB, 0x0200), (btn::BACK, 0x1000), (btn::START, 0x2000),
        (btn::LSTICK, 0x4000), (btn::RSTICK, 0x8000),
    ] {
        if p.buttons & c != 0 { buttons |= m; }
    }
    if lt > 0 { buttons |= 0x0400; } // L2 digital
    if rt > 0 { buttons |= 0x0800; } // R2 digital
    let mut special = 0u8;
    if p.buttons & btn::GUIDE != 0 { special |= 0x01; } // botón PS
    if p.buttons & (btn::TOUCH | btn::MISC) != 0 { special |= 0x02; } // clic del panel táctil
    Ds4Report {
        thumb_lx: axis_to_u8(p.left.0, false),
        thumb_ly: axis_to_u8(p.left.1, true), // PlayStation: Y crece hacia abajo
        thumb_rx: axis_to_u8(p.right.0, false),
        thumb_ry: axis_to_u8(p.right.1, true),
        buttons,
        special,
        trigger_l: lt,
        trigger_r: rt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: u32) -> PadState { PadState { buttons, ..Default::default() } }

    #[test]
    fn xbox_caras_y_menu() {
        assert_eq!(to_xbox(&pad(btn::SOUTH)).buttons, xbtn::A);
        assert_eq!(to_xbox(&pad(btn::NORTH)).buttons, xbtn::Y);
        assert_eq!(to_xbox(&pad(btn::BACK | btn::START)).buttons, xbtn::BACK | xbtn::START);
    }

    #[test]
    fn xbox_gatillo_digital_se_vuelve_analogico() {
        let g = to_xbox(&pad(btn::LT));
        assert_eq!((g.left_trigger, g.right_trigger), (255, 0));
        let g = to_xbox(&PadState { lt: 100, ..Default::default() });
        assert_eq!(g.left_trigger, 100);
    }

    #[test]
    fn xbox_sticks_pasan_tal_cual() {
        let g = to_xbox(&PadState { left: (1000, -2000), right: (-3000, 4000), ..Default::default() });
        assert_eq!((g.thumb_lx, g.thumb_ly, g.thumb_rx, g.thumb_ry), (1000, -2000, -3000, 4000));
    }

    #[test]
    fn ds4_reposo_es_centro_y_hat_neutro() {
        let r = to_ds4(&PadState::default());
        assert_eq!((r.thumb_lx, r.thumb_ly), (127, 128)); // ±1 por el redondeo de i16→u8
        assert_eq!(r.buttons, 8);
        assert_eq!((r.special, r.trigger_l, r.trigger_r), (0, 0, 0));
    }

    #[test]
    fn ds4_caras_posicionales() {
        assert_eq!(to_ds4(&pad(btn::SOUTH)).buttons & 0xFFF0, 0x0020); // ✕
        assert_eq!(to_ds4(&pad(btn::EAST)).buttons & 0xFFF0, 0x0040); // ○
        assert_eq!(to_ds4(&pad(btn::WEST)).buttons & 0xFFF0, 0x0010); // □
        assert_eq!(to_ds4(&pad(btn::NORTH)).buttons & 0xFFF0, 0x0080); // △
    }

    #[test]
    fn ds4_hat_diagonales() {
        assert_eq!(to_ds4(&pad(btn::UP)).buttons & 0xF, 0);
        assert_eq!(to_ds4(&pad(btn::UP | btn::RIGHT)).buttons & 0xF, 1);
        assert_eq!(to_ds4(&pad(btn::DOWN | btn::LEFT)).buttons & 0xF, 5);
        assert_eq!(to_ds4(&pad(btn::LEFT)).buttons & 0xF, 6);
    }

    #[test]
    fn ds4_y_invertida_gatillos_y_especiales() {
        let r = to_ds4(&PadState { left: (0, 32767), lt: 255, buttons: btn::GUIDE | btn::MISC, ..Default::default() });
        assert_eq!(r.thumb_ly, 0); // arriba = 0 en PlayStation
        assert_eq!(r.trigger_l, 255);
        assert!(r.buttons & 0x0400 != 0);
        assert_eq!(r.special, 0x03);
    }

    #[test]
    fn entrada_a_salida_ps_a_xbox() {
        // Un ✕ de DualShock llega al juego como A de Xbox (misma posición)
        let ps = crate::dualshock::parse_ds4(&{ let mut r = [0u8; 64]; r[0] = 1; r[1..5].fill(128); r[5] = 0x28; r }).unwrap();
        assert_eq!(to_xbox(&ps).buttons, xbtn::A);
    }
}
