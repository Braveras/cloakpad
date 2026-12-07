//! Vibración de vuelta al mando físico: lo que el juego envía al mando virtual (motores grande y
//! pequeño) se traduce al informe de salida del mando real. Todo aquí es lógica pura (sin E/S ni
//! reloj propio: el tiempo entra como parámetro) para poder probarla sin hardware.
//!
//! ## Switch Pro Controller (verificado en cuanto al formato; la sensación solo con el mando en la mano)
//!
//! Informe de salida `0x10` («solo vibración»), según dekuNukem/Nintendo_Switch_Reverse_Engineering,
//! `bluetooth_hid_notes.md` («OUTPUT 0x10», «Rumble data») y `rumble_data_table.md`:
//!
//! ```text
//! byte 0      0x10
//! byte 1      contador de paquetes, 0x0..0xF, +1 por paquete enviado (da la vuelta)
//! bytes 2..5  datos de vibración del actuador izquierdo (4 bytes)
//! bytes 6..9  datos de vibración del actuador derecho   (4 bytes)
//! ```
//!
//! Cada actuador son 4 bytes: banda alta (2 bytes) y banda baja (2 bytes):
//!
//! ```text
//! byte 0  = hf & 0xFF                      hf: frecuencia alta, 0x0004..0x01FC en pasos de 4
//! byte 1  = hf_amp + (hf >> 8)             hf_amp = índice_amplitud * 2 (0x00..0xC8 seguro)
//! byte 2  = lf + (lf_amp >> 8)             lf: frecuencia baja, 0x01..0x7F
//! byte 3  = lf_amp & 0xFF                  lf_amp = índice_amplitud / 2 + 0x40 (| 0x8000 si el índice es impar)
//! ```
//!
//! Frecuencia codificada: `enc = round(log2(freq / 10) * 32)`; `hf = (enc - 0x60) * 4`; `lf = enc - 0x40`.
//! Amplitud (0.0..1.0) a índice: `round(log2(amp * 8.7) * 32)` si amp > 0.23, `round(log2(amp * 17) * 16)`
//! si amp > 0.12, y 0 (apagado) por debajo. La tabla de la fuente marca como «máximo seguro» la amplitud 1.0
//! (índice 100: HA `C8`, LA `00 72`); las superiores «no son seguras para los actuadores resonantes lineales»,
//! así que aquí el índice se limita SIEMPRE a 100. El valor neutro (apagado) es `00 01 40 40` (320 Hz, 0.0; 160 Hz, 0.0).
//!
//! Conversión usada: motor GRANDE → banda baja a ~160 Hz; motor PEQUEÑO → banda alta a ~320 Hz; el mismo par de
//! datos en los dos actuadores. Es una aproximación simple (los motores de Xbox/PlayStation son masas giratorias,
//! los del Switch actuadores lineales), pero es segura y se nota.
//!
//! ## DualShock 4 / DualSense (EXPERIMENTAL, desactivado)
//!
//! Formatos de los informes de salida USB según el driver `hid-playstation` de Linux. No se han podido contrastar
//! con un mando real ni con documentación de primera mano en este entorno, así que solo se generan si se pide
//! explícitamente `experimental = true` (en el motor es una constante en `false`); los tests solo fijan el formato.

/// Vibración pedida por un juego: intensidad de cada motor (0..=255).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vibration {
    /// Motor grande (graves).
    pub large: u8,
    /// Motor pequeño (agudos).
    pub small: u8,
}

impl Vibration {
    pub const OFF: Vibration = Vibration { large: 0, small: 0 };
    pub fn is_off(self) -> bool { self == Self::OFF }
}

/// Aplica la fuerza global (0..=100 %) a los dos motores.
pub fn scale(v: Vibration, strength_pct: u8) -> Vibration {
    let p = strength_pct.min(100) as u32;
    let f = |m: u8| ((m as u32 * p + 50) / 100) as u8;
    Vibration { large: f(v.large), small: f(v.small) }
}

/// Qué vibración debe llevar el mando ahora: la del juego (si hay emulación y está activada) o la de la
/// prueba (si está en curso); apagada en cualquier otro caso. Ya escalada con la fuerza.
pub fn target(emulating: bool, enabled: bool, strength: u8, game: Vibration, test: Option<Vibration>) -> Vibration {
    if let Some(t) = test { return scale(t, strength); }
    if emulating && enabled { scale(game, strength) } else { Vibration::OFF }
}

// ───────────────────────── Switch Pro: datos de vibración HD ─────────────────────────

/// Frecuencia de la banda baja (Hz) y de la alta (Hz) usadas.
pub const LOW_HZ: f32 = 160.0;
pub const HIGH_HZ: f32 = 320.0;
/// Índice de amplitud máximo permitido (amplitud 1.0 = «máximo seguro» de la fuente).
pub const MAX_AMP_IDX: u8 = 100;

fn freq_code(hz: f32) -> u8 { ((hz.clamp(0.0, 1252.0) / 10.0).log2() * 32.0).round() as u8 }

/// Índice de amplitud (0 = apagado) de una amplitud 0.0..=1.0, limitado a [`MAX_AMP_IDX`].
pub fn amp_index(amp: f32) -> u8 {
    let amp = amp.clamp(0.0, 1.0);
    let idx = if amp > 0.23 { ((amp * 8.7).log2() * 32.0).round() }
        else if amp > 0.12 { ((amp * 17.0).log2() * 16.0).round() }
        else { 0.0 };
    (idx as u8).min(MAX_AMP_IDX)
}

/// Cuatro bytes de vibración de un actuador del Pro Controller.
pub fn switch_rumble_bytes(low_amp: f32, high_amp: f32) -> [u8; 4] {
    let hf: u16 = (freq_code(HIGH_HZ) as u16 - 0x60) * 4;
    let lf: u8 = freq_code(LOW_HZ) - 0x40;
    let hi = amp_index(high_amp);
    let lo = amp_index(low_amp);
    let hf_amp = hi * 2;
    let lf_amp: u16 = (lo / 2) as u16 + 0x40 + if lo % 2 == 1 { 0x8000 } else { 0 };
    [
        (hf & 0xFF) as u8,
        hf_amp + ((hf >> 8) & 0xFF) as u8,
        lf + ((lf_amp >> 8) & 0xFF) as u8,
        (lf_amp & 0xFF) as u8,
    ]
}

/// Informe de salida 0x10 completo (10 bytes; hidapi rellena hasta el tamaño del informe).
pub fn switch_report(counter: u8, v: Vibration) -> Vec<u8> {
    let d = switch_rumble_bytes(v.large as f32 / 255.0, v.small as f32 / 255.0);
    let mut r = vec![0x10, counter & 0x0F];
    r.extend_from_slice(&d);
    r.extend_from_slice(&d);
    r
}

// ───────────────────────── PlayStation (experimental) ─────────────────────────

/// DualShock 4 por USB: informe 0x05 de 32 bytes. Banderas de `hid-playstation`: valid_flag0 bit 0 = actualizar
/// motores. motor_right (pequeño) en el byte 4 y motor_left (grande) en el 5. No toca la barra de luz.
pub fn ds4_report(v: Vibration) -> Vec<u8> {
    let mut r = vec![0u8; 32];
    r[0] = 0x05;
    r[1] = 0x01;
    r[4] = v.small;
    r[5] = v.large;
    r
}

/// DualSense por USB: informe 0x02 de 63 bytes. valid_flag0 bits 0 (vibración compatible) y 1 (selección de
/// hápticos); valid_flag2 bit 2 (vibración compatible, firmware nuevo). motor_right (pequeño) en el byte 3 y
/// motor_left (grande) en el 4.
pub fn dualsense_report(v: Vibration) -> Vec<u8> {
    let mut r = vec![0u8; 63];
    r[0] = 0x02;
    r[1] = 0x01 | 0x02;
    r[3] = v.small;
    r[4] = v.large;
    r[40] = 0x04;
    r
}

// ───────────────────────── Conductor: cadencia, contador y apagado ─────────────────────────

/// Separación mínima entre informes (≤ 60 Hz).
pub const MIN_INTERVAL_MS: u64 = 17;
/// Con la vibración en marcha y sin cambios, se refresca a este ritmo (el mando no la mantiene solo).
pub const KEEPALIVE_MS: u64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Switch, Ds4, DualSense }

/// Decide QUÉ informe enviar y CUÁNDO para un modelo de mando. No hace E/S: devuelve los bytes.
#[derive(Debug)]
pub struct RumbleDriver {
    kind: Kind,
    counter: u8,
    cur: Vibration,
    last_ms: Option<u64>,
}

impl RumbleDriver {
    /// `None` si el modelo no admite vibración (o es PlayStation y no se activó `experimental`).
    pub fn new(model: crate::pad::PadModel, experimental: bool) -> Option<Self> {
        use crate::pad::PadModel::*;
        let kind = match model {
            SwitchPro => Kind::Switch,
            DualShock4 if experimental => Kind::Ds4,
            DualSense if experimental => Kind::DualSense,
            _ => return None,
        };
        Some(Self { kind, counter: 0, cur: Vibration::OFF, last_ms: None })
    }

    fn build(&mut self, v: Vibration) -> Vec<u8> {
        self.cur = v;
        match self.kind {
            Kind::Switch => {
                let r = switch_report(self.counter, v);
                self.counter = (self.counter + 1) & 0x0F;
                r
            }
            Kind::Ds4 => ds4_report(v),
            Kind::DualSense => dualsense_report(v),
        }
    }

    /// Un paso del bucle: informe a enviar ahora (si toca) para llegar a `target`.
    pub fn step(&mut self, now_ms: u64, target: Vibration) -> Option<Vec<u8>> {
        if target.is_off() && self.cur.is_off() { return None; }
        let wait = if target != self.cur { MIN_INTERVAL_MS } else { KEEPALIVE_MS };
        if self.last_ms.is_some_and(|l| now_ms.wrapping_sub(l) < wait) { return None; }
        self.last_ms = Some(now_ms);
        Some(self.build(target))
    }

    /// Informe de «vibración apagada», sin esperar a la cadencia y aunque ya constara apagada
    /// (al parar, desactivar Cloak, perder el mando o cerrar: mejor repetir que dejarlo vibrando).
    pub fn off(&mut self, now_ms: u64) -> Vec<u8> {
        self.last_ms = Some(now_ms);
        self.build(Vibration::OFF)
    }

    /// Informe para `v` sin esperar a la cadencia (prueba de vibración: se quiere ver el resultado del envío).
    pub fn force(&mut self, now_ms: u64, v: Vibration) -> Vec<u8> {
        self.last_ms = Some(now_ms);
        self.build(v)
    }

    /// ¿Está la vibración encendida según lo último enviado?
    pub fn is_on(&self) -> bool { !self.cur.is_off() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::PadModel;

    #[test]
    fn apagado_es_el_neutro_de_la_fuente() {
        assert_eq!(switch_rumble_bytes(0.0, 0.0), [0x00, 0x01, 0x40, 0x40]);
        let r = switch_report(0, Vibration::OFF);
        assert_eq!(r, vec![0x10, 0, 0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
    }

    #[test]
    fn indices_de_amplitud_de_la_tabla() {
        assert_eq!(amp_index(0.0), 0);
        assert_eq!(amp_index(0.1), 0);
        assert_eq!(amp_index(1.0), 100); // HA c8 / LA 00 72
        assert_eq!(amp_index(0.5), 68); // 0.501 = HA 88 / LA 00 62
        assert_eq!(amp_index(0.25), 36);
        assert_eq!(amp_index(0.28), 41);
        assert_eq!(amp_index(5.0), 100); // nunca por encima del máximo seguro
        assert_eq!(amp_index(f32::NAN), 0);
    }

    #[test]
    fn bytes_a_plena_amplitud() {
        // alta: hf=0x0100 → [0x00, 0xC8+0x01]; baja: lf=0x40, lf_amp=0x0072 → [0x40, 0x72]
        assert_eq!(switch_rumble_bytes(1.0, 1.0), [0x00, 0xC9, 0x40, 0x72]);
        // solo banda baja
        assert_eq!(switch_rumble_bytes(1.0, 0.0), [0x00, 0x01, 0x40, 0x72]);
        // solo banda alta
        assert_eq!(switch_rumble_bytes(0.0, 1.0), [0x00, 0xC9, 0x40, 0x40]);
        // índice impar → bit 0x8000 de lf_amp en el byte 2
        let b = switch_rumble_bytes(0.28, 0.0); // idx 41 → lf_amp 0x8054
        assert_eq!((b[2], b[3]), (0x40 + 0x80, 0x54));
    }

    #[test]
    fn nunca_supera_el_maximo_seguro() {
        for i in 0..=255u8 {
            for j in [0u8, 77, 255] {
                let r = switch_report(0, Vibration { large: i, small: j });
                let (hf_amp, lf_amp_lo) = (r[3] & 0xFE, r[5]);
                assert!(hf_amp <= 0xC8, "{r:02X?}");
                assert!(lf_amp_lo <= 0x72, "{r:02X?}");
                assert_eq!(r[2..6], r[6..10]); // mismo dato en los dos actuadores
            }
        }
    }

    #[test]
    fn escalado_de_fuerza() {
        let v = Vibration { large: 200, small: 100 };
        assert_eq!(scale(v, 100), v);
        assert_eq!(scale(v, 50), Vibration { large: 100, small: 50 });
        assert_eq!(scale(v, 0), Vibration::OFF);
        assert_eq!(scale(v, 250), v); // se limita a 100
        assert_eq!(scale(Vibration { large: 255, small: 255 }, 50), Vibration { large: 128, small: 128 });
    }

    #[test]
    fn objetivo_segun_estado() {
        let g = Vibration { large: 255, small: 10 };
        let test = Some(Vibration { large: 200, small: 200 });
        assert_eq!(target(true, true, 100, g, None), g);
        assert_eq!(target(false, true, 100, g, None), Vibration::OFF); // sin Cloak
        assert_eq!(target(true, false, 100, g, None), Vibration::OFF); // desactivada
        assert_eq!(target(true, true, 0, g, None), Vibration::OFF);
        assert_eq!(target(false, false, 50, g, test), Vibration { large: 100, small: 100 }); // la prueba manda
    }

    #[test]
    fn contador_incremental_0_a_15() {
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        let mut seen = vec![];
        let mut t = 0u64;
        for i in 0..20u8 {
            t += 20;
            let r = d.step(t, Vibration { large: i + 1, small: 0 }).unwrap();
            seen.push(r[1]);
        }
        let want: Vec<u8> = (0..20u8).map(|i| i % 16).collect();
        assert_eq!(seen, want);
    }

    #[test]
    fn cadencia_maxima_60_hz_y_refresco() {
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        let v = Vibration { large: 255, small: 0 };
        assert!(d.step(0, v).is_some());
        assert!(d.step(5, Vibration { large: 100, small: 0 }).is_none()); // demasiado pronto
        assert!(d.step(16, Vibration { large: 100, small: 0 }).is_none());
        assert!(d.step(17, Vibration { large: 100, small: 0 }).is_some());
        // sin cambios: refresco cada 50 ms
        assert!(d.step(40, Vibration { large: 100, small: 0 }).is_none());
        assert!(d.step(67, Vibration { large: 100, small: 0 }).is_some());
        // 1 s de cambios continuos nunca pasa de 60 informes
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        let n = (0..1000u64).filter(|t| d.step(*t, Vibration { large: (*t % 200 + 1) as u8, small: 0 }).is_some()).count();
        assert!(n <= 60, "{n}");
    }

    #[test]
    fn apagado_al_parar_y_a_la_fuerza() {
        let mut d = RumbleDriver::new(PadModel::SwitchPro, false).unwrap();
        assert!(d.step(0, Vibration::OFF).is_none()); // ya apagado: nada que enviar
        d.step(0, Vibration { large: 255, small: 255 }).unwrap();
        assert!(d.is_on());
        let off = d.step(20, Vibration::OFF).unwrap(); // el juego para
        assert_eq!(off[2..6], [0x00, 0x01, 0x40, 0x40]);
        assert!(!d.is_on());
        assert!(d.step(100, Vibration::OFF).is_none());
        // off() siempre devuelve el informe, aunque ya esté apagado y sin esperar la cadencia
        let again = d.off(101);
        assert_eq!(again[0], 0x10);
        assert_eq!(again[2..6], [0x00, 0x01, 0x40, 0x40]);
        d.step(200, Vibration { large: 9, small: 9 }).unwrap();
        let o = d.off(201); // 1 ms después: ignora la cadencia
        assert_eq!(o[3], 0x01);
        assert!(!d.is_on());
    }

    #[test]
    fn modelos_sin_soporte_o_experimentales() {
        assert!(RumbleDriver::new(PadModel::SwitchPro, false).is_some());
        assert!(RumbleDriver::new(PadModel::Generic, true).is_none());
        // PlayStation: desactivado salvo experimental
        assert!(RumbleDriver::new(PadModel::DualShock4, false).is_none());
        assert!(RumbleDriver::new(PadModel::DualSense, false).is_none());
        let mut d = RumbleDriver::new(PadModel::DualShock4, true).unwrap();
        assert_eq!(d.step(0, Vibration { large: 9, small: 3 }).unwrap(), ds4_report(Vibration { large: 9, small: 3 }));
        let mut d = RumbleDriver::new(PadModel::DualSense, true).unwrap();
        assert_eq!(d.off(0), dualsense_report(Vibration::OFF));
    }

    #[test]
    fn formato_de_informes_playstation() {
        let v = Vibration { large: 0xAA, small: 0x55 };
        let r = ds4_report(v);
        assert_eq!((r.len(), r[0], r[1], r[4], r[5]), (32, 0x05, 0x01, 0x55, 0xAA));
        assert!(r[6..9].iter().all(|b| *b == 0)); // no toca la barra de luz
        let r = dualsense_report(v);
        assert_eq!((r.len(), r[0], r[1], r[3], r[4], r[40]), (63, 0x02, 0x03, 0x55, 0xAA, 0x04));
    }
}
