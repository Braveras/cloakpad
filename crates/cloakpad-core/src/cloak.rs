//! Ocultación del mando físico. La implementación es de cada plataforma (`crate::platform`):
//! HidHide en Windows (con copia de seguridad de sus listas), `EVIOCGRAB` en Linux (sin estado
//! persistente que restaurar). Aquí solo se reexporta la API común.
pub use crate::platform::{has_pending_backup, restore, restore_forced, HideGuard};
