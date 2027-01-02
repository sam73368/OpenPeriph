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
pub mod lien;
pub mod pilote;
pub mod service;
pub mod touches;
pub mod vibrations;
pub mod virtuel;
#[cfg(test)]
mod reference;

use serde::{Deserialize, Serialize};

pub const SONY: u16 = 0x054C;
pub const MODELES: [(u16, &str); 2] = [(0x0CE6, "DualSense"), (0x0DF2, "DualSense Edge")];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Barre {
    /// Comme les autres appareils.
    #[default]
    Bureau,
    /// Du vert au rouge selon la batterie.
    Batterie,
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
    pub joueurs: Joueurs,
    pub voyant: Voyant,
    /// Force des vibrations, en pourcentage (0 à 200).
    pub force: u16,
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
            joueurs: Joueurs::Eteints,
            voyant: Voyant::Eteint,
            force: 100,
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
    fn voyants_de_batterie() {
        assert_eq!([5, 25, 55, 95, 100, 0].map(|b| Joueurs::Batterie.pattern(b)), [1, 3, 7, 31, 31, 1]);
    }
}
