//! Estado de mando canónico. Todos los mandos de entrada se traducen a `PadState` y de él
//! se generan todas las salidas: así cualquier entrada sirve para cualquier salida.
//! Los botones se identifican por POSICIÓN física (sur/este/oeste/norte), no por su letra.

/// Máscara de botones canónicos.
pub mod btn {
    pub const SOUTH: u32 = 1 << 0; // Xbox A · PS ✕ · Nintendo B
    pub const EAST: u32 = 1 << 1; // Xbox B · PS ○ · Nintendo A
    pub const WEST: u32 = 1 << 2; // Xbox X · PS □ · Nintendo Y
    pub const NORTH: u32 = 1 << 3; // Xbox Y · PS △ · Nintendo X
    pub const LB: u32 = 1 << 4; // L1 · LB · L
    pub const RB: u32 = 1 << 5;
    pub const LSTICK: u32 = 1 << 6;
    pub const RSTICK: u32 = 1 << 7;
    pub const BACK: u32 = 1 << 8; // Select · Share/Create · Minus
    pub const START: u32 = 1 << 9; // Start · Options · Plus
    pub const GUIDE: u32 = 1 << 10; // Guide · PS · Home
    pub const UP: u32 = 1 << 11;
    pub const DOWN: u32 = 1 << 12;
    pub const LEFT: u32 = 1 << 13;
    pub const RIGHT: u32 = 1 << 14;
    pub const MISC: u32 = 1 << 15; // Captura (Switch) · Mute (DualSense)
    pub const TOUCH: u32 = 1 << 16; // clic del panel táctil
    /// L2/R2 como botón digital (los analógicos van aparte en lt/rt)
    pub const LT: u32 = 1 << 17;
    pub const RT: u32 = 1 << 18;

    pub const NAMES: [(&str, u32); 19] = [
        ("S", SOUTH), ("E", EAST), ("W", WEST), ("N", NORTH), ("LB", LB), ("RB", RB),
        ("L3", LSTICK), ("R3", RSTICK), ("BACK", BACK), ("START", START), ("GUIDE", GUIDE),
        ("UP", UP), ("DOWN", DOWN), ("LEFT", LEFT), ("RIGHT", RIGHT), ("MISC", MISC),
        ("TOUCH", TOUCH), ("LT", LT), ("RT", RT),
    ];
}

/// Tipo de conexión del mando físico.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bus {
    Usb,
    Bluetooth,
    #[default]
    Unknown,
}

impl Bus {
    /// Identificador estable (el que ve la interfaz).
    pub fn id(self) -> &'static str {
        match self { Bus::Usb => "usb", Bus::Bluetooth => "bluetooth", Bus::Unknown => "unknown" }
    }

    /// Deduce el bus por la ruta HID o el Instance ID cuando hidapi no lo informa.
    /// Windows: un mando Bluetooth clásico cuelga de `BTHENUM` y su HID lleva el UUID del perfil HID
    /// (`{00001124-0000-1000-8000-00805f9b34fb}`; BLE usa `BTHLEDEVICE` / `{00001812-...}`), y uno USB
    /// es `HID\VID_xxxx&PID_xxxx`. Linux: el Instance ID es `<padre>/<BUS>:<VID>:<PID>.<n>` con BUS 0005 = Bluetooth
    /// y 0003 = USB (`/dev/hidraw*` solo no dice nada).
    pub fn deduce(path_or_id: &str) -> Bus {
        let u = path_or_id.to_uppercase();
        let has = |s: &str| u.contains(s);
        if has("BTHENUM") || has("BTHLEDEVICE") || has("00001124-0000-1000-8000-00805F9B34FB") || has("00001812-0000-1000-8000-00805F9B34FB") || has("/0005:") {
            Bus::Bluetooth
        } else if has("HID#VID_") || has("HID\\VID_") || has("/0003:") || has("USB#") {
            Bus::Usb
        } else {
            Bus::Unknown
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub buttons: u32,
    pub lt: u8,
    pub rt: u8,
    /// Sticks normalizados: -32768..32767, Y positivo = arriba.
    pub left: (i16, i16),
    pub right: (i16, i16),
}

impl PadState {
    pub fn pressed_names(&self) -> Vec<&'static str> {
        btn::NAMES.iter().filter(|(_, m)| self.buttons & m != 0).map(|(n, _)| *n).collect()
    }
}

/// Batería del mando físico (no forma parte de `PadState`, que es `Copy` y va al mando virtual).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// Movimiento del mando físico (giroscopio + acelerómetro), ya en unidades físicas y con el sesgo de reposo
/// del giro restado. Va por un canal aparte (como la batería) porque `PadState` es `Copy`, viaja al mando
/// virtual y lo comparan muchos tests: el movimiento solo lo usa el módulo `gyro`.
///
/// Ejes del mando (Switch Pro, ver `switch::imu_axes`): x = hacia la derecha, y = hacia delante (lejos del
/// jugador), z = hacia arriba con el mando plano y los sticks hacia arriba. Giro con la regla de la mano derecha.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Motion {
    /// Velocidad angular en grados por segundo.
    pub gyro: [f32; 3],
    /// Aceleración en g (en reposo, la gravedad: |accel| ≈ 1).
    pub accel: [f32; 3],
}

/// Familia de nombres de botones (para etiquetar en la interfaz).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Nintendo,
    Xbox,
    PlayStation,
}

impl Family {
    pub fn id(self) -> &'static str {
        match self { Family::Nintendo => "nintendo", Family::Xbox => "xbox", Family::PlayStation => "playstation" }
    }
}

/// Modelos de mando físico reconocidos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadModel {
    SwitchPro,
    DualShock4,
    DualSense,
    /// Cualquier otro Joystick/Game Pad HID, leído según su descriptor (experimental).
    Generic,
}

impl PadModel {
    pub fn id(self) -> &'static str {
        match self { PadModel::SwitchPro => "switchpro", PadModel::DualShock4 => "ds4", PadModel::DualSense => "dualsense", PadModel::Generic => "generic" }
    }
    pub fn name(self) -> &'static str {
        match self { PadModel::SwitchPro => "Switch Pro Controller", PadModel::DualShock4 => "DualShock 4", PadModel::DualSense => "DualSense", PadModel::Generic => "Mando genérico" }
    }
    pub fn family(self) -> Family {
        match self { PadModel::SwitchPro => Family::Nintendo, PadModel::Generic => Family::Xbox, _ => Family::PlayStation }
    }
    /// ¿Entrega movimiento (giroscopio + acelerómetro) que Cloakpad sepa leer?
    /// Hoy solo el Switch Pro. Para añadir DualShock 4 / DualSense: el informe de entrada 0x01 (USB) trae el
    /// giroscopio y el acelerómetro en i16 (DS4: bytes 13..25; DualSense: 16..28), con su calibración en el
    /// informe de características (0x02 DS4 / 0x05 DualSense). Habría que parsearlos en `dualshock.rs`,
    /// devolverlos como `Motion` y poner aquí `true` para ese modelo.
    pub fn has_motion(self) -> bool {
        matches!(self, PadModel::SwitchPro)
    }
    /// ¿Probado con hardware real por el autor?
    pub fn verified(self) -> bool {
        matches!(self, PadModel::SwitchPro)
    }
}

/// Convierte un eje de 8 bits sin signo (0..255, centro 128) a i16 con el signo indicado.
pub fn axis_u8(v: u8, invert: bool) -> i16 {
    let c = (v as i32 - 128) * 257; // 0→-32896, 255→32639 (≈ rango completo)
    let c = c.clamp(-32768, 32767) as i16;
    if invert { c.saturating_neg() } else { c }
}

/// Decodifica un hat de 4 bits (0=N, 1=NE, … 7=NO, 8+=ninguno) a botones de cruceta.
pub fn hat_to_dpad(h: u8) -> u32 {
    use btn::*;
    match h & 0x0F {
        0 => UP, 1 => UP | RIGHT, 2 => RIGHT, 3 => DOWN | RIGHT,
        4 => DOWN, 5 => DOWN | LEFT, 6 => LEFT, 7 => UP | LEFT,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ejes_u8() {
        assert_eq!(axis_u8(128, false), 0);
        assert!(axis_u8(255, false) > 32000);
        assert!(axis_u8(0, false) < -32000);
        assert!(axis_u8(0, true) > 32000); // invertido: y de PlayStation (abajo+) → arriba+
    }

    #[test]
    fn hat() {
        assert_eq!(hat_to_dpad(0), btn::UP);
        assert_eq!(hat_to_dpad(3), btn::DOWN | btn::RIGHT);
        assert_eq!(hat_to_dpad(8), 0);
        assert_eq!(hat_to_dpad(15), 0);
    }

    #[test]
    fn nombres_pulsados() {
        let s = PadState { buttons: btn::SOUTH | btn::START, ..Default::default() };
        assert_eq!(s.pressed_names(), vec!["S", "START"]);
    }
}
