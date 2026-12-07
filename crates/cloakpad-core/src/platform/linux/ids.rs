//! Device identity on Linux, from sysfs.
//!
//! hidapi (hidraw backend) gives paths like `/dev/hidraw3`. From that a stable identifier
//! `<parent>/<HID device>` is derived by looking at the real target of `/sys/class/hidraw/hidraw3/device`:
//!
//! ```text
//! /sys/devices/pci0000:00/.../usb1/1-2/1-2:1.0/0003:054C:09CC.0005
//!                                       └ parent ┘ └ HID device ┘      → "1-2:1.0/0003:054C:09CC.0005"
//! ```
//!
//! The HID device (`0003:054C:09CC.0005`) is also the name of `/sys/bus/hid/devices/<..>`,
//! from which its evdev nodes hang (`input/input*/event*`): that is how what must be grabbed is found.
//! The functions in this file that do not touch the file system are pure and are tested everywhere.
use std::path::{Path, PathBuf};

/// `"<parent>/<hid>"` from the canonical sysfs path of the HID device.
pub fn id_from_sysfs_path(canonical: &str) -> Option<String> {
    let mut it = canonical.trim_end_matches('/').rsplit('/');
    let hid = it.next().filter(|s| !s.is_empty())?;
    let parent = it.next().filter(|s| !s.is_empty())?;
    // A valid HID name is `BBBB:VVVV:PPPP.IIII`.
    parse_hid_name(hid)?;
    Some(format!("{parent}/{hid}"))
}

/// `(bus, vid, pid)` of a sysfs HID name: `0003:054C:09CC.0005` → `(3, 0x054C, 0x09CC)`.
pub fn parse_hid_name(name: &str) -> Option<(u16, u16, u16)> {
    let (ids, _inst) = name.split_once('.')?;
    let mut p = ids.split(':');
    let (b, v, d) = (p.next()?, p.next()?, p.next()?);
    if p.next().is_some() { return None; }
    Some((u16::from_str_radix(b, 16).ok()?, u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(d, 16).ok()?))
}

/// Name of the HID device inside the id (`...:09CC.0005`).
pub fn hid_name(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// Key that groups the interfaces of the same controller: the parent without the USB interface suffix
/// (`1-2:1.0` → `1-2`). Bluetooth parents (`hci0:11`) are left untouched so controllers are not mixed.
pub fn device_key(id: &str) -> &str {
    let parent = id.rsplit_once('/').map_or(id, |(p, _)| p);
    match parent.split_once(':') {
        Some((dev, iface)) if is_usb_device_name(dev) && is_usb_interface(iface) => dev,
        _ => parent,
    }
}

/// `1-2`, `3-1.4.2`, `usb1`… (`bus-puerto[.puerto]*`)
fn is_usb_device_name(s: &str) -> bool {
    let Some((bus, ports)) = s.split_once('-') else { return false };
    !bus.is_empty() && bus.bytes().all(|b| b.is_ascii_digit())
        && !ports.is_empty() && ports.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `1.0` (configuration.interface)
fn is_usb_interface(s: &str) -> bool {
    s.split_once('.').is_some_and(|(c, i)| !c.is_empty() && !i.is_empty() && c.bytes().chain(i.bytes()).all(|b| b.is_ascii_digit()))
}

/// Does the sysfs path belong to a virtual device (uhid, uinput…)? It does if it hangs under
/// `/sys/devices/virtual/`. A real controller hangs under `usb`/`pci`/`bluetooth`.
pub fn path_is_virtual(canonical: &str) -> bool {
    canonical.contains("/devices/virtual/")
}

/// `/dev/hidraw3` → `hidraw3`.
pub fn hidraw_name(dev_path: &str) -> Option<&str> {
    let b = dev_path.rsplit('/').next()?;
    let n = b.strip_prefix("hidraw")?;
    (!n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())).then_some(b)
}

/// Does the sysfs capabilities bitmap (`capabilities/key`: hexadecimal words separated
/// by spaces, most significant first, of `unsigned long` = 64 bits on x86-64) have bit `bit` set?
/// `word_bits` is 64 on 64-bit systems and 32 on 32-bit ones.
pub fn bitmap_has(bitmap: &str, bit: usize, word_bits: usize) -> bool {
    let words: Vec<&str> = bitmap.split_whitespace().collect();
    let idx_from_end = bit / word_bits;
    let Some(w) = words.len().checked_sub(1 + idx_from_end).and_then(|i| words.get(i)) else { return false };
    u64::from_str_radix(w, 16).is_ok_and(|v| v >> (bit % word_bits) & 1 == 1)
}

// ── file system access ──

const SYS: &str = "/sys";

/// Stable id of a controller from the hidraw path given by hidapi.
pub fn instance_id_from_hid_path(dev_path: &str) -> Option<String> {
    let name = hidraw_name(dev_path)?;
    let canonical = std::fs::canonicalize(Path::new(SYS).join("class/hidraw").join(name).join("device")).ok()?;
    id_from_sysfs_path(&canonical.to_string_lossy())
}

/// Is it a virtual HID device (e.g. a DualShock created with uhid by another program)?
pub fn is_virtual(id: &str) -> bool {
    std::fs::canonicalize(Path::new(SYS).join("bus/hid/devices").join(hid_name(id)))
        .map(|p| path_is_virtual(&p.to_string_lossy()))
        .unwrap_or(false)
}

/// `/dev/input/eventN` nodes of a HID device (all its `input*`: the controller, the touchpad,
/// the motion sensors… which the kernel exposes as separate devices).
pub fn event_nodes_of_hid(id: &str) -> Vec<PathBuf> {
    let input_dir = Path::new(SYS).join("bus/hid/devices").join(hid_name(id)).join("input");
    let mut out = Vec::new();
    let Ok(inputs) = std::fs::read_dir(input_dir) else { return out };
    for inp in inputs.flatten() {
        let Ok(children) = std::fs::read_dir(inp.path()) else { continue };
        for c in children.flatten() {
            let n = c.file_name().to_string_lossy().into_owned();
            if n.strip_prefix("event").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) {
                out.push(Path::new("/dev/input").join(n));
            }
        }
    }
    out.sort();
    out
}

/// PHYSICAL evdev nodes (`/dev/input/eventN`) whose `id/vendor` and `id/product` match (virtual ones are
/// excluded: our own virtual controller may have the same VID:PID).
pub fn event_nodes_by_usb_id(vid: u16, pid: u16) -> Vec<PathBuf> {
    nodes_by_usb_id(vid, pid, false)
}

fn nodes_by_usb_id(vid: u16, pid: u16, want_virtual: bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(Path::new(SYS).join("class/input")) else { return vec![] };
    let hex = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|s| u16::from_str_radix(s.trim(), 16).ok());
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .filter(|e| {
            let dev = e.path().join("device");
            let virt = std::fs::canonicalize(&dev).is_ok_and(|p| path_is_virtual(&p.to_string_lossy()));
            virt == want_virtual && hex(dev.join("id/vendor")) == Some(vid) && hex(dev.join("id/product")) == Some(pid)
        })
        .map(|e| Path::new("/dev/input").join(e.file_name()))
        .collect();
    out.sort();
    out
}

/// Like [`event_nodes_by_usb_id`] but only the VIRTUAL ones (uinput): for the self-test.
pub fn virtual_event_nodes_by_usb_id(vid: u16, pid: u16) -> Vec<PathBuf> {
    nodes_by_usb_id(vid, pid, true)
}

/// evdev nodes that look like a controller (declare `BTN_GAMEPAD`/`BTN_SOUTH`), excluding virtual ones.
pub fn gamepad_event_nodes() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(Path::new(SYS).join("class/input")) else { return vec![] };
    let word_bits = usize::BITS as usize;
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .filter(|e| {
            let dev = e.path().join("device");
            let is_pad = std::fs::read_to_string(dev.join("capabilities/key"))
                .is_ok_and(|k| bitmap_has(&k, super::abi::BTN_GAMEPAD as usize, word_bits));
            let virt = std::fs::canonicalize(&dev).is_ok_and(|p| path_is_virtual(&p.to_string_lossy()));
            is_pad && !virt
        })
        .map(|e| Path::new("/dev/input").join(e.file_name()))
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const USB: &str = "/sys/devices/pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/0003:054C:09CC.0005";
    const BT: &str = "/sys/devices/pci0000:00/0000:00:14.3/usb1/1-10/1-10:1.0/bluetooth/hci0/hci0:11/0005:057E:2009.0007";
    const UHID: &str = "/sys/devices/virtual/misc/uhid/0003:054C:09CC.0009";

    #[test]
    fn id_y_nombre() {
        assert_eq!(id_from_sysfs_path(USB).unwrap(), "1-2:1.0/0003:054C:09CC.0005");
        assert_eq!(hid_name("1-2:1.0/0003:054C:09CC.0005"), "0003:054C:09CC.0005");
        assert_eq!(id_from_sysfs_path(BT).unwrap(), "hci0:11/0005:057E:2009.0007");
        assert!(id_from_sysfs_path("/sys/devices/foo/bar").is_none()); // not a HID name
        assert!(id_from_sysfs_path("").is_none());
        assert_eq!(parse_hid_name("0005:057E:2009.0007"), Some((5, 0x057E, 0x2009)));
        assert_eq!(parse_hid_name("zzzz:057E:2009.0007"), None);
    }

    #[test]
    fn la_clave_agrupa_interfaces_usb_pero_no_mandos_bluetooth() {
        let a = "1-2:1.0/0003:054C:09CC.0005";
        let b = "1-2:1.1/0003:054C:09CC.0006";
        let c = "1-3:1.0/0003:054C:09CC.0007";
        assert_eq!(device_key(a), "1-2");
        assert_eq!(device_key(a), device_key(b));
        assert_ne!(device_key(a), device_key(c));
        assert_eq!(device_key("3-1.4.2:1.0/0003:2DC8:9021.0001"), "3-1.4.2");
        // two different Bluetooth controllers are not mixed
        assert_ne!(device_key("hci0:11/0005:057E:2009.0007"), device_key("hci0:12/0005:057E:2009.0008"));
    }

    #[test]
    fn dispositivos_virtuales() {
        assert!(path_is_virtual(UHID));
        assert!(!path_is_virtual(USB));
        assert!(!path_is_virtual(BT));
    }

    #[test]
    fn nombre_de_hidraw() {
        assert_eq!(hidraw_name("/dev/hidraw3"), Some("hidraw3"));
        assert_eq!(hidraw_name("/dev/hidraw"), None);
        assert_eq!(hidraw_name("/dev/input/event3"), None);
        assert_eq!(hidraw_name("\\\\?\\hid#vid"), None);
    }

    #[test]
    fn bitmap_de_capacidades() {
        // BTN_SOUTH = 0x130 = 304 → with 64-bit words: 5th from the end, bit 48
        assert!(bitmap_has("1000000000000 0 0 0 0", 304, 64)); // 0x1000000000000 = 1 << 48
        assert!(!bitmap_has("10000 0 0 0 0", 304, 64)); // only bit 16
        assert!(!bitmap_has("0 0 0 0", 304, 64)); // bitmap demasiado corto
        // with 32-bit words: 10th from the end, bit 16
        assert!(bitmap_has("10000 0 0 0 0 0 0 0 0 0", 304, 32));
        assert!(bitmap_has("1", 0, 64));
        assert!(bitmap_has("1 0 0", 128, 64));
        assert!(!bitmap_has("", 0, 64));
        assert!(!bitmap_has("xyz", 0, 64));
    }
}
