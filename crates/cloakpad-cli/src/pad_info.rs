//! `cloakpad-cli pad-info [--probe]`: lista cada dispositivo de juego HID (VID:PID, ruta, bus, usage page/usage) y, con
//! `--probe`, abre cada mando reconocido y muestra durante 2 s qué informes llegan (id y longitud). Pensado para que
//! el usuario pueda pasar la salida de un mando Bluetooth. No envía nada salvo el protocolo mínimo de activación de cada
//! modelo (handshake del Switch Pro; lectura del feature report de calibración en DualShock 4 / DualSense por Bluetooth).
use cloakpad_core::{devices::{self, Bus, RawInput}, dualshock, platform};
use hidapi::HidApi;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const PROBE_SECS: u64 = 2;

fn bus_label(b: Bus) -> &'static str {
    match b { Bus::Usb => "USB", Bus::Bluetooth => "Bluetooth", Bus::Unknown => "desconocido" }
}

/// `pad-info --json`: the same listing as machine-readable data (no probing).
fn run_json(api: &HidApi) -> i32 {
    use crate::out::{self, exit};
    let mut list = Vec::new();
    for d in api.device_list() {
        let (vid, pid) = (d.vendor_id(), d.product_id());
        let path = d.path().to_string_lossy().to_string();
        let id = platform::instance_id_from_hid_path(&path);
        let game = d.usage_page() == 0x01 && matches!(d.usage(), 0x04 | 0x05);
        if !game && devices::model_for(vid, pid).is_none() && !devices::not_yet(vid, pid) { continue; }
        let bus = devices::bus_of(d, id.as_deref().unwrap_or(""));
        let model = match devices::model_for(vid, pid) {
            Some(m) => serde_json::json!(m.id()),
            None if devices::not_yet(vid, pid) => serde_json::json!("unsupported"),
            None => serde_json::json!("generic"),
        };
        list.push(serde_json::json!({
            "vid_pid": format!("{vid:04X}:{pid:04X}"), "product": d.product_string(), "bus": bus.id(), "usage_page": d.usage_page(), "usage": d.usage(),
            "game_pad": game, "interface": d.interface_number(), "path": path, "instance_id": id,
            "virtual": id.as_deref().is_some_and(platform::is_virtual), "model": model,
        }));
    }
    out::ok(serde_json::json!({ "count": list.len(), "devices": list }), String::new);
    exit::OK
}

pub fn run(args: &[String]) -> i32 {
    let probe = args.iter().any(|a| a == "--probe");
    if crate::out::json_mode() {
        if probe { return crate::out::fail("usage", "--probe is interactive diagnostics output and has no --json form", crate::out::exit::USAGE); }
        return match HidApi::new() { Ok(a) => run_json(&a), Err(e) => crate::out::fail("failed", &format!("cannot start HID access: {e}"), crate::out::exit::ERROR) };
    }
    let api = match HidApi::new() { Ok(a) => a, Err(e) => { eprintln!("No se pudo iniciar hidapi: {e}"); return 1 } };
    let mut shown = 0;
    for d in api.device_list() {
        let (vid, pid) = (d.vendor_id(), d.product_id());
        let path = d.path().to_string_lossy().to_string();
        let id = platform::instance_id_from_hid_path(&path);
        let game = d.usage_page() == 0x01 && matches!(d.usage(), 0x04 | 0x05);
        if !game && devices::model_for(vid, pid).is_none() && !devices::not_yet(vid, pid) { continue; }
        shown += 1;
        let virt = id.as_deref().is_some_and(platform::is_virtual);
        let bus = devices::bus_of(d, id.as_deref().unwrap_or(""));
        println!("{:04X}:{:04X}  {}", vid, pid, d.product_string().unwrap_or("(sin nombre)"));
        println!("    bus: {} (hidapi: {:?}){}", bus_label(bus), d.bus_type(), if virt { "  [mando virtual]" } else { "" });
        println!("    usage page/usage: 0x{:04X}/0x{:04X}{}  interfaz: {}", d.usage_page(), d.usage(), if game { " (Game Pad/Joystick)" } else { "" }, d.interface_number());
        println!("    ruta: {path}");
        if let Some(i) = &id { println!("    instance id: {i}"); }
        match devices::model_for(vid, pid) {
            Some(m) => println!("    modelo: {}", m.name()),
            None if devices::not_yet(vid, pid) => println!("    modelo: reconocido pero NO soportado todavía"),
            None => println!("    modelo: genérico (lector HID genérico)"),
        }
    }
    if shown == 0 { println!("Ningún dispositivo de juego HID encontrado."); }
    if !probe { println!("\nCon --probe se abre cada mando y se muestran 2 s de informes."); return 0; }

    println!();
    let pads = devices::list(&api);
    if pads.is_empty() { println!("Nada que sondear: ningún mando reconocido."); return 0; }
    for info in &pads {
        println!("── Sondeo de {} ({:04X}:{:04X}, {}) ──", info.name, info.vid, info.pid, bus_label(info.bus));
        println!("    colecciones HID del mando: {}", info.all_ids.len());
        let raw = match RawInput::open(&api, info) {
            Ok(r) => r,
            Err(e) => { println!("    no se pudo abrir: {e}"); continue }
        };
        let mut seen: BTreeMap<(u8, usize), (u32, u32, Vec<u8>)> = BTreeMap::new(); // (id, len) → (n, crc ok, ejemplo)
        let end = Instant::now() + Duration::from_secs(PROBE_SECS);
        let mut buf = [0u8; 512];
        let mut err = None;
        while Instant::now() < end {
            match raw.read(&mut buf, 100) {
                Ok(0) => {}
                Ok(n) => {
                    let e = seen.entry((buf[0], n)).or_insert_with(|| (0, 0, buf[..n.min(24)].to_vec()));
                    e.0 += 1;
                    if matches!(buf[0], 0x11 | 0x31) && dualshock::bt_input_crc_ok(&buf[..n]) { e.1 += 1; }
                }
                Err(x) => { err = Some(x.to_string()); break }
            }
        }
        if let Some(x) = err { println!("    error de lectura: {x}"); }
        if seen.is_empty() { println!("    no llegó ningún informe en {PROBE_SECS} s (¿mando dormido o ocupado por otro programa?)"); }
        for ((id, len), (n, crc, ex)) in &seen {
            let crc = if matches!(id, 0x11 | 0x31) { format!("  CRC válido en {crc}/{n}") } else { String::new() };
            let hex: Vec<String> = ex.iter().map(|b| format!("{b:02X}")).collect();
            println!("    informe 0x{id:02X}  longitud {len:3}  x{n:<4} ({:.0}/s){crc}\n        ejemplo: {}", *n as f32 / PROBE_SECS as f32, hex.join(" "));
        }
    }
    0
}
