//! Descubrimiento y apertura de mandos físicos.
use crate::dualshock::HidPad;
use crate::generic::GenericPad;
use crate::hidhide::instance_id_from_hid_path;
use crate::pad::{PadModel, PadState};
use crate::switch::SwitchPad;
use hidapi::{HidApi, HidResult};
use std::ffi::CString;

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// Instance ID de PnP (sirve como identificador estable y para HidHide).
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

/// ¿Es un mando virtual creado por ViGEmBus (p. ej. el nuestro)? Se reconoce porque algún
/// ancestro en el árbol de dispositivos es un bus virtual `ROOT\...` (ViGEm = `ROOT\SYSTEM`);
/// un mando real cuelga de USB/PCI/Bluetooth, cuya cadena solo acaba en `ROOT\ACPI_HAL`.
#[cfg(windows)]
pub fn is_virtual(instance_id: &str) -> bool {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_Get_Device_IDW, CM_Get_Parent, CM_Locate_DevNodeW, CR_SUCCESS};
    let wide: Vec<u16> = instance_id.encode_utf16().chain([0]).collect();
    let mut node = 0u32;
    if unsafe { CM_Locate_DevNodeW(&mut node, wide.as_ptr(), 0) } != CR_SUCCESS { return false; }
    let root_prefix = format!("ROOT{}", '\u{5c}');
    for _ in 0..16 {
        let mut parent = 0u32;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS { return false; }
        let mut buf = [0u16; 512];
        if unsafe { CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) } != CR_SUCCESS { return false; }
        let id = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
        // Todo el árbol cuelga de ROOT\ACPI_HAL (legítimo); un bus virtual como ViGEm es ROOT\SYSTEM.
        let up = id.to_uppercase();
        if up.starts_with(&root_prefix) && !up.starts_with(&format!("{root_prefix}ACPI_HAL")) { return true; }
        node = parent;
    }
    false
}

#[cfg(not(windows))]
pub fn is_virtual(_: &str) -> bool { false }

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

/// Clave que agrupa las colecciones HID de un mismo mando: el Instance ID sin el sufijo final
/// de colección (`...&0000`, `...&0001`).
fn device_key(id: &str) -> &str {
    id.rfind('&').map_or(id, |i| &id[..i])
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

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        match self { Input::Switch(p) => p.poll(), Input::Hid(p) => p.poll(), Input::Generic(p) => p.poll() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clave_agrupa_colecciones() {
        let a = "HID\\VID_2DC8&PID_9021&MI_00\\7&1A2B&0&0000";
        let b = "HID\\VID_2DC8&PID_9021&MI_00\\7&1A2B&0&0001";
        let c = "HID\\VID_2DC8&PID_9021&MI_00\\7&FFFF&0&0000";
        assert_eq!(device_key(a), device_key(b));
        assert_ne!(device_key(a), device_key(c));
    }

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
