//! DualShock 4 y DualSense por USB (reporte de entrada 0x01) y por Bluetooth (0x11 / 0x31).
//! ⚠ Escritos según la documentación pública del formato; probados con reportes sintéticos
//! pero SIN mando real: se consideran experimentales hasta verificarlos con hardware.
//!
//! Bluetooth (fuentes: `hid-sony.c` y `hid-playstation.c` del kernel de Linux):
//! * Al conectar, el mando manda el informe simple 0x01 (10 bytes, solo botones y ejes). Para que pase al
//!   completo hay que LEER un feature report: DualShock 4 el 0x05 (calibración, 41 bytes; el 0x02 de 37 es el de USB y
//!   también sirve) y DualSense el 0x05 (calibración, 41 bytes).
//! * DualShock 4: informe de entrada 0x11 de 78 bytes: `[0x11, flags, 0x00, <mismos campos que el 0x01 de USB desde
//!   el byte 1>…, CRC32]`, o sea todos los offsets del informe USB desplazados +2. Estado de batería en el 32 (USB: 30).
//! * DualSense: informe 0x31 de 78 bytes: `[0x31, etiqueta, <campos del 0x01 de USB desde el byte 1>…, CRC32]`: offsets
//!   desplazados +1. Estado de batería en el 54 (USB: 53).
//! * Los 4 últimos bytes de los informes de 78 bytes son un CRC32 (polinomio estándar IEEE, reflejado, init 0xFFFFFFFF,
//!   xorout 0xFFFFFFFF) en little-endian calculado sobre un byte de semilla seguido de los 74 anteriores: 0xA1 en los de
//!   ENTRADA, 0xA2 en los de SALIDA (y 0xA3 en los feature reports). `hid-playstation` descarta los informes con CRC
//!   erróneo; aquí también.
use crate::pad::{axis_u8, btn, hat_to_dpad, Battery, Bus, PadModel, PadState};
use hidapi::{HidDevice, HidResult};

/// Tamaño de los informes Bluetooth largos (0x11 del DualShock 4, 0x31 del DualSense), CRC incluido.
pub const BT_REPORT_LEN: usize = 78;
const SEED_INPUT: u8 = 0xA1;
const SEED_OUTPUT: u8 = 0xA2;

/// CRC32 (IEEE 802.3, el de zlib) de `seed` seguido de `data`.
pub fn ps_crc32(seed: u8, data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in std::iter::once(&seed).chain(data) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// ¿El informe de entrada Bluetooth de 78 bytes trae un CRC válido (semilla 0xA1)?
pub fn bt_input_crc_ok(r: &[u8]) -> bool {
    r.len() == BT_REPORT_LEN && r[BT_REPORT_LEN - 4..] == ps_crc32(SEED_INPUT, &r[..BT_REPORT_LEN - 4]).to_le_bytes()
}

/// Rellena los 4 últimos bytes de un informe de SALIDA Bluetooth con su CRC32 (semilla 0xA2).
pub fn seal_bt_output(r: &mut [u8]) {
    let n = r.len();
    if n < 5 { return; }
    let c = ps_crc32(SEED_OUTPUT, &r[..n - 4]).to_le_bytes();
    r[n - 4..].copy_from_slice(&c);
}

/// DualShock 4 por Bluetooth, informe 0x11: mismos campos que el 0x01 de USB con los offsets +2.
pub fn parse_ds4_bt(r: &[u8]) -> Option<PadState> {
    if r.len() != BT_REPORT_LEN || r[0] != 0x11 || !bt_input_crc_ok(r) { return None; }
    let mut usb = [0u8; 10];
    usb[0] = 0x01;
    usb[1..].copy_from_slice(&r[3..12]);
    parse_ds4(&usb)
}

/// DualSense por Bluetooth, informe 0x31: mismos campos que el 0x01 de USB con los offsets +1.
pub fn parse_dualsense_bt(r: &[u8]) -> Option<PadState> {
    if r.len() != BT_REPORT_LEN || r[0] != 0x31 || !bt_input_crc_ok(r) { return None; }
    let mut usb = [0u8; 11];
    usb[0] = 0x01;
    usb[1..].copy_from_slice(&r[2..12]);
    parse_dualsense(&usb)
}

/// Cualquier informe de entrada de DualShock 4 (USB 0x01 / Bluetooth simple 0x01 / Bluetooth 0x11).
pub fn parse_ds4_any(r: &[u8]) -> Option<PadState> {
    match r.first()? { 0x11 => parse_ds4_bt(r), _ => parse_ds4(r) }
}

/// Cualquier informe de entrada de DualSense (USB 0x01 / Bluetooth 0x31). El 0x01 corto de Bluetooth (10 bytes, formato
/// DualShock) no se interpreta: el mando manda el 0x31 en cuanto se lee su calibración.
pub fn parse_dualsense_any(r: &[u8]) -> Option<PadState> {
    match r.first()? { 0x31 => parse_dualsense_bt(r), _ => parse_dualsense(r) }
}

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
    pub bus: Bus,
    battery: std::cell::Cell<Option<Battery>>,
}

impl HidPad {
    /// Por Bluetooth lee además el feature report de calibración, que es lo que hace que el mando pase de los
    /// informes simples 0x01 a los completos 0x11 / 0x31 (si falla, se sigue: puede que ya estuvieran activos).
    pub fn new(dev: HidDevice, model: PadModel, bus: Bus) -> Self {
        let me = Self { dev, model, bus, battery: Default::default() };
        if bus == Bus::Bluetooth { me.activate_bt(); }
        me
    }

    fn activate_bt(&self) {
        let reports: &[(u8, usize)] = match self.model {
            PadModel::DualShock4 => &[(0x05, 41), (0x02, 37)],
            PadModel::DualSense => &[(0x05, 41)],
            _ => &[],
        };
        for &(id, len) in reports {
            let mut buf = vec![0u8; len];
            buf[0] = id;
            if self.dev.get_feature_report(&mut buf).is_ok() { break; }
        }
    }

    /// Lee un informe tal cual llega (diagnóstico: `cloakpad-cli pad-info --probe`).
    pub fn read_raw(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> { self.dev.read_timeout(buf, timeout_ms) }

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
            PadModel::DualShock4 => parse_ds4_any(&r[..n]),
            PadModel::DualSense => parse_dualsense_any(&r[..n]),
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
    // ── Bluetooth ──

    /// Sella un informe de entrada de 78 bytes con su CRC (semilla 0xA1), como lo mandaría el mando.
    fn seal_input(r: &mut [u8; 78]) {
        let c = ps_crc32(0xA1, &r[..74]).to_le_bytes();
        r[74..].copy_from_slice(&c);
    }

    #[test]
    fn crc32_con_vectores_conocidos() {
        // «123456789» sin semilla útil: CRC-32/ISO-HDLC = 0xCBF43926; con semilla se calcula sobre [semilla] + datos.
        // Vectores calculados con zlib.crc32 de Python (independiente de esta implementación).
        assert_eq!(ps_crc32(0xA1, b"123456789"), 0x88ED_2411);
        let mut r = [0u8; 78];
        r[0] = 0x11; r[1] = 0xC0; // DualShock 4, todo cero
        assert_eq!(ps_crc32(0xA1, &r[..74]), 0xE586_6583);
        for (i, b) in r.iter_mut().enumerate().take(74).skip(1) { *b = i as u8; }
        r[1] = 1;
        assert_eq!(ps_crc32(0xA1, &r[..74]), 0xA0DC_02D2); // entrada
        assert_eq!(ps_crc32(0xA2, &r[..74]), 0x7F4E_4C34); // salida
    }

    #[test]
    fn crc_de_salida_se_sella_en_los_cuatro_ultimos_bytes() {
        let mut r = [0u8; 78];
        r[0] = 0x11;
        for (i, b) in r.iter_mut().enumerate().take(74).skip(1) { *b = i as u8; }
        seal_bt_output(&mut r);
        assert_eq!(&r[74..], &0x7F4E_4C34u32.to_le_bytes());
        // y no es el CRC de entrada: el mismo informe, validado como entrada, falla
        assert!(!bt_input_crc_ok(&r));
    }

    fn ds4_bt(a: u8, b: u8, c: u8) -> [u8; 78] {
        let mut r = [0u8; 78];
        r[0] = 0x11; r[1] = 0xC0;
        r[3] = 128; r[4] = 128; r[5] = 128; r[6] = 128; // sticks (USB 1..4 → +2)
        r[7] = a; r[8] = b; r[9] = c; // botones (USB 5..7)
        r[32] = 0x15; // batería: cable, nivel 5
        seal_input(&mut r);
        r
    }

    #[test]
    fn ds4_bluetooth_botones_sticks_gatillos_bateria() {
        let s = parse_ds4_any(&ds4_bt(0x08, 0, 0)).unwrap();
        assert_eq!((s.buttons, s.lt, s.rt, s.left, s.right), (0, 0, 0, (0, 0), (0, 0)));
        let mut r = ds4_bt(0x20 | 0x01, 0x01 | 0x20, 0x01); // ✕ + cruceta derecha-arriba(1) ; L1 + Options ; PS
        r[10] = 200; r[11] = 90; r[3] = 255; r[4] = 0; // gatillos (USB 8, 9) y stick izq. a derecha/arriba
        seal_input(&mut r);
        let s = parse_ds4_any(&r).unwrap();
        assert!(s.buttons & btn::SOUTH != 0 && s.buttons & btn::UP != 0 && s.buttons & btn::RIGHT != 0);
        assert!(s.buttons & btn::LB != 0 && s.buttons & btn::START != 0 && s.buttons & btn::GUIDE != 0);
        assert_eq!((s.lt, s.rt), (200, 90));
        assert!(s.left.0 > 32000 && s.left.1 > 32000);
        assert_eq!(ds4_battery(&r), bat(55, true));
    }

    #[test]
    fn ds4_bluetooth_rechaza_crc_malo_y_tamanos_raros() {
        let mut r = ds4_bt(0x08, 0, 0);
        r[8] ^= 0x01; // un bit cambiado
        assert!(parse_ds4_any(&r).is_none());
        let ok = ds4_bt(0x08, 0, 0);
        assert!(parse_ds4_any(&ok[..77]).is_none());
        // el informe simple 0x01 de Bluetooth (10 bytes) se sigue entendiendo mientras no llega el 0x11
        let mut simple = [0u8; 10];
        simple[0] = 0x01; simple[1..5].copy_from_slice(&[128; 4]); simple[5] = 0x48;
        assert_eq!(parse_ds4_any(&simple).unwrap().buttons, btn::EAST);
    }

    fn ds_bt(x: u8, hat_face: u8, shoulders: u8, misc: u8) -> [u8; 78] {
        let mut r = [0u8; 78];
        r[0] = 0x31; r[1] = 0x10;
        r[2] = x; r[3] = 128; r[4] = 128; r[5] = 128; // sticks (USB 1..4 → +1)
        r[6] = 255; r[7] = 10; // gatillos (USB 5, 6)
        r[9] = hat_face; r[10] = shoulders; r[11] = misc; // botones (USB 8..10)
        r[54] = 0x19; // cargando, nivel 9
        seal_input(&mut r);
        r
    }

    #[test]
    fn dualsense_bluetooth_campos_y_bateria() {
        let r = ds_bt(255, 0x28, 0x10, 0x05);
        let s = parse_dualsense_any(&r).unwrap();
        assert_eq!((s.lt, s.rt), (255, 10));
        assert_eq!(s.buttons, btn::SOUTH | btn::BACK | btn::GUIDE | btn::MISC);
        assert!(s.left.0 > 32000);
        assert_eq!(dualsense_battery(&r), bat(95, true));
    }

    #[test]
    fn dualsense_bluetooth_rechaza_crc_malo_y_otros_informes() {
        let mut r = ds_bt(128, 0x08, 0, 0);
        r[77] ^= 0xFF;
        assert!(parse_dualsense_any(&r).is_none());
        let mut ds4_like = ds_bt(128, 0x08, 0, 0);
        ds4_like[0] = 0x11; // un 0x11 no es un informe de DualSense
        assert!(parse_dualsense_any(&ds4_like).is_none());
        assert!(parse_dualsense_any(&[]).is_none());
        // y por USB todo sigue igual
        let mut u = [0u8; 64];
        u[0] = 0x01; u[8] = 0x28;
        assert_eq!(parse_dualsense_any(&u).unwrap().buttons, btn::SOUTH);
    }
}
