//! Inicio con la sesión (registro HKCU\...\Run en Windows, `.desktop` de autostart en Linux).
//! Se arranca con `--minimized` para que viva en la bandeja.

/// Línea de comando que se registra: ruta del exe entre comillas + `--minimized`.
pub fn command_line(exe: &str) -> String { format!("\"{exe}\" --minimized") }

/// ¿Arranca Cloakpad con la sesión? (Registro en Windows, `~/.config/autostart` en Linux.)
pub fn is_enabled() -> bool { crate::platform::autostart_is_enabled() }

pub fn set_enabled(on: bool) -> Result<(), String> { crate::platform::autostart_set_enabled(on) }

#[cfg(test)]
mod tests {
    #[test]
    fn linea_de_comando_con_comillas() {
        assert_eq!(super::command_line("C:/Program Files/x/cloakpad.exe"), "\"C:/Program Files/x/cloakpad.exe\" --minimized");
    }
}
