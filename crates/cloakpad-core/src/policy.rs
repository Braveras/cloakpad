//! Activation policy: decides, based on the user's button and the per-game profiles,
//! whether Cloak should be active and with which output/settings. It is a pure state machine
//! (no Windows or clock of its own) so that it can be tested.
use crate::settings::{Profile, Settings, Tuning};
use std::collections::HashSet;

/// Time it stays active after the game closes (avoids flicker when restarting the game
/// or with launchers that relaunch the process).
pub const GRACE_MS: u64 = 3000;

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub active: bool,
    /// Profile currently in control (by name), if any.
    pub profile: Option<String>,
    /// Active thanks to a profile and not the manual button.
    pub auto: bool,
    pub output: String,
    pub tuning: Tuning,
    /// Name of the "use the controller directly" profile that has Cloak paused: while it exists,
    /// `active` is `false` even if the button is on or an automatic profile is running. Only reported
    /// if, without that profile, Cloak would be active (if it was off there is nothing to pause).
    pub paused_by: Option<String>,
}

#[derive(Default)]
pub struct Policy {
    manual: bool,
    /// The user turned it off while a profile kept it active: it is not reactivated until
    /// the profile stops matching.
    suppressed: Option<String>,
    matched: Option<Profile>,
    last_match_ms: Option<u64>,
    /// Pass-through profile running (with the same grace as `matched`).
    pass: Option<Profile>,
    last_pass_ms: Option<u64>,
}

impl Policy {
    pub fn new(manual: bool) -> Self { Self { manual, ..Default::default() } }

    pub fn manual(&self) -> bool { self.manual }

    /// The user presses the main button.
    pub fn set_manual(&mut self, on: bool) {
        self.manual = on;
        // Turning off while a profile is active = "not now": respected until the game closes.
        self.suppressed = if on { None } else { self.matched.as_ref().map(|p| p.id.clone()) };
    }

    /// Advances one instant. `running` = running executables (lowercase).
    pub fn tick(&mut self, now_ms: u64, running: &HashSet<String>, s: &Settings) -> Decision {
        // Pass-through takes precedence over everything else; its grace avoids flicker when the game is relaunched.
        let pass_hit = s.profiles.iter().find(|p| p.enabled && p.passthrough && running.contains(&p.exe)).cloned();
        match pass_hit {
            Some(p) => {
                self.pass = Some(p);
                self.last_pass_ms = Some(now_ms);
            }
            None => {
                if self.last_pass_ms.is_none_or(|t| now_ms.saturating_sub(t) >= GRACE_MS) {
                    self.pass = None;
                    self.last_pass_ms = None;
                }
            }
        }
        // Pass-through profiles are not matched as a normal profile.
        let hit = s.profiles.iter().find(|p| p.enabled && !p.passthrough && running.contains(&p.exe)).cloned();
        match hit {
            Some(p) => {
                self.matched = Some(p);
                self.last_match_ms = Some(now_ms);
            }
            None => {
                let expired = self.last_match_ms.is_none_or(|t| now_ms.saturating_sub(t) >= GRACE_MS);
                if expired {
                    self.matched = None;
                    self.last_match_ms = None;
                    self.suppressed = None;
                }
            }
        }
        let auto = self.matched.as_ref().is_some_and(|p| self.suppressed.as_deref() != Some(p.id.as_str()));
        let would_be = self.manual || auto;
        let paused_by = self.pass.as_ref().filter(|_| would_be).map(|p| p.name.clone());
        let active = would_be && paused_by.is_none();
        let auto = auto && active;
        let prof = self.matched.as_ref().filter(|_| active);
        let output = prof.and_then(|p| p.output.clone()).unwrap_or_else(|| s.output.clone());
        let tuning = prof.and_then(|p| p.tuning.clone()).unwrap_or_else(|| s.tuning.clone());
        Decision {
            active,
            profile: prof.map(|p| p.name.clone()),
            auto: auto && !self.manual,
            output,
            tuning,
            paused_by,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(exes: &[&str]) -> HashSet<String> { exes.iter().map(|s| s.to_string()).collect() }

    fn settings() -> Settings {
        let mut s = Settings::default();
        s.profiles = vec![
            Profile { id: "1".into(), name: "Elden".into(), exe: "eldenring.exe".into(), output: Some("ds4".into()), ..Default::default() },
            Profile { id: "2".into(), name: "Otro".into(), exe: "otro.exe".into(), enabled: true, ..Default::default() },
        ];
        s
    }

    #[test]
    fn nothing_means_off() {
        let mut p = Policy::new(false);
        let d = p.tick(0, &set(&[]), &settings());
        assert!(!d.active && !d.auto && d.profile.is_none());
        assert_eq!(d.output, "xbox360");
    }

    #[test]
    fn manual_activates_with_global_output() {
        let mut p = Policy::new(false);
        p.set_manual(true);
        let d = p.tick(0, &set(&[]), &settings());
        assert!(d.active && !d.auto);
    }

    #[test]
    fn profile_activates_alone_and_applies_its_output() {
        let mut p = Policy::new(false);
        let d = p.tick(0, &set(&["eldenring.exe"]), &settings());
        assert!(d.active && d.auto);
        assert_eq!(d.output, "ds4");
        assert_eq!(d.profile.as_deref(), Some("Elden"));
    }

    #[test]
    fn grace_when_the_game_closes() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(0, &set(&["eldenring.exe"]), &s);
        assert!(p.tick(1000, &set(&[]), &s).active);
        assert!(p.tick(2999, &set(&[]), &s).active);
        assert!(!p.tick(3000, &set(&[]), &s).active);
        // and it is reactivated if the game comes back
        assert!(p.tick(4000, &set(&["eldenring.exe"]), &s).active);
    }

    #[test]
    fn manual_off_with_profile_is_respected_until_it_closes() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(0, &set(&["eldenring.exe"]), &s);
        p.set_manual(false);
        assert!(!p.tick(100, &set(&["eldenring.exe"]), &s).active);
        assert!(!p.tick(200, &set(&["eldenring.exe"]), &s).active);
        // the game closes beyond the grace → the suppression is released
        p.tick(5000, &set(&[]), &s);
        assert!(p.tick(6000, &set(&["eldenring.exe"]), &s).active);
    }

    #[test]
    fn manual_on_plus_profile_uses_the_profile_output_but_is_not_auto() {
        let mut p = Policy::new(true);
        let d = p.tick(0, &set(&["eldenring.exe"]), &settings());
        assert!(d.active && !d.auto);
        assert_eq!(d.output, "ds4");
    }

    #[test]
    fn disabled_profile_does_not_count_and_the_first_one_wins() {
        let mut s = settings();
        s.profiles[0].enabled = false;
        let mut p = Policy::new(false);
        assert!(!p.tick(0, &set(&["eldenring.exe"]), &s).active);
        let d = p.tick(10, &set(&["eldenring.exe", "otro.exe"]), &s);
        assert_eq!(d.profile.as_deref(), Some("Otro"));
    }

    #[test]
    fn turning_off_in_one_game_does_not_block_another_profile() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(0, &set(&["eldenring.exe"]), &s);
        p.set_manual(false);
        assert!(!p.tick(100, &set(&["eldenring.exe"]), &s).active);
        let mut s2 = s.clone();
        s2.profiles[0].enabled = false; // Elden stops counting; opens a different profile
        let d = p.tick(200, &set(&["eldenring.exe", "otro.exe"]), &s2);
        assert_eq!(d.profile.as_deref(), Some("Otro"));
        assert!(d.active, "otro perfil distinto debe activarse");
    }

    #[test]
    fn clock_going_backwards_does_not_blow_up() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(10_000, &set(&["eldenring.exe"]), &s);
        // now less than last_match: saturating_sub → still within the grace
        assert!(p.tick(5, &set(&[]), &s).active);
    }

    fn settings_pt() -> Settings {
        let mut s = settings();
        s.profiles.push(Profile { id: "3".into(), name: "Dolphin".into(), exe: "dolphin.exe".into(), passthrough: true, ..Default::default() });
        s
    }

    #[test]
    fn passthrough_with_cloak_off_does_nothing() {
        let mut p = Policy::new(false);
        let d = p.tick(0, &set(&["dolphin.exe"]), &settings_pt());
        assert!(!d.active && d.paused_by.is_none() && d.profile.is_none());
    }

    #[test]
    fn passthrough_pauses_manual_and_returns_after_the_grace() {
        let mut p = Policy::new(true);
        let s = settings_pt();
        assert!(p.tick(0, &set(&[]), &s).active);
        let d = p.tick(500, &set(&["dolphin.exe"]), &s);
        assert!(!d.active && !d.auto && d.paused_by.as_deref() == Some("Dolphin"));
        assert!(p.manual(), "the button is still on underneath");
        // closes the game: stays paused during the grace (no flicker) and then comes back on its own
        assert!(!p.tick(1000, &set(&[]), &s).active);
        assert!(!p.tick(3499, &set(&[]), &s).active);
        let d = p.tick(3500, &set(&[]), &s);
        assert!(d.active && d.paused_by.is_none());
    }

    #[test]
    fn passthrough_takes_priority_over_auto_profile_which_applies_on_exit() {
        let mut p = Policy::new(false);
        let s = settings_pt();
        let both = set(&["eldenring.exe", "dolphin.exe"]);
        let d = p.tick(0, &both, &s);
        assert!(!d.active && !d.auto && d.paused_by.as_deref() == Some("Dolphin"));
        // Dolphin closes, Elden stays: after the grace Elden is applied
        let only = set(&["eldenring.exe"]);
        assert!(!p.tick(1000, &only, &s).active);
        let d = p.tick(3000, &only, &s);
        assert!(d.active && d.auto && d.profile.as_deref() == Some("Elden") && d.output == "ds4");
    }

    #[test]
    fn passthrough_does_not_flicker_if_the_game_relaunches() {
        let mut p = Policy::new(true);
        let s = settings_pt();
        p.tick(0, &set(&["dolphin.exe"]), &s);
        assert!(!p.tick(1000, &set(&[]), &s).active);
        assert!(!p.tick(1500, &set(&["dolphin.exe"]), &s).active);
        assert!(!p.tick(4000, &set(&["dolphin.exe"]), &s).active);
    }

    #[test]
    fn disabled_passthrough_does_not_count_and_manual_during_pause_is_kept() {
        let mut s = settings_pt();
        s.profiles[2].enabled = false;
        let mut p = Policy::new(true);
        assert!(p.tick(0, &set(&["dolphin.exe"]), &s).active);
        let s = settings_pt();
        let mut p = Policy::new(false);
        p.tick(0, &set(&["dolphin.exe"]), &s);
        p.set_manual(true); // turned on while paused: stays paused and activates at the end
        assert!(!p.tick(100, &set(&["dolphin.exe"]), &s).active);
        assert!(p.tick(10_000, &set(&[]), &s).active);
    }
}
