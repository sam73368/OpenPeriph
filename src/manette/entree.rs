//! Ce que la manette dit : boutons, sticks, pavé tactile, batterie.

use serde::{Deserialize, Serialize};

pub const LEN: usize = 63;
/// Un état complet, sans l'enveloppe du message.
pub type Brut = [u8; LEN];
pub const TOUCH_W: i32 = 1920;
pub const TOUCH_H: i32 = 1080;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Bouton {
    Croix, Rond, Carre, Triangle,
    Haut, Bas, Gauche, Droite,
    L1, R1, L2, R2, L3, R3,
    Create, Options, Ps, Pave, Micro,
    FnGauche, FnDroite, PaletteGauche, PaletteDroite,
    PaveClicGauche, PaveClicCentre, PaveClicDroite,
    PaveGauche, PaveCentre, PaveDroite,
    DeuxDoigts, DeuxDoigtsClic,
    StickGHaut, StickGBas, StickGGauche, StickGDroite,
    StickDHaut, StickDBas, StickDGauche, StickDDroite,
}

use Bouton::*;

pub const TOUS: [(Bouton, &str); 39] = [
    (Croix, "Croix"), (Rond, "Rond"), (Carre, "Carré"), (Triangle, "Triangle"),
    (Haut, "Flèche haut"), (Bas, "Flèche bas"), (Gauche, "Flèche gauche"), (Droite, "Flèche droite"),
    (L1, "L1"), (R1, "R1"), (L2, "L2"), (R2, "R2"), (L3, "L3 (stick gauche enfoncé)"), (R3, "R3 (stick droit enfoncé)"),
    (Create, "Create"), (Options, "Options"), (Ps, "PS"), (Pave, "Clic du pavé"), (Micro, "Micro"),
    (FnGauche, "Edge : Fn gauche"), (FnDroite, "Edge : Fn droite"), (PaletteGauche, "Edge : palette gauche"), (PaletteDroite, "Edge : palette droite"),
    (PaveClicGauche, "Pavé, clic à gauche"), (PaveClicCentre, "Pavé, clic au centre"), (PaveClicDroite, "Pavé, clic à droite"),
    (PaveGauche, "Pavé, doigt à gauche"), (PaveCentre, "Pavé, doigt au centre"), (PaveDroite, "Pavé, doigt à droite"),
    (DeuxDoigts, "Pavé, toucher à deux doigts"), (DeuxDoigtsClic, "Pavé, clic à deux doigts"),
    (StickGHaut, "Stick gauche vers le haut"), (StickGBas, "Stick gauche vers le bas"), (StickGGauche, "Stick gauche vers la gauche"), (StickGDroite, "Stick gauche vers la droite"),
    (StickDHaut, "Stick droit vers le haut"), (StickDBas, "Stick droit vers le bas"), (StickDGauche, "Stick droit vers la gauche"), (StickDDroite, "Stick droit vers la droite"),
];

const FLECHES: u64 = Haut.mask() | Bas.mask() | Gauche.mask() | Droite.mask();

impl Bouton {
    pub const fn mask(self) -> u64 {
        1 << self as u8
    }
    pub fn name(self) -> &'static str {
        TOUS[self as usize].1
    }
    /// N'existe que sur la DualSense Edge.
    pub fn edge(self) -> bool {
        matches!(self, FnGauche | FnDroite | PaletteGauche | PaletteDroite)
    }
    fn bit(self) -> Option<(usize, u8)> {
        Some(match self {
            Carre => (7, 0x10), Croix => (7, 0x20), Rond => (7, 0x40), Triangle => (7, 0x80),
            L1 => (8, 1), R1 => (8, 2), L2 => (8, 4), R2 => (8, 8),
            Create => (8, 0x10), Options => (8, 0x20), L3 => (8, 0x40), R3 => (8, 0x80),
            Ps => (9, 1), Pave => (9, 2), Micro => (9, 4),
            FnGauche => (9, 0x10), FnDroite => (9, 0x20), PaletteGauche => (9, 0x40), PaletteDroite => (9, 0x80),
            _ => return None,
        })
    }
    /// Axe du stick, et sens (vrai : vers 0).
    fn stick(self) -> Option<(usize, bool)> {
        Some(match self {
            StickGHaut => (1, true), StickGBas => (1, false), StickGGauche => (0, true), StickGDroite => (0, false),
            StickDHaut => (3, true), StickDBas => (3, false), StickDGauche => (2, true), StickDDroite => (2, false),
            _ => return None,
        })
    }
}

/// Un doigt sur le pavé : numéro, x, y.
pub fn doigt(s: &Brut, i: usize) -> Option<(u8, i32, i32)> {
    let o = 32 + i * 4;
    (s[o] & 0x80 == 0).then(|| (s[o] & 0x7F, s[o + 1] as i32 | (s[o + 2] as i32 & 15) << 8, s[o + 2] as i32 >> 4 | (s[o + 3] as i32) << 4))
}

/// Tout ce qui est enfoncé, un bit par `Bouton`.
pub fn lire(s: &Brut) -> u64 {
    let mut m = 0;
    for (b, _) in TOUS {
        let on = match (b.bit(), b.stick()) {
            (Some((o, k)), _) => s[o] & k != 0,
            (_, Some((a, low))) => if low { s[a] <= 64 } else { s[a] >= 192 },
            _ => false,
        };
        if on {
            m |= b.mask();
        }
    }
    let hat = s[7] & 15;
    for (b, l) in [(Haut, [7, 0, 1]), (Droite, [1, 2, 3]), (Bas, [3, 4, 5]), (Gauche, [5, 6, 7])] {
        if l.contains(&hat) {
            m |= b.mask();
        }
    }
    let click = s[9] & 2 != 0;
    match (doigt(s, 0), doigt(s, 1)) {
        (Some(_), Some(_)) if click => m |= DeuxDoigtsClic.mask(),
        (Some((_, x, _)), None) | (None, Some((_, x, _))) => {
            let z = (x * 3 / TOUCH_W).clamp(0, 2) as u8;
            m |= 1 << (PaveGauche as u8 + z);
            if click {
                m |= 1 << (PaveClicGauche as u8 + z);
            }
        }
        _ => {}
    }
    m
}

fn croix(s: &mut Brut, m: u64) {
    let on = |b: Bouton| m & b.mask() != 0;
    let hat = match (on(Haut), on(Droite), on(Bas), on(Gauche)) {
        (true, false, false, false) => 0,
        (true, true, false, false) => 1,
        (false, true, false, false) => 2,
        (false, true, true, false) => 3,
        (false, false, true, false) => 4,
        (false, false, true, true) => 5,
        (false, false, false, true) => 6,
        (true, false, false, true) => 7,
        _ => 8,
    };
    s[7] = s[7] & 0xF0 | hat;
}

/// Cache ces boutons au jeu.
pub fn cacher(s: &mut Brut, m: u64) {
    if m == 0 {
        return;
    }
    let held = lire(s);
    for (b, _) in TOUS.iter().filter(|b| m & b.0.mask() != 0) {
        if let Some((o, k)) = b.bit() {
            s[o] &= !k;
        }
        if let Some((a, _)) = b.stick() {
            s[a] = 128;
        }
        match b {
            L2 => s[4] = 0,
            R2 => s[5] = 0,
            PaveClicGauche | PaveClicCentre | PaveClicDroite | DeuxDoigtsClic => s[9] &= !2,
            _ => {}
        }
    }
    if m & FLECHES != 0 {
        croix(s, held & !m);
    }
}

/// Appuie sur ces boutons aux yeux du jeu.
pub fn presser(s: &mut Brut, m: u64, l2: u8, r2: u8) {
    if m == 0 {
        return;
    }
    let held = lire(s);
    for (b, _) in TOUS.iter().filter(|b| m & b.0.mask() != 0) {
        if let Some((o, k)) = b.bit() {
            s[o] |= k;
        }
        if let Some((a, low)) = b.stick() {
            s[a] = if low { 0 } else { 255 };
        }
        match b {
            L2 => s[4] = l2,
            R2 => s[5] = r2,
            _ => {}
        }
    }
    if m & FLECHES != 0 {
        croix(s, held | m);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Courant {
    #[default]
    Batterie,
    Charge,
    Pleine,
    /// Trop chaud, trop froid, ou chargeur en panne.
    Erreur,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sante {
    pub batterie: u8,
    pub courant: Courant,
    pub casque: bool,
    pub micro_casque: bool,
}

pub fn sante(s: &Brut) -> Sante {
    let courant = match s[52] >> 4 {
        0 => Courant::Batterie,
        1 => Courant::Charge,
        2 => Courant::Pleine,
        _ => Courant::Erreur,
    };
    Sante { batterie: if courant == Courant::Pleine { 100 } else { ((s[52] & 15) * 10 + 5).min(100) }, courant, casque: s[53] & 1 != 0, micro_casque: s[53] & 2 != 0 }
}

/// Toucher bref à deux doigts, sans bouger ni cliquer.
#[derive(Default)]
pub struct Tape {
    start: f64,
    until: f64,
    at: (i32, i32),
    down: bool,
    spoiled: bool,
}

impl Tape {
    /// `now` en millisecondes.
    pub fn update(&mut self, s: &Brut, now: f64) -> u64 {
        let (a, b) = (doigt(s, 0), doigt(s, 1));
        if let (Some((_, x, y)), Some(_)) = (a, b) {
            if !self.down {
                (self.down, self.spoiled, self.start, self.at) = (true, false, now, (x, y));
            }
            self.spoiled |= (x - self.at.0).abs() + (y - self.at.1).abs() > 60;
        }
        if self.down {
            self.spoiled |= s[9] & 2 != 0;
            if a.is_none() && b.is_none() {
                if !self.spoiled && now - self.start <= 220.0 {
                    self.until = now + 90.0;
                }
                self.down = false;
            }
        }
        if now < self.until { DeuxDoigts.mask() } else { 0 }
    }
}

/// Manette au repos : sticks au centre, aucun doigt.
pub fn repos() -> Brut {
    let mut s = [0; LEN];
    s[..4].fill(128);
    (s[7], s[32], s[36], s[52]) = (8, 0x80, 0x80, 7);
    s[25..27].copy_from_slice(&8192i16.to_le_bytes());
    s
}

/// Pose un doigt (tests et démo).
pub fn poser(s: &mut Brut, i: usize, id: u8, x: i32, y: i32) {
    let o = 32 + i * 4;
    s[o..o + 4].copy_from_slice(&[id & 0x7F, x as u8, (x >> 8) as u8 & 15 | (y as u8) << 4, (y >> 4) as u8]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_bouton_a_sa_place() {
        for (i, (b, n)) in TOUS.iter().enumerate() {
            assert_eq!(*b as usize, i, "{n}");
        }
        for (b, n) in TOUS.iter().filter(|b| !matches!(b.0, Pave | PaveClicGauche | PaveClicCentre | PaveClicDroite | PaveGauche | PaveCentre | PaveDroite | DeuxDoigts | DeuxDoigtsClic)) {
            let mut s = repos();
            assert_eq!(lire(&s), 0);
            presser(&mut s, b.mask(), 255, 255);
            assert_eq!(lire(&s), b.mask(), "{n}");
            cacher(&mut s, b.mask());
            assert_eq!(s, repos(), "{n}");
        }
    }

    #[test]
    fn fleches_en_diagonale() {
        let mut s = repos();
        presser(&mut s, Haut.mask(), 0, 0);
        presser(&mut s, Droite.mask(), 0, 0);
        assert_eq!(s[7] & 15, 1);
        cacher(&mut s, Haut.mask());
        assert_eq!(s[7] & 15, 2);
    }

    #[test]
    fn pave_en_trois_parties() {
        let mut s = repos();
        poser(&mut s, 0, 3, 1900, 1000);
        assert_eq!(doigt(&s, 0), Some((3, 1900, 1000)));
        assert_eq!(lire(&s), PaveDroite.mask());
        s[9] |= 2;
        assert_eq!(lire(&s), PaveDroite.mask() | PaveClicDroite.mask() | Pave.mask());
        poser(&mut s, 1, 4, 10, 10);
        assert_eq!(lire(&s), DeuxDoigtsClic.mask() | Pave.mask());
    }

    #[test]
    fn toucher_a_deux_doigts() {
        let mut t = Tape::default();
        let mut s = repos();
        poser(&mut s, 0, 1, 500, 500);
        poser(&mut s, 1, 2, 900, 500);
        assert_eq!(t.update(&s, 0.0), 0);
        assert_eq!(t.update(&repos(), 100.0), DeuxDoigts.mask());
        assert_eq!(t.update(&repos(), 200.0), 0);
        t.update(&s, 1000.0);
        assert_eq!(t.update(&repos(), 1500.0), 0, "trop long");
    }

    #[test]
    fn batterie() {
        let mut s = repos();
        assert_eq!((sante(&s).batterie, sante(&s).courant), (75, Courant::Batterie));
        s[52] = 0x2A;
        assert_eq!((sante(&s).batterie, sante(&s).courant), (100, Courant::Pleine));
        s[52] = 0xA0;
        assert_eq!(sante(&s).courant, Courant::Erreur);
    }
}
