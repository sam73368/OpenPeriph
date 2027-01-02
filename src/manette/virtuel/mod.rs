//! Manette virtuelle : Windows et les jeux voient une manette branchée par câble, que la vraie
//! manette commande, même en Bluetooth. Porté de ZerkSense5 (MIT, florinp93).
//!
//! OpenPeriph ne contient aucun pilote. Il ouvre une prise USB réseau, sur cet ordinateur
//! seulement ; le pilote libre et signé usbip-win2, installé à la demande, s'y branche.

pub mod appareils;
pub mod descripteurs;
#[cfg(test)]
mod essais;
pub mod installer;
pub mod son;
pub mod usbip;

pub use appareils::Vraie;

use super::entree::Brut;
use super::lien::Manette;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Non,
    /// Choisie pour chaque jeu, d'après PCGamingWiki.
    Auto,
    DualSense,
    DualShock4,
    Xbox360,
}

impl Mode {
    pub const ALL: [(Mode, &'static str, &'static str); 5] = [
        (Mode::Auto, "Automatique", "OpenPeriph choisit pour chaque jeu, d'après PCGamingWiki : DualSense, DualShock 4 ou Xbox 360."),
        (Mode::Non, "La vraie manette", "Rien de plus : les jeux la voient telle qu'elle est branchée."),
        (Mode::DualSense, "DualSense par câble", "Pour les jeux qui gèrent la manette PS5 : gâchettes, vibrations fines, haut-parleur et micro, même en Bluetooth."),
        (Mode::DualShock4, "DualShock 4", "Pour les jeux qui ne connaissent que la manette PS4 : gyroscope, pavé tactile, lumière et vibrations."),
        (Mode::Xbox360, "Xbox 360", "Pour presque tous les jeux, même anciens. Sans gyroscope ni pavé tactile."),
    ];
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|m| m.0 == self).map_or("", |m| m.1)
    }
}

/// Une manette virtuelle et sa prise.
pub struct Pont {
    pub mode: Mode,
    appareil: Arc<dyn appareils::Manette>,
    serveur: Arc<usbip::Serveur>,
}

impl Pont {
    pub fn new(vraie: Arc<dyn Vraie>, mode: Mode, port: u16) -> std::io::Result<Arc<Self>> {
        let pc = std::env::var("COMPUTERNAME").unwrap_or_default();
        let appareil: Arc<dyn appareils::Manette> = match mode {
            Mode::DualShock4 => Arc::new(appareils::DualShock4::new(vraie, &pc)),
            Mode::Xbox360 => Arc::new(appareils::Xbox360::new(vraie, &pc)),
            _ => Arc::new(appareils::DualSense::new(vraie)),
        };
        let serveur = usbip::Serveur::start(appareil.clone(), port)?;
        Ok(Arc::new(Self { mode, appareil, serveur }))
    }
    pub fn port(&self) -> u16 {
        self.serveur.port
    }
    pub fn branche(&self) -> bool {
        self.serveur.branchee()
    }
    pub fn etat(&self, s: &Brut) {
        let (ep, r) = self.appareil.etat(s);
        self.serveur.entree(ep, &r);
    }
    pub fn stop(&self) {
        self.serveur.stop();
    }
}

/// Où en est la manette virtuelle, pour l'interface.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Statut {
    #[default]
    Arret,
    /// Le pilote usbip-win2 n'est pas installé.
    SansPilote,
    Branchement,
    Branchee(Mode),
    /// Windows veut l'accord de l'utilisateur pour brancher.
    Accord,
    Erreur(String),
}

/// Pilotes présents sur ce PC : usbip-win2, HidHide.
static OUTILS: Mutex<Option<(bool, bool)>> = Mutex::new(None);

/// Vrai si l'outil est installé. `None` : pas encore regardé.
pub fn present(o: installer::Outil) -> Option<bool> {
    OUTILS.lock().unwrap().map(|(a, b)| if o == installer::Outil::Usbip { a } else { b })
}

static STATUT: Mutex<Statut> = Mutex::new(Statut::Arret);
static VOULU: Mutex<(Mode, bool)> = Mutex::new((Mode::Non, false));

pub fn statut() -> Statut {
    STATUT.lock().unwrap().clone()
}
fn dire(s: Statut) {
    *STATUT.lock().unwrap() = s;
}
/// Le service dit quel mode le profil demande.
pub(super) fn vouloir(m: Mode) {
    VOULU.lock().unwrap().0 = m;
}
/// L'utilisateur demande un nouvel essai, avec la demande de Windows s'il le faut.
pub fn reessayer() {
    VOULU.lock().unwrap().1 = true;
}

static LANCE: AtomicBool = AtomicBool::new(false);
static FINI: AtomicBool = AtomicBool::new(false);

/// À la fermeture d'OpenPeriph : laisse le temps de débrancher proprement.
pub fn attendre() {
    let end = Instant::now() + Duration::from_secs(3);
    while LANCE.load(Relaxed) && !FINI.load(Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Branche, change ou débranche la manette virtuelle.
pub(super) fn run(quit: &dyn Fn() -> bool) {
    LANCE.store(true, Relaxed);
    let mut cur: Option<(Arc<Manette>, Arc<Pont>, Option<u32>)> = None;
    let mut refuse: Option<(String, Mode)> = None;
    let mut pilote: (Option<std::path::PathBuf>, Option<Instant>) = (None, None);
    let mut depuis = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(150));
        let (mode, encore) = {
            let mut v = VOULU.lock().unwrap();
            (v.0, std::mem::take(&mut v.1))
        };
        // Sans chemin, c'est une manette du mode démo.
        let m = super::service::toutes().into_iter().find(|m| !m.chemin.is_empty()).filter(|_| !quit() && mode != Mode::Non);
        if encore {
            (refuse, pilote.1) = (None, None);
        }
        // Les outils s'installent pendant qu'OpenPeriph tourne.
        if pilote.1.is_none_or(|t| t.elapsed() > Duration::from_secs(if super::service::toutes().is_empty() { 20 } else { 5 })) && !quit() {
            pilote = (crate::platform::usbip_exe(), Some(Instant::now()));
            *OUTILS.lock().unwrap() = Some((pilote.0.is_some(), crate::platform::hidhide_ready()));
        }
        // Rien ne va plus avec l'ancienne : on la débranche proprement.
        if let Some((old, p, port)) = &cur {
            let keep = m.as_ref().is_some_and(|m| Arc::ptr_eq(m, old)) && p.mode == mode && !encore;
            if !keep {
                if let Some(n) = port {
                    crate::platform::usbip_detach(*n);
                }
                p.stop();
                *old.virtuelle.lock().unwrap() = None;
                old.rendre_jeu();
                cur = None;
                dire(Statut::Arret);
                // Windows a besoin d'un instant pour oublier la précédente.
                std::thread::sleep(Duration::from_millis(400));
            } else if p.branche() {
                dire(Statut::Branchee(mode));
                depuis = Instant::now();
            } else if depuis.elapsed() > Duration::from_secs(12) {
                dire(Statut::Erreur("Windows a débranché la manette virtuelle. Vérifie qu'aucun autre logiciel de manette n'est ouvert, puis réessaie.".into()));
            }
        }
        if quit() {
            FINI.store(true, Relaxed);
            return;
        }
        let Some(m) = m.filter(|_| cur.is_none()) else {
            if cur.is_none() {
                let demo = mode != Mode::Non && !super::service::toutes().is_empty();
                dire(if demo { Statut::Branchee(mode) } else { Statut::Arret });
                refuse = None;
            }
            continue;
        };
        if refuse.as_ref() == Some(&(m.key.clone(), mode)) {
            continue;
        }
        let Some(exe) = pilote.0.clone() else {
            dire(Statut::SansPilote);
            continue;
        };
        dire(Statut::Branchement);
        let p = match Pont::new(m.clone(), mode, 3240) {
            Ok(p) => p,
            Err(e) => {
                dire(Statut::Erreur(format!("La prise virtuelle ne s'ouvre pas : {e}")));
                refuse = Some((m.key.clone(), mode));
                continue;
            }
        };
        *m.virtuelle.lock().unwrap() = Some(p.clone());
        match crate::platform::usbip_attach(&exe, p.port(), encore) {
            Ok(n) => {
                depuis = Instant::now();
                cur = Some((m, p, n));
            }
            Err(e) => {
                p.stop();
                *m.virtuelle.lock().unwrap() = None;
                m.rendre_jeu();
                refuse = Some((m.key.clone(), mode));
                dire(e);
            }
        }
    }
}
