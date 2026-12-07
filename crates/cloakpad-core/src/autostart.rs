//! Start with the session (registry HKCU\...\Run on Windows, autostart `.desktop` on Linux).
//! It is started with `--minimized` so that it lives in the tray.

/// Command line that is registered: quoted exe path + `--minimized`.
pub fn command_line(exe: &str) -> String { format!("\"{exe}\" --minimized") }

/// Does Cloakpad start with the session? (Registry on Windows, `~/.config/autostart` on Linux.)
pub fn is_enabled() -> bool { crate::platform::autostart_is_enabled() }

pub fn set_enabled(on: bool) -> Result<(), String> { crate::platform::autostart_set_enabled(on) }

#[cfg(test)]
mod tests {
    #[test]
    fn linea_de_comando_con_comillas() {
        assert_eq!(super::command_line("C:/Program Files/x/cloakpad.exe"), "\"C:/Program Files/x/cloakpad.exe\" --minimized");
    }
}
