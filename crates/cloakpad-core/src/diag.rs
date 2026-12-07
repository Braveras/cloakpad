//! Diagnostics: checks why a game might see the controller twice (or not at all) and suggests fixes. It runs
//! inside the engine thread (HidHide only allows one handle).
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level { Ok, Info, Warn, Error }

#[derive(Serialize, Clone, Debug)]
pub struct Check {
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// Action the UI can offer to fix it: "restore" | "recalibrate" | …
    pub fix: Option<&'static str>,
}

fn c(level: Level, title: &str, detail: impl Into<String>) -> Check {
    Check { level, title: title.into(), detail: detail.into(), fix: None }
}

/// What the engine knows at the moment of diagnosing.
pub struct Facts {
    /// Does the mechanism that hides the controller (HidHide / evdev) work? `None` = cannot be checked
    /// right now (the engine has it in use for emulation).
    pub hider_ok: Option<bool>,
    /// Does the mechanism that creates the virtual controller (ViGEmBus / uinput) work?
    pub virtual_ok: bool,
    pub pending_backup: bool,
    /// Physical controller currently being hidden (vid, pid), if emulating.
    pub emulating: Option<(u16, u16)>,
    pub pad_connected: bool,
    pub running: HashSet<String>,
}

/// Programs that also capture or remap controllers and can cause duplicate inputs.
pub const CONFLICTS: &[(&str, &str)] = &[
    ("ds4windows.exe", "DS4Windows"),
    ("rewasd.exe", "reWASD"),
    ("rewasdservice.exe", "reWASD"),
    ("betterjoyforcemu.exe", "BetterJoy"),
    ("inputmapper.exe", "InputMapper"),
    ("joytokey.exe", "JoyToKey"),
    ("x360ce.exe", "x360ce"),
    ("vjoyconf.exe", "vJoy"),
    ("hidguardian.exe", "HidGuardian"),
    // Linux (names are normalised with ".exe", see `settings::normalize_exe`)
    ("antimicrox.exe", "AntiMicroX"),
    ("sc-controller.exe", "SC Controller"),
    ("inputplumber.exe", "InputPlumber"),
    ("xboxdrv.exe", "xboxdrv"),
];

pub fn conflicts(running: &HashSet<String>) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = CONFLICTS.iter().filter(|(e, _)| running.contains(*e)).map(|(_, n)| *n).collect();
    v.dedup();
    v
}

pub fn run(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();

    out.extend(crate::platform::backend_checks(f));

    if f.pending_backup && f.emulating.is_none() {
        let mut ch = c(Level::Warn, "Pending HidHide configuration", "It was left unrestored from a previous session (abrupt exit).");
        ch.fix = Some("restore");
        out.push(ch);
    }

    let found = conflicts(&f.running);
    if !found.is_empty() {
        out.push(c(
            Level::Warn,
            "Another controller program is running",
            format!("{} may create duplicate inputs. Close it while using Cloakpad.", found.join(", ")),
        ));
    }
    if f.running.contains("steam.exe") {
        out.push(c(
            Level::Info,
            "Steam is open",
            "Steam Input can remap controllers on its own. If you only see a doubled controller in Steam, turn off Steam Input for that game.",
        ));
    }

    if !f.pad_connected {
        out.push(c(Level::Info, "Controller", "No physical controller is connected."));
    } else if let Some((vid, pid)) = f.emulating {
        out.extend(crate::platform::visibility_checks(vid, pid));
    } else {
        out.push(c(Level::Info, "Hidden controller test", "Turn on Cloak to check that the physical controller gets hidden."));
    }
    out
}

/// Exit code of the probe process.
pub const EXIT_VISIBLE: i32 = 10;
pub const EXIT_HIDDEN: i32 = 11;

/// Runs in the probe process (`--probe-visible vid:pid`, used on Windows): does this process see the controller?
pub fn probe_main(arg: &str) -> i32 {
    let Some((v, p)) = arg.split_once(':') else { return 2 };
    let (Ok(vid), Ok(pid)) = (u16::from_str_radix(v, 16), u16::from_str_radix(p, 16)) else { return 2 };
    match hidapi::HidApi::new() {
        Ok(api) => {
            if api.device_list().any(|d| d.vendor_id() == vid && d.product_id() == pid) { EXIT_VISIBLE } else { EXIT_HIDDEN }
        }
        Err(_) => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { hider_ok: Some(true), virtual_ok: true, pending_backup: false, emulating: None, pad_connected: true, running: HashSet::new() }
    }

    #[test]
    fn detects_conflicting_programs_without_repeats() {
        let r: HashSet<String> = ["ds4windows.exe", "rewasd.exe", "rewasdservice.exe", "notepad.exe"].iter().map(|s| s.to_string()).collect();
        assert_eq!(conflicts(&r), vec!["DS4Windows", "reWASD"]);
        assert!(conflicts(&HashSet::new()).is_empty());
    }

    #[test]
    fn pending_backup_offers_fix_only_when_not_emulating() {
        let mut f = facts();
        f.pending_backup = true;
        assert!(run(&f).iter().any(|c| c.fix == Some("restore")));
        f.emulating = Some((0x057E, 0x2009)); // while emulating the backup is normal
        // (we do not run the real probe here: we only check that restoring is not offered)
        let no_pad = Facts { pad_connected: false, ..f };
        assert!(!run(&no_pad).iter().any(|c| c.fix == Some("restore")));
    }

    #[test]
    fn driver_errors_are_reported() {
        let mut f = facts();
        f.virtual_ok = false;
        f.hider_ok = Some(false);
        let r = run(&f);
        assert_eq!(r.iter().filter(|c| c.level == Level::Error).count(), 2);
    }

    #[test]
    fn invalid_probe_arguments() {
        assert_eq!(probe_main("garbage"), 2);
        assert_eq!(probe_main("zz:zz"), 2);
    }

    #[test]
    fn probe_of_nonexistent_controller_says_hidden() {
        // 0000:0000 does not exist on any machine
        assert_eq!(probe_main("0000:0000"), EXIT_HIDDEN);
    }
}
