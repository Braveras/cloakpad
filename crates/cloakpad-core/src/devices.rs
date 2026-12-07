//! Descubrimiento y apertura de mandos físicos.
use crate::dualshock::HidPad;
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

/// Lista los mandos físicos reconocidos (sin los virtuales), sin repetidos.
pub fn list(api: &HidApi) -> Vec<DeviceInfo> {
    let mut out: Vec<DeviceInfo> = Vec::new();
    for d in api.device_list() {
        let Some(model) = model_for(d.vendor_id(), d.product_id()) else { continue };
        if !(d.usage_page() == 0x01 && matches!(d.usage(), 0x04 | 0x05)) { continue; }
        let Some(id) = instance_id_from_hid_path(&d.path().to_string_lossy()) else { continue };
        if out.iter().any(|x| x.id == id) || is_virtual(&id) { continue; }
        out.push(DeviceInfo { id, model, vid: d.vendor_id(), pid: d.product_id(), path: d.path().to_owned() });
    }
    out
}

/// Mando de entrada abierto, de cualquier modelo.
pub enum Input {
    Switch(SwitchPad),
    Hid(HidPad),
}

impl Input {
    pub fn open(api: &HidApi, info: &DeviceInfo, auto_center: bool) -> HidResult<Self> {
        match info.model {
            PadModel::SwitchPro => Ok(Input::Switch(SwitchPad::open(api, &info.path, auto_center)?)),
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

    pub fn poll(&self) -> HidResult<Option<PadState>> {
        match self { Input::Switch(p) => p.poll(), Input::Hid(p) => p.poll() }
    }
}
