//! Nintendo Switch Pro Controller por USB y por Bluetooth (protocolo según
//! dekuNukem/Nintendo_Switch_Reverse_Engineering, `bluetooth_hid_notes.md`, `imu_sensor_notes.md`, `spi_flash_notes.md`).
//!
//! Por USB el mando se activa con los comandos `0x80` (sección «USB» de las notas). Por Bluetooth NO hay comandos
//! `0x80`: el mando empieza enviando informes simples `0x3F` y hay que pedirle el modo estándar con el subcomando
//! `0x03` (argumento `0x30`) dentro de un informe de salida `0x01` (contador, 8 bytes de vibración neutra,
//! subcomando, argumentos). Desde ahí el informe `0x30`, la respuesta `0x21` a los subcomandos (IMU `0x40`, SPI `0x10`,
//! luz de jugador `0x30`, vibración `0x48`) y la vibración HD (informe de salida `0x10`) tienen exactamente los mismos
//! offsets que por USB, así que el parseo es compartido. La diferencia práctica en Windows es el tamaño: el informe
//! de salida `0x01` por Bluetooth mide 49 bytes (id + 48), no 64, y un `write` de otro tamaño lo rechaza la pila HID.
//!
//! ⚠ La ruta Bluetooth está implementada según la documentación y probada con informes sintéticos, pero pendiente de
//! verificar con un mando real emparejado por Bluetooth.
use crate::pad::Bus;
use hidapi::{HidDevice, HidResult};

pub const VID: u16 = 0x057E;
pub const PID: u16 = 0x2009;

pub struct ProController {
    dev: HidDevice,
    counter: std::cell::Cell<u8>,
    /// Informes seguidos con el IMU a cero (ver `poll`: otro programa pudo apagarlo) y cuándo se le reenvió la orden.
    imu_zero_run: std::cell::Cell<u32>,
    imu_kick: std::cell::Cell<Option<Instant>>,
    /// Calibración del IMU leída de la SPI del mando (o la teórica si no respondió).
    imu: ImuCal,
    /// De dónde salió `imu` (para diagnóstico).
    imu_cal_source: ImuCalSource,
    bus: Bus,
    /// Bluetooth: informes simples 0x3F seguidos (el mando no está en modo estándar) y cuándo se le reenvió la orden.
    simple_run: std::cell::Cell<u32>,
    mode_kick: std::cell::Cell<Option<Instant>>,
}

/// Tamaño del informe de salida 0x01 (subcomandos): USB 64 bytes, Bluetooth 49 (id + 48).
pub const OUT_LEN_USB: usize = 64;
pub const OUT_LEN_BT: usize = 49;
/// Vibración neutra (HD rumble «parada») de los informes 0x01 y 0x10.
pub const RUMBLE_NEUTRAL: [u8; 8] = [0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40];

/// Informe de salida 0x01 con un subcomando: `[0x01, contador, 8 bytes de vibración neutra, subcomando, args…]`
/// rellenado con ceros hasta `len`.
pub fn subcommand_report(counter: u8, sub: u8, args: &[u8], len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len.max(11 + args.len())];
    buf[0] = 0x01;
    buf[1] = counter & 0x0F;
    buf[2..10].copy_from_slice(&RUMBLE_NEUTRAL);
    buf[10] = sub;
    buf[11..11 + args.len()].copy_from_slice(args);
    buf
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    pub buttons: u32, // bits: ver BUTTON_NAMES
    pub left: (u16, u16),
    pub right: (u16, u16),
    pub battery: u8,
    /// Las 3 muestras de IMU del informe 0x30 (cada una: acelerómetro xyz + giroscopio xyz, i16 crudos).
    pub imu: Option<[[i16; 6]; 3]>,
}

pub const BUTTON_NAMES: [&str; 22] = [
    "Y", "X", "B", "A", "SR_R", "SL_R", "R", "ZR", // byte 3
    "-", "+", "R3", "L3", "Home", "Cap", "?", "?", // byte 4
    "Down", "Up", "Right", "Left", "SR_L", "SL_L", // byte 5 (L y ZL abajo)
];

impl ProController {
    /// Abre ESE dispositivo concreto (por ruta), para no confundir dos mandos idénticos.
    pub fn open_path(api: &hidapi::HidApi, path: &std::ffi::CStr, bus: Bus) -> HidResult<Self> {
        let dev = api.open_path(path)?;
        let mut c = Self {
            dev, counter: Default::default(), imu_zero_run: Default::default(), imu_kick: Default::default(),
            imu: ImuCal::THEORETICAL, imu_cal_source: ImuCalSource::Theoretical,
            bus, simple_run: Default::default(), mode_kick: Default::default(),
        };
        c.handshake()?;
        Ok(c)
    }

    pub fn bus(&self) -> Bus { self.bus }

    /// Lee un informe tal cual llega (diagnóstico: `cloakpad-cli pad-info --probe`).
    pub fn read_raw(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        self.dev.read_timeout(buf, timeout_ms)
    }

    pub fn imu_cal(&self) -> &ImuCal { &self.imu }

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
        if self.bus == Bus::Bluetooth {
            // Sin comandos 0x80 (solo existen por USB). El mando está en modo simple (0x3F): se le pide el estándar 0x30,
            // esperando el ack 0x21; si la primera orden se pierde (mando recién despertado) se repite una vez.
            if self.subcommand_reply(0x03, &[0x30], IMU_REPLY_TIMEOUT)?.is_none() {
                let _ = self.subcommand_reply(0x03, &[0x30], IMU_REPLY_TIMEOUT)?;
            }
            // Vibración HD habilitada (0x48) y luz de jugador 1 (0x30): con ella el mando deja de parpadear «sin asignar».
            let _ = self.subcommand_reply(0x48, &[0x01], IMU_REPLY_TIMEOUT);
            let _ = self.subcommand_reply(0x30, &[0x01], IMU_REPLY_TIMEOUT);
        } else {
            // 0x01 estado/MAC, 0x02 handshake UART, 0x04 forzar solo-USB (sin timeout a Bluetooth)
            for cmd in [0x01u8, 0x02, 0x04] {
                self.send_usb(cmd)?;
            }
            // Modo de reporte completo 0x30
            self.subcommand(0x03, &[0x30])?;
        }
        // IMU: subcomando 0x40 (enable IMU) y calibración de la SPI. Todo esto es opcional: si el mando no
        // responde se sigue con la calibración teórica y la conexión no se ve afectada.
        let _ = self.subcommand_reply(0x40, &[0x01], IMU_REPLY_TIMEOUT);
        let (cal, src) = self.read_imu_cal();
        self.imu = cal;
        self.imu_cal_source = src;
        Ok(())
    }

    /// Envía un subcomando y espera su respuesta (informe 0x21 con el mismo id de subcomando en el byte 14),
    /// descartando los informes de entrada que lleguen mientras tanto. `Ok(None)` = sin respuesta a tiempo.
    fn subcommand_reply(&self, sub: u8, args: &[u8], timeout: Duration) -> HidResult<Option<[u8; 64]>> {
        self.subcommand(sub, args)?;
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            let mut r = [0u8; 64];
            let n = self.dev.read_timeout(&mut r, 50)?;
            if n >= 15 && r[0] == 0x21 && r[14] == sub { return Ok(Some(r)); }
        }
        Ok(None)
    }

    /// Lee `len` (≤ 29) bytes de la SPI flash del mando (subcomando 0x10). None si no responde o la respuesta
    /// no corresponde a esa dirección.
    fn spi_read(&self, addr: u32, len: u8) -> Option<Vec<u8>> {
        let a = addr.to_le_bytes();
        for _ in 0..2 {
            let r = self.subcommand_reply(0x10, &[a[0], a[1], a[2], a[3], len], IMU_REPLY_TIMEOUT).ok().flatten()?;
            if let Some(d) = parse_spi_reply(&r, addr, len) { return Some(d); }
        }
        None
    }

    /// Calibración del IMU: primero la de usuario (0x8026, válida si empieza por la marca B2 A1), luego la de
    /// fábrica (0x6020). Fuente: dekuNukem/Nintendo_Switch_Reverse_Engineering, spi_flash_notes.md
    /// («Factory configuration and calibration» / «User calibration»).
    fn read_imu_cal(&self) -> (ImuCal, ImuCalSource) {
        if let Some(m) = self.spi_read(0x8026, 26) {
            if m.len() == 26 && m[0] == 0xB2 && m[1] == 0xA1 {
                if let Some(c) = ImuCal::parse(&m[2..26]) { return (c, ImuCalSource::User); }
            }
        }
        if let Some(f) = self.spi_read(0x6020, 24) {
            if let Some(c) = ImuCal::parse(&f) { return (c, ImuCalSource::Factory); }
        }
        (ImuCal::THEORETICAL, ImuCalSource::Theoretical)
    }

    pub fn subcommand(&self, sub: u8, args: &[u8]) -> HidResult<()> {
        let len = if self.bus == Bus::Bluetooth { OUT_LEN_BT } else { OUT_LEN_USB };
        let buf = subcommand_report(self.counter.get(), sub, args, len);
        self.counter.set((self.counter.get() + 1) & 0x0F);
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
        // Bluetooth: si el mando vuelve de dormir o se reconecta en modo simple (0x3F), se repite la orden del modo estándar.
        if self.bus == Bus::Bluetooth && n > 0 {
            if r[0] == 0x3F {
                let run = self.simple_run.get() + 1;
                self.simple_run.set(run);
                if run >= SIMPLE_REPORTS_BEFORE_KICK && self.mode_kick.get().is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                    self.mode_kick.set(Some(Instant::now()));
                    let _ = self.subcommand(0x03, &[0x30]);
                }
            } else if r[0] == 0x30 {
                self.simple_run.set(0);
            }
        }
        let Some(s) = parse_standard(&r[..n]) else { return Ok(None) };
        let imu = s.imu;
        // Otro programa (p. ej. Steam al reaparecer el mando tras ocultarlo) puede apagar el IMU: el informe sigue
        // llegando pero con las muestras a cero. Un acelerómetro vivo nunca da 0 exacto en los tres ejes durante
        // 0,4 s, así que se reenvía «activar IMU» (como mucho una vez por segundo).
        if let Some(raw) = &imu {
            if raw.iter().all(|s| s[..3] == [0, 0, 0]) {
                let run = self.imu_zero_run.get() + 1;
                self.imu_zero_run.set(run);
                if run >= IMU_DEAD_REPORTS && self.imu_kick.get().is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                    self.imu_kick.set(Some(Instant::now()));
                    let _ = self.subcommand(0x40, &[0x01]);
                }
            } else {
                self.imu_zero_run.set(0);
            }
        }
        Ok(Some(s))
    }
}

/// Informes simples 0x3F seguidos (Bluetooth) tras los que se reenvía «modo estándar».
const SIMPLE_REPORTS_BEFORE_KICK: u32 = 20;

/// Informe estándar 0x30 (USB 64 bytes, Bluetooth 49 con el id incluido) → estado crudo. `None` si es otro informe o
/// viene truncado. Misma disposición por los dos buses: botones 3..6, stick izq. 6..9, der. 9..12, batería en el nibble alto
/// del byte 2 e IMU (3 muestras) en 13..49.
pub fn parse_standard(r: &[u8]) -> Option<State> {
    if r.len() < 12 || r[0] != 0x30 { return None; }
    let mut buttons = r[3] as u32 | (r[4] as u32) << 8 | (r[5] as u32) << 16;
    // L y ZL están en bits altos del byte 5: los dejamos en 0x40/0x80 → bits 22/23
    buttons &= 0x00FF_FFFF;
    let stick = |b: &[u8]| -> (u16, u16) {
        (b[0] as u16 | ((b[1] as u16 & 0x0F) << 8), (b[1] as u16 >> 4) | ((b[2] as u16) << 4))
    };
    let imu = (r.len() >= 49).then(|| parse_imu(&r[13..49]));
    Some(State { buttons, left: stick(&r[6..9]), right: stick(&r[9..12]), battery: r[2] >> 4, imu })
}

// ───────────────────────── IMU (giroscopio + acelerómetro) ─────────────────────────
//
// Fuentes: dekuNukem/Nintendo_Switch_Reverse_Engineering, `imu_sensor_notes.md` y `spi_flash_notes.md`.
// * Subcomando 0x40 con argumento 0x01 = activar el IMU.
// * El informe 0x30 trae 3 muestras de IMU de 12 bytes (bytes 13..49), una cada 5 ms: acelerómetro
//   x, y, z y giroscopio x, y, z, todo i16 little-endian.
// * Escala nominal con la configuración por defecto (acelerómetro ±8 G, giroscopio ±2000 °/s):
//   0,000244 g/LSB (= 1/4096) y 0,06103 °/s/LSB (= 2000/32768).
// * Calibración (SPI 0x6020 de fábrica; 0x8026 de usuario, tras la marca B2 A1): 24 bytes = origen del
//   acelerómetro (3×i16), «coeficiente de sensibilidad» del acelerómetro (3×i16), origen del giro (3×i16) y
//   coeficiente del giro (3×i16).
//
// Conversión usada, contrastada con el mando real de este proyecto (ver docs/FUNCIONES.md):
// * Acelerómetro:  g = raw · 4 / coef   (coef = 16384 → 1/4096 g/LSB). El «origen» NO se resta: con este mando,
//   restarlo daba |a| = 0,89 g en reposo (error del 11 %) y sin restarlo 1,02 g.
// * Giroscopio:  °/s = (raw − origen) · 936 / (coef − origen). El mando entrega coef = 15335 y
//   936/15343 = 0,06100 °/s/LSB, que coincide con la escala nominal ±2000 °/s sobre 16 bits (2000/32768 = 0,06103);
//   por eso la calibración teórica del giro es origen 0 y coef 15335 (la cifra de dekuNukem, 13371, con 936
//   daría 0,070 °/s/LSB, la sensibilidad de la hoja de datos del sensor a ±2000 °/s, y con 816 daría 0,0610).
//   El sentido físico (¿0,061 o 0,053 o 0,070?) se verifica girando el mando un ángulo conocido (visor «ángulo
//   acumulado» de la pestaña Giroscopio).

/// Tiempo máximo de espera de la respuesta a un subcomando del IMU / SPI.
const IMU_REPLY_TIMEOUT: Duration = Duration::from_millis(400);
/// Informes seguidos con el acelerómetro a cero tras los que se da el IMU por apagado y se reactiva.
const IMU_DEAD_REPORTS: u32 = 30;

const ACC_FULL_G: f32 = 4.0;
/// Fondo de escala del giroscopio (°/s) que corresponde a `coef - origen` de la calibración (lo usa también `gyrotest`).
pub const GYRO_FULL_DPS: f32 = 936.0;

/// Calibración del IMU en el marco de ejes del propio sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImuCal {
    pub acc_origin: [f32; 3],
    pub acc_coef: [f32; 3],
    pub gyro_origin: [f32; 3],
    pub gyro_coef: [f32; 3],
}

/// De dónde sale la calibración del IMU en uso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImuCalSource { User, Factory, Theoretical }

impl ImuCal {
    /// Valores teóricos (usados si el mando no entrega los suyos): escalas nominales ±8 G y ±2000 °/s.
    pub const THEORETICAL: ImuCal = ImuCal {
        acc_origin: [0.0; 3], acc_coef: [16384.0; 3], gyro_origin: [0.0; 3], gyro_coef: [15335.0; 3],
    };

    /// Interpreta los 24 bytes de calibración. None si salen valores absurdos (SPI sin calibrar o corrupta):
    /// los orígenes deben estar cerca de 0 y los coeficientes cerca de los nominales.
    pub fn parse(b: &[u8]) -> Option<ImuCal> {
        if b.len() < 24 { return None; }
        let v = |i: usize| i16::from_le_bytes([b[2 * i], b[2 * i + 1]]) as f32;
        let arr = |o: usize| [v(o), v(o + 1), v(o + 2)];
        let c = ImuCal { acc_origin: arr(0), acc_coef: arr(3), gyro_origin: arr(6), gyro_coef: arr(9) };
        let ok = |orig: &[f32; 3], coef: &[f32; 3], nominal: f32| {
            (0..3).all(|i| orig[i].abs() <= 4000.0 && (coef[i] - orig[i] - nominal).abs() <= nominal * 0.35)
        };
        (ok(&c.acc_origin, &c.acc_coef, 16384.0) && ok(&c.gyro_origin, &c.gyro_coef, 15335.0)).then_some(c)
    }

    /// Una muestra cruda (acelerómetro xyz, giroscopio xyz) → (g, °/s) en los ejes del sensor.
    pub fn convert(&self, raw: &[i16; 6]) -> ([f32; 3], [f32; 3]) {
        let mut a = [0.0; 3];
        let mut g = [0.0; 3];
        for i in 0..3 {
            a[i] = raw[i] as f32 * ACC_FULL_G / self.acc_coef[i];
            g[i] = (raw[3 + i] as f32 - self.gyro_origin[i]) * GYRO_FULL_DPS / (self.gyro_coef[i] - self.gyro_origin[i]);
        }
        (a, g)
    }
}

/// 36 bytes (3 muestras de 12) → 3 × [acc xyz, gyro xyz] crudos.
pub fn parse_imu(b: &[u8]) -> [[i16; 6]; 3] {
    let mut out = [[0i16; 6]; 3];
    for (k, s) in out.iter_mut().enumerate() {
        for (i, v) in s.iter_mut().enumerate() {
            let o = k * 12 + i * 2;
            *v = i16::from_le_bytes([b[o], b[o + 1]]);
        }
    }
    out
}

/// Respuesta a un SPI read (informe 0x21): ack en el byte 13 (bit 7), subcomando 0x10 en el 14, la dirección
/// repetida en 15..19, la longitud en 19 y los datos desde el 20. None si no es la respuesta pedida.
pub fn parse_spi_reply(r: &[u8], addr: u32, len: u8) -> Option<Vec<u8>> {
    let end = 20 + len as usize;
    if r.len() < end || r[0] != 0x21 || r[13] & 0x80 == 0 || r[14] != 0x10 { return None; }
    if r[15..19] != addr.to_le_bytes() || r[19] != len { return None; }
    Some(r[20..end].to_vec())
}

/// Cambio de ejes de sensor a ejes canónicos del mando (`pad::Motion`: x derecha, y delante, z arriba).
/// Determinado con el mando real y el acelerómetro (prueba del 2026-12-07, logs de `probar-giroscopio`): plano
/// la gravedad cae en +z; de pie sobre el morro, en +x del sensor; de canto con el lado derecho arriba, en
/// −y del sensor. Por tanto morro = x del sensor, derecha = −y del sensor, arriba = z. El giroscopio comparte
/// marco con el acelerómetro (verificado: la gravedad medida gira como predice el giro integrado), así que
/// se aplica igual a los dos.
pub fn imu_axes(v: [f32; 3]) -> [f32; 3] { [-v[1], v[0], v[2]] }

/// Media de las 3 muestras de un informe, convertida y en ejes canónicos (el sesgo del giro NO está restado).
pub fn motion_from_raw(cal: &ImuCal, raw: &[[i16; 6]; 3]) -> crate::pad::Motion {
    let (mut a, mut g) = ([0.0f32; 3], [0.0f32; 3]);
    for s in raw {
        let (sa, sg) = cal.convert(s);
        for i in 0..3 { a[i] += sa[i] / 3.0; g[i] += sg[i] / 3.0; }
    }
    crate::pad::Motion { gyro: imu_axes(g), accel: imu_axes(a) }
}

/// Media y desviación típica por eje de una serie de vectores.
pub fn mean_std(v: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let n = v.len().max(1) as f32;
    let mut m = [0.0; 3];
    for x in v { for i in 0..3 { m[i] += x[i] / n; } }
    let mut s = [0.0; 3];
    for x in v { for i in 0..3 { s[i] += (x[i] - m[i]).powi(2) / n; } }
    (m, [s[0].sqrt(), s[1].sqrt(), s[2].sqrt()])
}

/// Desviación típica máxima (°/s) para dar por «quieto» el mando al calibrar el giro, y sesgo máximo creíble.
pub const GYRO_REST_STD_MAX: f32 = 1.5;
pub const GYRO_BIAS_MAX: f32 = 30.0;
/// Duración de la calibración del giro y mínimo de informes válidos.
pub const GYRO_CAL_MS: u64 = 800;
pub const GYRO_CAL_MIN_SAMPLES: usize = 20;

/// Resultado de calibrar el sesgo del giroscopio en reposo.
#[derive(Clone, Debug, PartialEq)]
pub enum GyroCalOutcome {
    /// Sesgo aceptado (°/s por eje) y ruido (desviación típica, °/s).
    Done { bias: [f32; 3], noise: [f32; 3], samples: usize },
    /// Faltaron lecturas de movimiento.
    NoData { samples: usize },
    /// El mando se movió (o el sesgo es absurdo): se conserva el sesgo anterior.
    Moved { noise: [f32; 3], samples: usize },
}

/// Decide si una serie de lecturas del giro (°/s, mando en reposo) sirve para calibrar.
pub fn judge_gyro_rest(g: &[[f32; 3]]) -> GyroCalOutcome {
    if g.len() < GYRO_CAL_MIN_SAMPLES { return GyroCalOutcome::NoData { samples: g.len() }; }
    let (bias, noise) = mean_std(g);
    let still = noise.iter().all(|s| *s <= GYRO_REST_STD_MAX) && bias.iter().all(|b| b.abs() <= GYRO_BIAS_MAX);
    if still { GyroCalOutcome::Done { bias, noise, samples: g.len() } } else { GyroCalOutcome::Moved { noise, samples: g.len() } }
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
    /// Última muestra de movimiento sin recoger (`take_motion`).
    motion: std::cell::Cell<Option<crate::pad::Motion>>,
    /// Sesgo del giro en reposo (°/s, ejes canónicos), restado a cada muestra.
    gyro_bias: [f32; 3],
    left: StickCal,
    right: StickCal,
}

impl SwitchPad {
    pub const MODEL: PadModel = PadModel::SwitchPro;

    pub fn open(api: &hidapi::HidApi, path: &std::ffi::CStr, bus: Bus, auto_center: bool) -> HidResult<Self> {
        let pad = ProController::open_path(api, path, bus)?;
        let mut me = Self { pad, battery: Default::default(), motion: Default::default(), gyro_bias: [0.0; 3], left: StickCal::centered(2048.0, 2048.0), right: StickCal::centered(2048.0, 2048.0) };
        if auto_center { me.recalibrate(); }
        // Sesgo del giro en reposo al conectar; si el mando se está moviendo se queda en 0 (el botón
        // «Calibrar giroscopio» lo repite cuando se quiera).
        let _ = me.calibrate_gyro();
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
            if let Some(raw) = &s.imu {
                let mut m = motion_from_raw(self.pad.imu_cal(), raw);
                for i in 0..3 { m.gyro[i] -= self.gyro_bias[i]; }
                self.motion.set(Some(m));
            }
            switch_to_pad(&s, &self.left, &self.right)
        }))
    }

    /// Movimiento del último informe (una sola vez: devuelve None hasta el siguiente informe).
    pub fn take_motion(&self) -> Option<crate::pad::Motion> { self.motion.take() }

    /// Calibración del IMU en uso y de dónde sale.
    pub fn imu_cal(&self) -> (ImuCal, ImuCalSource) { (*self.pad.imu_cal(), self.pad.imu_cal_source) }

    /// Mide el sesgo del giroscopio con el mando quieto (`GYRO_CAL_MS`). Solo se acepta si el movimiento es
    /// mínimo (ruido ≤ `GYRO_REST_STD_MAX` °/s por eje); si no, se conserva el sesgo anterior.
    pub fn calibrate_gyro(&mut self) -> GyroCalOutcome {
        let mut g: Vec<[f32; 3]> = Vec::new();
        let end = Instant::now() + Duration::from_millis(GYRO_CAL_MS);
        while Instant::now() < end {
            if let Ok(Some(State { imu: Some(raw), .. })) = self.pad.poll() {
                g.push(motion_from_raw(self.pad.imu_cal(), &raw).gyro);
            }
        }
        let out = judge_gyro_rest(&g);
        if let GyroCalOutcome::Done { bias, .. } = &out { self.gyro_bias = *bias; }
        out
    }

    /// Sesgo del giro en uso (°/s).
    pub fn gyro_bias(&self) -> [f32; 3] { self.gyro_bias }

    /// Última batería leída (None hasta el primer informe válido).
    pub fn battery(&self) -> Option<crate::pad::Battery> { self.battery.get() }

    /// Informe de salida (vibración, ver `rumble`).
    pub fn write_report(&self, data: &[u8]) -> HidResult<()> { self.pad.write_report(data) }

    pub fn bus(&self) -> Bus { self.pad.bus() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(buttons: u32, left: (u16, u16), right: (u16, u16)) -> State {
        State { buttons, left, right, battery: 9, imu: None }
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

    // ── IMU ──
    fn cal_bytes(v: [i16; 12]) -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() }

    #[test]
    fn escala_teorica_del_imu() {
        let c = ImuCal::THEORETICAL;
        // 4096 LSB = 1 g (±8 G sobre 16 bits); 16384 LSB = 4 g
        let (a, g) = c.convert(&[4096, -4096, 0, 0, 0, 0]);
        assert!((a[0] - 1.0).abs() < 1e-6 && (a[1] + 1.0).abs() < 1e-6 && a[2] == 0.0, "{a:?}");
        assert_eq!(g, [0.0; 3]);
        // 0,06103 °/s por LSB: 16384 LSB = 1000 °/s
        let (_, g) = c.convert(&[0, 0, 0, 16384, 0, -1000]);
        assert!((g[0] - 1000.0).abs() < 1.0, "{g:?}");
        assert!((g[2] + 61.03).abs() < 0.05, "{g:?}");
    }

    #[test]
    fn calibracion_resta_origen_y_reescala() {
        // orígenes distintos de cero y coeficientes distintos por eje
        let b = cal_bytes([100, -50, 20, 16500, 16200, 16384, 30, -20, 10, 15400, 15300, 15335]);
        let c = ImuCal::parse(&b).expect("válida");
        // giro: en su origen da 0 °/s
        let (_, g) = c.convert(&[0, 0, 0, 30, -20, 10]);
        assert!(g.iter().all(|x| x.abs() < 1e-6), "{g:?}");
        // un coeficiente equivale a su fondo de escala: acelerómetro raw = coef → 4 g; giro origen + (coef − origen) → 936 °/s
        let (a, g) = c.convert(&[16500, 16200, 16384, 30 + (15400 - 30), 0, 0]);
        assert!(a.iter().all(|x| (x - 4.0).abs() < 1e-4), "{a:?}");
        assert!((g[0] - 936.0).abs() < 1e-2, "{g:?}");
        // el origen del acelerómetro no se resta (ver comentario del módulo)
        let (a, _) = c.convert(&[100, -50, 20, 0, 0, 0]);
        assert!(a[0] > 0.02, "{a:?}");
    }

    #[test]
    fn calibracion_absurda_se_descarta() {
        assert!(ImuCal::parse(&[0xFF; 24]).is_none()); // SPI sin escribir (−1 en todo)
        assert!(ImuCal::parse(&[0u8; 24]).is_none()); // coeficientes 0
        assert!(ImuCal::parse(&[0u8; 10]).is_none()); // corta
        let nominal = cal_bytes([0, 0, 0, 16384, 16384, 16384, 0, 0, 0, 15335, 15335, 15335]);
        assert_eq!(ImuCal::parse(&nominal), Some(ImuCal::THEORETICAL));
    }

    #[test]
    fn muestras_del_informe_0x30() {
        let mut b = vec![0u8; 36];
        b[0..2].copy_from_slice(&4096i16.to_le_bytes()); // muestra 0, acc x
        b[10..12].copy_from_slice(&(-300i16).to_le_bytes()); // muestra 0, gyro z
        b[12 + 6..12 + 8].copy_from_slice(&500i16.to_le_bytes()); // muestra 1, gyro x
        b[24 + 2..24 + 4].copy_from_slice(&(-1i16).to_le_bytes()); // muestra 2, acc y
        let r = parse_imu(&b);
        assert_eq!((r[0][0], r[0][5], r[1][3], r[2][1]), (4096, -300, 500, -1));
        // la media de las 3 muestras
        let m = motion_from_raw(&ImuCal::THEORETICAL, &[[3 * 4096, 0, 0, 0, 0, 0], [0; 6], [0; 6]]);
        assert!((m.accel[1] - 1.0).abs() < 1e-5, "{m:?}"); // x del sensor = morro = y canónico
    }

    /// Posturas medidas con el mando real (prueba del 2026-12-07): la gravedad que lee el sensor debe acabar
    /// en el eje canónico «arriba» (z) cuando está plano, en y (morro) cuando está de pie sobre el morro y en
    /// x (derecha) cuando está de canto con el lado derecho hacia arriba.
    #[test]
    fn ejes_canonicos_con_las_posturas_medidas() {
        let plano = imu_axes([-0.17, 0.0, 1.0]);
        assert!(plano[2] > 0.99 && plano[0].abs() < 0.01 && plano[1].abs() < 0.2, "{plano:?}");
        let de_pie = imu_axes([0.99, -0.01, 0.12]);
        assert!(de_pie[1] > 0.98, "{de_pie:?}");
        let canto = imu_axes([-0.21, -0.98, 0.0]);
        assert!(canto[0] > 0.97, "{canto:?}");
        // proper: no es una reflexión (determinante +1) → el giro no cambia de sentido
        let (x, y, z) = (imu_axes([1.0, 0.0, 0.0]), imu_axes([0.0, 1.0, 0.0]), imu_axes([0.0, 0.0, 1.0]));
        let det = x[0] * (y[1] * z[2] - y[2] * z[1]) - x[1] * (y[0] * z[2] - y[2] * z[0]) + x[2] * (y[0] * z[1] - y[1] * z[0]);
        assert!((det - 1.0).abs() < 1e-6, "det {det}");
    }

    // ── Bluetooth ──

    /// Informe estándar 0x30 de 49 bytes tal como lo entrega Windows por Bluetooth (id incluido).
    fn bt_0x30() -> [u8; 49] {
        let mut r = [0u8; 49];
        r[0] = 0x30;
        r[1] = 0x7B; // temporizador
        r[2] = 0x91; // batería llena + cargando, conexión 1
        r[3] = 0b0000_1010; // derecha: A (bit 3) y X (bit 1)
        r[4] = 0b0000_0010; // +
        r[5] = 0b0100_0001; // abajo (bit 0) y L (bit 6)
        // sticks de 12 bits empaquetados en 3 bytes cada uno (x en 0..12, y en 12..24)
        let (lx, ly, rx, ry) = (0x7F5u16, 0x801u16, 0x123u16, 0xEDCu16);
        r[6] = lx as u8; r[7] = ((lx >> 8) as u8 & 0x0F) | ((ly & 0x0F) << 4) as u8; r[8] = (ly >> 4) as u8;
        r[9] = rx as u8; r[10] = ((rx >> 8) as u8 & 0x0F) | ((ry & 0x0F) << 4) as u8; r[11] = (ry >> 4) as u8;
        r[12] = 0x80; // vibrador
        // IMU: muestra 0 con acelerómetro z = 4096 (1 g) y giro x = 100
        r[13 + 4..13 + 6].copy_from_slice(&4096i16.to_le_bytes());
        r[13 + 6..13 + 8].copy_from_slice(&100i16.to_le_bytes());
        r
    }

    #[test]
    fn informe_estandar_bluetooth_botones_sticks_bateria() {
        let s = parse_standard(&bt_0x30()).expect("0x30 válido");
        assert_eq!(s.buttons & S_A, S_A);
        assert_eq!(s.buttons & S_X, S_X);
        assert_eq!(s.buttons & S_PLUS, S_PLUS);
        assert_eq!(s.buttons & S_DOWN, S_DOWN);
        assert_eq!(s.buttons & S_L, S_L);
        assert_eq!(s.buttons & (S_B | S_Y | S_ZL | S_ZR), 0);
        assert_eq!(s.left, (0x7F5, 0x801));
        assert_eq!(s.right, (0x123, 0xEDC));
        assert_eq!(battery_from_nibble(s.battery), Some(crate::pad::Battery { percent: 100, charging: true }));
        // se traduce igual que por USB
        let p = switch_to_pad(&s, &CAL, &CAL);
        assert_eq!(p.buttons, btn::EAST | btn::NORTH | btn::START | btn::DOWN | btn::LB);
    }

    #[test]
    fn informe_estandar_bluetooth_imu() {
        let s = parse_standard(&bt_0x30()).unwrap();
        let raw = s.imu.expect("49 bytes traen IMU");
        assert_eq!((raw[0][2], raw[0][3], raw[1], raw[2]), (4096, 100, [0; 6], [0; 6]));
        let m = motion_from_raw(&ImuCal::THEORETICAL, &raw);
        assert!((m.accel[2] - 1.0 / 3.0).abs() < 1e-4, "{m:?}"); // la media de las 3 muestras
        assert!(m.gyro[1] > 1.9 && m.gyro[1] < 2.1, "{m:?}"); // 100·0,061/3 ≈ 2,03 °/s (x del sensor = y canónico)
        // un informe sin IMU (corto) sigue dando botones
        assert!(parse_standard(&bt_0x30()[..12]).unwrap().imu.is_none());
    }

    #[test]
    fn informes_que_no_son_0x30_se_ignoran() {
        let mut simple = [0u8; 12]; // informe simple 0x3F de Bluetooth: 12 bytes con el id
        simple[0] = 0x3F;
        assert!(parse_standard(&simple).is_none());
        let mut r = bt_0x30();
        r[0] = 0x21; // respuesta a un subcomando
        assert!(parse_standard(&r).is_none());
        assert!(parse_standard(&[]).is_none());
        assert!(parse_standard(&[0x30; 8]).is_none());
    }

    #[test]
    fn informe_de_activacion_por_bluetooth() {
        // subcomando 0x03 (modo de informe de entrada) = 0x30, con contador 5, de 49 bytes
        let r = subcommand_report(5, 0x03, &[0x30], OUT_LEN_BT);
        assert_eq!(r.len(), 49);
        assert_eq!(&r[..11], &[0x01, 0x05, 0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40, 0x03]);
        assert_eq!(r[11], 0x30);
        assert!(r[12..].iter().all(|b| *b == 0));
        // el contador es de 4 bits y da la vuelta
        assert_eq!(subcommand_report(0x17, 0x40, &[0x01], OUT_LEN_BT)[1], 0x07);
        // USB: mismo contenido, 64 bytes (comportamiento previo)
        let u = subcommand_report(0, 0x10, &[0x26, 0x80, 0x00, 0x00, 26], OUT_LEN_USB);
        assert_eq!((u.len(), u[0], u[10], &u[11..16]), (64, 0x01, 0x10, &[0x26u8, 0x80, 0, 0, 26][..]));
    }

    #[test]
    fn respuesta_spi() {
        let mut r = [0u8; 64];
        r[0] = 0x21; r[13] = 0x90; r[14] = 0x10;
        r[15..19].copy_from_slice(&0x6020u32.to_le_bytes());
        r[19] = 24;
        for i in 0..24 { r[20 + i] = i as u8; }
        let d = parse_spi_reply(&r, 0x6020, 24).unwrap();
        assert_eq!((d.len(), d[0], d[23]), (24, 0, 23));
        assert!(parse_spi_reply(&r, 0x8026, 24).is_none()); // otra dirección
        assert!(parse_spi_reply(&r, 0x6020, 20).is_none()); // otra longitud
        r[13] = 0x00; // sin ack
        assert!(parse_spi_reply(&r, 0x6020, 24).is_none());
        r[13] = 0x90; r[0] = 0x30; // no es un 0x21
        assert!(parse_spi_reply(&r, 0x6020, 24).is_none());
        assert!(parse_spi_reply(&r[..30], 0x6020, 24).is_none()); // truncada
    }

    #[test]
    fn calibracion_del_giro_en_reposo() {
        // ruido bajo con sesgo constante: se acepta y se mide el sesgo
        let g: Vec<[f32; 3]> = (0..60).map(|i| { let n = if i % 2 == 0 { 0.2 } else { -0.2 }; [1.5 + n, -2.0 - n, 0.7] }).collect();
        match judge_gyro_rest(&g) {
            GyroCalOutcome::Done { bias, noise, samples } => {
                assert_eq!(samples, 60);
                assert!((bias[0] - 1.5).abs() < 1e-4 && (bias[1] + 2.0).abs() < 1e-4 && (bias[2] - 0.7).abs() < 1e-4, "{bias:?}");
                assert!(noise.iter().all(|n| *n < 0.3));
            }
            o => panic!("{o:?}"),
        }
        // movimiento durante la medida: se rechaza
        let mv: Vec<[f32; 3]> = (0..60).map(|i| [if i < 30 { 0.0 } else { 90.0 }, 0.0, 0.0]).collect();
        assert!(matches!(judge_gyro_rest(&mv), GyroCalOutcome::Moved { .. }));
        // sesgo absurdo constante (mando girando sin parar)
        assert!(matches!(judge_gyro_rest(&vec![[200.0, 0.0, 0.0]; 60]), GyroCalOutcome::Moved { .. }));
        // casi sin lecturas
        assert!(matches!(judge_gyro_rest(&g[..5]), GyroCalOutcome::NoData { samples: 5 }));
        // tras restar el sesgo, el reposo da cero
        let (bias, _) = mean_std(&g);
        let after: Vec<[f32; 3]> = g.iter().map(|x| [x[0] - bias[0], x[1] - bias[1], x[2] - bias[2]]).collect();
        let (m, _) = mean_std(&after);
        assert!(m.iter().all(|x| x.abs() < 1e-4));
    }
}
