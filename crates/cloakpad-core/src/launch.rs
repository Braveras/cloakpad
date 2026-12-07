//! Launching system things from the interface: download pages (closed list) and the controller
//! test tool. No shell: the program is run with its own arguments.

/// Only URLs the interface may open. No arbitrary URLs.
pub const ALLOWED_URLS: &[&str] = &[
    "https://github.com/nefarius/HidHide/releases/latest",
    "https://github.com/nefarius/ViGEmBus/releases/latest",
];
// The list is the same on all platforms: they are the Windows driver pages. On Linux
// the interface does not need them (there are no drivers to install), but the closed list still protects.

/// Fixed download list, a Cloakpad issues page (`issue::is_allowed`) or a Cloakpad release page with a strict `vX.Y.Z` tag (`update::is_release_page`).
pub fn url_allowed(url: &str) -> bool { ALLOWED_URLS.contains(&url) || crate::issue::is_allowed(url) || crate::update::is_release_page(url) }

/// Opens a URL from the closed list in the browser. Each platform uses its opener without going through a shell.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url_allowed(url) { return Err("Address not allowed.".into()); }
    crate::platform::open_url_unchecked(url)
}

/// Opens the system's controller test tool, where the virtual controller is seen
/// ("Game Controllers" / joy.cpl on Windows; `jstest-gtk` on Linux if installed).
pub fn open_game_controllers() -> Result<(), String> {
    crate::platform::open_game_controllers()
}

/// Opens the logs folder in the file explorer. Only that folder: the interface passes no path.
pub fn open_logs_folder() -> Result<(), String> {
    let dir = crate::applog::logs_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn’t create the logs folder: {e}"))?;
    #[cfg(windows)]
    let r = std::process::Command::new("explorer.exe").arg(&dir).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(&dir).spawn();
    r.map(|_| ()).map_err(|e| format!("Couldn’t open the logs folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_urls_from_the_list() {
        assert!(url_allowed("https://github.com/nefarius/HidHide/releases/latest"));
        assert!(url_allowed("https://github.com/nefarius/ViGEmBus/releases/latest"));
        for bad in ["", "https://evil.example/", "https://github.com/nefarius/HidHide/releases/latest&calc",
                    "https://github.com/nefarius/HidHide/releases/latest ", "http://github.com/nefarius/HidHide/releases/latest",
                    "file:///C:/Windows/System32/calc.exe", "calc.exe", "https://github.com/nefarius/HidHide"] {
            assert!(!url_allowed(bad), "{bad}");
            assert!(open_url(bad).is_err());
        }
        assert!(url_allowed("https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=Hello"));
        assert!(!url_allowed("https://github.com/Braveras/cloakpad/issues/new?template=app_report.yml&title=Hello world"));
    }
}
