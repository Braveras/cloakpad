//! Carpeta de ajustes. Las funciones puras reciben el entorno como argumento para poder probarlas
//! en cualquier sistema.
use std::path::PathBuf;

/// Windows: `%APPDATA%\cloakpad`.
pub fn config_dir_appdata(appdata: Option<&str>) -> PathBuf {
    PathBuf::from(appdata.filter(|s| !s.is_empty()).unwrap_or(".")).join("cloakpad")
}

/// Linux (XDG): `$XDG_CONFIG_HOME/cloakpad`, o `~/.config/cloakpad`.
/// Según la especificación XDG, una ruta relativa en `XDG_CONFIG_HOME` se ignora.
pub fn config_dir_xdg(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    xdg_base_dir(xdg_config_home, home).join("cloakpad")
}

/// `$XDG_CONFIG_HOME` o `~/.config` (sin el subdirectorio de la aplicación).
pub fn xdg_base_dir(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    match (xdg_config_home.filter(|s| s.starts_with('/')), home.filter(|s| !s.is_empty())) {
        (Some(x), _) => PathBuf::from(x),
        (None, Some(h)) => PathBuf::from(h).join(".config"),
        (None, None) => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_usa_appdata() {
        assert_eq!(config_dir_appdata(Some("C:/Users/a/AppData/Roaming")), PathBuf::from("C:/Users/a/AppData/Roaming").join("cloakpad"));
        assert_eq!(config_dir_appdata(None), PathBuf::from(".").join("cloakpad"));
        assert_eq!(config_dir_appdata(Some("")), PathBuf::from(".").join("cloakpad"));
    }

    #[test]
    fn linux_prefiere_xdg_y_cae_a_home() {
        assert_eq!(config_dir_xdg(Some("/x/cfg"), Some("/home/a")), PathBuf::from("/x/cfg").join("cloakpad"));
        assert_eq!(config_dir_xdg(None, Some("/home/a")), PathBuf::from("/home/a").join(".config").join("cloakpad"));
        // XDG relativa o vacía: se ignora
        assert_eq!(config_dir_xdg(Some("rel"), Some("/home/a")), PathBuf::from("/home/a").join(".config").join("cloakpad"));
        assert_eq!(config_dir_xdg(Some(""), Some("/home/a")), PathBuf::from("/home/a").join(".config").join("cloakpad"));
        assert_eq!(config_dir_xdg(None, None), PathBuf::from(".").join("cloakpad"));
    }
}
