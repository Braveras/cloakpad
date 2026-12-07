//! Autostart on Linux: `.desktop` entry in `~/.config/autostart` (XDG standard, honored by
//! GNOME, KDE, XFCE, Cinnamon, MATE…). Pure code plus reading/writing one file.
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "cloakpad.desktop";

/// Escapes a path for the `Exec` key of a `.desktop`: in double quotes and with `\` before
/// `"`, `` ` ``, `$` and `\` (rules of the Desktop Entry Specification, "Exec key"). `%` is also doubled
/// because in `Exec` it introduces field codes (`%f`, `%u`…).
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

/// Contents of the autostart entry. `exe` is the path of the executable (or the AppImage).
pub fn entry(exe: &str) -> String {
    // .desktop strings do not allow line breaks: they are dropped for safety.
    let exe: String = exe.chars().filter(|c| !c.is_control()).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName=Cloakpad\nComment=Hides your physical controller and emulates a virtual one\n\
         Exec={} --minimized\nTerminal=false\nX-GNOME-Autostart-enabled=true\nStartupNotify=false\n",
        exec_quote(&exe)
    )
}

pub fn entry_path(autostart_dir: &Path) -> PathBuf { autostart_dir.join(FILE_NAME) }

/// `autostart` folder per XDG: `$XDG_CONFIG_HOME/autostart` or `~/.config/autostart`.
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
        // a line break in the path cannot inject new keys
        assert_eq!(entry("/a\nExec=evil").lines().filter(|l| l.starts_with("Exec=")).count(), 1);
    }

    #[test]
    fn carpeta_xdg() {
        assert_eq!(autostart_dir(Some("/x"), Some("/home/a")), PathBuf::from("/x/autostart"));
        assert_eq!(autostart_dir(None, Some("/home/a")), PathBuf::from("/home/a/.config/autostart"));
        assert_eq!(entry_path(Path::new("/x")), PathBuf::from("/x").join("cloakpad.desktop"));
    }
}
