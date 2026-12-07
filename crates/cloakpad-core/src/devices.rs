//! Descubrimiento y apertura de mandos físicos.
use crate::dualshock::HidPad;
use crate::generic::GenericPad;
use crate::platform::{device_key, instance_id_from_hid_path, is_virtual};
use crate::pad::{PadModel, PadState};
use crate::switch::SwitchPad;
use hidapi::{HidApi, HidResult};
use std::ffi::CString;

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// Identificador estable del mando: Instance ID de PnP en Windows (sirve también para HidHide);
    /// `<padre sysfs>/<dispositivo HID>` en Linux (de ahí se sacan sus nodos evdev).
    pub id: String,
    pub model: PadModel,
    /// Nombre legible (el del modelo, o el del producto para los genéricos).
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub path: CString,
}

pub fn model_for(vid: u16, pid: u16) -> Option<PadModel> {
    match (vid, pid) {
        (0x057E, 0x2009) => Some(PadModel::SwitchPro),
        (0x054C, 0x05C4) | (0x054C, 0x09CC) | (0x054C, 0x0BA0) => Some(PadModel::DualShock4),
        (0x054C, 0x0CE6) | (0x054C, 0x0DF2) => Some(PadModel::DualSense),
        _ => None,
    }
}

/// Mandos que Cloakpad reconoce pero NO soporta aún (protocolo propietario que no se ha podido
/// contrastar con documentación pública). No se listan como seleccionables ni caen en el lector genérico.
/// Joy-Con (057E:2006/2007), adaptador GameCube (057E:0337), Switch 2 (057E:2066/2067/2069/2073),
/// DualShock 3 (054C:0268, exige un informe de activación) y toda la familia Steam (28DE).
pub const NOT_YET: &[(u16, u16)] = &[
    (0x057E, 0x2006), (0x057E, 0x2007), (0x057E, 0x0337),
    (0x057E, 0x2066), (0x057E, 0x2067), (0x057E, 0x2069), (0x057E, 0x2073),
    (0x054C, 0x0268),
];

pub fn not_yet(vid: u16, pid: u16) -> bool {
    vid == 0x28DE || NOT_YET.contains(&(vid, pid))
}

/// Lista los mandos físicos (reconocidos y genéricos; sin los virtuales), una entrada por mando.
/// Los genéricos son experimentales. Si un mando expone varias colecciones HID se queda la de Game Pad.
pub fn list(api: &HidApi) -> Vec<DeviceInfo> {
    let mut out: Vec<(DeviceInfo, u16)> = Vec::new();
    for d in api.device_list() {
        let (vid, pid) = (d.vendor_id(), d.product_id());
        if !(d.usage_page() == 0x01 && matches!(d.usage(), 0x04 | 0x05)) || not_yet(vid, pid) { continue; }
        let Some(id) = instance_id_from_hid_path(&d.path().to_string_lossy()) else { continue };
        if is_virtual(&id) { continue; }
        let model = model_for(vid, pid).unwrap_or(PadModel::Generic);
        let name = match (model, d.product_string().map(str::trim)) {
            (PadModel::Generic, Some(s)) if !s.is_empty() => s.to_string(),
            (PadModel::Generic, _) => format!("Mando genérico ({vid:04X}:{pid:04X})"),
            (m, _) => m.name().to_string(),
        };
        let info = DeviceInfo { id, model, name, vid, pid, path: d.path().to_owned() };
        match out.iter_mut().find(|(x, _)| device_key(&x.id) == device_key(&info.id)) {
            None => out.push((info, d.usage())),
            // Prefiere la colección Game Pad (0x05) a la Joystick (0x04).
            Some(slot) if slot.1 == 0x04 && d.usage() == 0x05 => *slot = (info, 0x05),
            Some(_) => {}
        }
    }
    out.into_iter().map(|(i, _)| i).collect()
}

/// Mando de entrada abierto, de cualquier modelo.
pub enum Input {
    Switch(SwitchPad),
    Hid(HidPad),
    Generic(GenericPad),
}

impl Input {
    pub fn open(api: &HidApi, info: &DeviceInfo, auto_center: bool) -> HidResult<Self> {
        match info.model {
            PadModel::SwitchPro => Ok(Input::Switch(SwitchPad::open(api, &info.path, auto_center)?)),
            PadModel::Generic => Ok(Input::Generic(GenericPad::new(api.open_path(&info.path)?)?)),
            m => Ok(Input::Hid(HidPad::new(api.open_path(&info.path)?, m))),
        }
    }

    /// Vuelve a medir el centro de los sticks (solo el Switch Pro lo necesita).
    /// `None` si este mando no necesita calibración.
    pub fn recalibrate(&mut self) -> Option<crate::switch::CalibReport> {
        match self { Input::Switch(p) => Some(p.recalibrate()), _ => None }
    }

    /// Cambia entre centro medido y centro teórico.
    pub fn set_auto_center(&mut self, on: bool) {
        if let Input::Switch(p) = self { if on { p.recalibrate(); } else { p.use_theoretical_center(); } }
    }

    /// Batería del mando físico, si ya se ha leído y el modelo la informa.
    pub fn battery(&self) -> Option<crate::pad::Battery> {
        match self { Input::Switch(p) => p.battery(), Input::Hid(p) => p.battery(), Input::Generic(_) => None }
    }

    /// Movimiento del último informe leído (una sola vez por informe); `None` si el modelo no tiene IMU
    /// (`PadModel::has_motion`) o no ha llegado uno nuevo.
    pub fn take_motion(&self) -> Option<crate::pad::Motion> {
        match self { Input::Switch(p) => p.take_motion(), _ => None }
    }

    /// Mide el sesgo del giroscopio con el mando quieto. `None` si el mando no tiene giroscopio.
    pub fn calibrate_gyro(&mut self) -> Option<crate::switch::GyroCalOutcome> {
        match self { Input::Switch(p) => Some(p.calibrate_gyro()), _ => None }
    }

    /// Envía un informe de salida (vibración). Los mandos genéricos no admiten escritura.
    pub fn send_report(&self, data: &[u8]) -> HidResult<()> {
        match self {
            Input::Switch(p) => p.write_report(data),
            Input::Hid(p) => p.write_report(data),
            Input::Generic(_) => Err(hidapi::HidError::HidApiError { message: "este mando no admite informes de salida".into() }),
        }
    }

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        match self { Input::Switch(p) => p.poll(), Input::Hid(p) => p.poll(), Input::Generic(p) => p.poll() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_soportados() {
        assert!(not_yet(0x057E, 0x2006)); // Joy-Con L
        assert!(not_yet(0x057E, 0x0337)); // adaptador GameCube
        assert!(not_yet(0x28DE, 0x1205)); // Steam Deck / Steam Controller
        assert!(!not_yet(0x057E, 0x2009)); // Switch Pro sí
        assert_eq!(model_for(0x054C, 0x0DF2), Some(PadModel::DualSense)); // DualSense Edge
        assert_eq!(model_for(0x18D1, 0x9400), None); // Stadia → genérico
    }
}
