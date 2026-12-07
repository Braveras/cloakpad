//! Lanzar cosas de Windows desde la interfaz: páginas de descarga (lista cerrada) y el panel
//! «Dispositivos de juego» (joy.cpl). Sin shell: se ejecuta el programa con argumentos propios.
use std::process::Command;

/// Únicas URLs que la interfaz puede abrir. Nada de URLs arbitrarias.
pub const ALLOWED_URLS: &[&str] = &[
    "https://github.com/nefarius/HidHide/releases/latest",
    "https://github.com/nefarius/ViGEmBus/releases/latest",
];

pub fn url_allowed(url: &str) -> bool { ALLOWED_URLS.contains(&url) }

#[cfg(windows)]
fn no_window(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
fn no_window(c: &mut Command) -> &mut Command { c }

/// Abre en el navegador una URL de la lista cerrada. `rundll32 url.dll,FileProtocolHandler`
/// recibe la URL como un único argumento (no pasa por cmd.exe).
pub fn open_url(url: &str) -> Result<(), String> {
    if !url_allowed(url) { return Err("Dirección no permitida.".into()); }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_urls_de_la_lista() {
        assert!(url_allowed("https://github.com/nefarius/HidHide/releases/latest"));
        assert!(url_allowed("https://github.com/nefarius/ViGEmBus/releases/latest"));
        for bad in ["", "https://evil.example/", "https://github.com/nefarius/HidHide/releases/latest&calc",
                    "https://github.com/nefarius/HidHide/releases/latest ", "http://github.com/nefarius/HidHide/releases/latest",
                    "file:///C:/Windows/System32/calc.exe", "calc.exe", "https://github.com/nefarius/HidHide"] {
            assert!(!url_allowed(bad), "{bad}");
            assert!(open_url(bad).is_err());
        }
    }
}
