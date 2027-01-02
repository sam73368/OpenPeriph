//! Manettes PlayStation 5 : lumière, gâchettes adaptatives, vibrations, boutons, pavé tactile,
//! gyroscope, batterie et mods DSX. Porté de ZerkSense5 (MIT, florinp93).
//!
//! Rien n'est écrit dans la mémoire de la manette. Le garde-fou ne laisse passer que les
//! messages d'état, de vibrations et de son.

pub mod dsx;
pub mod entree;
pub mod etat;
pub mod gachettes;
pub mod gyro;
pub mod jeux;
pub mod lien;
pub mod pilote;
pub mod service;
pub mod touches;
pub mod vibrations;
pub mod virtuel;
#[cfg(test)]
mod reference;

use crate::color::Rgb;
use serde::{Deserialize, Serialize};

pub const SONY: u16 = 0x054C;
pub const MODELES: [(u16, &str); 2] = [(0x0CE6, "DualSense"), (0x0DF2, "DualSense Edge")];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Barre {
    /// Comme les autres appareils.
    #[default]
    Bureau,
    Fixe,
    Respiration,
    ArcEnCiel,
    /// Du vert au rouge selon la batterie.
    Batterie,
    /// Suit les vibrations tirées du son.
    Son,
}

impl Barre {
    pub const ALL: [(Barre, &'static str, &'static str); 6] = [
        (Barre::Bureau, "Comme le bureau", "La même ambiance que tes autres appareils, au même rythme."),
        (Barre::Fixe, "Fixe", "Une seule couleur."),
        (Barre::Respiration, "Respiration", "La couleur monte et descend doucement."),
        (Barre::ArcEnCiel, "Arc-en-ciel", "Toutes les couleurs, l'une après l'autre."),
        (Barre::Batterie, "Batterie", "Vert quand elle est pleine, rouge quand elle est vide. Elle pulse pendant la charge."),
        (Barre::Son, "Son du jeu", "La couleur bat avec les basses du jeu."),
    ];
    /// La couleur choisie sert-elle, et la vitesse ?
    pub fn uses(self) -> (bool, bool) {
        (matches!(self, Barre::Fixe | Barre::Respiration | Barre::Son), matches!(self, Barre::Respiration | Barre::ArcEnCiel))
    }
    pub fn teinte(self, couleur: Rgb, allure: u8, t: f64, batterie: u8, charge: bool, niveau: f32) -> Rgb {
        let v = allure.clamp(1, 10) as f64 / 5.0;
        let onde = |periode: f64| 0.5 - 0.5 * (std::f64::consts::TAU * t / periode).cos();
        match self {
            Barre::Bureau | Barre::Fixe => couleur,
            Barre::Respiration => couleur.scale((0.08 + 0.92 * onde(4.0 / v)) as f32),
            Barre::ArcEnCiel => Rgb::hsv((t * v / 9.0).fract() as f32, 1.0, 1.0),
            Barre::Batterie => Rgb::hsv(batterie.min(100) as f32 / 300.0, 1.0, if charge { (0.35 + 0.65 * onde(2.0)) as f32 } else { 1.0 }),
            Barre::Son => couleur.scale(0.06 + 0.94 * (niveau * 1.5).min(1.0)),
        }
    }
}

/// Pourquoi une manette branchée n'est pas dans OpenPeriph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Souci {
    /// HidHide la cache à tous les programmes qu'il ne connaît pas.
    Cachee,
    /// Un autre programme l'a ouverte pour lui seul, ou Windows refuse.
    Prise,
}

/// Comment se joue la vibration d'un jeu qui ne connaît que les deux moteurs classiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    #[default]
    Fine,
    Classique,
}

/// Où sort le son envoyé à la manette en Bluetooth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Sortie {
    /// Le casque s'il est branché, sinon le haut-parleur.
    #[default]
    Auto,
    HautParleur,
    Casque,
}

/// Haut-parleur et micro de la manette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Audio {
    pub sortie: Sortie,
    /// Amplification du haut-parleur, de 0 à 7.
    pub gain: u8,
    /// Micro : 0 automatique, 1 celui de la manette, 2 celui du casque.
    pub micro: u8,
    /// Windows et le jeu ne changent plus le volume.
    pub fixe: bool,
    /// Réserve de son dans la manette, de 16 à 128.
    pub tampon: u8,
}

impl Default for Audio {
    fn default() -> Self {
        Self { sortie: Sortie::Auto, gain: 0, micro: 0, fixe: false, tampon: 48 }
    }
}

/// Un effet de gâchette gardé, avec son nom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Garde {
    pub nom: String,
    pub effet: gachettes::Effet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Joueurs {
    #[default]
    Eteints,
    Un,
    Deux,
    Trois,
    Quatre,
    Batterie,
}

impl Joueurs {
    pub const ALL: [(Joueurs, &'static str); 6] =
        [(Joueurs::Eteints, "Éteints"), (Joueurs::Un, "Joueur 1"), (Joueurs::Deux, "Joueur 2"), (Joueurs::Trois, "Joueur 3"), (Joueurs::Quatre, "Joueur 4"), (Joueurs::Batterie, "Batterie")];
    /// Voyants allumés, de gauche à droite.
    pub fn pattern(self, batterie: u8) -> u8 {
        match self {
            Joueurs::Eteints => 0,
            Joueurs::Un => 0x04,
            Joueurs::Deux => 0x0A,
            Joueurs::Trois => 0x15,
            Joueurs::Quatre => 0x1B,
            Joueurs::Batterie => (1u8 << batterie.div_ceil(20).clamp(1, 5)) - 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Voyant {
    #[default]
    Eteint,
    Allume,
    Clignote,
    /// Allumé quand le micro de Windows est coupé.
    MicroPc,
}

impl Voyant {
    pub const ALL: [(Voyant, &'static str); 4] = [(Voyant::Eteint, "Éteint"), (Voyant::Allume, "Allumé"), (Voyant::Clignote, "Clignotant"), (Voyant::MicroPc, "Micro du PC coupé")];
}

/// Tous les réglages d'une manette. Communs à tous les profils, ou propres à un seul.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglages {
    /// OpenPeriph ne touche plus aux gâchettes, aux voyants ni aux boutons : le jeu décide.
    pub laisser: bool,
    /// Force des gâchettes enlevée, de 0 à 10.
    pub adoucir: u8,
    pub barre: Barre,
    pub couleur: Rgb,
    /// Vitesse de la lumière, de 1 à 10.
    pub allure: u8,
    pub joueurs: Joueurs,
    pub voyant: Voyant,
    /// Force des vibrations, en pourcentage (0 à 200).
    pub force: u16,
    pub style: Style,
    pub audio: Audio,
    pub gauche: gachettes::Effet,
    pub droite: gachettes::Effet,
    pub son: vibrations::Son,
    pub pave: touches::Pave,
    pub visee: gyro::Visee,
    pub liens: Vec<touches::Lien>,
    /// Ce que les jeux voient à la place de la vraie manette.
    pub virtuelle: virtuel::Mode,
    /// Le jeu peut prendre la lumière et les gâchettes (manette virtuelle).
    pub au_jeu: bool,
    /// Les gâchettes tremblent avec les moteurs (manette virtuelle).
    pub recul: Recul,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Recul {
    #[default]
    Non,
    Deux,
    Droite,
}

impl Default for Reglages {
    fn default() -> Self {
        Self {
            laisser: false,
            adoucir: 0,
            barre: Barre::Bureau,
            couleur: Rgb::new(0, 0x40, 0xFF),
            allure: 5,
            joueurs: Joueurs::Eteints,
            voyant: Voyant::Eteint,
            force: 100,
            style: Style::Fine,
            audio: Audio::default(),
            gauche: Default::default(),
            droite: Default::default(),
            son: Default::default(),
            pave: Default::default(),
            visee: Default::default(),
            liens: vec![],
            virtuelle: Default::default(),
            au_jeu: true,
            recul: Recul::Non,
        }
    }
}

impl Reglages {
    pub fn fix(&mut self) {
        self.adoucir = self.adoucir.min(10);
        self.force = self.force.min(200);
        self.allure = self.allure.clamp(1, 10);
        let a = &mut self.audio;
        (a.gain, a.micro, a.tampon) = (a.gain.min(7), a.micro.min(2), a.tampon.clamp(16, 128));
        self.gauche.fix();
        self.droite.fix();
        let s = &mut self.son;
        (s.force, s.grave, s.seuil, s.douceur) = (s.force.min(200), s.grave.clamp(30, 250), s.seuil.min(30), s.douceur.clamp(20, 400));
        self.pave.vitesse = self.pave.vitesse.clamp(1, 10);
        self.visee.vitesse = self.visee.vitesse.clamp(1, 50);
        self.liens.truncate(64);
        for l in &mut self.liens {
            let mut seen = 0;
            l.boutons.retain(|b| {
                let new = seen & b.mask() == 0;
                seen |= b.mask();
                new
            });
        }
    }
    pub fn effet(&mut self, side: usize) -> &mut gachettes::Effet {
        if side == 0 { &mut self.gauche } else { &mut self.droite }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglages_aller_retour() {
        use touches::{Fait, Lien};
        let mut r = Reglages { joueurs: Joueurs::Trois, ..Default::default() };
        r.gauche.genre = gachettes::Genre::Arc;
        r.liens = vec![
            Lien { boutons: vec![entree::Bouton::Ps, entree::Bouton::Ps, entree::Bouton::L1], fait: Fait::Touche { mods: 2, vk: 65 }, garde: true },
            Lien { boutons: vec![entree::Bouton::DeuxDoigts], fait: Fait::Commande { action: crate::config::HotAction::Lumieres }, garde: false },
            Lien { boutons: vec![], fait: Fait::Rien, garde: false },
        ];
        r.fix();
        assert_eq!(r.liens[0].boutons.len(), 2);
        let t = toml::to_string_pretty(&r).unwrap();
        assert_eq!(toml::from_str::<Reglages>(&t).unwrap(), r, "{t}");
        assert_eq!(toml::from_str::<Reglages>("").unwrap(), Reglages::default());
    }

    #[test]
    fn lumieres_de_la_barre() {
        let b = Rgb::new(0, 64, 255);
        let c = |m: Barre, t: f64, bat: u8, ch: bool, n: f32| m.teinte(b, 5, t, bat, ch, n);
        assert_eq!(c(Barre::Fixe, 9.0, 0, false, 0.0), b);
        assert_eq!(c(Barre::Respiration, 2.0, 0, false, 0.0), b, "au sommet après une demi-période de 4 s");
        assert!(c(Barre::Respiration, 0.0, 0, false, 0.0).b < 30);
        assert_eq!(c(Barre::ArcEnCiel, 0.0, 0, false, 0.0), Rgb::new(255, 0, 0));
        assert_eq!(c(Barre::ArcEnCiel, 3.0, 0, false, 0.0), Rgb::new(0, 255, 0), "tour complet en 9 s");
        assert_eq!([0, 50, 100].map(|x| c(Barre::Batterie, 0.0, x, false, 0.0)), [Rgb::new(255, 0, 0), Rgb::new(255, 255, 0), Rgb::new(0, 255, 0)]);
        assert!(c(Barre::Batterie, 0.0, 100, true, 0.0).g < 100 && c(Barre::Batterie, 1.0, 100, true, 0.0).g == 255);
        assert!(c(Barre::Son, 0.0, 0, false, 0.0).b < 20 && c(Barre::Son, 0.0, 0, false, 0.7) == b);
    }

    #[test]
    fn voyants_de_batterie() {
        assert_eq!([5, 25, 55, 95, 100, 0].map(|b| Joueurs::Batterie.pattern(b)), [1, 3, 7, 31, 31, 1]);
    }
}
