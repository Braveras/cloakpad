//! Settings folder. The pure functions receive the environment as an argument so they can be tested
//! on any system.
use std::path::PathBuf;

/// Windows: `%APPDATA%\cloakpad`.
pub fn config_dir_appdata(appdata: Option<&str>) -> PathBuf {
    PathBuf::from(appdata.filter(|s| !s.is_empty()).unwrap_or(".")).join("cloakpad")
}

/// Linux (XDG): `$XDG_CONFIG_HOME/cloakpad`, or `~/.config/cloakpad`.
/// Per the XDG specification, a relative path in `XDG_CONFIG_HOME` is ignored.
pub fn config_dir_xdg(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    xdg_base_dir(xdg_config_home, home).join("cloakpad")
}

/// `$XDG_CONFIG_HOME` or `~/.config` (without the application subdirectory).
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
    fn windows_uses_appdata() {
        assert_eq!(config_dir_appdata(Some("C:/Users/a/AppData/Roaming")), PathBuf::from("C:/Users/a/AppData/Roaming").join("cloakpad"));
        assert_eq!(config_dir_appdata(None), PathBuf::from(".").join("cloakpad"));
        assert_eq!(config_dir_appdata(Some("")), PathBuf::from(".").join("cloakpad"));
    }

    #[test]
    fn linux_prefers_xdg_and_falls_back_to_home() {
        assert_eq!(config_dir_xdg(Some("/x/cfg"), Some("/home/a")), PathBuf::from("/x/cfg").join("cloakpad"));
        assert_eq!(config_dir_xdg(None, Some("/home/a")), PathBuf::from("/home/a").join(".config").join("cloakpad"));
        // relative or empty XDG: ignored
        assert_eq!(config_dir_xdg(Some("rel"), Some("/home/a")), PathBuf::from("/home/a").join(".config").join("cloakpad"));
        assert_eq!(config_dir_xdg(Some(""), Some("/home/a")), PathBuf::from("/home/a").join(".config").join("cloakpad"));
        assert_eq!(config_dir_xdg(None, None), PathBuf::from(".").join("cloakpad"));
    }
}
