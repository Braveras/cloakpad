//! Discovery and opening of physical controllers.
use crate::dualshock::HidPad;
use crate::generic::GenericPad;
use crate::platform::{device_key, instance_id_from_hid_path, is_virtual};
pub use crate::pad::Bus;
use crate::pad::{PadModel, PadState};
use crate::switch::SwitchPad;
use hidapi::{HidApi, HidResult};
use std::ffi::CString;

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// Stable controller identifier: PnP Instance ID on Windows (also used for HidHide);
    /// `<sysfs parent>/<HID device>` on Linux (its evdev nodes are derived from it).
    pub id: String,
    pub model: PadModel,
    /// Human-readable name (the model's, or the product's for generic ones).
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub path: CString,
    /// Controller connection (USB / Bluetooth / unknown).
    pub bus: Bus,
    /// Instance ID of ALL HID collections of the same controller (includes `id`; Bluetooth controllers often expose several):
    /// these are the ones that must be hidden together.
    pub all_ids: Vec<String>,
}

/// Specific pads (VID:PID + connection) a tester confirmed on real hardware, besides the models `PadModel::verified` covers.
/// A generic HID pad is only listed after a field report; the model alone does not make it verified.
const VERIFIED_PADS: &[(u16, u16, Bus)] = &[
    (0x045E, 0x02FF, Bus::Usb), // PowerA wired pad that identifies itself as "Xbox One For Windows" (USB), field report
];

impl DeviceInfo {
    /// Tested with real hardware: a verified model, or one of the field-reported pads above.
    pub fn verified(&self) -> bool {
        self.model.verified() || VERIFIED_PADS.contains(&(self.vid, self.pid, self.bus))
    }
}

/// Connection type of an HID device. The path / Instance ID wins when conclusive (`BTHENUM`, the HID profile
/// UUID, `HID\VID_`); otherwise hidapi's `bus_type()`.
pub fn bus_of(d: &hidapi::DeviceInfo, id: &str) -> Bus {
    let deduced = Bus::deduce(id);
    let deduced = if deduced == Bus::Unknown { Bus::deduce(&d.path().to_string_lossy()) } else { deduced };
    match (deduced, d.bus_type()) {
        (Bus::Unknown, hidapi::BusType::Usb) => Bus::Usb,
        (Bus::Unknown, hidapi::BusType::Bluetooth) => Bus::Bluetooth,
        (b, _) => b,
    }
}

pub fn model_for(vid: u16, pid: u16) -> Option<PadModel> {
    match (vid, pid) {
        (0x057E, 0x2009) => Some(PadModel::SwitchPro),
        (0x054C, 0x05C4) | (0x054C, 0x09CC) | (0x054C, 0x0BA0) => Some(PadModel::DualShock4),
        (0x054C, 0x0CE6) | (0x054C, 0x0DF2) => Some(PadModel::DualSense),
        _ => None,
    }
}

/// Controllers that Cloakpad recognizes but does NOT support yet (proprietary protocol that could not be
/// checked against public documentation). They are not listed as selectable nor fall into the generic reader.
/// Joy-Con (057E:2006/2007), GameCube adapter (057E:0337), Switch 2 (057E:2066/2067/2069/2073),
/// DualShock 3 (054C:0268, requires an activation report) and the whole Steam family (28DE).
pub const NOT_YET: &[(u16, u16)] = &[
    (0x057E, 0x2006), (0x057E, 0x2007), (0x057E, 0x0337),
    (0x057E, 0x2066), (0x057E, 0x2067), (0x057E, 0x2069), (0x057E, 0x2073),
    (0x054C, 0x0268),
];

pub fn not_yet(vid: u16, pid: u16) -> bool {
    vid == 0x28DE || NOT_YET.contains(&(vid, pid))
}

/// Lists the physical controllers (recognized and generic; without the virtual ones), one entry per controller.
/// Generic ones are experimental. If a controller exposes several HID collections, the Game Pad one is kept.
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
            (PadModel::Generic, _) => format!("Generic controller ({vid:04X}:{pid:04X})"),
            (m, _) => m.name().to_string(),
        };
        let bus = bus_of(d, &id);
        let info = DeviceInfo { all_ids: vec![id.clone()], id, model, name, vid, pid, path: d.path().to_owned(), bus };
        match out.iter_mut().find(|(x, _)| device_key(&x.id) == device_key(&info.id)) {
            None => out.push((info, d.usage())),
            // Prefer the Game Pad collection (0x05) over the Joystick (0x04).
            Some(slot) if slot.1 == 0x04 && d.usage() == 0x05 => *slot = (info, 0x05),
            Some(_) => {}
        }
    }
    let mut out: Vec<DeviceInfo> = out.into_iter().map(|(i, _)| i).collect();
    // All HID collections of the same controller (any usage), to hide them together.
    for info in &mut out {
        for d in api.device_list() {
            if let Some(other) = instance_id_from_hid_path(&d.path().to_string_lossy()) {
                if device_key(&other) == device_key(&info.id) && !info.all_ids.iter().any(|x| x.eq_ignore_ascii_case(&other)) {
                    info.all_ids.push(other);
                }
            }
        }
    }
    out
}

/// Input opened only to read raw reports (diagnostics). Applies each model's/bus's activation protocol
/// (and nothing else): Switch Pro handshake, feature report of PlayStation controllers over Bluetooth.
pub enum RawInput {
    Switch(crate::switch::ProController),
    Hid(HidPad),
    Generic(hidapi::HidDevice),
}

impl RawInput {
    pub fn open(api: &HidApi, info: &DeviceInfo) -> HidResult<Self> {
        match info.model {
            PadModel::SwitchPro => Ok(RawInput::Switch(crate::switch::ProController::open_path(api, &info.path, info.bus)?)),
            PadModel::Generic => Ok(RawInput::Generic(api.open_path(&info.path)?)),
            m => Ok(RawInput::Hid(HidPad::new(api.open_path(&info.path)?, m, info.bus))),
        }
    }

    pub fn read(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        match self {
            RawInput::Switch(p) => p.read_raw(buf, timeout_ms),
            RawInput::Hid(p) => p.read_raw(buf, timeout_ms),
            RawInput::Generic(d) => d.read_timeout(buf, timeout_ms),
        }
    }
}

/// Opened input controller, of any model.
pub enum Input {
    Switch(SwitchPad),
    Hid(HidPad),
    Generic(GenericPad),
}

impl Input {
    pub fn open(api: &HidApi, info: &DeviceInfo, auto_center: bool) -> HidResult<Self> {
        match info.model {
            PadModel::SwitchPro => Ok(Input::Switch(SwitchPad::open(api, &info.path, info.bus, auto_center)?)),
            PadModel::Generic => Ok(Input::Generic(GenericPad::new(api.open_path(&info.path)?)?)),
            m => Ok(Input::Hid(HidPad::new(api.open_path(&info.path)?, m, info.bus))),
        }
    }

    /// Measures the stick centers again (only the Switch Pro needs it).
    /// `None` if this controller needs no calibration.
    pub fn recalibrate(&mut self) -> Option<crate::switch::CalibReport> {
        match self { Input::Switch(p) => Some(p.recalibrate()), _ => None }
    }

    /// Switches between measured center and theoretical center.
    pub fn set_auto_center(&mut self, on: bool) {
        if let Input::Switch(p) = self { if on { p.recalibrate(); } else { p.use_theoretical_center(); } }
    }

    /// Battery of the physical controller, if already read and the model reports it.
    pub fn battery(&self) -> Option<crate::pad::Battery> {
        match self { Input::Switch(p) => p.battery(), Input::Hid(p) => p.battery(), Input::Generic(_) => None }
    }

    /// Motion from the last report read (once per report); `None` if the model has no IMU
    /// (`PadModel::has_motion`) or no new one has arrived.
    pub fn take_motion(&self) -> Option<crate::pad::Motion> {
        match self { Input::Switch(p) => p.take_motion(), _ => None }
    }

    /// Measures the gyroscope bias with the controller at rest. `None` if the controller has no gyroscope.
    pub fn calibrate_gyro(&mut self) -> Option<crate::switch::GyroCalOutcome> {
        match self { Input::Switch(p) => Some(p.calibrate_gyro()), _ => None }
    }

    /// Puts a Switch Pro's player lights back to "player 1" (no-op for other controllers).
    pub fn reassert_player_light(&self) {
        if let Input::Switch(p) = self { p.reassert_player_light(); }
    }

    /// Sends an output report (rumble). Generic controllers do not support writing.
    pub fn send_report(&self, data: &[u8]) -> HidResult<()> {
        match self {
            Input::Switch(p) => p.write_report(data),
            Input::Hid(p) => p.write_report(data),
            Input::Generic(_) => Err(hidapi::HidError::HidApiError { message: "this controller does not support output reports".into() }),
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
    fn field_reported_pads_are_verified_only_for_their_id_and_bus() {
        let mk = |vid, pid, bus, model| DeviceInfo { id: "x".into(), model, name: "n".into(), vid, pid, path: CString::new("x").unwrap(), bus, all_ids: vec![] };
        assert!(mk(0x045E, 0x02FF, Bus::Usb, PadModel::Generic).verified());
        assert!(!mk(0x045E, 0x02FF, Bus::Bluetooth, PadModel::Generic).verified()); // not tested over Bluetooth
        assert!(!mk(0x1234, 0x5678, Bus::Usb, PadModel::Generic).verified()); // other generic pads stay experimental
        assert!(mk(0x057E, 0x2009, Bus::Usb, PadModel::SwitchPro).verified());
    }

    #[test]
    fn unsupported() {
        assert!(not_yet(0x057E, 0x2006)); // Joy-Con L
        assert!(not_yet(0x057E, 0x0337)); // GameCube adapter
        assert!(not_yet(0x28DE, 0x1205)); // Steam Deck / Steam Controller
        assert!(!not_yet(0x057E, 0x2009)); // Switch Pro yes
        assert_eq!(model_for(0x054C, 0x0DF2), Some(PadModel::DualSense)); // DualSense Edge
        assert_eq!(model_for(0x18D1, 0x9400), None); // Stadia → generic
    }

    #[test]
    fn bus_from_path_or_instance_id() {
        let bs = '\\';
        // Windows, Switch Pro over USB and Bluetooth (hidapi path / PnP Instance ID)
        let usb = format!("HID{bs}VID_057E&PID_2009{bs}8&35C399E5&0&0000");
        let bt = format!("HID{bs}{{00001124-0000-1000-8000-00805F9B34FB}}_VID&0002057E_PID&2009{bs}9&1A2B3C4D&0&0000");
        assert_eq!(Bus::deduce(&usb), Bus::Usb);
        assert_eq!(Bus::deduce(&bt), Bus::Bluetooth);
        assert_eq!(Bus::deduce(&format!("{bs}{bs}?{bs}hid#vid_057e&pid_2009#8&35c399e5&0&0000#{{4d1e55b2-f16f-11cf-88cb-001111000030}}")), Bus::Usb);
        assert_eq!(Bus::deduce(&format!("{bs}{bs}?{bs}hid#{{00001124-0000-1000-8000-00805f9b34fb}}_vid&0002057e_pid&2009#9&1a2b&0&0000#{{4d1e55b2-f16f-11cf-88cb-001111000030}}")), Bus::Bluetooth);
        assert_eq!(Bus::deduce(&format!("BTHENUM{bs}DEV_B88AEC123456{bs}7&1&0&BLUETOOTHDEVICE_B88AEC123456")), Bus::Bluetooth);
        // Linux: Instance ID `<parent>/<bus>:<vid>:<pid>.<n>` (0003 USB, 0005 Bluetooth)
        assert_eq!(Bus::deduce("3-1.4.2:1.0/0003:057E:2009.0001"), Bus::Usb);
        assert_eq!(Bus::deduce("hci0:11/0005:057E:2009.0007"), Bus::Bluetooth);
        assert_eq!(Bus::deduce("/dev/hidraw0"), Bus::Unknown);
        assert_eq!(Bus::Bluetooth.id(), "bluetooth");
    }

    #[test]
    fn a_usb_and_a_bluetooth_pad_of_the_same_model_are_not_mixed() {
        let bs = '\\';
        let usb = format!("HID{bs}VID_057E&PID_2009{bs}8&35C399E5&0&0000");
        let bt = format!("HID{bs}{{00001124-0000-1000-8000-00805F9B34FB}}_VID&0002057E_PID&2009{bs}9&1A2B3C4D&0&0000");
        let bt2 = format!("HID{bs}{{00001124-0000-1000-8000-00805F9B34FB}}_VID&0002057E_PID&2009{bs}9&1A2B3C4D&0&0001");
        assert_ne!(device_key(&usb), device_key(&bt));
        assert_eq!(device_key(&bt), device_key(&bt2)); // the collections of the same BT controller are grouped
    }
}
