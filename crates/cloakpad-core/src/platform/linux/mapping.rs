//! Mapeo del `PadState` canónico a los eventos evdev de un mando virtual uinput.
//! Código puro (sin `/dev/uinput`): se prueba en cualquier sistema. El dispositivo real lo crea
//! `virtual_pad.rs` a partir de [`spec`].
//!
//! Los dos mandos imitan EXACTAMENTE lo que expone el driver real del kernel, porque juegos,
//! SDL, Steam y Wine/Proton eligen su mapeo por VID/PID + capacidades:
//!
//! ## Xbox 360 (`xpad`, 045e:028e, «Microsoft X-Box 360 pad», bus USB)
//!
//! | PadState (posición física) | evdev                         | Notas                                   |
//! |----------------------------|-------------------------------|-----------------------------------------|
//! | `SOUTH` (A)                | `BTN_SOUTH` = `BTN_A` 0x130   |                                         |
//! | `EAST` (B)                 | `BTN_EAST` = `BTN_B` 0x131    |                                         |
//! | `WEST` (X)                 | 0x133, llamado `BTN_X`/`BTN_NORTH` | xpad usa `BTN_X`; el código 0x133 es el que el kernel llama `BTN_NORTH` |
//! | `NORTH` (Y)                | 0x134, llamado `BTN_Y`/`BTN_WEST`  | ídem: xpad usa `BTN_Y` = 0x134 = `BTN_WEST` |
//! | `LB` / `RB`                | `BTN_TL` / `BTN_TR`           |                                         |
//! | `BACK` / `START` / `GUIDE` | `BTN_SELECT` / `BTN_START` / `BTN_MODE` |                               |
//! | `LSTICK` / `RSTICK`        | `BTN_THUMBL` / `BTN_THUMBR`   |                                         |
//! | `UP/DOWN/LEFT/RIGHT`       | `ABS_HAT0Y` (-1 arriba) / `ABS_HAT0X` (-1 izq.) | sin botones de cruceta |
//! | `left` (x, y)              | `ABS_X`, `ABS_Y`              | -32768..32767; Y invertida (abajo = positivo) |
//! | `right` (x, y)             | `ABS_RX`, `ABS_RY`            | ídem                                    |
//! | `lt` / `rt` (+ botón LT/RT)| `ABS_Z` / `ABS_RZ`            | 0..255; el botón digital = 255 si no hay analógico |
//! | `MISC`, `TOUCH`            | (se descartan)                | el 360 no tiene esos botones            |
//!
//! ## DualShock 4 (`hid-sony`, 054c:09cc, bus USB)
//!
//! | PadState                   | evdev                         | Notas                                   |
//! |----------------------------|-------------------------------|-----------------------------------------|
//! | `SOUTH` (✕) / `EAST` (○)   | `BTN_SOUTH` / `BTN_EAST`      |                                         |
//! | `WEST` (□) / `NORTH` (△)   | `BTN_WEST` 0x134 / `BTN_NORTH` 0x133 | aquí el nombre coincide con la posición |
//! | `LB` / `RB`                | `BTN_TL` / `BTN_TR`           | L1 / R1                                 |
//! | `lt`/`rt` > 0              | `BTN_TL2` / `BTN_TR2`         | L2 / R2 digital, como el mando real     |
//! | `BACK` / `START` / `GUIDE` | `BTN_SELECT` / `BTN_START` / `BTN_MODE` | Share / Options / PS          |
//! | `LSTICK` / `RSTICK`        | `BTN_THUMBL` / `BTN_THUMBR`   | L3 / R3                                 |
//! | `TOUCH` / `MISC`           | `BTN_TOUCH`                   | clic del panel táctil                   |
//! | cruceta                    | `ABS_HAT0X` / `ABS_HAT0Y`     |                                         |
//! | `left` (x, y)              | `ABS_X`, `ABS_Y`              | 0..255, centro 128; Y invertida         |
//! | `right` (x, y)             | `ABS_Z`, `ABS_RZ`             | 0..255 (así los expone hid-sony)        |
//! | `lt` / `rt`                | `ABS_RX` / `ABS_RY`           | 0..255 (L2 / R2 analógicos)             |
//!
//! NOTA: la tabla del DualShock 4 está escrita a partir del driver `hid-sony` y NO se ha contrastado
//! con un dispositivo real (ver docs/PLATAFORMAS.md).
use super::abi::*;
use crate::output::OutputKind;
use crate::pad::{btn, PadState};

/// Descripción de un eje evdev.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbsSpec { pub code: u16, pub min: i32, pub max: i32, pub fuzz: i32, pub flat: i32 }

/// Identidad y capacidades del dispositivo uinput.
#[derive(Clone, Copy, Debug)]
pub struct PadSpec {
    pub name: &'static str,
    pub bustype: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    pub keys: &'static [u16],
    pub abs: &'static [AbsSpec],
}

const fn abs(code: u16, min: i32, max: i32, fuzz: i32, flat: i32) -> AbsSpec { AbsSpec { code, min, max, fuzz, flat } }

pub const XBOX360: PadSpec = PadSpec {
    name: "Microsoft X-Box 360 pad",
    bustype: BUS_USB,
    vendor: 0x045e,
    product: 0x028e,
    version: 0x0110,
    keys: &[BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_SELECT, BTN_START, BTN_MODE, BTN_THUMBL, BTN_THUMBR],
    abs: &[
        abs(ABS_X, -32768, 32767, 16, 128),
        abs(ABS_Y, -32768, 32767, 16, 128),
        abs(ABS_Z, 0, 255, 0, 0),
        abs(ABS_RX, -32768, 32767, 16, 128),
        abs(ABS_RY, -32768, 32767, 16, 128),
        abs(ABS_RZ, 0, 255, 0, 0),
        abs(ABS_HAT0X, -1, 1, 0, 0),
        abs(ABS_HAT0Y, -1, 1, 0, 0),
    ],
};

pub const DUALSHOCK4: PadSpec = PadSpec {
    name: "Sony Interactive Entertainment Wireless Controller",
    bustype: BUS_USB,
    vendor: 0x054c,
    product: 0x09cc,
    version: 0x8111,
    keys: &[BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_TL2, BTN_TR2, BTN_SELECT, BTN_START, BTN_MODE, BTN_THUMBL, BTN_THUMBR, BTN_TOUCH],
    abs: &[
        abs(ABS_X, 0, 255, 0, 0),
        abs(ABS_Y, 0, 255, 0, 0),
        abs(ABS_Z, 0, 255, 0, 0),
        abs(ABS_RX, 0, 255, 0, 0),
        abs(ABS_RY, 0, 255, 0, 0),
        abs(ABS_RZ, 0, 255, 0, 0),
        abs(ABS_HAT0X, -1, 1, 0, 0),
        abs(ABS_HAT0Y, -1, 1, 0, 0),
    ],
};

pub fn spec(kind: OutputKind) -> &'static PadSpec {
    match kind { OutputKind::Xbox360 => &XBOX360, OutputKind::DualShock4 => &DUALSHOCK4 }
}

/// Estado completo del mando virtual: valor de cada tecla y de cada eje, en el orden de [`PadSpec`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub keys: Vec<(u16, i32)>,
    pub abs: Vec<(u16, i32)>,
}

/// Valor del gatillo: analógico si lo hay; si solo hay botón digital, a tope.
fn trigger(analog: u8, digital: bool) -> u8 {
    if analog == 0 && digital { 255 } else { analog }
}

/// Eje de -1 a 1 (los opuestos se anulan).
fn hat(neg: bool, pos: bool) -> i32 { pos as i32 - neg as i32 }

/// i16 → 0..255 (centro 128). Misma fórmula que `output::to_ds4`; `invert` para la Y de PlayStation.
fn to_u8(v: i16, invert: bool) -> i32 {
    let u = ((v as i32 + 32768) / 257).clamp(0, 255);
    if invert { 255 - u } else { u }
}

/// Eje con signo de evdev: Y positiva = abajo, al revés que `PadState`.
fn flip(v: i16) -> i32 { v.saturating_neg() as i32 }

fn pressed(p: &PadState, mask: u32) -> i32 { (p.buttons & mask != 0) as i32 }

/// `PadState` → estado del mando virtual del tipo pedido.
pub fn frame(kind: OutputKind, p: &PadState) -> Frame {
    let lt = trigger(p.lt, p.buttons & btn::LT != 0);
    let rt = trigger(p.rt, p.buttons & btn::RT != 0);
    let hat_x = hat(p.buttons & btn::LEFT != 0, p.buttons & btn::RIGHT != 0);
    let hat_y = hat(p.buttons & btn::UP != 0, p.buttons & btn::DOWN != 0);
    match kind {
        OutputKind::Xbox360 => Frame {
            keys: vec![
                (BTN_SOUTH, pressed(p, btn::SOUTH)),
                (BTN_EAST, pressed(p, btn::EAST)),
                (BTN_NORTH, pressed(p, btn::WEST)), // Xbox X (izquierda) = BTN_X = 0x133
                (BTN_WEST, pressed(p, btn::NORTH)), // Xbox Y (arriba)    = BTN_Y = 0x134
                (BTN_TL, pressed(p, btn::LB)),
                (BTN_TR, pressed(p, btn::RB)),
                (BTN_SELECT, pressed(p, btn::BACK)),
                (BTN_START, pressed(p, btn::START)),
                (BTN_MODE, pressed(p, btn::GUIDE)),
                (BTN_THUMBL, pressed(p, btn::LSTICK)),
                (BTN_THUMBR, pressed(p, btn::RSTICK)),
            ],
            abs: vec![
                (ABS_X, p.left.0 as i32),
                (ABS_Y, flip(p.left.1)),
                (ABS_Z, lt as i32),
                (ABS_RX, p.right.0 as i32),
                (ABS_RY, flip(p.right.1)),
                (ABS_RZ, rt as i32),
                (ABS_HAT0X, hat_x),
                (ABS_HAT0Y, hat_y),
            ],
        },
        OutputKind::DualShock4 => Frame {
            keys: vec![
                (BTN_SOUTH, pressed(p, btn::SOUTH)),
                (BTN_EAST, pressed(p, btn::EAST)),
                (BTN_NORTH, pressed(p, btn::NORTH)),
                (BTN_WEST, pressed(p, btn::WEST)),
                (BTN_TL, pressed(p, btn::LB)),
                (BTN_TR, pressed(p, btn::RB)),
                (BTN_TL2, (lt > 0) as i32),
                (BTN_TR2, (rt > 0) as i32),
                (BTN_SELECT, pressed(p, btn::BACK)),
                (BTN_START, pressed(p, btn::START)),
                (BTN_MODE, pressed(p, btn::GUIDE)),
                (BTN_THUMBL, pressed(p, btn::LSTICK)),
                (BTN_THUMBR, pressed(p, btn::RSTICK)),
                (BTN_TOUCH, pressed(p, btn::TOUCH | btn::MISC)),
            ],
            abs: vec![
                (ABS_X, to_u8(p.left.0, false)),
                (ABS_Y, to_u8(p.left.1, true)),
                (ABS_Z, to_u8(p.right.0, false)),
                (ABS_RX, lt as i32),
                (ABS_RY, rt as i32),
                (ABS_RZ, to_u8(p.right.1, true)),
                (ABS_HAT0X, hat_x),
                (ABS_HAT0Y, hat_y),
            ],
        },
    }
}

/// Un evento evdev `(tipo, código, valor)`.
pub type Ev = (u16, u16, i32);

/// Eventos necesarios para pasar de `prev` a `next` (todo si `prev` es `None`), terminados en `SYN_REPORT`.
/// Devuelve vacío si no hay cambios (no se emite ni el `SYN_REPORT`).
pub fn diff(prev: Option<&Frame>, next: &Frame) -> Vec<Ev> {
    let mut out = Vec::new();
    for (i, &(code, v)) in next.keys.iter().enumerate() {
        if prev.and_then(|p| p.keys.get(i)).map(|&(_, o)| o) != Some(v) { out.push((EV_KEY, code, v)); }
    }
    for (i, &(code, v)) in next.abs.iter().enumerate() {
        if prev.and_then(|p| p.abs.get(i)).map(|&(_, o)| o) != Some(v) { out.push((EV_ABS, code, v)); }
    }
    if !out.is_empty() { out.push((EV_SYN, SYN_REPORT, 0)); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: u32) -> PadState { PadState { buttons, ..Default::default() } }
    fn key(f: &Frame, code: u16) -> i32 { f.keys.iter().find(|k| k.0 == code).unwrap().1 }
    fn axis(f: &Frame, code: u16) -> i32 { f.abs.iter().find(|k| k.0 == code).unwrap().1 }

    #[test]
    fn identidad_exacta_xbox360() {
        let s = spec(OutputKind::Xbox360);
        assert_eq!((s.vendor, s.product, s.name), (0x045e, 0x028e, "Microsoft X-Box 360 pad"));
        assert_eq!(s.keys.len(), 11);
        for code in [ABS_X, ABS_Y, ABS_RX, ABS_RY] {
            let a = s.abs.iter().find(|a| a.code == code).unwrap();
            assert_eq!((a.min, a.max), (-32768, 32767));
        }
        for code in [ABS_Z, ABS_RZ] {
            let a = s.abs.iter().find(|a| a.code == code).unwrap();
            assert_eq!((a.min, a.max), (0, 255));
        }
        assert!(s.abs.iter().any(|a| a.code == ABS_HAT0X && a.min == -1 && a.max == 1));
        assert!(s.abs.iter().any(|a| a.code == ABS_HAT0Y && a.min == -1 && a.max == 1));
    }

    #[test]
    fn identidad_dualshock4() {
        let s = spec(OutputKind::DualShock4);
        assert_eq!((s.vendor, s.product), (0x054c, 0x09cc));
        assert!(s.abs.iter().all(|a| a.code >= ABS_HAT0X || (a.min, a.max) == (0, 255)));
    }

    #[test]
    fn el_frame_tiene_una_entrada_por_capacidad_y_en_orden() {
        for kind in [OutputKind::Xbox360, OutputKind::DualShock4] {
            let (s, f) = (spec(kind), frame(kind, &PadState::default()));
            assert_eq!(f.keys.iter().map(|k| k.0).collect::<Vec<_>>(), s.keys);
            assert_eq!(f.abs.iter().map(|k| k.0).collect::<Vec<_>>(), s.abs.iter().map(|a| a.code).collect::<Vec<_>>());
        }
    }

    #[test]
    fn todos_los_valores_caen_dentro_de_su_rango() {
        let extremos = [
            PadState { buttons: u32::MAX, lt: 255, rt: 255, left: (-32768, -32768), right: (32767, 32767) },
            PadState { buttons: 0, lt: 0, rt: 0, left: (32767, 32767), right: (-32768, -32768) },
            PadState::default(),
        ];
        for kind in [OutputKind::Xbox360, OutputKind::DualShock4] {
            for p in &extremos {
                let f = frame(kind, p);
                for (spec_abs, (code, v)) in spec(kind).abs.iter().zip(&f.abs) {
                    assert_eq!(spec_abs.code, *code);
                    assert!((spec_abs.min..=spec_abs.max).contains(v), "{kind:?} eje {code:#x} = {v}");
                }
                assert!(f.keys.iter().all(|&(_, v)| v == 0 || v == 1));
            }
        }
    }

    #[test]
    fn xbox_botones_de_cara_por_posicion() {
        let f = frame(OutputKind::Xbox360, &pad(btn::SOUTH));
        assert_eq!((key(&f, 0x130), key(&f, 0x131), key(&f, 0x133), key(&f, 0x134)), (1, 0, 0, 0)); // A
        // X de Xbox (oeste) es el código 0x133 (BTN_X) y Y (norte) el 0x134 (BTN_Y)
        assert_eq!(key(&frame(OutputKind::Xbox360, &pad(btn::WEST)), 0x133), 1);
        assert_eq!(key(&frame(OutputKind::Xbox360, &pad(btn::NORTH)), 0x134), 1);
    }

    #[test]
    fn xbox_menu_hombros_y_sticks_pulsados() {
        let f = frame(OutputKind::Xbox360, &pad(btn::BACK | btn::START | btn::GUIDE | btn::LB | btn::RSTICK));
        assert_eq!((key(&f, BTN_SELECT), key(&f, BTN_START), key(&f, BTN_MODE), key(&f, BTN_TL), key(&f, BTN_THUMBR), key(&f, BTN_TR)), (1, 1, 1, 1, 1, 0));
    }

    #[test]
    fn xbox_y_invertida_y_extremos_sin_desbordar() {
        let f = frame(OutputKind::Xbox360, &PadState { left: (1000, 32767), right: (-5, -32768), ..Default::default() });
        assert_eq!(axis(&f, ABS_X), 1000);
        assert_eq!(axis(&f, ABS_Y), -32767); // arriba = negativo en evdev
        assert_eq!(axis(&f, ABS_RX), -5);
        assert_eq!(axis(&f, ABS_RY), 32767); // -(-32768) saturado
    }

    #[test]
    fn xbox_gatillos_digital_y_analogico() {
        let f = frame(OutputKind::Xbox360, &pad(btn::LT));
        assert_eq!((axis(&f, ABS_Z), axis(&f, ABS_RZ)), (255, 0));
        let f = frame(OutputKind::Xbox360, &PadState { rt: 90, ..Default::default() });
        assert_eq!(axis(&f, ABS_RZ), 90);
    }

    #[test]
    fn cruceta_a_hat() {
        let h = |b| { let f = frame(OutputKind::Xbox360, &pad(b)); (axis(&f, ABS_HAT0X), axis(&f, ABS_HAT0Y)) };
        assert_eq!(h(0), (0, 0));
        assert_eq!(h(btn::UP), (0, -1));
        assert_eq!(h(btn::DOWN | btn::RIGHT), (1, 1));
        assert_eq!(h(btn::LEFT | btn::UP), (-1, -1));
        assert_eq!(h(btn::LEFT | btn::RIGHT), (0, 0)); // opuestos se anulan
    }

    #[test]
    fn ds4_reposo_centro_128_y_sin_botones() {
        let f = frame(OutputKind::DualShock4, &PadState::default());
        assert_eq!((axis(&f, ABS_X), axis(&f, ABS_Y), axis(&f, ABS_Z), axis(&f, ABS_RZ)), (127, 128, 127, 128)); // ±1 por redondeo
        assert!(f.keys.iter().all(|k| k.1 == 0));
    }

    #[test]
    fn ds4_caras_gatillos_y_especiales() {
        assert_eq!(key(&frame(OutputKind::DualShock4, &pad(btn::WEST)), BTN_WEST), 1); // □
        assert_eq!(key(&frame(OutputKind::DualShock4, &pad(btn::NORTH)), BTN_NORTH), 1); // △
        let f = frame(OutputKind::DualShock4, &PadState { left: (0, 32767), lt: 255, buttons: btn::GUIDE | btn::MISC, ..Default::default() });
        assert_eq!(axis(&f, ABS_Y), 0); // arriba = 0 en PlayStation
        assert_eq!(axis(&f, ABS_RX), 255); // L2 analógico
        assert_eq!((key(&f, BTN_TL2), key(&f, BTN_TR2), key(&f, BTN_MODE), key(&f, BTN_TOUCH)), (1, 0, 1, 1));
    }

    #[test]
    fn ds4_derecho_y_gatillos_en_los_ejes_de_hid_sony() {
        let f = frame(OutputKind::DualShock4, &PadState { right: (32767, -32768), rt: 40, ..Default::default() });
        assert_eq!(axis(&f, ABS_Z), 255); // stick derecho X
        assert_eq!(axis(&f, ABS_RZ), 255); // stick derecho Y: abajo (-32768) → 255
        assert_eq!(axis(&f, ABS_RY), 40); // R2
    }

    #[test]
    fn diff_emite_todo_la_primera_vez_y_luego_solo_cambios() {
        let a = frame(OutputKind::Xbox360, &PadState::default());
        let first = diff(None, &a);
        assert_eq!(first.len(), a.keys.len() + a.abs.len() + 1);
        assert_eq!(*first.last().unwrap(), (EV_SYN, SYN_REPORT, 0));
        assert!(diff(Some(&a), &a).is_empty());
        let b = frame(OutputKind::Xbox360, &pad(btn::SOUTH));
        assert_eq!(diff(Some(&a), &b), vec![(EV_KEY, BTN_SOUTH, 1), (EV_SYN, SYN_REPORT, 0)]);
        assert_eq!(diff(Some(&b), &a), vec![(EV_KEY, BTN_SOUTH, 0), (EV_SYN, SYN_REPORT, 0)]);
    }
}
