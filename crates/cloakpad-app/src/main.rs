#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cloakpad_core::{
    engine::{DeviceView, Engine},
    output::OutputKind,
};
use serde::Serialize;
use tauri::{Manager, RunEvent, State};

#[derive(Serialize)]
struct Device {
    id: String,
    name: &'static str,
    family: &'static str,
    verified: bool,
}

impl From<&DeviceView> for Device {
    fn from(d: &DeviceView) -> Self {
        Self { id: d.id.clone(), name: d.name, family: d.family, verified: d.verified }
    }
}

#[derive(Serialize)]
struct Output {
    id: &'static str,
    name: &'static str,
    family: &'static str,
}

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
    /// Botones canónicos pulsados (por posición): S, E, W, N, LB, RB, LT, RT, UP…
    pressed: Vec<&'static str>,
    left: [f32; 2],
    right: [f32; 2],
    input: Option<Device>,
    devices: Vec<Device>,
    output: Output,
}

fn norm(v: (i16, i16)) -> [f32; 2] {
    [v.0 as f32 / 32768.0, v.1 as f32 / 32768.0]
}

#[tauri::command]
fn get_status(engine: State<Engine>) -> Status {
    let s = engine.snapshot();
    let (mut pressed, mut left, mut right) = (Vec::new(), [0.0, 0.0], [0.0, 0.0]);
    if let Some(st) = s.state {
        pressed = st.pressed_names();
        left = norm(st.left);
        right = norm(st.right);
    }
    Status {
        hidhide_ok: s.hidhide_ok,
        vigem_ok: s.vigem_ok,
        pad_connected: s.pad_connected,
        enabled: s.enabled,
        hidden: s.hidden,
        virtual_connected: s.virtual_connected,
        xinput_slot: s.xinput_slot,
        hz: s.hz,
        message: s.message,
        pressed,
        left,
        right,
        input: s.input.as_ref().map(Device::from),
        devices: s.devices.iter().map(Device::from).collect(),
        output: Output { id: s.output.id(), name: s.output.name(), family: s.output.family().id() },
    }
}

#[tauri::command]
fn set_enabled(on: bool, engine: State<Engine>) {
    engine.set_enabled(on);
}

#[tauri::command]
fn set_output(id: String, engine: State<Engine>) {
    if let Some(kind) = OutputKind::from_id(&id) {
        engine.set_output(kind);
    }
}

#[tauri::command]
fn select_device(id: Option<String>, engine: State<Engine>) {
    engine.select_device(id);
}

fn main() {
    tauri::Builder::default()
        .manage(Engine::start())
        .invoke_handler(tauri::generate_handler![get_status, set_enabled, set_output, select_device])
        .build(tauri::generate_context!())
        .expect("error al construir la aplicación")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // Al cerrar: detener el motor, que restaura las listas de HidHide.
                app.state::<Engine>().shutdown();
            }
        });
}
