//! Nintendo Switch Pro Controller por USB (protocolo según dekuNukem/Nintendo_Switch_Reverse_Engineering).
use hidapi::{HidDevice, HidResult};

pub const VID: u16 = 0x057E;
pub const PID: u16 = 0x2009;

pub struct ProController {
    dev: HidDevice,
    counter: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    pub buttons: u32, // bits: ver BUTTON_NAMES
    pub left: (u16, u16),
    pub right: (u16, u16),
    pub battery: u8,
}

pub const BUTTON_NAMES: [&str; 22] = [
    "Y", "X", "B", "A", "SR_R", "SL_R", "R", "ZR", // byte 3
    "-", "+", "R3", "L3", "Home", "Cap", "?", "?", // byte 4
    "Down", "Up", "Right", "Left", "SR_L", "SL_L", // byte 5 (L y ZL abajo)
];

impl ProController {
    /// Abre ESE dispositivo concreto (por ruta), para no confundir dos mandos idénticos.
    pub fn open_path(api: &hidapi::HidApi, path: &std::ffi::CStr) -> HidResult<Self> {
        let dev = api.open_path(path)?;
        let mut c = Self { dev, counter: 0 };
        c.handshake()?;
        Ok(c)
    }

    /// Envía un informe de salida tal cual (el primer byte es el id de informe; hidapi rellena hasta el tamaño).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> {
        self.dev.write(data).map(|_| ())
    }

    fn send_usb(&self, cmd: u8) -> HidResult<Vec<u8>> {
        let mut buf = [0u8; 64];
        buf[0] = 0x80;
        buf[1] = cmd;
        self.dev.write(&buf)?;
        let mut resp = [0u8; 64];
        let n = self.dev.read_timeout(&mut resp, 500)?;
        Ok(resp[..n].to_vec())
    }

    fn handshake(&mut self) -> HidResult<()> {
        // 0x01 estado/MAC, 0x02 handshake UART, 0x04 forzar solo-USB (sin timeout a Bluetooth)
        for cmd in [0x01u8, 0x02, 0x04] {
            self.send_usb(cmd)?;
        }
        // Modo de reporte completo 0x30
        self.subcommand(0x03, &[0x30])?;
        Ok(())
    }

    pub fn subcommand(&mut self, sub: u8, args: &[u8]) -> HidResult<()> {
        let mut buf = [0u8; 64];
        buf[0] = 0x01;
        buf[1] = self.counter;
        self.counter = (self.counter + 1) & 0x0F;
        // rumble neutro
        buf[2..10].copy_from_slice(&[0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
        buf[10] = sub;
        buf[11..11 + args.len()].copy_from_slice(args);
        self.dev.write(&buf)?;
        Ok(())
    }

    /// Lee un reporte 0x30; None si es otro tipo o timeout.
    pub fn poll(&self) -> HidResult<Option<State>> {
        let mut r = [0u8; 64];
        let n = self.dev.read_timeout(&mut r, 100)?;
        if n > 0 && std::env::var("CLOAKPAD_DEBUG").is_ok() {
            println!("raw id={:02X} len={n} {:02X?}", r[0], &r[..n.min(16)]);
        }
        if n < 12 || r[0] != 0x30 {
            return Ok(None);
        }
        let mut buttons = r[3] as u32 | (r[4] as u32) << 8 | (r[5] as u32) << 16;
        // L y ZL están en bits altos del byte 5: los dejamos en 0x40/0x80 → bits 22/23
        buttons &= 0x00FF_FFFF;
        let stick = |b: &[u8]| -> (u16, u16) {
            (b[0] as u16 | ((b[1] as u16 & 0x0F) << 8), (b[1] as u16 >> 4) | ((b[2] as u16) << 4))
        };
        Ok(Some(State { buttons, left: stick(&r[6..9]), right: stick(&r[9..12]), battery: r[2] >> 4 }))
    }
}

/// Batería del Pro Controller a partir del nibble alto del byte 2 del informe 0x30
/// (`State.battery`). Fuente: dekuNukem/Nintendo_Switch_Reverse_Engineering,
/// bluetooth_hid_notes.md, «Standard input report format»: bits 3..1 = nivel
/// (8 lleno, 6 medio, 4 bajo, 2 crítico, 0 vacío) y bit 0 = cargando. El mando solo da
/// 4 escalones, así que el porcentaje es una aproximación (el punto medio de cada tramo).
pub fn battery_from_nibble(n: u8) -> Option<crate::pad::Battery> {
    let percent = match n & 0x0E {
        0x8 => 100,
        0x6 => 75,
        0x4 => 50,
        0x2 => 25,
        0x0 => 5,
        _ => return None,
    };
    Some(crate::pad::Battery { percent, charging: n & 1 == 1 })
}

pub fn describe(s: &State) -> String {
    let mut names: Vec<&str> = BUTTON_NAMES
        .iter()
        .enumerate()
        .filter(|(i, n)| s.buttons >> i & 1 == 1 && **n != "?")
        .map(|(_, n)| *n)
        .collect();
    if s.buttons >> 22 & 1 == 1 { names.push("L"); }
    if s.buttons >> 23 & 1 == 1 { names.push("ZL"); }
    format!("L=({:4},{:4}) R=({:4},{:4}) bat={} [{}]", s.left.0, s.left.1, s.right.0, s.right.1, s.battery, names.join(" "))
}

// ───────────────────────── Traducción a PadState ─────────────────────────
use crate::pad::{btn, PadModel, PadState};
use std::time::{Duration, Instant};

// Bits de State.buttons (ver BUTTON_NAMES; L y ZL en 22/23)
const S_Y: u32 = 1 << 0;
const S_X: u32 = 1 << 1;
const S_B: u32 = 1 << 2;
const S_A: u32 = 1 << 3;
const S_R: u32 = 1 << 6;
const S_ZR: u32 = 1 << 7;
const S_MINUS: u32 = 1 << 8;
const S_PLUS: u32 = 1 << 9;
const S_R3: u32 = 1 << 10;
const S_L3: u32 = 1 << 11;
const S_HOME: u32 = 1 << 12;
const S_CAP: u32 = 1 << 13;
const S_DOWN: u32 = 1 << 16;
const S_UP: u32 = 1 << 17;
const S_RIGHT: u32 = 1 << 18;
const S_LEFT: u32 = 1 << 19;
const S_L: u32 = 1 << 22;
const S_ZL: u32 = 1 << 23;

/// Calibración simple de un stick: centro medido en reposo y radio útil.
#[derive(Clone, Copy, Debug)]
pub struct StickCal {
    pub cx: f32,
    pub cy: f32,
    pub range: f32,
}

impl StickCal {
    pub const DEFAULT_RANGE: f32 = 1500.0;
    pub fn centered(cx: f32, cy: f32) -> Self { Self { cx, cy, range: Self::DEFAULT_RANGE } }
    fn axis(v: u16, c: f32, range: f32) -> i16 { (((v as f32 - c) / range).clamp(-1.0, 1.0) * 32767.0) as i16 }
    pub fn apply(&self, raw: (u16, u16)) -> (i16, i16) {
        (Self::axis(raw.0, self.cx, self.range), Self::axis(raw.1, self.cy, self.range))
    }
}

/// Traducción pura (testeable) del estado crudo del Pro Controller al estado canónico.
pub fn switch_to_pad(s: &State, left: &StickCal, right: &StickCal) -> PadState {
    const MAP: [(u32, u32); 17] = [
        (S_B, btn::SOUTH), (S_A, btn::EAST), (S_Y, btn::WEST), (S_X, btn::NORTH),
        (S_L, btn::LB), (S_R, btn::RB), (S_MINUS, btn::BACK), (S_PLUS, btn::START),
        (S_HOME, btn::GUIDE), (S_CAP, btn::MISC), (S_L3, btn::LSTICK), (S_R3, btn::RSTICK),
        (S_UP, btn::UP), (S_DOWN, btn::DOWN), (S_LEFT, btn::LEFT), (S_RIGHT, btn::RIGHT),
        (S_ZL, btn::LT),
    ];
    let mut buttons = MAP.iter().filter(|(sw, _)| s.buttons & sw != 0).fold(0, |a, (_, c)| a | c);
    if s.buttons & S_ZR != 0 { buttons |= btn::RT; }
    PadState {
        buttons,
        lt: if s.buttons & S_ZL != 0 { 255 } else { 0 },
        rt: if s.buttons & S_ZR != 0 { 255 } else { 0 },
        left: left.apply(s.left),
        right: right.apply(s.right),
    }
}

/// Resultado de una calibración: centros medidos (valores crudos de 12 bits) y si se aceptaron.
#[derive(Clone, Debug)]
pub struct CalibReport {
    pub samples: u32,
    pub left: (f32, f32),
    pub right: (f32, f32),
    pub left_ok: bool,
    pub right_ok: bool,
}

impl CalibReport {
    pub fn describe(&self) -> String {
        if self.samples < 3 {
            return "No llegaron lecturas del mando: se usa el centro teórico.".into();
        }
        let f = |name: &str, c: (f32, f32), ok: bool| {
            if ok { format!("{name} ({:.0}, {:.0})", c.0, c.1) } else { format!("{name} ({:.0}, {:.0}) fuera de rango → centro teórico", c.0, c.1) }
        };
        format!("Centros medidos: {} · {}. Suelta los sticks al recalibrar.", f("izq", self.left, self.left_ok), f("der", self.right, self.right_ok))
    }
}

/// ¿Es plausible que (cx, cy) sea el centro en reposo de un stick? El teórico es 2048.
pub fn sane_center(cx: f32, cy: f32) -> bool {
    (cx - 2048.0).abs() <= 700.0 && (cy - 2048.0).abs() <= 700.0
}

/// Pro Controller listo para usar: handshake hecho y centros de sticks calibrados en reposo.
pub struct SwitchPad {
    pad: ProController,
    battery: std::cell::Cell<Option<crate::pad::Battery>>,
    left: StickCal,
    right: StickCal,
}

impl SwitchPad {
    pub const MODEL: PadModel = PadModel::SwitchPro;

    pub fn open(api: &hidapi::HidApi, path: &std::ffi::CStr, auto_center: bool) -> HidResult<Self> {
        let pad = ProController::open_path(api, path)?;
        let mut me = Self { pad, battery: Default::default(), left: StickCal::centered(2048.0, 2048.0), right: StickCal::centered(2048.0, 2048.0) };
        if auto_center { me.recalibrate(); }
        Ok(me)
    }

    /// Usa el centro teórico (2048) sin medir: el drift de reposo queda visible.
    pub fn use_theoretical_center(&mut self) {
        self.left = StickCal::centered(2048.0, 2048.0);
        self.right = StickCal::centered(2048.0, 2048.0);
    }

    /// Mide el centro de los sticks en reposo (0,5 s). Si el resultado es absurdo (stick tocado
    /// durante la medición, sin lecturas) se usa el centro teórico 2048 en vez de un centro malo.
    pub fn recalibrate(&mut self) -> CalibReport {
        let (mut n, mut l, mut r) = (0f32, (0f32, 0f32), (0f32, 0f32));
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            if let Ok(Some(s)) = self.pad.poll() {
                n += 1.0;
                l = (l.0 + s.left.0 as f32, l.1 + s.left.1 as f32);
                r = (r.0 + s.right.0 as f32, r.1 + s.right.1 as f32);
            }
        }
        if n < 3.0 {
            self.use_theoretical_center();
            return CalibReport { samples: n as u32, left: (2048.0, 2048.0), right: (2048.0, 2048.0), left_ok: false, right_ok: false };
        }
        let pick = |sum: (f32, f32)| {
            let (cx, cy) = (sum.0 / n, sum.1 / n);
            if sane_center(cx, cy) { (StickCal::centered(cx, cy), (cx, cy), true) } else { (StickCal::centered(2048.0, 2048.0), (cx, cy), false) }
        };
        let (lc, lraw, lok) = pick(l);
        let (rc, rraw, rok) = pick(r);
        self.left = lc;
        self.right = rc;
        CalibReport { samples: n as u32, left: lraw, right: rraw, left_ok: lok, right_ok: rok }
    }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        Ok(self.pad.poll()?.map(|s| {
            if let Some(b) = battery_from_nibble(s.battery) { self.battery.set(Some(b)); }
            switch_to_pad(&s, &self.left, &self.right)
        }))
    }

    /// Última batería leída (None hasta el primer informe válido).
    pub fn battery(&self) -> Option<crate::pad::Battery> { self.battery.get() }

    /// Informe de salida (vibración, ver `rumble`).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> { self.pad.write_report(data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(buttons: u32, left: (u16, u16), right: (u16, u16)) -> State {
        State { buttons, left, right, battery: 9 }
    }
    const CAL: StickCal = StickCal { cx: 2000.0, cy: 2000.0, range: 1500.0 };
    fn conv(buttons: u32) -> PadState { switch_to_pad(&st(buttons, (2000, 2000), (2000, 2000)), &CAL, &CAL) }

    #[test]
    fn bateria_del_pro_controller() {
        use crate::pad::Battery;
        assert_eq!(battery_from_nibble(0x8), Some(Battery { percent: 100, charging: false }));
        assert_eq!(battery_from_nibble(0x9), Some(Battery { percent: 100, charging: true }));
        assert_eq!(battery_from_nibble(0x6), Some(Battery { percent: 75, charging: false }));
        assert_eq!(battery_from_nibble(0x5), Some(Battery { percent: 50, charging: true }));
        assert_eq!(battery_from_nibble(0x2), Some(Battery { percent: 25, charging: false }));
        assert_eq!(battery_from_nibble(0x0), Some(Battery { percent: 5, charging: false }));
        assert_eq!(battery_from_nibble(0xE), None); // valor no documentado
        // el nibble sale del byte 2 del informe, como lo extrae `poll`
        let byte2 = 0x91u8; // lleno + cargando, conexión 1
        assert_eq!(battery_from_nibble(byte2 >> 4), Some(Battery { percent: 100, charging: true }));
    }

    #[test]
    fn centro_plausible() {
        assert!(sane_center(2048.0, 2100.0));
        assert!(sane_center(1500.0, 2500.0));
        assert!(!sane_center(100.0, 2048.0));
        assert!(!sane_center(2048.0, 4000.0));
    }

    #[test]
    fn reposo_da_ceros() {
        let p = conv(0);
        assert_eq!((p.buttons, p.lt, p.rt, p.left, p.right), (0, 0, 0, (0, 0), (0, 0)));
    }

    #[test]
    fn caras_por_posicion() {
        assert_eq!(conv(S_B).buttons, btn::SOUTH); // B de Nintendo está abajo
        assert_eq!(conv(S_A).buttons, btn::EAST);
        assert_eq!(conv(S_Y).buttons, btn::WEST);
        assert_eq!(conv(S_X).buttons, btn::NORTH);
    }

    #[test]
    fn gatillos_digitales_se_vuelven_analogicos() {
        let p = conv(S_ZL | S_ZR | S_L | S_R);
        assert_eq!((p.lt, p.rt), (255, 255));
        assert_eq!(p.buttons, btn::LB | btn::RB | btn::LT | btn::RT);
    }

    #[test]
    fn sticks_saturan_y_conservan_signo() {
        let p = switch_to_pad(&st(0, (3500, 500), (2000, 2750)), &CAL, &CAL);
        assert_eq!(p.left, (32767, -32767));
        assert_eq!(p.right, (0, 16383));
    }

    #[test]
    fn todos_los_botones_distintos() {
        let all = [S_B, S_A, S_Y, S_X, S_L, S_R, S_MINUS, S_PLUS, S_HOME, S_CAP, S_L3, S_R3, S_UP, S_DOWN, S_LEFT, S_RIGHT];
        let mut seen = 0u32;
        for b in all {
            let r = conv(b).buttons;
            assert_eq!(r.count_ones(), 1, "{b:#x}");
            assert_eq!(seen & r, 0, "botón duplicado");
            seen |= r;
        }
    }
}
