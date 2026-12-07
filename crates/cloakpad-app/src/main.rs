#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cloakpad_core::{engine::Engine, switch};
use serde::Serialize;
use tauri::{Manager, RunEvent, State};

#[derive(Serialize)]
struct Status {
    hidhide_ok: bool,
    vigem_ok: bool,
    pad_connected: bool,
    enabled: bool,
    hidden: bool,
    virtual_connected: bool,
    xinput_slot: Option<u32>,
    hz: f32,
    message: String,
    pressed: Vec<&'static str>,
    left: [f32; 2],
    right: [f32; 2],
}

/// Posición del stick en -1..1 (y positivo = arriba) para dibujar; el centro es aproximado.
fn stick(raw: (u16, u16)) -> [f32; 2] {
    let n = |v: u16| ((v as f32 - 2048.0) / 1500.0).clamp(-1.0, 1.0);
    [n(raw.0), n(raw.1)]
}

#[tauri::command]
fn get_status(engine: State<Engine>) -> Status {
    let s = engine.snapshot();
    let (mut pressed, mut left, mut right) = (Vec::new(), [0.0, 0.0], [0.0, 0.0]);
    if let Some(st) = s.state {
        for (i, name) in switch::BUTTON_NAMES.iter().enumerate() {
            if st.buttons >> i & 1 == 1 && *name != "?" { pressed.push(*name); }
        }
        if st.buttons >> 22 & 1 == 1 { pressed.push("L"); }
        if st.buttons >> 23 & 1 == 1 { pressed.push("ZL"); }
        left = stick(st.left);
        right = stick(st.right);
    }
    Status {
        hidhide_ok: s.hidhide_ok, vigem_ok: s.vigem_ok, pad_connected: s.pad_connected, enabled: s.enabled,
        hidden: s.hidden, virtual_connected: s.virtual_connected, xinput_slot: s.xinput_slot, hz: s.hz,
        message: s.message, pressed, left, right,
    }
}

#[tauri::command]
fn set_enabled(on: bool, engine: State<Engine>) {
    engine.set_enabled(on);
}

fn main() {
    tauri::Builder::default()
        .manage(Engine::start())
        .invoke_handler(tauri::generate_handler![get_status, set_enabled])
        .build(tauri::generate_context!())
        .expect("error al construir la aplicación")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // Al cerrar: detener el motor, que restaura las listas de HidHide.
                app.state::<Engine>().shutdown();
            }
        });
}
