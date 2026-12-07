//! Traducción del estado del Pro Controller a un mando Xbox 360 (disposición posicional,
//! como Steam Input: B de Nintendo abajo = A de Xbox).
use crate::switch::State;
use vigem_client::{XButtons, XGamepad};

// Bits de State.buttons (ver switch::BUTTON_NAMES)
const Y: u32 = 1 << 0;
const X: u32 = 1 << 1;
const B: u32 = 1 << 2;
const A: u32 = 1 << 3;
const R: u32 = 1 << 6;
const ZR: u32 = 1 << 7;
const MINUS: u32 = 1 << 8;
const PLUS: u32 = 1 << 9;
const R3: u32 = 1 << 10;
const L3: u32 = 1 << 11;
const HOME: u32 = 1 << 12;
const DOWN: u32 = 1 << 16;
const UP: u32 = 1 << 17;
const RIGHT: u32 = 1 << 18;
const LEFT: u32 = 1 << 19;
const L: u32 = 1 << 22;
const ZL: u32 = 1 << 23;

/// Calibración simple de un stick: centro medido en reposo y radio útil.
#[derive(Clone, Copy, Debug)]
pub struct StickCal {
    pub cx: f32,
    pub cy: f32,
    pub range: f32,
}

impl StickCal {
    pub const DEFAULT_RANGE: f32 = 1500.0;
    pub fn centered(cx: f32, cy: f32) -> Self {
        Self { cx, cy, range: Self::DEFAULT_RANGE }
    }
    fn axis(v: u16, c: f32, range: f32) -> i16 {
        (((v as f32 - c) / range).clamp(-1.0, 1.0) * 32767.0) as i16
    }
    pub fn apply(&self, raw: (u16, u16)) -> (i16, i16) {
        (Self::axis(raw.0, self.cx, self.range), Self::axis(raw.1, self.cy, self.range))
    }
}

pub fn to_xbox(s: &State, left: &StickCal, right: &StickCal) -> XGamepad {
    let map = [
        (B, XButtons::A),
        (A, XButtons::B),
        (Y, XButtons::X),
        (X, XButtons::Y),
        (L, XButtons::LB),
        (R, XButtons::RB),
        (MINUS, XButtons::BACK),
        (PLUS, XButtons::START),
        (HOME, XButtons::GUIDE),
        (L3, XButtons::LTHUMB),
        (R3, XButtons::RTHUMB),
        (UP, XButtons::UP),
        (DOWN, XButtons::DOWN),
        (LEFT, XButtons::LEFT),
        (RIGHT, XButtons::RIGHT),
    ];
    let raw = map.iter().filter(|(sw, _)| s.buttons & sw != 0).fold(0u16, |acc, (_, xb)| acc | xb);
    let (lx, ly) = left.apply(s.left);
    let (rx, ry) = right.apply(s.right);
    XGamepad {
        buttons: XButtons { raw },
        left_trigger: if s.buttons & ZL != 0 { 255 } else { 0 },
        right_trigger: if s.buttons & ZR != 0 { 255 } else { 0 },
        thumb_lx: lx,
        thumb_ly: ly,
        thumb_rx: rx,
        thumb_ry: ry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(buttons: u32, left: (u16, u16), right: (u16, u16)) -> State {
        State { buttons, left, right, battery: 9 }
    }
    const CAL: StickCal = StickCal { cx: 2000.0, cy: 2000.0, range: 1500.0 };

    #[test]
    fn reposo_da_ceros() {
        let g = to_xbox(&st(0, (2000, 2000), (2000, 2000)), &CAL, &CAL);
        assert_eq!((g.buttons.raw, g.left_trigger, g.right_trigger, g.thumb_lx, g.thumb_ly), (0, 0, 0, 0, 0));
    }

    #[test]
    fn layout_posicional_abxy() {
        // B de Nintendo (abajo) = A de Xbox
        assert_eq!(to_xbox(&st(B, (2000, 2000), (2000, 2000)), &CAL, &CAL).buttons.raw, XButtons::A);
        assert_eq!(to_xbox(&st(A, (2000, 2000), (2000, 2000)), &CAL, &CAL).buttons.raw, XButtons::B);
        assert_eq!(to_xbox(&st(Y, (2000, 2000), (2000, 2000)), &CAL, &CAL).buttons.raw, XButtons::X);
        assert_eq!(to_xbox(&st(X, (2000, 2000), (2000, 2000)), &CAL, &CAL).buttons.raw, XButtons::Y);
    }

    #[test]
    fn gatillos_y_hombros() {
        let g = to_xbox(&st(ZL | ZR | L | R, (2000, 2000), (2000, 2000)), &CAL, &CAL);
        assert_eq!((g.left_trigger, g.right_trigger), (255, 255));
        assert_eq!(g.buttons.raw, XButtons::LB | XButtons::RB);
    }

    #[test]
    fn sticks_saturan_y_conservan_signo() {
        let g = to_xbox(&st(0, (3500, 500), (2000, 2750)), &CAL, &CAL);
        assert_eq!(g.thumb_lx, 32767);
        assert_eq!(g.thumb_ly, -32767);
        assert_eq!(g.thumb_rx, 0);
        assert_eq!(g.thumb_ry, 16383);
    }

    #[test]
    fn todos_los_botones_distintos() {
        let all = [B, A, Y, X, L, R, MINUS, PLUS, HOME, L3, R3, UP, DOWN, LEFT, RIGHT];
        let mut seen = 0u16;
        for b in all {
            let r = to_xbox(&st(b, (2000, 2000), (2000, 2000)), &CAL, &CAL).buttons.raw;
            assert_eq!(r.count_ones(), 1);
            assert_eq!(seen & r, 0, "botón duplicado");
            seen |= r;
        }
    }
}
