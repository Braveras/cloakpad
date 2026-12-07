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
}

#[derive(Default)]
pub struct Policy {
    manual: bool,
    /// El usuario apagó mientras un perfil lo mantenía activo: no se reactiva hasta que
    /// el perfil deje de coincidir.
    suppressed: Option<String>,
    matched: Option<Profile>,
    last_match_ms: Option<u64>,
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
        let hit = s.profiles.iter().find(|p| p.enabled && running.contains(&p.exe)).cloned();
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
        let active = self.manual || auto;
        let prof = self.matched.as_ref().filter(|_| active);
        let output = prof.and_then(|p| p.output.clone()).unwrap_or_else(|| s.output.clone());
        let tuning = prof.and_then(|p| p.tuning.clone()).unwrap_or_else(|| s.tuning.clone());
        Decision {
            active,
            profile: prof.map(|p| p.name.clone()),
            auto: auto && !self.manual,
            output,
            tuning,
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
}
