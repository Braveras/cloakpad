//! Backend Windows: abrir la web y el panel «Dispositivos de juego» (joy.cpl). Sin shell.
use std::process::Command;

fn no_window(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

/// `rundll32 url.dll,FileProtocolHandler` recibe la URL como un único argumento (no pasa por cmd.exe).
/// El llamador ya comprobó la lista cerrada de URLs.
pub fn open_url_unchecked(url: &str) -> Result<(), String> {
    no_window(Command::new("rundll32.exe").arg("url.dll,FileProtocolHandler").arg(url))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir el navegador: {e}"))
}

/// Abre «Configurar controladores de juego» de Windows (joy.cpl), donde se ve el mando virtual.
pub fn open_game_controllers() -> Result<(), String> {
    no_window(Command::new("control.exe").arg("joy.cpl"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("No se pudo abrir joy.cpl: {e}"))
}
