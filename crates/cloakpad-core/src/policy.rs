//! Política de activación: decide, según el botón del usuario y los perfiles por juego,
//! si Cloak debe estar activo y con qué salida/ajustes. Es una máquina de estados pura
//! (sin Windows ni reloj propio) para poder probarla.
use crate::settings::{Profile, Settings, Tuning};
use std::collections::HashSet;

/// Tiempo que se mantiene activo tras cerrarse el juego (evita parpadeos al reiniciar el juego
/// o con launchers que relanzan el proceso).
pub const GRACE_MS: u64 = 3000;

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub active: bool,
    /// Perfil que está mandando ahora (por nombre), si lo hay.
    pub profile: Option<String>,
    /// Activo gracias a un perfil y no por el botón manual.
    pub auto: bool,
    pub output: String,
    pub tuning: Tuning,
    /// Nombre del perfil «usar el mando directamente» que tiene a Cloak en pausa: mientras exista,
    /// `active` es `false` aunque el botón esté encendido o corra un perfil automático. Solo se informa
    /// si, sin ese perfil, Cloak estaría activo (si estaba apagado no hay nada que pausar).
    pub paused_by: Option<String>,
}

#[derive(Default)]
pub struct Policy {
    manual: bool,
    /// El usuario apagó mientras un perfil lo mantenía activo: no se reactiva hasta que
    /// el perfil deje de coincidir.
    suppressed: Option<String>,
    matched: Option<Profile>,
    last_match_ms: Option<u64>,
    /// Perfil de paso-a-través en marcha (con la misma gracia que `matched`).
    pass: Option<Profile>,
    last_pass_ms: Option<u64>,
}

impl Policy {
    pub fn new(manual: bool) -> Self { Self { manual, ..Default::default() } }

    pub fn manual(&self) -> bool { self.manual }

    /// El usuario pulsa el botón principal.
    pub fn set_manual(&mut self, on: bool) {
        self.manual = on;
        // Apagar mientras un perfil está activo = "ahora no": se respeta hasta que el juego cierre.
        self.suppressed = if on { None } else { self.matched.as_ref().map(|p| p.id.clone()) };
    }

    /// Avanza un instante. `running` = ejecutables en marcha (en minúsculas).
    pub fn tick(&mut self, now_ms: u64, running: &HashSet<String>, s: &Settings) -> Decision {
        // El paso-a-través manda sobre todo lo demás; su gracia evita parpadeos al relanzar el juego.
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
        // Los perfiles de paso-a-través no se emparejan como perfil normal.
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
    fn sin_nada_esta_apagado() {
        let mut p = Policy::new(false);
        let d = p.tick(0, &set(&[]), &settings());
        assert!(!d.active && !d.auto && d.profile.is_none());
        assert_eq!(d.output, "xbox360");
    }

    #[test]
    fn manual_activa_con_salida_global() {
        let mut p = Policy::new(false);
        p.set_manual(true);
        let d = p.tick(0, &set(&[]), &settings());
        assert!(d.active && !d.auto);
    }

    #[test]
    fn perfil_activa_solo_y_aplica_su_salida() {
        let mut p = Policy::new(false);
        let d = p.tick(0, &set(&["eldenring.exe"]), &settings());
        assert!(d.active && d.auto);
        assert_eq!(d.output, "ds4");
        assert_eq!(d.profile.as_deref(), Some("Elden"));
    }

    #[test]
    fn gracia_al_cerrar_el_juego() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(0, &set(&["eldenring.exe"]), &s);
        assert!(p.tick(1000, &set(&[]), &s).active);
        assert!(p.tick(2999, &set(&[]), &s).active);
        assert!(!p.tick(3000, &set(&[]), &s).active);
        // y se reactiva si el juego vuelve
        assert!(p.tick(4000, &set(&["eldenring.exe"]), &s).active);
    }

    #[test]
    fn apagar_a_mano_con_perfil_se_respeta_hasta_que_cierre() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(0, &set(&["eldenring.exe"]), &s);
        p.set_manual(false);
        assert!(!p.tick(100, &set(&["eldenring.exe"]), &s).active);
        assert!(!p.tick(200, &set(&["eldenring.exe"]), &s).active);
        // el juego se cierra más allá de la gracia → se libera la supresión
        p.tick(5000, &set(&[]), &s);
        assert!(p.tick(6000, &set(&["eldenring.exe"]), &s).active);
    }

    #[test]
    fn manual_encendido_mas_perfil_usa_la_salida_del_perfil_pero_no_es_auto() {
        let mut p = Policy::new(true);
        let d = p.tick(0, &set(&["eldenring.exe"]), &settings());
        assert!(d.active && !d.auto);
        assert_eq!(d.output, "ds4");
    }

    #[test]
    fn perfil_desactivado_no_cuenta_y_manda_el_primero() {
        let mut s = settings();
        s.profiles[0].enabled = false;
        let mut p = Policy::new(false);
        assert!(!p.tick(0, &set(&["eldenring.exe"]), &s).active);
        let d = p.tick(10, &set(&["eldenring.exe", "otro.exe"]), &s);
        assert_eq!(d.profile.as_deref(), Some("Otro"));
    }

    #[test]
    fn apagar_en_un_juego_no_bloquea_otro_perfil() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(0, &set(&["eldenring.exe"]), &s);
        p.set_manual(false);
        assert!(!p.tick(100, &set(&["eldenring.exe"]), &s).active);
        let mut s2 = s.clone();
        s2.profiles[0].enabled = false; // Elden deja de contar; abre otro perfil distinto
        let d = p.tick(200, &set(&["eldenring.exe", "otro.exe"]), &s2);
        assert_eq!(d.profile.as_deref(), Some("Otro"));
        assert!(d.active, "otro perfil distinto debe activarse");
    }

    #[test]
    fn reloj_que_retrocede_no_revienta() {
        let mut p = Policy::new(false);
        let s = settings();
        p.tick(10_000, &set(&["eldenring.exe"]), &s);
        // now menor que last_match: saturating_sub → sigue dentro de la gracia
        assert!(p.tick(5, &set(&[]), &s).active);
    }

    fn settings_pt() -> Settings {
        let mut s = settings();
        s.profiles.push(Profile { id: "3".into(), name: "Dolphin".into(), exe: "dolphin.exe".into(), passthrough: true, ..Default::default() });
        s
    }

    #[test]
    fn paso_a_traves_con_cloak_apagado_no_hace_nada() {
        let mut p = Policy::new(false);
        let d = p.tick(0, &set(&["dolphin.exe"]), &settings_pt());
        assert!(!d.active && d.paused_by.is_none() && d.profile.is_none());
    }

    #[test]
    fn paso_a_traves_pausa_el_manual_y_vuelve_tras_la_gracia() {
        let mut p = Policy::new(true);
        let s = settings_pt();
        assert!(p.tick(0, &set(&[]), &s).active);
        let d = p.tick(500, &set(&["dolphin.exe"]), &s);
        assert!(!d.active && !d.auto && d.paused_by.as_deref() == Some("Dolphin"));
        assert!(p.manual(), "el botón sigue encendido por debajo");
        // cierra el juego: sigue en pausa durante la gracia (sin parpadeo) y luego vuelve solo
        assert!(!p.tick(1000, &set(&[]), &s).active);
        assert!(!p.tick(3499, &set(&[]), &s).active);
        let d = p.tick(3500, &set(&[]), &s);
        assert!(d.active && d.paused_by.is_none());
    }

    #[test]
    fn paso_a_traves_tiene_prioridad_sobre_perfil_automatico_y_este_se_aplica_al_salir() {
        let mut p = Policy::new(false);
        let s = settings_pt();
        let both = set(&["eldenring.exe", "dolphin.exe"]);
        let d = p.tick(0, &both, &s);
        assert!(!d.active && !d.auto && d.paused_by.as_deref() == Some("Dolphin"));
        // Dolphin se cierra, Elden sigue: tras la gracia se aplica Elden
        let only = set(&["eldenring.exe"]);
        assert!(!p.tick(1000, &only, &s).active);
        let d = p.tick(3000, &only, &s);
        assert!(d.active && d.auto && d.profile.as_deref() == Some("Elden") && d.output == "ds4");
    }

    #[test]
    fn paso_a_traves_no_parpadea_si_el_juego_se_relanza() {
        let mut p = Policy::new(true);
        let s = settings_pt();
        p.tick(0, &set(&["dolphin.exe"]), &s);
        assert!(!p.tick(1000, &set(&[]), &s).active);
        assert!(!p.tick(1500, &set(&["dolphin.exe"]), &s).active);
        assert!(!p.tick(4000, &set(&["dolphin.exe"]), &s).active);
    }

    #[test]
    fn paso_a_traves_desactivado_no_cuenta_y_manual_durante_la_pausa_se_conserva() {
        let mut s = settings_pt();
        s.profiles[2].enabled = false;
        let mut p = Policy::new(true);
        assert!(p.tick(0, &set(&["dolphin.exe"]), &s).active);
        let s = settings_pt();
        let mut p = Policy::new(false);
        p.tick(0, &set(&["dolphin.exe"]), &s);
        p.set_manual(true); // se enciende en pausa: sigue pausado y se activa al terminar
        assert!(!p.tick(100, &set(&["dolphin.exe"]), &s).active);
        assert!(p.tick(10_000, &set(&[]), &s).active);
    }
}
