#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cloakpad_core::{
    autostart,
    diag::{self, Check},
    engine::{DeviceView, Engine},
    lock::{self, InstanceLock},
    output::OutputKind,
    procs,
    settings::{normalize_exe, Profile, Settings, Tuning},
};
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, RunEvent, State, WindowEvent,
};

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
    /// Cloak activo ahora (botón o perfil).
    enabled: bool,
    /// Lo que pidió el usuario con el botón.
    manual: bool,
    /// Activo por un perfil de juego.
    auto: bool,
    profile: Option<String>,
    hidden: bool,
    virtual_connected: bool,
    xinput_slot: Option<u32>,
    hz: f32,
    message: String,
    crashed: bool,
    /// Botones canónicos pulsados (por posición): S, E, W, N, LB, RB, LT, RT, UP…
    pressed: Vec<&'static str>,
    left: [f32; 2],
    right: [f32; 2],
    input: Option<Device>,
    devices: Vec<Device>,
    output: Output,
    settings: Settings,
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
        manual: s.manual,
        auto: s.auto,
        profile: s.profile,
        hidden: s.hidden,
        virtual_connected: s.virtual_connected,
        xinput_slot: s.xinput_slot,
        hz: s.hz,
        message: s.message,
        crashed: s.crashed,
        pressed,
        left,
        right,
        input: s.input.as_ref().map(Device::from),
        devices: s.devices.iter().map(Device::from).collect(),
        output: Output { id: s.output.id(), name: s.output.name(), family: s.output.family().id() },
        settings: s.settings,
    }
}

#[tauri::command]
fn set_enabled(on: bool, engine: State<Engine>) {
    engine.set_manual(on);
}

#[tauri::command]
fn set_output(id: String, engine: State<Engine>) {
    if let Some(kind) = OutputKind::from_id(&id) {
        engine.update(move |s| s.output = kind.id().into());
    }
}

#[tauri::command]
fn select_device(id: Option<String>, engine: State<Engine>) {
    engine.select_device(id);
}

#[tauri::command]
fn recalibrate(engine: State<Engine>) {
    engine.recalibrate();
}

#[tauri::command]
fn set_tuning(tuning: Tuning, engine: State<Engine>) {
    engine.update(move |s| s.tuning = tuning);
}

/// Opciones simples de tipo sí/no.
#[tauri::command]
fn set_option(key: String, on: bool, engine: State<Engine>) {
    engine.update(move |s| match key.as_str() {
        "auto_enable_on_launch" => s.auto_enable_on_launch = on,
        "keep_in_tray_when_active" => s.keep_in_tray_when_active = on,
        _ => {}
    });
}

#[tauri::command]
fn add_profile(exe: String, name: Option<String>, engine: State<Engine>) {
    let Some(exe) = normalize_exe(&exe) else { return };
    engine.update(move |s| {
        if s.profiles.iter().any(|p| p.exe == exe) { return; }
        let n = s.profiles.iter().filter_map(|p| p.id.strip_prefix('p').and_then(|n| n.parse::<u32>().ok())).max().unwrap_or(0) + 1;
        let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
        s.profiles.push(Profile { id: format!("p{n}"), name, exe, ..Default::default() });
    });
}

#[tauri::command]
fn remove_profile(id: String, engine: State<Engine>) {
    engine.update(move |s| s.profiles.retain(|p| p.id != id));
}

#[tauri::command]
fn set_profile_enabled(id: String, on: bool, engine: State<Engine>) {
    engine.update(move |s| if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.enabled = on });
}

/// `output` = None → usa la salida global.
#[tauri::command]
fn set_profile_output(id: String, output: Option<String>, engine: State<Engine>) {
    engine.update(move |s| if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) { p.output = output });
}

#[derive(Serialize)]
struct AppEntry {
    exe: String,
    title: String,
}

#[tauri::command]
fn list_apps(engine: State<Engine>) -> Vec<AppEntry> {
    let used: Vec<String> = engine.snapshot().settings.profiles.into_iter().map(|p| p.exe).collect();
    procs::visible_apps().into_iter().filter(|a| !used.contains(&a.exe)).map(|a| AppEntry { exe: a.exe, title: a.title }).collect()
}

#[tauri::command]
async fn diagnose(engine: State<'_, Engine>) -> Result<Vec<Check>, ()> {
    Ok(engine.diagnose())
}

#[tauri::command]
fn fix(what: String, engine: State<Engine>) {
    engine.fix(&what);
}

#[tauri::command]
fn get_autostart() -> bool {
    autostart::is_enabled()
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<bool, String> {
    autostart::set_enabled(on)?;
    Ok(autostart::is_enabled())
}

/// Con Cloak activo, cerrar la ventana la manda a la bandeja en vez de apagar el mando virtual.
fn keep_in_tray(app: &AppHandle) -> bool {
    let s = app.state::<Engine>().snapshot();
    s.enabled && s.settings.keep_in_tray_when_active && !s.crashed
}

/// Botón X de la barra de título propia (el cierre del sistema pasa por `on_window_event`).
#[tauri::command]
fn close_window(window: tauri::WebviewWindow, app: AppHandle) {
    if keep_in_tray(&app) { let _ = window.hide(); } else { app.exit(0); }
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn toggle_cloak(app: &AppHandle) {
    let engine = app.state::<Engine>();
    let on = engine.snapshot().enabled;
    engine.set_manual(!on);
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Abrir Cloakpad", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Activar Cloak", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &toggle, &PredefinedMenuItem::separator(app)?, &quit])?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("Cloakpad")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show_window(app),
            "toggle" => toggle_cloak(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() { b = b.icon(icon.clone()); }
    b.build(app)?;

    // El texto del menú y el tooltip siguen el estado real.
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let s = app.state::<Engine>().snapshot();
            if last != Some(s.enabled) {
                last = Some(s.enabled);
                let _ = toggle.set_text(if s.enabled { "Desactivar Cloak" } else { "Activar Cloak" });
                if let Some(t) = app.tray_by_id("main") {
                    let _ = t.set_tooltip(Some(if s.enabled { "Cloakpad — Cloak activo" } else { "Cloakpad" }));
                }
            }
        }
    });
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Proceso de prueba del diagnóstico (copia de este exe lanzada desde %TEMP%): no abre ventana.
    if args.first().map(String::as_str) == Some("--probe-visible") {
        std::process::exit(diag::probe_main(args.get(1).map(String::as_str).unwrap_or("")));
    }
    let minimized = args.iter().any(|a| a == "--minimized");

    // Una sola copia: la segunda solo trae al frente la primera. Se comprueba ANTES de crear el
    // motor, que restaura/modifica HidHide.
    let Some(_lock) = InstanceLock::acquire() else {
        // Un arranque automático (--minimized) no debe sacar la ventana de la instancia en bandeja.
        if !minimized { lock::focus_primary(); }
        return;
    };

    tauri::Builder::default()
        .manage(Engine::start())
        .invoke_handler(tauri::generate_handler![
            get_status, set_enabled, set_output, select_device, recalibrate, set_tuning, set_option,
            add_profile, remove_profile, set_profile_enabled, set_profile_output, list_apps, diagnose, fix,
            get_autostart, set_autostart, close_window
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if keep_in_tray(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            if let Err(e) = setup_tray(app.handle()) { eprintln!("No se pudo crear el icono de bandeja: {e}"); }
            // Sin bandeja no se puede arrancar oculto: nadie podría abrir la ventana.
            let has_tray = app.handle().tray_by_id("main").is_some();
            if !(minimized && has_tray) { show_window(app.handle()); }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error al construir la aplicación")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                // Al cerrar: detener el motor, que restaura las listas de HidHide.
                app.state::<Engine>().shutdown();
                lock::clear_pid_file();
            }
        });
}
