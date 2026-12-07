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
    pub fn open(api: &hidapi::HidApi) -> HidResult<Self> {
        let dev = api.open(VID, PID)?;
        let mut c = Self { dev, counter: 0 };
        c.handshake()?;
        Ok(c)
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
        for (name, cmd) in [("status", 0x01), ("handshake", 0x02), ("solo-USB", 0x04)] {
            let r = self.send_usb(cmd)?;
            println!("  80 {cmd:02X} ({name}) -> {:02X?}", &r[..r.len().min(12)]);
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
