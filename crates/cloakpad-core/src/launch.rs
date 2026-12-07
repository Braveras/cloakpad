//! Lanzar cosas del sistema desde la interfaz: páginas de descarga (lista cerrada) y la herramienta
//! de prueba de mandos. Sin shell: se ejecuta el programa con argumentos propios.

/// Únicas URLs que la interfaz puede abrir. Nada de URLs arbitrarias.
pub const ALLOWED_URLS: &[&str] = &[
    "https://github.com/nefarius/HidHide/releases/latest",
    "https://github.com/nefarius/ViGEmBus/releases/latest",
];
// La lista es la misma en todas las plataformas: son las páginas de los drivers de Windows. En Linux
// la interfaz no las necesita (no hay drivers que instalar), pero la lista cerrada sigue protegiendo.

pub fn url_allowed(url: &str) -> bool { ALLOWED_URLS.contains(&url) }

/// Abre en el navegador una URL de la lista cerrada. Cada plataforma usa su opener sin pasar por un shell.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url_allowed(url) { return Err("Dirección no permitida.".into()); }
    crate::platform::open_url_unchecked(url)
}

/// Abre la herramienta de prueba de mandos del sistema, donde se ve el mando virtual
/// («Dispositivos de juego» / joy.cpl en Windows; `jstest-gtk` en Linux si está instalado).
pub fn open_game_controllers() -> Result<(), String> {
    crate::platform::open_game_controllers()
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
