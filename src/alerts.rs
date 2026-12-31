//! Alertes lumineuses : un évènement du PC fait clignoter une partie du bureau.

use crate::color::Rgb;
use crate::effects::Zone;
use crate::state::State;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Une application attire l'attention (bouton orange dans la barre des tâches).
    Appli,
    Minuteur,
    /// Charge moyenne du processeur, en %.
    Processeur,
    /// Mémoire vive utilisée, en %.
    Memoire,
    /// Température de la carte graphique, en °C.
    CarteGraphique,
    /// Un disque montre des signes de panne.
    Disque,
}

impl When {
    pub const ALL: [(When, &'static str); 6] = [
        (When::Appli, "Une application m'appelle"),
        (When::Minuteur, "Le minuteur est fini"),
        (When::Processeur, "Processeur trop chargé"),
        (When::Memoire, "Mémoire presque pleine"),
        (When::CarteGraphique, "Carte graphique trop chaude"),
        (When::Disque, "Un disque faiblit"),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|w| w.0 == self).map_or("", |w| w.1)
    }
    /// Limites permises, valeur de départ et unité.
    pub fn limit(self) -> Option<(f32, f32, f32, &'static str)> {
        match self {
            When::Processeur => Some((50.0, 100.0, 95.0, "%")),
            When::Memoire => Some((50.0, 99.0, 90.0, "%")),
            When::CarteGraphique => Some((50.0, 100.0, 83.0, "°C")),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Pulser,
    Clignoter,
    Fixe,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alert {
    pub on: bool,
    pub when: When,
    /// Applications concernées (« discord.exe »). Vide = toutes.
    pub apps: Vec<String>,
    pub limit: f32,
    pub color: Rgb,
    pub style: Style,
    pub seconds: u32,
    /// Écrire aussi un message sur l'écran du clavier.
    pub oled: bool,
    pub zone: Zone,
}

impl Default for Alert {
    fn default() -> Self {
        Self::new(When::Appli)
    }
}

impl Alert {
    pub fn new(when: When) -> Self {
        let color = match when {
            When::Appli => Rgb::new(0x5B, 0x6C, 0xFF),
            When::Minuteur => Rgb::new(0x2B, 0xE3, 0x7C),
            _ => Rgb::new(0xFF, 0x3A, 0x12),
        };
        Self { on: true, when, apps: vec![], limit: when.limit().map_or(0.0, |l| l.2), color, style: Style::Pulser, seconds: 6, oled: true, zone: Zone::default() }
    }

    pub fn fix(&mut self) {
        self.seconds = self.seconds.clamp(2, 60);
        if let Some((a, b, d, _)) = self.when.limit() {
            self.limit = if self.limit.is_finite() { self.limit.clamp(a, b) } else { d };
        }
    }
}

/// Une alerte affichée en ce moment.
#[derive(Debug, Clone)]
pub struct Active {
    pub alert: Alert,
    pub since: Instant,
    pub text: String,
}

impl Active {
    /// Part de la couleur de l'alerte (0..1). `None` : terminée.
    pub fn level(&self, now: Instant) -> Option<f32> {
        let t = now.saturating_duration_since(self.since).as_secs_f32();
        let end = self.alert.seconds as f32;
        if t >= end {
            return None;
        }
        // Fondu d'entrée et de sortie, pour ne jamais éblouir d'un coup.
        let edge = (t / 0.15).min((end - t) / 0.4).clamp(0.0, 1.0);
        Some(edge * match self.alert.style {
            Style::Fixe => 1.0,
            Style::Pulser => 0.5 - 0.5 * (t * std::f32::consts::TAU / 1.2).cos(),
            // Deux éclats par seconde au plus : sous le seuil dangereux pour les personnes photosensibles.
            Style::Clignoter => ((t * 2.0).fract() < 0.5) as u8 as f32,
        })
    }
}

/// Déclenche les alertes de ce type. `app` : application à l'origine.
pub fn fire(s: &mut State, when: When, text: String, app: Option<&str>) {
    let found: Vec<Alert> = s
        .cfg
        .alerts
        .iter()
        .filter(|a| a.on && a.when == when && (a.apps.is_empty() || app.is_some_and(|x| a.apps.iter().any(|n| n.eq_ignore_ascii_case(x)))))
        .cloned()
        .collect();
    for alert in found {
        show(s, alert, text.clone());
    }
}

pub fn show(s: &mut State, alert: Alert, text: String) {
    // La même alerte repart de zéro au lieu de s'empiler.
    s.alerts.retain(|a| a.alert != alert);
    if s.alerts.len() < 8 {
        s.alerts.push(Active { alert, since: Instant::now(), text });
    }
}

/// Mesure au-dessus d'une limite : déclenche une fois, puis attend que ça redescende.
#[derive(Default)]
pub struct Watch {
    /// Depuis quand la limite est dépassée, et alerte déjà envoyée.
    over: Vec<(When, u32, bool)>,
}

/// Secondes de dépassement avant d'alerter : un pic d'une seconde n'est pas un problème.
const HOLD: u32 = 10;

impl Watch {
    /// Appelé une fois par seconde. Retourne vrai au moment d'alerter.
    pub fn step(&mut self, when: When, value: f32, limit: f32) -> bool {
        let i = self.over.iter().position(|o| o.0 == when).unwrap_or_else(|| {
            self.over.push((when, 0, false));
            self.over.len() - 1
        });
        let o = &mut self.over[i];
        if value >= limit {
            o.1 += 1;
            if o.1 >= HOLD && !o.2 {
                o.2 = true;
                return true;
            }
        } else if value < limit - 5.0 {
            (o.1, o.2) = (0, false);
        }
        false
    }
}

/// Minuteur en cours.
#[derive(Debug, Clone, Copy)]
pub struct Timer {
    pub end: Instant,
    pub total: Duration,
}

impl Timer {
    pub fn start(minutes: u32) -> Self {
        let total = Duration::from_secs(minutes.clamp(1, 600) as u64 * 60);
        Self { end: Instant::now() + total, total }
    }
    pub fn left(&self) -> Duration {
        self.end.saturating_duration_since(Instant::now())
    }
}

/// « 4:07 » ou « 1:02:09 »
pub fn clock(d: Duration) -> String {
    // La dernière seconde s'affiche « 0:01 », pas « 0:00 ».
    let s = d.as_secs_f32().ceil() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surveille_sans_repeter() {
        let mut w = Watch::default();
        let mut n = 0;
        let mut go = |v: f32, secs: u32| (0..secs).for_each(|_| n += w.step(When::Processeur, v, 90.0) as u32);
        go(99.0, 5);
        go(20.0, 1); // pic trop court
        go(99.0, 60); // une seule alerte
        go(87.0, 5); // pas assez redescendu
        go(99.0, 60);
        go(50.0, 1);
        go(99.0, 10);
        assert_eq!(n, 2);
    }

    #[test]
    fn declenche_selon_l_application() {
        let mut s = State::default();
        s.cfg.alerts = vec![Alert { apps: vec!["discord.exe".into()], ..Alert::new(When::Appli) }, Alert::new(When::Minuteur)];
        fire(&mut s, When::Appli, "a".into(), Some("teams.exe"));
        assert!(s.alerts.is_empty());
        fire(&mut s, When::Appli, "a".into(), Some("Discord.exe"));
        fire(&mut s, When::Appli, "b".into(), Some("Discord.exe"));
        assert_eq!((s.alerts.len(), s.alerts[0].text.as_str()), (1, "b"));
        let a = &s.alerts[0];
        assert_eq!(a.level(a.since), Some(0.0));
        assert!(a.level(a.since + Duration::from_millis(600)).unwrap() > 0.9);
        assert_eq!(a.level(a.since + Duration::from_secs(6)), None);
    }

    #[test]
    fn affiche_le_temps() {
        assert_eq!(clock(Duration::from_millis(500)), "0:01");
        assert_eq!(clock(Duration::from_secs(247)), "4:07");
        assert_eq!(clock(Duration::from_secs(3729)), "1:02:09");
    }
}
