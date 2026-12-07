//! Motor: un hilo que detecta mandos, lee el elegido y, según la política (botón del usuario +
//! perfiles por juego), lo oculta con HidHide y emite el mando virtual. Publica un `Snapshot`.
//!
//! Todo lo que toca el ocultador (HidHide en Windows, que solo admite un handle abierto) vive en este
//! hilo, y la
//! interfaz se comunica con él por un canal, así que no hay candados que se puedan envenenar.
use crate::{
    applog, cloak,
    devices::{self, DeviceInfo, Input},
    diag::{self, Check},
    output::OutputKind,
    pad::{Battery, Motion, PadState},
    platform::{self, HideGuard, Hider, VirtualGamepad, VirtualPad, HIDER_NAME},
    policy::Policy,
    procs,
    rumble::{self, RumbleDriver, Vibration},
    settings::Settings,
    tuning::{self, TuningState},
};
use hidapi::HidApi;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Descripción de un mando físico para la interfaz.
#[derive(Clone, Debug)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub family: &'static str,
    pub verified: bool,
    /// El mando entrega movimiento (giroscopio + acelerómetro).
    pub has_motion: bool,
    /// Conexión: "usb" | "bluetooth" | "unknown".
    pub bus: &'static str,
}

impl From<&DeviceInfo> for DeviceView {
    fn from(d: &DeviceInfo) -> Self {
        Self { id: d.id.clone(), name: d.name.clone(), vid: d.vid, pid: d.pid, family: d.model.family().id(), verified: d.model.verified(), has_motion: d.model.has_motion(), bus: d.bus.id() }
    }
}

/// Estado de la última recalibración, para que la interfaz pueda dar feedback.
#[derive(Clone, Debug)]
pub struct Calib {
    /// Contador: cambia en cada recalibración (la interfaz lo usa para mostrar un aviso nuevo).
    pub id: u32,
    /// "running" | "done" | "warn" | "na" | "error"
    pub state: &'static str,
    pub text: String,
}

/// Aviso persistente: la sesión anterior terminó sin restaurar HidHide (cierre inesperado).
/// Se mantiene hasta que el usuario lo descarta.
#[derive(Clone, Debug)]
pub struct Recovery {
    /// `true` = el mando ya se restauró; `false` = falló y se sigue reintentando.
    pub ok: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    /// El mecanismo que oculta el mando está disponible (HidHide en Windows, evdev en Linux).
    /// El nombre del campo se conserva por compatibilidad con la interfaz.
    pub hidhide_ok: bool,
    /// El mecanismo que crea el mando virtual está disponible (ViGEmBus en Windows, uinput en Linux).
    pub vigem_ok: bool,
    pub pad_connected: bool,
    /// Cloak está activo ahora (por el botón o por un perfil).
    pub enabled: bool,
    /// Lo que el usuario pidió con el botón (puede diferir de `enabled` por los perfiles).
    pub manual: bool,
    /// Activo gracias a un perfil, no al botón.
    pub auto: bool,
    pub profile: Option<String>,
    /// Perfil «usar el mando directamente» que tiene a Cloak en pausa (ver `policy::Decision::paused_by`).
    pub paused_by: Option<String>,
    pub hidden: bool,
    pub virtual_connected: bool,
    pub xinput_slot: Option<u32>,
    /// Lo que ven los juegos (tras remapeo y ajustes).
    pub state: Option<PadState>,
    /// Lo que entrega el mando físico (ya normalizado, sin ajustes del usuario).
    pub raw: Option<PadState>,
    pub calib: Option<Calib>,
    /// Batería del mando físico (si el modelo la informa y ya se ha leído).
    pub battery: Option<Battery>,
    /// Último movimiento del mando físico (giroscopio en °/s sin sesgo, acelerómetro en g), si el modelo lo tiene.
    pub motion: Option<Motion>,
    /// Estado de la última calibración del giroscopio (mismo formato que `calib`).
    pub gyro_calib: Option<Calib>,
    /// Vista previa en vivo del giroscopio: salida resultante, puerta, ratchet y flick stick (`gyro::GyroInfo`).
    pub gyro_info: crate::gyro::GyroInfo,
    /// La plataforma puede mover el ratón (giroscopio → ratón).
    pub mouse_supported: bool,
    /// Restauración tras un cierre inesperado, pendiente de que el usuario la descarte.
    pub recovery: Option<Recovery>,
    pub hz: f32,
    pub message: String,
    /// El hilo del motor murió por un error interno: hay que reiniciar la aplicación.
    pub crashed: bool,
    /// La capa Shift está activa (el botón Shift configurado está pulsado).
    pub shift_active: bool,
    /// El mando de entrada en uso admite vibración (y se le puede devolver la del juego).
    pub rumble_supported: bool,
    /// Mando de entrada en uso.
    pub input: Option<DeviceView>,
    /// Todos los mandos detectados (para elegir).
    pub devices: Vec<DeviceView>,
    pub output: OutputKind,
    pub settings: Settings,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            hidhide_ok: false, vigem_ok: false, pad_connected: false, enabled: false, manual: false, auto: false,
            profile: None, paused_by: None, hidden: false, virtual_connected: false, xinput_slot: None, state: None, raw: None, calib: None, battery: None, motion: None, gyro_calib: None, gyro_info: Default::default(), mouse_supported: platform::mouse_supported(), recovery: None, hz: 0.0,
            shift_active: false, rumble_supported: false,
            message: String::new(), crashed: false, input: None, devices: vec![], output: OutputKind::Xbox360,
            settings: Settings::default(),
        }
    }
}

type Update = Box<dyn FnOnce(&mut Settings) + Send>;

enum Cmd {
    Manual(bool),
    Update(Update),
    Select(Option<String>),
    Recalibrate,
    /// Mide el sesgo del giroscopio con el mando quieto.
    CalibrateGyro,
    Diagnose(mpsc::Sender<Vec<Check>>),
    Fix(String),
    /// Desactiva Cloak y fuerza la restauración de HidHide desde la copia de seguridad.
    RestoreNow(mpsc::Sender<Result<String, String>>),
    DismissRecovery,
    /// Vibra 0,4 s el mando físico (verifica que el informe se envía) y responde con el resultado.
    TestRumble(mpsc::Sender<Result<(), String>>),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

struct Shared {
    snap: Mutex<Snapshot>,
    quit: std::sync::atomic::AtomicBool,
}

pub struct Engine {
    shared: Arc<Shared>,
    tx: Mutex<mpsc::Sender<Cmd>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    /// Arranca el motor. El llamador debe haber obtenido antes el `InstanceLock`: este motor
    /// restaura/modifica HidHide y dos motores a la vez se pisarían.
    pub fn start() -> Self {
        let (mut settings, warn) = Settings::load();
        settings = settings.sanitized();
        let mut msg = warn.unwrap_or_default();
        if !msg.is_empty() { applog::warn(format!("Ajustes: {msg}")); }
        applog::info(format!(
            "Ajustes cargados: salida {}, {} perfil(es), vibración {}, giroscopio {:?}",
            settings.output, settings.profiles.len(), settings.rumble_enabled, settings.tuning.gyro.mode
        ));
        let mut recovery = None;
        // Si una sesión anterior murió sin restaurar HidHide, lo arreglamos antes de nada.
        if cloak::has_pending_backup() {
            let (r, ok) = match cloak::restore() {
                Ok(()) => ("Se restauró la configuración de HidHide de una sesión anterior.".to_string(), true),
                Err(e) => (format!("No se pudo restaurar HidHide de una sesión anterior: {e}"), false),
            };
            if ok { applog::warn(format!("Restauración al arrancar: {r}")); } else { applog::error(format!("Restauración al arrancar: {r}")); }
            recovery = Some(Recovery {
                ok,
                text: if ok { "Cloakpad se cerró mal la última vez; tu mando se ha restaurado.".into() }
                      else { "Cloakpad se cerró mal la última vez y no se pudo restaurar tu mando todavía; se reintentará solo.".into() },
            });
            msg = if msg.is_empty() { r } else { format!("{msg} {r}") };
        }
        let shared = Arc::new(Shared {
            snap: Mutex::new(Snapshot { message: msg, recovery, settings: settings.clone(), output: output_of(&settings.output), ..Default::default() }),
            quit: Default::default(),
        });
        let (tx, rx) = mpsc::channel();
        let s = shared.clone();
        let thread = std::thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| worker(&s, rx, settings)));
            if r.is_err() {
                applog::error("El hilo del motor terminó por un error interno (pánico); se muestra el aviso en la interfaz.");
                // Al desenrollar se soltaron la emulación y el guard: HidHide ya está restaurado.
                let mut sn = lock(&s.snap);
                sn.crashed = true;
                sn.enabled = false;
                sn.hidden = false;
                sn.virtual_connected = false;
                sn.pad_connected = false;
                sn.message = "Error interno: el motor se detuvo (el mando físico vuelve a estar visible). Reinicia Cloakpad.".into();
            }
        });
        Self { shared, tx: Mutex::new(tx), thread: Mutex::new(Some(thread)) }
    }

    fn send(&self, c: Cmd) { let _ = lock(&self.tx).send(c); }

    pub fn snapshot(&self) -> Snapshot { lock(&self.shared.snap).clone() }
    /// Botón principal del usuario.
    pub fn set_manual(&self, on: bool) { self.send(Cmd::Manual(on)); }
    /// Cambia ajustes de forma atómica dentro del motor (se sanean y se guardan).
    pub fn update(&self, f: impl FnOnce(&mut Settings) + Send + 'static) { self.send(Cmd::Update(Box::new(f))); }
    /// Elige el mando de entrada por su id; `None` = automático.
    pub fn select_device(&self, id: Option<String>) { self.send(Cmd::Select(id)); }
    pub fn recalibrate(&self) { self.send(Cmd::Recalibrate); }
    /// «Calibrar giroscopio»: el estado va a `Snapshot::gyro_calib`. Bloquea el motor ~0,8 s.
    pub fn calibrate_gyro(&self) { self.send(Cmd::CalibrateGyro); }
    pub fn fix(&self, what: &str) { self.send(Cmd::Fix(what.to_string())); }
    /// El usuario descarta el aviso de «cierre inesperado».
    pub fn dismiss_recovery(&self) { self.send(Cmd::DismissRecovery); }

    /// «Probar vibración»: vibra 0,4 s el mando físico y se apaga solo. Devuelve el motivo si no se puede.
    pub fn test_rumble(&self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.send(Cmd::TestRumble(tx));
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| Err("El motor no respondió a tiempo.".into()))
    }

    /// «Restaurar mi mando»: apaga Cloak (suelta el mando virtual) y fuerza la restauración de las
    /// listas de HidHide desde la copia. Se ejecuta en el hilo del motor (único dueño de HidHide).
    pub fn restore_now(&self) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        self.send(Cmd::RestoreNow(tx));
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| Err("El motor no respondió a tiempo.".into()))
    }

    /// Ejecuta el diagnóstico en el hilo del motor. Bloquea hasta 15 s.
    pub fn diagnose(&self) -> Vec<Check> {
        let (tx, rx) = mpsc::channel();
        self.send(Cmd::Diagnose(tx));
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| {
            vec![Check { level: diag::Level::Error, title: "Diagnóstico".into(), detail: "El motor no respondió a tiempo.".into(), fix: None }]
        })
    }

    /// Detiene el hilo y espera a que restaure HidHide. Idempotente.
    pub fn shutdown(&self) {
        self.shared.quit.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(t) = lock(&self.thread).take() {
            let _ = t.join();
            applog::info("Motor detenido (HidHide restaurado).");
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) { self.shutdown(); }
}

/// «DualSense 054C:0CE6 (usb)»: modelo, VID:PID y conexión (sin identificadores del equipo).
fn describe_device(d: &DeviceInfo) -> String {
    format!("{} {:04X}:{:04X} ({}, modelo {})", d.name, d.vid, d.pid, d.bus.id(), d.model.id())
}

/// Anota en el registro los mandos que aparecen o desaparecen respecto a la última vez.
fn log_device_changes(devices: &[DeviceInfo], logged: &mut Vec<String>) {
    let now: Vec<String> = devices.iter().map(describe_device).collect();
    for d in &now { if !logged.contains(d) { applog::info(format!("Mando detectado: {d}")); } }
    for d in logged.iter() { if !now.contains(d) { applog::info(format!("Mando ya no detectado: {d}")); } }
    *logged = now;
}

fn output_of(id: &str) -> OutputKind { OutputKind::from_id(id).unwrap_or(OutputKind::Xbox360) }

/// Qué mando usar: el elegido por id; si no está, uno del mismo modelo que el preferido; si no, el primero.
pub fn pick_device<'a>(devices: &'a [DeviceInfo], sel: Option<&str>, pref_model: Option<&str>) -> Option<&'a DeviceInfo> {
    sel.and_then(|id| devices.iter().find(|d| d.id == id))
        .or_else(|| pref_model.and_then(|m| devices.iter().find(|d| d.model.id() == m)))
        .or_else(|| devices.first())
}

/// Todo lo que existe solo mientras hay emulación. Al soltarlo: se desconecta el mando virtual
/// y, por el orden de campos, después se restauran las listas de HidHide.
struct Emulation {
    vpad: VirtualPad,
    kind: OutputKind,
    slot: Option<u32>,
    /// Vibración que piden los juegos al mando virtual (si el backend/salida la notifica).
    vib_rx: Option<std::sync::mpsc::Receiver<Vibration>>,
    _guard: HideGuard,
}

impl Drop for Emulation {
    fn drop(&mut self) { self.vpad.unplug(); }
}

fn start_emulation(dev: &DeviceInfo, kind: OutputKind) -> Result<Emulation, String> {
    // Antes de ocultar nada: si el mando virtual no está disponible (ViGEmBus / uinput), ocultar el
    // físico solo dejaría al usuario sin mando.
    platform::virtual_check()?;
    let guard = HideGuard::hide_all(&dev.all_ids).map_err(|e| format!("No se pudo ocultar el mando con {HIDER_NAME}: {e}"))?;
    let mut vpad = VirtualPad::plug(kind)?;
    let slot = vpad.xinput_slot();
    let vib_rx = vpad.vibration();
    Ok(Emulation { vpad, kind, slot, vib_rx, _guard: guard })
}

/// Vibración de PlayStation (DualShock 4 / DualSense): sin contrastar con hardware, desactivada.
const EXPERIMENTAL_PS_RUMBLE: bool = false;
/// Duración y fuerza (antes de aplicar el ajuste) de «Probar vibración».
const TEST_RUMBLE_MS: u64 = 400;
const TEST_RUMBLE: Vibration = Vibration { large: 255, small: 200 };

/// Apaga la vibración del mando físico (siempre, aunque ya constara apagada). Los errores se ignoran:
/// si el mando ya no está, no hay nada que apagar.
fn silence(pad: &Option<Input>, drv: &mut Option<RumbleDriver>, now_ms: u64) {
    if let (Some(p), Some(d)) = (pad, drv) { let _ = p.send_report(&d.off(now_ms)); }
}

fn test_rumble(pad: &Option<Input>, drv: &mut Option<RumbleDriver>, s: &Settings, now_ms: u64) -> Result<(), String> {
    let Some(p) = pad else { return Err("No hay ningún mando conectado.".into()) };
    let Some(d) = drv else { return Err("Este mando no admite vibración todavía.".into()) };
    if !s.rumble_enabled { return Err("La vibración está desactivada en los ajustes.".into()); }
    if s.rumble_strength == 0 { return Err("La fuerza de vibración está en 0 %.".into()); }
    let rep = d.force(now_ms, rumble::scale(TEST_RUMBLE, s.rumble_strength));
    p.send_report(&rep).map_err(|e| format!("No se pudo enviar la vibración al mando: {e}"))
}

const SCAN_FAST: Duration = Duration::from_secs(1);
const SCAN_SLOW: Duration = Duration::from_secs(2);
const RETRY_AFTER_FAIL: Duration = Duration::from_secs(10);
const POLICY_EVERY: Duration = Duration::from_millis(500);

fn worker(sh: &Shared, rx: mpsc::Receiver<Cmd>, mut settings: Settings) {
    use std::sync::atomic::Ordering;
    let say = |m: String| lock(&sh.snap).message = m;
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            applog::error(format!("No se pudo iniciar el acceso a mandos (HID): {e}"));
            let mut sn = lock(&sh.snap);
            sn.crashed = true;
            sn.message = format!("No se pudo iniciar el acceso a mandos (HID): {e}. Reinicia Cloakpad.");
            return;
        }
    };
    let t0 = Instant::now();
    let mut policy = Policy::new(settings.auto_enable_on_launch);
    let mut decision = policy.tick(0, &Default::default(), &settings);
    let mut last_policy: Option<Instant> = None;
    let mut pad: Option<Input> = None;
    let mut cur: Option<DeviceInfo> = None;
    let mut emu: Option<Emulation> = None;
    let mut devices: Vec<DeviceInfo> = Vec::new();
    let mut last_scan: Option<Instant> = None; // None = escanear ya
    let (mut win_start, mut win_count) = (Instant::now(), 0u32);
    let mut failed_at: Option<Instant> = None;
    let mut restore_at: Option<Instant> = None;
    let mut calib_id = 0u32;
    let mut gyro_calib_id = 0u32;
    let mut motion_sample: Option<Motion> = None;
    let mut gyro_view = crate::gyro::GyroInfo::default();
    let mut raw_sample: Option<PadState> = None;
    let mut sel: Option<String> = None;
    let (mut want_prev, mut out_prev) = (false, decision.output.clone());
    let mut running_cache = std::collections::HashSet::new();
    let (mut hidhide_ok, mut vigem_ok) = (false, false);
    let mut rdrv: Option<RumbleDriver> = None;
    let mut game_vib = Vibration::OFF;
    let mut test_until: Option<u64> = None;
    let mut tstate = TuningState::default();
    let (mut emu_prev, mut shift_now, mut rumble_failed) = (false, false, false);
    // Estado ya anotado en el registro (solo se escriben los cambios, nunca una línea por ciclo).
    let mut logged_devs: Vec<String> = Vec::new();
    let mut logged_drivers: Option<(bool, bool)> = None;
    let mut logged_emu: Option<(OutputKind, String)> = None;
    let mut last_start_err = String::new();

    while !sh.quit.load(Ordering::SeqCst) {
        // 1. Órdenes de la interfaz.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Manual(on) => { policy.set_manual(on); last_policy = None; } // reflejarlo ya, no en 500 ms
                Cmd::Update(f) => {
                    let device_model = settings.device_model.clone();
                    let auto_before = settings.auto_center;
                    f(&mut settings);
                    settings.device_model = device_model; // lo gestiona el motor
                    settings = settings.sanitized();
                    if let Err(e) = settings.save() {
                        applog::error(format!("No se pudieron guardar los ajustes: {e}"));
                        say(format!("No se pudieron guardar los ajustes: {e}"));
                    }
                    if settings.auto_center != auto_before {
                        // la medida del centro tarda 0,5 s: que el mando virtual no se quede con el último frame
                        if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); }
                        if let Some(p) = pad.as_mut() { p.set_auto_center(settings.auto_center); }
                    }
                    last_policy = None; // reevaluar ya
                }
                Cmd::Select(id) => {
                    settings.device_model = id.as_ref().and_then(|i| devices.iter().find(|d| &d.id == i)).map(|d| d.model.id().to_string());
                    let _ = settings.save();
                    sel = id;
                    silence(&pad, &mut rdrv, t0.elapsed().as_millis() as u64);
                    emu = None;
                    pad = None;
                    rdrv = None;
                    cur = None;
                    last_scan = None;
                }
                Cmd::TestRumble(tx) => {
                    let now = t0.elapsed().as_millis() as u64;
                    let r = test_rumble(&pad, &mut rdrv, &settings, now);
                    if r.is_ok() { test_until = Some(now + TEST_RUMBLE_MS); }
                    let _ = tx.send(r);
                }
                Cmd::Recalibrate => {
                    calib_id += 1;
                    let set = |state: &'static str, text: String| lock(&sh.snap).calib = Some(Calib { id: calib_id, state, text });
                    match pad.as_mut() {
                        None => set("error", "No hay ningún mando conectado.".into()),
                        Some(p) => {
                            set("running", "Calibrando… no toques los sticks (0,5 s).".into());
                            if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); }
                            match p.recalibrate() {
                                Some(r) if r.left_ok && r.right_ok => set("done", r.describe()),
                                Some(r) => { applog::warn(format!("Calibración de sticks dudosa: {}", r.describe())); set("warn", r.describe()) }
                                None => set("na", "Este mando no necesita calibración.".into()),
                            }
                        }
                    }
                }
                Cmd::CalibrateGyro => {
                    use crate::switch::GyroCalOutcome as O;
                    gyro_calib_id += 1;
                    let set = |state: &'static str, text: String| lock(&sh.snap).gyro_calib = Some(Calib { id: gyro_calib_id, state, text });
                    match pad.as_mut() {
                        None => set("error", "No hay ningún mando conectado.".into()),
                        Some(p) => {
                            set("running", "Calibrando giroscopio… deja el mando quieto sobre la mesa (0,8 s).".into());
                            if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); }
                            match p.calibrate_gyro() {
                                Some(O::Done { bias, noise, .. }) => {
                                    let n = noise.iter().cloned().fold(0.0f32, f32::max);
                                    set("done", format!("Giroscopio calibrado: sesgo ({:.2}, {:.2}, {:.2}) °/s, ruido {:.2} °/s.", bias[0], bias[1], bias[2], n));
                                }
                                Some(O::NoData { .. }) => { applog::error("Calibración del giroscopio fallida: no llegaron lecturas de movimiento."); set("error", "No llegaron lecturas de movimiento del mando.".into()) }
                                Some(O::Moved { .. }) => {
                                    applog::warn("Calibración del giroscopio fallida: el mando se movió; se mantiene el sesgo anterior.");
                                    set("warn", "El mando se movió durante la calibración del giroscopio; se mantiene el sesgo anterior. Déjalo quieto sobre la mesa y repite.".into())
                                }
                                None => set("na", "Este mando no tiene giroscopio compatible.".into()),
                            }
                        }
                    }
                }
                Cmd::Diagnose(tx) => {
                    if let Some(e) = emu.as_mut() { e.vpad.update(&PadState::default()); } // sin botones colgados durante la prueba
                    let facts = diag::Facts {
                        hider_ok: if emu.is_some() { None } else { Some(platform::hider_ready()) },
                        virtual_ok: platform::virtual_ready(),
                        pending_backup: cloak::has_pending_backup(),
                        emulating: emu.as_ref().and_then(|_| cur.as_ref().map(|c| (c.vid, c.pid))),
                        pad_connected: pad.is_some(),
                        running: procs::running_exes(),
                    };
                    let _ = tx.send(diag::run(&facts));
                }
                Cmd::RestoreNow(tx) => {
                    // Primero se apaga Cloak (también frente a un perfil que lo mantenga activo) y se
                    // suelta la emulación, que ya restaura por su cuenta; después se fuerza lo que quede.
                    policy.set_manual(false);
                    decision = policy.tick(t0.elapsed().as_millis() as u64, &running_cache, &settings);
                    last_policy = None;
                    let had_emu = emu.take().is_some();
                    let r = match cloak::restore_forced(3, Duration::from_millis(400)) {
                        Ok(true) | Ok(false) if had_emu && !cloak::has_pending_backup() =>
                            Ok(format!("Listo: Cloak se desactivó, se restauró {HIDER_NAME} y tu mando físico vuelve a estar visible.")),
                        Ok(true) => Ok(format!("Listo: se restauró la configuración de {HIDER_NAME} y tu mando físico vuelve a estar visible.")),
                        Ok(false) => Ok(format!("Listo: Cloak está desactivado y no había nada pendiente en {HIDER_NAME}; tu mando físico está visible.")),
                        Err(e) => Err(format!("No se pudo restaurar {HIDER_NAME}: {e}. Comprueba que {HIDER_NAME} esté instalado y reinicia el equipo si acabas de instalarlo.")),
                    };
                    match &r {
                        Ok(m) => applog::info(format!("Restaurar mi mando: {m}")),
                        Err(m) => applog::error(format!("Restaurar mi mando: {m}")),
                    }
                    if r.is_ok() {
                        if let Some(rc) = lock(&sh.snap).recovery.as_mut() { rc.ok = true; }
                    }
                    say(match &r { Ok(m) | Err(m) => m.clone() });
                    let _ = tx.send(r);
                }
                Cmd::DismissRecovery => lock(&sh.snap).recovery = None,
                Cmd::Fix(what) => {
                    if what == "restore" && emu.is_none() {
                        say(match cloak::restore() {
                            Ok(()) => { applog::info("Diagnóstico → Arreglar: configuración de HidHide restaurada."); "Configuración de HidHide restaurada.".into() }
                            Err(e) => { applog::error(format!("Diagnóstico → Arreglar: no se pudo restaurar HidHide: {e}")); format!("No se pudo restaurar HidHide: {e}") }
                        });
                    }
                }
            }
        }

        // 2. Política: ¿debe estar activo Cloak, con qué salida y ajustes?
        if last_policy.is_none_or(|t| t.elapsed() >= POLICY_EVERY) {
            last_policy = Some(Instant::now());
            if !settings.profiles.is_empty() { running_cache = procs::running_exes(); } else { running_cache.clear(); }
            decision = policy.tick(t0.elapsed().as_millis() as u64, &running_cache, &settings);
        }
        let want = decision.active;
        let out_kind = output_of(&decision.output);
        if want != want_prev || decision.output != out_prev { failed_at = None; }
        want_prev = want;
        out_prev = decision.output.clone();

        // 3. Escaneo: cada segundo sin mando abierto; cada 2 s (solo refrescar la lista) con mando y sin emulación.
        let period = if pad.is_none() { SCAN_FAST } else { SCAN_SLOW };
        if emu.is_none() && last_scan.is_none_or(|t| t.elapsed() > period) {
            last_scan = Some(Instant::now());
            let _ = api.refresh_devices();
            devices = devices::list(&api);
            log_device_changes(&devices, &mut logged_devs);
            if pad.is_none() {
                let pick = pick_device(&devices, sel.as_deref(), settings.device_model.as_deref()).cloned();
                if let Some(d) = pick {
                    match Input::open(&api, &d, settings.auto_center) {
                        Ok(p) => {
                            applog::info(format!("Mando abierto para lectura: {}", describe_device(&d)));
                            rdrv = RumbleDriver::new(d.model, EXPERIMENTAL_PS_RUMBLE); pad = Some(p); cur = Some(d);
                        }
                        Err(e) => {
                            applog::error(format!("No se pudo abrir {}: {e}", describe_device(&d)));
                            say(format!("No se pudo abrir {}: {e}", d.model.name()))
                        }
                    }
                }
            }
            hidhide_ok = platform::hider_ready();
            vigem_ok = platform::virtual_ready();
            if logged_drivers != Some((hidhide_ok, vigem_ok)) {
                logged_drivers = Some((hidhide_ok, vigem_ok));
                let st = |b: bool| if b { "disponible" } else { "NO disponible" };
                let line = format!("Componentes: {} {}, mando virtual {}", HIDER_NAME, st(hidhide_ok), st(vigem_ok));
                if hidhide_ok && vigem_ok { applog::info(line); } else { applog::warn(line); }
            }
        }

        // 4. Activar / desactivar / cambiar de salida.
        if let Some(c) = cur.clone().filter(|_| pad.is_some()) {
            if emu.as_ref().is_some_and(|e| e.kind != out_kind) { emu = None; }
            let retry_ok = failed_at.is_none_or(|t| t.elapsed() >= RETRY_AFTER_FAIL);
            if want && emu.is_none() && retry_ok {
                match start_emulation(&c, out_kind) {
                    Ok(e) => {
                        failed_at = None;
                        last_start_err.clear();
                        emu = Some(e);
                        say(match &decision.profile {
                            Some(p) => format!("Perfil «{p}»: emulando {} desde {}.", out_kind.name(), c.name),
                            None => format!("Emulando {} desde {}.", out_kind.name(), c.name),
                        });
                    }
                    Err(m) => {
                        failed_at = Some(Instant::now());
                        if m != last_start_err { applog::error(format!("No se pudo activar Cloak: {m}")); last_start_err = m.clone(); }
                        say(m);
                    }
                }
            } else if !want && emu.is_some() {
                emu = None;
                say("Emulación detenida; mando físico visible de nuevo.".into());
            }
        } else if emu.is_some() {
            emu = None; // sin mando de entrada no hay nada que emular
        }

        // 4b. Si una restauración de HidHide falló al soltar la emulación, la copia sigue en disco:
        // se reintenta hasta lograrlo (si no, el mando físico quedaría oculto para siempre).
        if emu.is_none() && cloak::has_pending_backup() && restore_at.is_none_or(|t| t.elapsed() >= RETRY_AFTER_FAIL) {
            restore_at = Some(Instant::now());
            match cloak::restore() {
                Ok(()) => {
                    applog::info("Reintento de restauración de HidHide: correcto.");
                    if let Some(rc) = lock(&sh.snap).recovery.as_mut() {
                        rc.ok = true;
                        rc.text = "Cloakpad se cerró mal la última vez; tu mando se ha restaurado.".into();
                    }
                    say("Se restauró HidHide: el mando físico vuelve a estar visible.".into())
                }
                Err(e) => { applog::error(format!("No se pudo restaurar HidHide (se reintentará): {e}")); say(format!("No se pudo restaurar HidHide (se reintentará): {e}")) }
            }
        }

        // El estado del turbo (toggles, fases) empieza limpio cada vez que se activa o desactiva la emulación.
        if emu.is_some() != emu_prev { emu_prev = emu.is_some(); tstate = TuningState::default(); }

        // 5. Leer una muestra, aplicar los ajustes de botones y reenviarla.
        let (mut lost, mut sample) = (false, None);
        if let Some(p) = &pad {
            match p.poll() {
                Ok(Some(st)) => {
                    // lo "crudo" que ve la interfaz va en las posiciones lógicas (tras intercambiar sticks),
                    // para que coincida con los ajustes por stick (zona muerta, inversión)
                    let mut raw = st;
                    if decision.tuning.swap_sticks { std::mem::swap(&mut raw.left, &mut raw.right); }
                    raw_sample = Some(raw);
                    // movimiento del informe (si el mando tiene IMU): al módulo de giroscopio y a la interfaz
                    let motion = p.take_motion();
                    if motion.is_some() { motion_sample = motion; }
                    let ap = tuning::apply_motion(st, &decision.tuning, t0.elapsed().as_millis() as u64, &mut tstate, motion.as_ref(), emu.is_some() && platform::mouse_supported());
                    // giroscopio → ratón: solo con Cloak activo (sin él los ajustes no se aplican a nada)
                    if emu.is_some() && ap.mouse != (0, 0) { platform::mouse_move(ap.mouse.0, ap.mouse.1); }
                    gyro_view = ap.gyro;
                    let st = ap.state;
                    shift_now = ap.shift;
                    sample = Some(st);
                    win_count += 1;
                    if let Some(e) = emu.as_mut() { e.vpad.update(&st); }
                }
                Ok(None) => {}
                Err(e) => { applog::warn(format!("Error de lectura del mando: {e}")); lost = true }
            }
        } else {
            std::thread::sleep(Duration::from_millis(50));
        }
        // 5b. Vibración: la del juego (o la de la prueba) hacia el mando físico, ≤ 60 informes/s, y siempre apagada
        // cuando no toca (el juego para, se desactiva Cloak, se pierde el mando o se cierra).
        let now = t0.elapsed().as_millis() as u64;
        match emu.as_ref() {
            None => game_vib = Vibration::OFF,
            Some(e) => if let Some(rx) = &e.vib_rx { while let Ok(v) = rx.try_recv() { game_vib = v; } },
        }
        if test_until.is_some_and(|u| now >= u) { test_until = None; }
        if !lost {
            let want_vib = rumble::target(emu.is_some(), settings.rumble_enabled, settings.rumble_strength, game_vib, test_until.map(|_| TEST_RUMBLE));
            if let (Some(p), Some(d)) = (&pad, &mut rdrv) {
                if let Some(rep) = d.step(now, want_vib) {
                    match p.send_report(&rep) {
                        Ok(()) => rumble_failed = false,
                        // se avisa una vez por racha de fallos, no en cada informe
                        Err(e) if !rumble_failed => { rumble_failed = true; applog::warn(format!("Error al escribir la vibración en el mando: {e}")); say(format!("No se pudo enviar la vibración al mando: {e}")); }
                        Err(_) => {}
                    }
                }
            }
        }
        if lost {
            silence(&pad, &mut rdrv, now);
            emu = None;
            pad = None;
            rdrv = None;
            shift_now = false;
            if let Some(c) = cur.take() { applog::info(format!("Mando desconectado o ilegible: {}", describe_device(&c))); }
            last_scan = None;
            say("Mando desconectado.".into());
        }

        // 5c. Registro de Cloak activado / desactivado (solo transiciones).
        let emu_now = emu.as_ref().map(|e| (e.kind, cur.as_ref().map(describe_device).unwrap_or_default()));
        if emu_now != logged_emu {
            match (&emu_now, &logged_emu) {
                (Some((k, d)), _) => applog::info(format!(
                    "Cloak activado: emulando {} desde {}{}", k.name(), d,
                    decision.profile.as_deref().map(|p| format!(" · perfil {}", applog::proc_tag(p))).unwrap_or_default()
                )),
                (None, Some(_)) => applog::info("Cloak desactivado: mando físico visible de nuevo."),
                (None, None) => {}
            }
            logged_emu = emu_now;
        }

        // 6. Publicar.
        let elapsed = win_start.elapsed();
        let mut s = lock(&sh.snap);
        s.enabled = want;
        s.manual = policy.manual();
        s.auto = decision.auto;
        s.profile = decision.profile.clone();
        s.paused_by = decision.paused_by.clone();
        s.output = out_kind;
        s.pad_connected = pad.is_some();
        s.battery = pad.as_ref().and_then(|p| p.battery());
        s.motion = if pad.is_some() { motion_sample } else { None };
        s.gyro_info = if pad.is_some() { gyro_view } else { Default::default() };
        s.hidden = emu.is_some();
        s.virtual_connected = emu.is_some();
        s.xinput_slot = emu.as_ref().and_then(|e| e.slot);
        s.shift_active = pad.is_some() && shift_now;
        s.rumble_supported = rdrv.is_some();
        s.input = cur.as_ref().map(DeviceView::from);
        s.devices = devices.iter().map(DeviceView::from).collect();
        s.settings = settings.clone();
        if emu.is_some() { s.hidhide_ok = true; s.vigem_ok = true; } else { s.hidhide_ok = hidhide_ok; s.vigem_ok = vigem_ok; }
        if let Some(st) = sample { s.state = Some(st); s.raw = raw_sample; }
        if pad.is_none() { s.state = None; s.raw = None; s.hz = 0.0; motion_sample = None; }
        if elapsed >= Duration::from_secs(1) {
            s.hz = win_count as f32 / elapsed.as_secs_f32();
            win_start = Instant::now();
            win_count = 0;
        }
    }
    silence(&pad, &mut rdrv, t0.elapsed().as_millis() as u64); // el mando no se queda vibrando al cerrar
    drop(emu); // restaura HidHide al salir
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::PadModel;
    use std::ffi::CString;

    fn dev(id: &str, model: PadModel) -> DeviceInfo {
        DeviceInfo { id: id.into(), model, name: model.name().into(), vid: 0, pid: 0, path: CString::new("x").unwrap(), bus: crate::pad::Bus::Usb, all_ids: vec![id.into()] }
    }

    #[test]
    fn eleccion_de_mando() {
        let ds = vec![dev("A", PadModel::DualShock4), dev("B", PadModel::SwitchPro), dev("C", PadModel::SwitchPro)];
        // por id
        assert_eq!(pick_device(&ds, Some("C"), None).unwrap().id, "C");
        // id que ya no existe → mismo modelo que el preferido
        assert_eq!(pick_device(&ds, Some("Z"), Some("switchpro")).unwrap().id, "B");
        // sin preferencias → el primero
        assert_eq!(pick_device(&ds, None, None).unwrap().id, "A");
        // modelo preferido ausente → el primero
        assert_eq!(pick_device(&ds, None, Some("dualsense")).unwrap().id, "A");
        assert!(pick_device(&[], Some("A"), Some("ds4")).is_none());
    }
}
