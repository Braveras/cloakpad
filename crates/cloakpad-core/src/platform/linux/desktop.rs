//! Autoarranque en Linux: entrada `.desktop` en `~/.config/autostart` (estándar XDG, lo respetan
//! GNOME, KDE, XFCE, Cinnamon, MATE…). Código puro más lectura/escritura de un archivo.
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "cloakpad.desktop";

/// Escapa una ruta para la clave `Exec` de un `.desktop`: entre comillas dobles y con `\` delante de
/// `"`, `` ` ``, `$` y `\` (reglas de la Desktop Entry Specification, «Exec key»). También se duplican
/// los `%` porque en `Exec` introducen códigos de campo (`%f`, `%u`…).
pub fn exec_quote(arg: &str) -> String {
    let mut s = String::with_capacity(arg.len() + 2);
    s.push('"');
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' | '\\' => { s.push('\\'); s.push(c); }
            '%' => s.push_str("%%"),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}

/// Contenido de la entrada de autoarranque. `exe` es la ruta del ejecutable (o del AppImage).
pub fn entry(exe: &str) -> String {
    // Las cadenas de un .desktop no admiten saltos de línea: se descartan por seguridad.
    let exe: String = exe.chars().filter(|c| !c.is_control()).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName=Cloakpad\nComment=Oculta tu mando físico y emula un mando virtual\n\
         Exec={} --minimized\nTerminal=false\nX-GNOME-Autostart-enabled=true\nStartupNotify=false\n",
        exec_quote(&exe)
    )
}

pub fn entry_path(autostart_dir: &Path) -> PathBuf { autostart_dir.join(FILE_NAME) }

/// Carpeta `autostart` según XDG: `$XDG_CONFIG_HOME/autostart` o `~/.config/autostart`.
pub fn autostart_dir(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    crate::platform::paths::xdg_base_dir(xdg_config_home, home).join("autostart")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_con_espacios_y_caracteres_especiales() {
        assert_eq!(exec_quote("/opt/Cloak pad/cloakpad-app"), "\"/opt/Cloak pad/cloakpad-app\"");
        assert_eq!(exec_quote("/a/b\"c$d`e\\f%g"), "\"/a/b\\\"c\\$d\\`e\\\\f%%g\"");
    }

    #[test]
    fn entrada_completa() {
        let e = entry("/usr/bin/cloakpad-app");
        assert!(e.starts_with("[Desktop Entry]\n"));
        assert!(e.contains("Exec=\"/usr/bin/cloakpad-app\" --minimized\n"));
        assert!(e.contains("Type=Application") && e.contains("Terminal=false"));
        // un salto de línea en la ruta no puede inyectar claves nuevas
        assert_eq!(entry("/a\nExec=evil").lines().filter(|l| l.starts_with("Exec=")).count(), 1);
    }

    #[test]
    fn carpeta_xdg() {
        assert_eq!(autostart_dir(Some("/x"), Some("/home/a")), PathBuf::from("/x/autostart"));
        assert_eq!(autostart_dir(None, Some("/home/a")), PathBuf::from("/home/a/.config/autostart"));
        assert_eq!(entry_path(Path::new("/x")), PathBuf::from("/x").join("cloakpad.desktop"));
    }
}
