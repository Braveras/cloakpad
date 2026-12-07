//! Running processes: to detect games (profiles) and to offer a list to the user.
use std::collections::HashSet;

/// Executable names (lowercase, normalized with `settings::normalize_exe`) of all the
/// running processes. On Linux it includes Wine/Proton `.exe`s.
pub fn running_exes() -> HashSet<String> { crate::platform::running_exes() }

/// System processes with a window that are never a game: hidden from the profile list.
const SYSTEM_NOISE: &[&str] = &[
    "applicationframehost.exe", "textinputhost.exe", "openwith.exe", "systemsettings.exe", "explorer.exe",
    "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "lockapp.exe", "widgets.exe",
    "taskmgr.exe", "windowsterminal.exe", "cmd.exe", "powershell.exe", "conhost.exe",
];

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Executable in lowercase ("eldenring.exe").
    pub exe: String,
    /// Title of one of its windows (so the user recognizes it).
    pub title: String,
}

/// Applications the user "sees open" (visible windows on Windows; game processes on
/// Linux, where there is no portable way to enumerate windows), without duplicates and without Cloakpad itself.
pub fn visible_apps() -> Vec<App> { crate::platform::visible_apps() }

/// Is it a system/desktop process that is never a game?
pub fn is_noise(exe: &str) -> bool { SYSTEM_NOISE.contains(&exe) }
