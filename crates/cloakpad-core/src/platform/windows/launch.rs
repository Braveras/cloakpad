//! Windows backend: open the website and the "Game Controllers" panel (joy.cpl). No shell.
use std::process::Command;

fn no_window(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

/// `rundll32 url.dll,FileProtocolHandler` receives the URL as a single argument (it does not go through cmd.exe).
/// The caller already checked the closed URL list.
pub fn open_url_unchecked(url: &str) -> Result<(), String> {
    no_window(Command::new("rundll32.exe").arg("url.dll,FileProtocolHandler").arg(url))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir el navegador: {e}"))
}

/// Opens Windows "Set up USB game controllers" (joy.cpl), where the virtual controller can be seen.
pub fn open_game_controllers() -> Result<(), String> {
    no_window(Command::new("control.exe").arg("joy.cpl"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir joy.cpl: {e}"))
}
