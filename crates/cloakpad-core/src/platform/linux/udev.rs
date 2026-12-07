//! Permisos de Linux: la regla udev que Cloakpad necesita y los mensajes de diagnóstico (en español,
//! con la acción concreta que debe hacer el usuario). Los mensajes se construyen a partir del tipo
//! de error de E/S, así que se prueban sin tocar `/dev`.
use std::io::ErrorKind;

/// Contenido de `packaging/linux/99-cloakpad.rules` (la misma regla que se documenta en docs/PLATAFORMAS.md).
pub const UDEV_RULES: &str = include_str!("../../../../../packaging/linux/99-cloakpad.rules");

pub const RULES_HOWTO: &str = "Instala la regla udev de Cloakpad: sudo cp packaging/linux/99-cloakpad.rules /etc/udev/rules.d/ \
    && sudo udevadm control --reload-rules && sudo udevadm trigger; después vuelve a conectar el mando.";

/// Qué hacer cuando no se puede abrir `/dev/uinput`.
pub fn uinput_advice(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::NotFound => "No existe /dev/uinput: el módulo del kernel no está cargado. \
            Cárgalo con «sudo modprobe uinput» y para que se cargue siempre: «echo uinput | sudo tee /etc/modules-load.d/uinput.conf».".into(),
        ErrorKind::PermissionDenied => format!("Sin permiso para escribir en /dev/uinput, necesario para crear el mando virtual. {RULES_HOWTO}"),
        other => format!("No se puede abrir /dev/uinput ({other}). Comprueba que el módulo uinput esté cargado y que tu usuario tenga permiso; {RULES_HOWTO}"),
    }
}

/// Qué hacer cuando no se puede abrir un nodo evdev (para agarrarlo).
pub fn evdev_advice(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::PermissionDenied => format!("Sin permiso para leer el mando en /dev/input. {RULES_HOWTO}"),
        other => format!("No se puede abrir el mando en /dev/input ({other}). {RULES_HOWTO}"),
    }
}

/// Qué hacer cuando no se puede abrir un `hidraw`.
pub fn hidraw_advice(kind: ErrorKind) -> String {
    match kind {
        ErrorKind::PermissionDenied => format!("Sin permiso para leer el mando por hidraw (/dev/hidraw*). {RULES_HOWTO}"),
        other => format!("No se puede abrir /dev/hidraw* ({other}). {RULES_HOWTO}"),
    }
}

/// El agarre exclusivo falló porque otro programa ya lo tiene.
pub const GRAB_BUSY: &str = "otro programa ya tiene el mando agarrado en exclusiva (Steam Input, antimicrox, otro Cloakpad…). Ciérralo e inténtalo de nuevo";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_regla_cubre_uinput_evdev_y_hidraw_con_uaccess() {
        for needle in ["KERNEL==\"uinput\"", "SUBSYSTEM==\"input\", KERNEL==\"event*\"", "KERNEL==\"hidraw*\"", "TAG+=\"uaccess\"", "057e", "054c"] {
            assert!(UDEV_RULES.contains(needle), "falta {needle}");
        }
        // cada regla activa termina asignando uaccess
        for l in UDEV_RULES.lines().filter(|l| !l.trim_start().starts_with('#') && !l.trim().is_empty()) {
            assert!(l.contains("TAG+=\"uaccess\""), "{l}");
        }
    }

    #[test]
    fn mensajes_accionables_en_espanol() {
        assert!(uinput_advice(ErrorKind::NotFound).contains("modprobe uinput"));
        let p = uinput_advice(ErrorKind::PermissionDenied);
        assert!(p.contains("99-cloakpad.rules") && p.contains("udevadm"));
        assert!(evdev_advice(ErrorKind::PermissionDenied).contains("99-cloakpad.rules"));
        assert!(hidraw_advice(ErrorKind::PermissionDenied).contains("hidraw"));
        assert!(uinput_advice(ErrorKind::Other).contains("uinput"));
    }
}
