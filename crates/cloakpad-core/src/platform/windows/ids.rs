//! Backend Windows: identidad de dispositivos HID (Instance ID de PnP) y detección de mandos virtuales.
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_Get_Device_IDW, CM_Get_Parent, CM_Locate_DevNodeW, CR_SUCCESS};

/// Ruta HID de hidapi (con prefijo y guiones) → instance ID de PnP, p. ej. HID, VID_057E&PID_2009, 8&35C399E5&0&0000 unidos con barra invertida.
pub fn instance_id_from_hid_path(path: &str) -> Option<String> {
    let bs = '\u{5c}';
    let rest = path.strip_prefix(format!("{bs}{bs}?{bs}").as_str())?;
    let mut p = rest.split('#');
    let (a, b, c) = (p.next()?, p.next()?, p.next()?);
    Some([a, b, c].join("\u{5c}").to_uppercase())
}

/// Clave que agrupa las colecciones HID de un mismo mando: el Instance ID sin el sufijo final
/// de colección (`...&0000`, `...&0001`).
pub fn device_key(id: &str) -> &str {
    id.rfind('&').map_or(id, |i| &id[..i])
}

/// ¿Es un mando virtual creado por ViGEmBus (p. ej. el nuestro)? Se reconoce porque algún
/// ancestro en el árbol de dispositivos es un bus virtual `ROOT\...` (ViGEm = `ROOT\SYSTEM`);
/// un mando real cuelga de USB/PCI/Bluetooth, cuya cadena solo acaba en `ROOT\ACPI_HAL`.
pub fn is_virtual(instance_id: &str) -> bool {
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
    fn id_desde_ruta_hid() {
        let p = "\\\\?\\hid#vid_057e&pid_2009#8&35c399e5&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(instance_id_from_hid_path(p).unwrap(), "HID\\VID_057E&PID_2009\\8&35C399E5&0&0000");
        assert!(instance_id_from_hid_path("/dev/hidraw0").is_none());
    }
}
