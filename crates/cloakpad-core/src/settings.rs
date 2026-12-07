//! Ajustes persistentes (JSON en `settings.json` dentro de la carpeta de ajustes de la plataforma).
//! Escritura atómica; si el archivo está corrupto se aparta y se usan valores por defecto.
use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}};

/// Ajustes de botones y sticks que se aplican antes de emitir el mando virtual.
/// Curva de respuesta de un stick tras la zona muerta.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    /// 1:1.
    #[default]
    Linear,
    /// Menos sensible cerca del centro (más precisión fina).
    Soft,
    /// Más sensible cerca del centro (reacciona antes).
    Sharp,
}

/// Nombres de salida válidos para el remapeo (más "NONE" = desactivar el botón).
pub fn valid_button(name: &str) -> bool {
    name == "NONE" || crate::pad::btn::NAMES.iter().any(|(n, _)| *n == name)
}

/// Modo del turbo.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TurboMode {
    /// Pulsa y suelta mientras mantienes el botón.
    #[default]
    Hold,
    /// Un toque deja el botón en turbo hasta el siguiente toque.
    Toggle,
}

/// Qué hace el giroscopio.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroMode {
    /// No hace nada.
    #[default]
    Off,
    /// Se suma al stick derecho (apuntado en shooters).
    Stick,
    /// Mueve el ratón (solo donde la plataforma lo admite; ver `platform::mouse_supported`).
    Mouse,
}

/// Cómo se sostiene el mando: qué giros cuentan como «mirar a los lados».
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroAxes {
    /// Girar el mando en horizontal (guiñada) + subir/bajar el morro (cabeceo).
    #[default]
    Turn,
    /// Inclinar el mando a izquierda/derecha (alabeo) + subir/bajar el morro (cabeceo).
    Tilt,
}

/// Cómo se usa el botón de activación del giro.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroGate {
    /// El giro actúa solo mientras se mantiene el botón.
    #[default]
    Hold,
    /// El giro actúa siempre, salvo mientras se mantiene el botón.
    Disable,
}

/// En qué unidades se expresa la sensibilidad del giroscopio.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GyroUnits {
    /// Antigua (la de las versiones anteriores): `sensitivity` es un múltiplo sin referencia física
    /// (stick: 1,0 = 100 °/s al tope; ratón: 4 px/grado). Es lo que se asigna a los archivos que no traen `units`.
    Legacy,
    /// «Una vuelta completa del juego = `turn_deg` grados de giro de muñeca» (valor por defecto de los perfiles nuevos).
    #[default]
    Turn,
    /// Calibración «real world» clásica: grados del juego = grados reales × `real_world` × `sensitivity`.
    Real,
}

fn legacy_units() -> GyroUnits { GyroUnits::Legacy }

pub const GYRO_TURN_DEG_DEFAULT: f32 = 180.0;
pub const GYRO_TURN_DEG_MIN: f32 = 20.0;
pub const GYRO_TURN_DEG_MAX: f32 = 1440.0;
pub const GYRO_REAL_DEFAULT: f32 = 1.0;
pub const GYRO_REAL_MIN: f32 = 0.1;
pub const GYRO_REAL_MAX: f32 = 10.0;
pub const GYRO_STICK_DPS_DEFAULT: f32 = 180.0;
pub const GYRO_STICK_DPS_MIN: f32 = 20.0;
pub const GYRO_STICK_DPS_MAX: f32 = 2000.0;
pub const GYRO_PX360_DEFAULT: f32 = 8000.0;
pub const GYRO_PX360_MIN: f32 = 200.0;
pub const GYRO_PX360_MAX: f32 = 200_000.0;
pub const GYRO_WINDOW_MAX: u8 = 100;
pub const GYRO_SMOOTH_THR_DEFAULT: f32 = 30.0;
pub const GYRO_SMOOTH_THR_MAX: f32 = 300.0;
pub const GYRO_ACCEL_MAX: f32 = 4.0;
pub const GYRO_ACCEL_SPEED_DEFAULT: f32 = 150.0;
pub const GYRO_ACCEL_SPEED_MIN: f32 = 20.0;
pub const GYRO_ACCEL_SPEED_MAX: f32 = 600.0;
pub const GYRO_FLICK_THR_DEFAULT: u8 = 90;
pub const GYRO_FLICK_THR_MIN: u8 = 50;
pub const GYRO_FLICK_TIME_DEFAULT: u16 = 100;
pub const GYRO_FLICK_TIME_MIN: u16 = 20;
pub const GYRO_FLICK_TIME_MAX: u16 = 500;
pub const GYRO_FLICK_SMOOTH_MAX: u16 = 300;

pub const GYRO_SENS_DEFAULT: f32 = 1.0;
pub const GYRO_SENS_MIN: f32 = 0.1;
pub const GYRO_SENS_MAX: f32 = 10.0;
pub const GYRO_DZ_DEFAULT: f32 = 2.0;
pub const GYRO_DZ_MAX: f32 = 20.0;
pub const GYRO_LIMIT_MIN: u8 = 10;

/// Ajustes del giroscopio (dentro de `Tuning`, así que también por perfil). Ver `gyro.rs`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GyroTuning {
    pub mode: GyroMode,
    pub axes: GyroAxes,
    /// Sensibilidad (0,1–10). Stick: 1,0 = una velocidad de giro de 100 °/s lleva el stick al tope.
    /// Ratón: 1,0 = 4 px por grado girado.
    pub sensitivity: f32,
    /// Umbral antijitter en °/s (0–20): por debajo no hay movimiento; por encima se reescala sin salto.
    pub deadzone: f32,
    /// Suavizado en % (0–100): 0 = sin filtro; 100 = constante de tiempo de 150 ms.
    pub smoothing: u8,
    /// Invierte el giro horizontal (izquierda/derecha).
    pub invert_x: bool,
    /// Invierte el giro vertical (arriba/abajo).
    pub invert_y: bool,
    /// Tope de lo que el giro puede sumar al stick, en % del recorrido (10–100).
    pub limit: u8,
    /// Botón canónico de activación (`None` = el giro actúa siempre).
    pub button: Option<String>,
    pub gate: GyroGate,

    // ── giroscopio avanzado (todo con valor por defecto: los archivos antiguos cargan sin estos campos) ──
    /// Unidades de la sensibilidad. Un archivo antiguo sin este campo se interpreta como `Legacy`.
    #[serde(default = "legacy_units")]
    pub units: GyroUnits,
    /// `Turn`: grados de giro de muñeca para una vuelta completa (360°) del juego.
    pub turn_deg: f32,
    /// `Real`: factor de calibración real (1,0 = el mando gira la vista 1:1). Se multiplica por `sensitivity`.
    pub real_world: f32,
    /// Salida a stick (`Turn`/`Real`): velocidad de giro de la cámara del juego con el stick al tope (°/s).
    pub stick_turn_dps: f32,
    /// Salida a ratón (`Turn`/`Real`): píxeles de ratón que dan una vuelta completa en el juego.
    pub mouse_px_360: f32,
    /// Botón de «ratchet»: mientras se mantiene, el giro se pausa (como levantar el ratón).
    pub ratchet_button: Option<String>,
    /// Suavizado por ventana corta (ms, 0 = sin él): media de las últimas muestras.
    pub smooth_window_ms: u8,
    /// Por encima de esta velocidad (°/s) el suavizado por ventana se anula (sin latencia en giros rápidos); 0 = siempre.
    pub smooth_threshold: f32,
    /// Aceleración por velocidad: ganancia extra máxima (0 = sin aceleración; 1 = hasta el doble).
    pub accel: f32,
    /// Velocidad (°/s del mando) a la que se alcanza la ganancia extra completa.
    pub accel_speed: f32,
    /// Flick stick: el stick derecho físico fija una dirección y gira la vista de golpe.
    pub flick: bool,
    /// Flick stick: umbral del stick (% del recorrido) a partir del cual se detecta la dirección.
    pub flick_threshold: u8,
    /// Flick stick: duración del giro inicial (ms).
    pub flick_time_ms: u16,
    /// Flick stick: suavizado (ms) del giro al mover el stick mientras se mantiene.
    pub flick_smooth_ms: u16,
}

impl Default for GyroTuning {
    fn default() -> Self {
        Self {
            mode: GyroMode::Off, axes: GyroAxes::Turn, sensitivity: GYRO_SENS_DEFAULT, deadzone: GYRO_DZ_DEFAULT,
            smoothing: 0, invert_x: false, invert_y: false, limit: 100, button: None, gate: GyroGate::Hold,
            units: GyroUnits::Turn, turn_deg: GYRO_TURN_DEG_DEFAULT, real_world: GYRO_REAL_DEFAULT,
            stick_turn_dps: GYRO_STICK_DPS_DEFAULT, mouse_px_360: GYRO_PX360_DEFAULT, ratchet_button: None,
            smooth_window_ms: 0, smooth_threshold: GYRO_SMOOTH_THR_DEFAULT, accel: 0.0, accel_speed: GYRO_ACCEL_SPEED_DEFAULT,
            flick: false, flick_threshold: GYRO_FLICK_THR_DEFAULT, flick_time_ms: GYRO_FLICK_TIME_DEFAULT, flick_smooth_ms: 0,
        }
    }
}

impl GyroTuning {
    pub fn sanitized(mut self) -> Self {
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        self.sensitivity = fin(self.sensitivity, GYRO_SENS_DEFAULT).clamp(GYRO_SENS_MIN, GYRO_SENS_MAX);
        self.deadzone = fin(self.deadzone, GYRO_DZ_DEFAULT).clamp(0.0, GYRO_DZ_MAX);
        self.smoothing = self.smoothing.min(100);
        self.limit = self.limit.clamp(GYRO_LIMIT_MIN, 100);
        if self.button.as_deref().is_some_and(|b| !real_button(b)) { self.button = None; }
        if self.ratchet_button.as_deref().is_some_and(|b| !real_button(b)) { self.ratchet_button = None; }
        self.turn_deg = fin(self.turn_deg, GYRO_TURN_DEG_DEFAULT).clamp(GYRO_TURN_DEG_MIN, GYRO_TURN_DEG_MAX);
        self.real_world = fin(self.real_world, GYRO_REAL_DEFAULT).clamp(GYRO_REAL_MIN, GYRO_REAL_MAX);
        self.stick_turn_dps = fin(self.stick_turn_dps, GYRO_STICK_DPS_DEFAULT).clamp(GYRO_STICK_DPS_MIN, GYRO_STICK_DPS_MAX);
        self.mouse_px_360 = fin(self.mouse_px_360, GYRO_PX360_DEFAULT).clamp(GYRO_PX360_MIN, GYRO_PX360_MAX);
        self.smooth_window_ms = self.smooth_window_ms.min(GYRO_WINDOW_MAX);
        self.smooth_threshold = fin(self.smooth_threshold, GYRO_SMOOTH_THR_DEFAULT).clamp(0.0, GYRO_SMOOTH_THR_MAX);
        self.accel = fin(self.accel, 0.0).clamp(0.0, GYRO_ACCEL_MAX);
        self.accel_speed = fin(self.accel_speed, GYRO_ACCEL_SPEED_DEFAULT).clamp(GYRO_ACCEL_SPEED_MIN, GYRO_ACCEL_SPEED_MAX);
        self.flick_threshold = self.flick_threshold.clamp(GYRO_FLICK_THR_MIN, 100);
        self.flick_time_ms = self.flick_time_ms.clamp(GYRO_FLICK_TIME_MIN, GYRO_FLICK_TIME_MAX);
        self.flick_smooth_ms = self.flick_smooth_ms.min(GYRO_FLICK_SMOOTH_MAX);
        self
    }
}

pub const TURBO_HZ_DEFAULT: u8 = 10;
pub const TURBO_HZ_MIN: u8 = 1;
pub const TURBO_HZ_MAX: u8 = 30;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Tuning {
    /// Intercambia Sur↔Este (A↔B).
    pub swap_ab: bool,
    /// Intercambia Oeste↔Norte (X↔Y).
    pub swap_xy: bool,
    /// Intercambia stick izquierdo y derecho (y sus clics).
    pub swap_sticks: bool,
    /// Intercambia gatillos (LT/RT) y hombros (LB/RB).
    pub swap_triggers_bumpers: bool,
    /// Zona muerta radial en porcentaje (0–30).
    pub deadzone_left: u8,
    pub deadzone_right: u8,
    /// Zona muerta exterior en porcentaje (0–20): el stick llega al máximo antes de llegar al tope físico.
    pub outer_left: u8,
    pub outer_right: u8,
    pub curve_left: Curve,
    pub curve_right: Curve,
    pub invert_lx: bool,
    pub invert_ly: bool,
    pub invert_rx: bool,
    pub invert_ry: bool,
    /// Remapeo botón de entrada → botón de salida (nombres canónicos de `pad::btn::NAMES`;
    /// "NONE" desactiva el botón). Lo que no aparece pasa tal cual.
    pub remap: std::collections::BTreeMap<String, String>,
    /// Botón modificador (nombre canónico; `None` = sin capa Shift). Mientras está pulsado no se envía
    /// a los juegos y el remapeo pasa a ser `shift_remap`.
    pub shift_button: Option<String>,
    /// Segundo mapa de remapeo, activo con el botón Shift pulsado (mismas reglas que `remap`).
    pub shift_remap: std::collections::BTreeMap<String, String>,
    /// Botones (de SALIDA, tras el remapeo) con turbo.
    pub turbo_buttons: std::collections::BTreeSet<String>,
    /// Pulsaciones por segundo del turbo (1–30).
    pub turbo_hz: u8,
    pub turbo_mode: TurboMode,
    /// Giroscopio (mandos con IMU).
    pub gyro: GyroTuning,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            swap_ab: false, swap_xy: false, swap_sticks: false, swap_triggers_bumpers: false,
            deadzone_left: 0, deadzone_right: 0, outer_left: 0, outer_right: 0,
            curve_left: Curve::Linear, curve_right: Curve::Linear,
            invert_lx: false, invert_ly: false, invert_rx: false, invert_ry: false,
            remap: Default::default(), shift_button: None, shift_remap: Default::default(),
            turbo_buttons: Default::default(), turbo_hz: TURBO_HZ_DEFAULT, turbo_mode: TurboMode::Hold,
            gyro: GyroTuning::default(),
        }
    }
}

/// Nombre de botón canónico real (no «NONE»).
pub fn real_button(name: &str) -> bool { name != "NONE" && valid_button(name) }

fn clean_map(m: &mut std::collections::BTreeMap<String, String>) {
    m.retain(|k, v| valid_button(k) && k != "NONE" && valid_button(v) && k != v);
}

impl Tuning {
    pub fn sanitized(mut self) -> Self {
        self.deadzone_left = self.deadzone_left.min(30);
        self.deadzone_right = self.deadzone_right.min(30);
        self.outer_left = self.outer_left.min(20);
        self.outer_right = self.outer_right.min(20);
        clean_map(&mut self.remap);
        clean_map(&mut self.shift_remap);
        if self.shift_button.as_deref().is_some_and(|b| !real_button(b)) { self.shift_button = None; }
        self.turbo_buttons.retain(|b| real_button(b));
        self.turbo_hz = self.turbo_hz.clamp(TURBO_HZ_MIN, TURBO_HZ_MAX);
        self.gyro = self.gyro.sanitized();
        self
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Nombre del ejecutable en minúsculas, p. ej. "eldenring.exe".
    pub exe: String,
    pub enabled: bool,
    /// "xbox360" | "ds4"; `None` = usar la salida global.
    pub output: Option<String>,
    /// `None` = usar los ajustes globales.
    pub tuning: Option<Tuning>,
    /// «Usar el mando directamente»: mientras el juego corre, Cloak no oculta ni emula nada (el juego
    /// habla con el mando físico: giroscopio y vibración HD nativos). Ver `policy.rs`.
    pub passthrough: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self { id: String::new(), name: String::new(), exe: String::new(), enabled: true, output: None, tuning: None, passthrough: false }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// Salida global: "xbox360" | "ds4".
    pub output: String,
    /// Modelo del último mando elegido (se prefiere al reconectar aunque cambie el puerto USB).
    pub device_model: Option<String>,
    /// Activar Cloak automáticamente al abrir Cloakpad.
    pub auto_enable_on_launch: bool,
    /// Si Cloak está activo, cerrar la ventana la deja en la bandeja en vez de salir.
    pub keep_in_tray_when_active: bool,
    /// Medir el centro de los sticks al abrir el mando (compensa el drift de reposo). Si se
    /// desactiva se usa el centro teórico y el drift se ve (y se corrige con la zona muerta).
    pub auto_center: bool,
    /// Ya se mostró (o se cerró) el asistente de primer uso. Los ajustes guardados antes de que
    /// existiera este campo cuentan como «ya vio el asistente» (ver `load_from`).
    pub onboarded: bool,
    /// Reenviar la vibración del juego al mando físico (si el modelo lo admite).
    pub rumble_enabled: bool,
    /// Fuerza de esa vibración, 0..=100 %.
    pub rumble_strength: u8,
    /// Avisar (con la ventana visible) cuando se detecta un juego de la biblioteca de perfiles sin perfil propio.
    pub library_suggestions: bool,
    /// Ids de la biblioteca para los que el usuario eligió «No volver a preguntar».
    pub library_ignored: Vec<String>,
    pub tuning: Tuning,
    pub profiles: Vec<Profile>,
    /// Local control channel (named pipe) used by the CLI and MCP server. Off by default; see `crate::control`.
    pub control: ControlSettings,
}

/// Settings of the local control channel (`crate::control`). Deliberately NOT part of the shareable export
/// (`export_settings` / `import_settings`), so a pasted configuration can never switch it on.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ControlSettings {
    /// Let other programs running as the same Windows user (CLI, MCP server, AI agents) control Cloakpad
    /// through the named pipe `cloakpad-control-<user>`. Default: `false`.
    pub enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            output: "xbox360".into(),
            device_model: None,
            auto_enable_on_launch: false,
            keep_in_tray_when_active: true,
            auto_center: true,
            onboarded: false,
            rumble_enabled: true,
            rumble_strength: 100,
            library_suggestions: true,
            library_ignored: vec![],
            tuning: Tuning::default(),
            profiles: vec![],
            control: ControlSettings::default(),
        }
    }
}

/// Deja un nombre de ejecutable listo para comparar: solo el nombre de archivo, en minúsculas,
/// con ".exe". Devuelve `None` si queda vacío o no es un nombre válido.
pub fn normalize_exe(input: &str) -> Option<String> {
    let name = input.trim().trim_matches('"').rsplit(['/', '\u{5c}']).next()?.trim().to_lowercase();
    if name.is_empty() || name == ".exe" { return None; }
    if name.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c)) { return None; }
    Some(if name.ends_with(".exe") { name } else { format!("{name}.exe") })
}

/// Carpeta de ajustes: `%APPDATA%\cloakpad` en Windows, `~/.config/cloakpad` (XDG) en Linux.
pub fn dir() -> PathBuf { crate::platform::config_dir() }

impl Settings {
    pub fn path() -> PathBuf { dir().join("settings.json") }

    /// Valida y corrige lo que haga falta (valores fuera de rango, salidas desconocidas, duplicados).
    pub fn sanitized(mut self) -> Self {
        if crate::output::OutputKind::from_id(&self.output).is_none() { self.output = "xbox360".into(); }
        self.tuning = self.tuning.sanitized();
        self.rumble_strength = self.rumble_strength.min(100);
        self.library_ignored.retain(|i| !i.is_empty() && i.len() <= 64);
        self.library_ignored.sort();
        self.library_ignored.dedup();
        self.library_ignored.truncate(500);
        let mut seen = std::collections::HashSet::new();
        self.profiles.retain_mut(|p| {
            let Some(exe) = normalize_exe(&p.exe) else { return false };
            p.exe = exe;
            if p.output.as_deref().is_some_and(|o| crate::output::OutputKind::from_id(o).is_none()) { p.output = None; }
            p.tuning = p.tuning.take().map(Tuning::sanitized);
            if p.passthrough { p.output = None; p.tuning = None; } // sin emulación no hay salida ni ajustes
            if p.name.trim().is_empty() { p.name = p.exe.trim_end_matches(".exe").to_string(); }
            // id vacío o repetido: se regenera en vez de descartar el perfil
            if p.id.is_empty() || seen.contains(&p.id) {
                let mut n = seen.len() + 1;
                while seen.contains(&format!("p{n}")) { n += 1; }
                p.id = format!("p{n}");
            }
            seen.insert(p.id.clone());
            true
        });
        // un ejecutable solo puede estar en un perfil
        let mut exes = std::collections::HashSet::new();
        self.profiles.retain(|p| exes.insert(p.exe.clone()));
        self
    }

    pub fn load() -> (Self, Option<String>) { Self::load_from(&Self::path()) }

    /// Reads the settings file WITHOUT side effects (unlike [`Settings::load`], a corrupt file is not moved
    /// aside). A missing file gives the defaults. Used by the read-only CLI commands.
    pub fn read_only() -> Result<Self, String> {
        let text = match fs::read_to_string(Self::path()) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("cannot read settings: {e}")),
        };
        serde_json::from_str::<Settings>(text.trim_start_matches('\u{feff}')).map(Settings::sanitized).map_err(|e| format!("settings file is not valid: {e}"))
    }

    pub fn load_from(path: &Path) -> (Self, Option<String>) {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), None),
            // el archivo existe: es un usuario que ya usaba Cloakpad, no hace falta el asistente
            Err(e) => return (Self { onboarded: true, ..Self::default() }, Some(format!("No se pudieron leer los ajustes: {e}"))),
        };
        // Editores de Windows (Bloc de notas, PowerShell 5) pueden añadir una marca BOM al inicio.
        let text = text.trim_start_matches('\u{feff}');
        match serde_json::from_str::<Settings>(text) {
            Ok(mut s) => {
                // Archivo anterior a este campo → usuario existente: no se le enseña el asistente.
                let has_field = serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| v.get("onboarded").is_some());
                if !has_field { s.onboarded = true; }
                (s.sanitized(), None)
            }
            Err(e) => {
                // Se aparta el archivo malo para no perderlo ni volver a fallar con él.
                let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let bad = path.with_extension(format!("bad-{ts}.json"));
                let _ = fs::rename(path, &bad);
                (Self { onboarded: true, ..Self::default() }, Some(format!("Los ajustes estaban dañados ({e}); se guardó una copia y se usan los valores por defecto.")))
            }
        }
    }

    pub fn save(&self) -> io::Result<()> { self.save_to(&Self::path()) }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(d) = path.parent() { fs::create_dir_all(d)?; }
        let tmp = path.with_extension("json.tmp");
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp)?;
            f.write_all(serde_json::to_string_pretty(self).map_err(io::Error::other)?.as_bytes())?;
            f.sync_all()?; // sin esto un corte de luz podría dejar un archivo vacío tras el rename
        }
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn giro_ajustes_por_defecto_y_saneado() {
        // un JSON antiguo sin «gyro» carga con el giro desactivado
        let t: Tuning = serde_json::from_str("{}").unwrap();
        assert_eq!(t.gyro, GyroTuning::default());
        assert_eq!(t.gyro.mode, GyroMode::Off);
        let bad = GyroTuning { sensitivity: f32::NAN, deadzone: 99.0, smoothing: 250, limit: 0, button: Some("XX".into()), ..Default::default() };
        let c = Tuning { gyro: bad, ..Default::default() }.sanitized().gyro;
        assert_eq!((c.sensitivity, c.deadzone, c.smoothing, c.limit, c.button), (GYRO_SENS_DEFAULT, GYRO_DZ_MAX, 100, GYRO_LIMIT_MIN, None));
        let far = GyroTuning { sensitivity: 1e9, button: Some("LB".into()), ..Default::default() }.sanitized();
        assert_eq!((far.sensitivity, far.button.as_deref()), (GYRO_SENS_MAX, Some("LB")));
        // ida y vuelta por JSON
        let g = GyroTuning { mode: GyroMode::Mouse, axes: GyroAxes::Tilt, gate: GyroGate::Disable, ..Default::default() };
        let back: GyroTuning = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cloakpad-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn ids_repetidos_se_regeneran_sin_perder_perfiles() {
        let p = |id: &str, exe: &str| Profile { id: id.into(), exe: exe.into(), ..Default::default() };
        let s = Settings { profiles: vec![p("", "a.exe"), p("p1", "b.exe"), p("p1", "c.exe")], ..Default::default() }.sanitized();
        assert_eq!(s.profiles.len(), 3);
        let ids: std::collections::HashSet<_> = s.profiles.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn exe_normalizado() {
        assert_eq!(normalize_exe("EldenRing.exe").as_deref(), Some("eldenring.exe"));
        assert_eq!(normalize_exe("  eldenring ").as_deref(), Some("eldenring.exe"));
        assert_eq!(normalize_exe("\"C:/Juegos/Mi Juego/Game.EXE\"").as_deref(), Some("game.exe"));
        assert_eq!(normalize_exe(&format!("C:{b}Games{b}x.exe", b = '\u{5c}')).as_deref(), Some("x.exe"));
        assert_eq!(normalize_exe(""), None);
        assert_eq!(normalize_exe("   "), None);
        assert_eq!(normalize_exe(".exe"), None);
        assert_eq!(normalize_exe("a|b"), None);
    }

    #[test]
    fn ida_y_vuelta() {
        let d = tmpdir("rt");
        let p = d.join("s.json");
        let mut s = Settings::default();
        s.output = "ds4".into();
        s.tuning.swap_ab = true;
        s.tuning.deadzone_left = 12;
        s.profiles.push(Profile { id: "a".into(), name: "Juego".into(), exe: "juego.exe".into(), ..Default::default() });
        s.save_to(&p).unwrap();
        let (l, warn) = Settings::load_from(&p);
        assert!(warn.is_none());
        assert_eq!(l, s);
        assert!(!d.join("s.json.tmp").exists(), "no debe quedar el temporal");
    }

    #[test]
    fn archivo_inexistente_da_valores_por_defecto_sin_aviso() {
        let d = tmpdir("nf");
        let (s, warn) = Settings::load_from(&d.join("no-existe.json"));
        assert_eq!(s, Settings::default());
        assert!(warn.is_none());
    }

    #[test]
    fn asistente_solo_para_instalaciones_nuevas() {
        let d = tmpdir("onb");
        // sin archivo: instalación nueva → asistente
        assert!(!Settings::load_from(&d.join("nada.json")).0.onboarded);
        // archivo previo sin el campo: usuario existente → sin asistente
        let p = d.join("viejo.json");
        fs::write(&p, r#"{"output":"ds4"}"#).unwrap();
        assert!(Settings::load_from(&p).0.onboarded);
        // el campo explícito se respeta
        let p2 = d.join("nuevo.json");
        fs::write(&p2, r#"{"onboarded":false}"#).unwrap();
        assert!(!Settings::load_from(&p2).0.onboarded);
        // guardado y recargado: se conserva
        let mut s = Settings::default();
        s.onboarded = true;
        s.save_to(&p2).unwrap();
        assert!(Settings::load_from(&p2).0.onboarded);
    }

    #[test]
    fn archivo_corrupto_se_aparta() {
        let d = tmpdir("bad");
        let p = d.join("s.json");
        fs::write(&p, "{ esto no es json").unwrap();
        let (s, warn) = Settings::load_from(&p);
        assert_eq!(s, Settings { onboarded: true, ..Settings::default() });
        assert!(warn.is_some());
        assert!(fs::read_dir(&d).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("s.bad-")));
        assert!(!p.exists());
    }

    #[test]
    fn tolera_bom_utf8() {
        let d = tmpdir("bom");
        let p = d.join("s.json");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(br#"{"output":"ds4"}"#);
        fs::write(&p, bytes).unwrap();
        let (s, warn) = Settings::load_from(&p);
        assert!(warn.is_none());
        assert_eq!(s.output, "ds4");
    }

    #[test]
    fn campos_desconocidos_y_faltantes_no_rompen() {
        let d = tmpdir("fwd");
        let p = d.join("s.json");
        fs::write(&p, r#"{"output":"ds4","futuro":123,"profiles":[{"exe":"Game"}]}"#).unwrap();
        let (s, warn) = Settings::load_from(&p);
        assert!(warn.is_none());
        assert_eq!(s.output, "ds4");
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profiles[0].exe, "game.exe");
        assert!(s.profiles[0].enabled);
        assert!(s.keep_in_tray_when_active); // por defecto
    }

    #[test]
    fn vibracion_por_defecto_y_saneada() {
        let d = Settings::default();
        assert!(d.rumble_enabled);
        assert_eq!(d.rumble_strength, 100);
        // un archivo antiguo sin los campos recibe los valores por defecto (activada, 100 %)
        let (l, _) = Settings::load_from(&{
            let p = tmpdir("rumble").join("s.json");
            fs::write(&p, r#"{"output":"ds4"}"#).unwrap();
            p
        });
        assert!(l.rumble_enabled && l.rumble_strength == 100);
        let s = Settings { rumble_strength: 250, rumble_enabled: false, ..Default::default() }.sanitized();
        assert_eq!((s.rumble_enabled, s.rumble_strength), (false, 100));
    }

    #[test]
    fn turbo_y_shift_saneados() {
        let mut t = Tuning::default();
        assert_eq!((t.turbo_hz, t.turbo_mode, t.shift_button.clone()), (10, TurboMode::Hold, None));
        t.turbo_hz = 0;
        t.turbo_buttons = ["S", "ZZ", "NONE", "RT"].iter().map(|s| s.to_string()).collect();
        t.shift_button = Some("NONE".into());
        t.shift_remap = [("S", "N"), ("W", "ZZ"), ("E", "E")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let t = t.sanitized();
        assert_eq!(t.turbo_hz, 1);
        assert_eq!(t.turbo_buttons.iter().map(String::as_str).collect::<Vec<_>>(), vec!["RT", "S"]);
        assert_eq!(t.shift_button, None);
        assert_eq!(t.shift_remap.get("S").map(String::as_str), Some("N"));
        assert_eq!(t.shift_remap.len(), 1);
        let mut u = Tuning::default();
        u.turbo_hz = 99;
        u.shift_button = Some("LT".into());
        let u = u.sanitized();
        assert_eq!((u.turbo_hz, u.shift_button.as_deref()), (30, Some("LT")));
    }

    #[test]
    fn tuning_antiguo_sin_turbo_ni_shift_se_lee() {
        let t: Tuning = serde_json::from_str(r#"{"swap_ab":true,"remap":{"S":"N"}}"#).unwrap();
        assert!(t.swap_ab && t.turbo_hz == 10 && t.shift_button.is_none() && t.turbo_buttons.is_empty());
        // ida y vuelta con turbo y shift
        let mut t = t;
        t.turbo_mode = TurboMode::Toggle;
        t.shift_button = Some("BACK".into());
        t.turbo_buttons.insert("S".into());
        let back: Tuning = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn saneado_corrige_valores_raros() {
        let mut s = Settings::default();
        s.output = "marciano".into();
        s.tuning.deadzone_left = 200;
        s.profiles = vec![
            Profile { id: "1".into(), exe: "a.exe".into(), output: Some("raro".into()), ..Default::default() },
            Profile { id: "1".into(), exe: "b.exe".into(), ..Default::default() }, // id repetido
            Profile { id: "3".into(), exe: "A.EXE".into(), ..Default::default() }, // exe repetido
            Profile { id: "4".into(), exe: "".into(), ..Default::default() },       // inválido
        ];
        let s = s.sanitized();
        assert_eq!(s.output, "xbox360");
        assert_eq!(s.tuning.deadzone_left, 30);
        assert_eq!(s.profiles.len(), 2); // a y b; el exe repetido y el vacío se descartan
        assert_eq!(s.profiles[0].output, None);
        assert_eq!(s.profiles[0].name, "a");
        assert_ne!(s.profiles[0].id, s.profiles[1].id); // el id repetido se regenera
    }

    #[test]
    fn perfil_paso_a_traves_defecto_saneado_e_ida_y_vuelta() {
        assert!(!Profile::default().passthrough);
        // ajustes antiguos sin el campo
        let p: Profile = serde_json::from_str(r#"{"exe":"dolphin.exe"}"#).unwrap();
        assert!(!p.passthrough);
        // saneado: el paso-a-través descarta salida y ajustes propios
        let raw = Profile { id: "1".into(), exe: "Dolphin.exe".into(), passthrough: true, output: Some("ds4".into()), tuning: Some(Tuning::default()), ..Default::default() };
        let s = Settings { profiles: vec![raw], ..Default::default() }.sanitized();
        assert!(s.profiles[0].passthrough && s.profiles[0].output.is_none() && s.profiles[0].tuning.is_none());
        // ida y vuelta por JSON (también lo que usa exportar/importar)
        let back: Vec<Profile> = serde_json::from_str(&serde_json::to_string(&s.profiles).unwrap()).unwrap();
        assert_eq!(back, s.profiles);
        // importación de un archivo antiguo con perfiles sin el campo
        let (l, w) = {
            let p = tmpdir("pt").join("s.json");
            fs::write(&p, r#"{"profiles":[{"id":"a","exe":"x.exe","output":"ds4"},{"id":"b","exe":"y.exe","passthrough":true}]}"#).unwrap();
            Settings::load_from(&p)
        };
        assert!(w.is_none());
        assert!(!l.profiles[0].passthrough && l.profiles[0].output.as_deref() == Some("ds4"));
        assert!(l.profiles[1].passthrough);
    }

    // ── giroscopio avanzado: migración, saneado y exportación ──

    fn advanced_gyro() -> GyroTuning {
        GyroTuning {
            mode: GyroMode::Mouse, units: GyroUnits::Real, turn_deg: 270.0, real_world: 1.7, sensitivity: 2.5, stick_turn_dps: 240.0, mouse_px_360: 9000.0,
            ratchet_button: Some("LB".into()), smooth_window_ms: 25, smooth_threshold: 45.0, accel: 1.5, accel_speed: 200.0,
            flick: true, flick_threshold: 85, flick_time_ms: 140, flick_smooth_ms: 40, button: Some("LT".into()), gate: GyroGate::Hold, ..Default::default()
        }
    }

    #[test]
    fn ajustes_antiguos_del_giro_migran_a_unidades_antiguas_sin_cambiar_nada() {
        // el JSON de la versión anterior (sin ninguno de los campos nuevos)
        let old = r#"{"gyro":{"mode":"stick","axes":"tilt","sensitivity":2.5,"deadzone":3.0,"smoothing":20,"invert_x":true,"invert_y":false,"limit":80,"button":"LB","gate":"disable"}}"#;
        let t: Tuning = serde_json::from_str(old).unwrap();
        let g = t.gyro.clone();
        assert_eq!(g.units, GyroUnits::Legacy);
        assert_eq!((g.mode, g.axes, g.sensitivity, g.deadzone, g.smoothing, g.invert_x, g.limit, g.button.as_deref(), g.gate), (GyroMode::Stick, GyroAxes::Tilt, 2.5, 3.0, 20, true, 80, Some("LB"), GyroGate::Disable));
        // lo nuevo está apagado o neutro
        assert!(!g.flick && g.ratchet_button.is_none() && g.accel == 0.0 && g.smooth_window_ms == 0);
        assert_eq!(t.clone().sanitized().gyro, g);
        // y se comporta como antes: 25 °/s con sensibilidad 2,5 (100 °/s = tope con 1,0) = 62,5 % del recorrido
        let m = crate::pad::Motion { gyro: [25.0, 0.0, 0.0], accel: [0.0, 0.0, 1.0] };
        let g = GyroTuning { smoothing: 0, deadzone: 0.0, ..g };
        let o = crate::gyro::process(Some(&m), &g, true, true, 10, &mut crate::gyro::GyroState::default());
        assert!((o.stick.1 as i32 - (0.625f32 * 32767.0) as i32).abs() <= 1, "{o:?}");
        // y el ratón: 4 px por grado con sensibilidad 1,0
        let gm = GyroTuning { mode: GyroMode::Mouse, sensitivity: 1.0, ..g };
        let mut st = crate::gyro::GyroState::default();
        // (Inclinar + invertir horizontal: h = -gy)
        let m = crate::pad::Motion { gyro: [0.0, -50.0, 0.0], accel: [0.0, 0.0, 1.0] };
        crate::gyro::process(Some(&m), &gm, true, true, 0, &mut st);
        assert_eq!(crate::gyro::process(Some(&m), &gm, true, true, 10, &mut st).mouse.0, 2);
    }

    #[test]
    fn perfil_antiguo_con_giro_activado_conserva_su_sensacion_y_los_nuevos_usan_unidades_reales() {
        // un perfil guardado antes con el giro activado
        let s: Settings = serde_json::from_str(r#"{"profiles":[{"id":"a","name":"A","exe":"a.exe","enabled":true,"tuning":{"gyro":{"mode":"mouse","sensitivity":3.0}}}]}"#).unwrap();
        let g = s.sanitized().profiles[0].tuning.clone().unwrap().gyro;
        assert_eq!((g.mode, g.units, g.sensitivity), (GyroMode::Mouse, GyroUnits::Legacy, 3.0));
        // un perfil nuevo (por código) parte de unidades reales con valores sensatos
        let d = GyroTuning::default();
        assert_eq!((d.units, d.turn_deg, d.mode, d.flick, d.accel), (GyroUnits::Turn, 180.0, GyroMode::Off, false, 0.0));
        assert_eq!(d.clone().sanitized(), d);
        // ajustes sin ninguna clave de giro: giro apagado
        let t: Tuning = serde_json::from_str("{}").unwrap();
        assert_eq!(t.gyro.mode, GyroMode::Off);
    }

    #[test]
    fn giro_avanzado_se_sanea_y_ida_y_vuelta_json() {
        let g = advanced_gyro();
        assert_eq!(g.clone().sanitized(), g);
        let back: GyroTuning = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
        let bad = GyroTuning {
            turn_deg: f32::NAN, real_world: 1e9, stick_turn_dps: -5.0, mouse_px_360: f32::INFINITY, ratchet_button: Some("XX".into()),
            smooth_window_ms: 255, smooth_threshold: 1e9, accel: -3.0, accel_speed: 0.0, flick_threshold: 3, flick_time_ms: 9000, flick_smooth_ms: 60000, ..Default::default()
        }.sanitized();
        assert_eq!((bad.turn_deg, bad.real_world, bad.stick_turn_dps, bad.mouse_px_360), (GYRO_TURN_DEG_DEFAULT, GYRO_REAL_MAX, GYRO_STICK_DPS_MIN, GYRO_PX360_DEFAULT));
        assert_eq!((bad.ratchet_button, bad.smooth_window_ms, bad.smooth_threshold, bad.accel, bad.accel_speed), (None, GYRO_WINDOW_MAX, GYRO_SMOOTH_THR_MAX, 0.0, GYRO_ACCEL_SPEED_MIN));
        assert_eq!((bad.flick_threshold, bad.flick_time_ms, bad.flick_smooth_ms), (GYRO_FLICK_THR_MIN, GYRO_FLICK_TIME_MAX, GYRO_FLICK_SMOOTH_MAX));
        // valores raros de enumerados caen en error de JSON (no se aceptan en silencio)
        assert!(serde_json::from_str::<GyroTuning>(r#"{"units":"furlongs"}"#).is_err());
    }

    #[test]
    fn giro_avanzado_por_perfil_y_exportable() {
        // cada perfil con sus propios ajustes (el global no se toca) y todo sobrevive a exportar/importar el JSON
        let global = Tuning { gyro: GyroTuning { mode: GyroMode::Stick, ..Default::default() }, ..Default::default() };
        let prof = Profile { id: "p".into(), name: "P".into(), exe: "p.exe".into(), tuning: Some(Tuning { gyro: advanced_gyro(), ..Default::default() }), ..Default::default() };
        let s = Settings { tuning: global.clone(), profiles: vec![prof.clone()], ..Default::default() };
        let text = serde_json::to_string_pretty(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        let back = back.sanitized();
        assert_eq!(back.tuning, global);
        assert_eq!(back.profiles[0].tuning.as_ref().unwrap().gyro, advanced_gyro());
        for k in ["flick", "ratchet_button", "turn_deg", "units", "smooth_window_ms", "accel_speed"] { assert!(text.contains(k), "{k}"); }
        // y la entrada de biblioteca que genera «Compartir» lleva los mismos ajustes
        let e = crate::library::entry_from_profile(&prof).unwrap();
        let j = serde_json::to_string(&e).unwrap();
        let e2: crate::library::Entry = serde_json::from_str(&j).unwrap();
        assert_eq!(e2.tuning.unwrap().gyro, advanced_gyro());
    }
}
