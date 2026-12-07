//! Instancia única. Dos copias de Cloakpad a la vez serían peligrosas: en Windows la segunda vería
//! la copia de seguridad de HidHide de la primera como "pendiente" y la restauraría, dejando el
//! mando visible en mitad de una partida; en Linux se pelearían por el `EVIOCGRAB` del mismo mando.
//! El mecanismo es de cada plataforma (mutex nombrado en Windows, `flock` en Linux).
use std::path::PathBuf;

pub use crate::platform::{focus_primary, InstanceLock};

/// Archivo con el PID de la instancia primaria (para localizar su ventana).
pub fn pid_file() -> PathBuf {
    crate::platform::config_dir().join("instance.pid")
}

/// Borra el archivo del PID (la app termina con `process::exit`, que no ejecuta los Drop).
pub fn clear_pid_file() {
    let _ = std::fs::remove_file(pid_file());
}
