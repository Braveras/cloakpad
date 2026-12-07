//! Procesos en marcha: para detectar juegos (perfiles) y para ofrecer una lista al usuario.
use std::collections::HashSet;

/// Nombres de ejecutable (en minúsculas, normalizados con `settings::normalize_exe`) de todos los
/// procesos en marcha. En Linux incluye los `.exe` de Wine/Proton.
pub fn running_exes() -> HashSet<String> { crate::platform::running_exes() }

/// Procesos del sistema con ventana que nunca son un juego: se ocultan de la lista de perfiles.
const SYSTEM_NOISE: &[&str] = &[
    "applicationframehost.exe", "textinputhost.exe", "openwith.exe", "systemsettings.exe", "explorer.exe",
    "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "lockapp.exe", "widgets.exe",
    "taskmgr.exe", "windowsterminal.exe", "cmd.exe", "powershell.exe", "conhost.exe",
];

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Ejecutable en minúsculas ("eldenring.exe").
    pub exe: String,
    /// Título de una de sus ventanas (para que el usuario lo reconozca).
    pub title: String,
}

/// Aplicaciones que el usuario "ve abiertas" (ventanas visibles en Windows; procesos de juego en
/// Linux, donde no hay una forma portable de enumerar ventanas), sin repetidos y sin el propio Cloakpad.
pub fn visible_apps() -> Vec<App> { crate::platform::visible_apps() }

/// ¿Es un proceso de sistema/escritorio que nunca es un juego?
pub fn is_noise(exe: &str) -> bool { SYSTEM_NOISE.contains(&exe) }
