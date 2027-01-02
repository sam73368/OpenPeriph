//! Gâchettes adaptatives : dix crans, une force de 1 à 8 sur chacun.

use serde::{Deserialize, Serialize};

pub type Brut = [u8; 11];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Genre {
    #[default]
    Libre,
    Resistance,
    /// La force change du début à la fin.
    Pente,
    /// Un cran qui cède, comme une détente.
    Detente,
    /// Se tend, puis claque.
    Arc,
    Vibration,
    Galop,
    Mitraillette,
    /// Tel qu'un jeu ou un mod l'a envoyé.
    Jeu,
}

impl Genre {
    pub const ALL: [(Genre, &'static str, &'static str); 8] = [
        (Genre::Libre, "Libre", "Aucune résistance, comme une gâchette ordinaire."),
        (Genre::Resistance, "Résistance", "Dure à partir d'un point, avec la même force jusqu'au bout."),
        (Genre::Pente, "Pente", "De plus en plus dure, ou de plus en plus molle. Bien pour une pédale."),
        (Genre::Detente, "Détente", "Résiste, puis cède d'un coup, comme une arme."),
        (Genre::Arc, "Arc", "Se tend, puis claque quand ça part."),
        (Genre::Vibration, "Vibration", "Tremble à partir d'un point."),
        (Genre::Galop, "Galop", "Deux coups rapprochés, puis une pause."),
        (Genre::Mitraillette, "Mitraillette", "Deux forces qui alternent très vite."),
    ];
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|g| g.0 == self).map_or("Effet d'un jeu", |g| g.1)
    }
    /// Cet effet se sert-il de : fin, force de fin, fréquence.
    pub fn uses(self) -> (bool, bool, bool) {
        match self {
            Genre::Libre | Genre::Resistance | Genre::Jeu => (false, false, false),
            Genre::Pente | Genre::Arc => (true, true, false),
            Genre::Detente => (true, false, false),
            Genre::Vibration => (false, false, true),
            Genre::Galop => (true, false, true),
            Genre::Mitraillette => (true, true, true),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effet {
    pub genre: Genre,
    /// Crans de 0 à 9.
    pub debut: u8,
    pub fin: u8,
    /// De 1 à 8.
    pub force: u8,
    pub force_fin: u8,
    /// En hertz.
    pub frequence: u8,
    /// Message d'origine d'un effet pris à un jeu.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brut: Option<Brut>,
}

impl Default for Effet {
    fn default() -> Self {
        Self { genre: Genre::Libre, debut: 2, fin: 6, force: 5, force_fin: 8, frequence: 30, brut: None }
    }
}

/// Effets prêts à l'emploi.
pub const PRETS: [(&str, Effet); 8] = {
    const fn e(genre: Genre, debut: u8, fin: u8, force: u8, force_fin: u8, frequence: u8) -> Effet {
        Effet { genre, debut, fin, force, force_fin, frequence, brut: None }
    }
    [
        ("Accélérateur", e(Genre::Pente, 0, 9, 1, 4, 30)),
        ("Frein", e(Genre::Pente, 1, 8, 2, 8, 30)),
        ("Pistolet", e(Genre::Detente, 3, 5, 7, 8, 30)),
        ("Fusil lourd", e(Genre::Detente, 2, 7, 8, 8, 30)),
        ("Arc", e(Genre::Arc, 1, 7, 5, 8, 30)),
        ("Mitraillette", e(Genre::Mitraillette, 2, 8, 6, 3, 12)),
        ("Moteur", e(Genre::Vibration, 1, 9, 3, 8, 40)),
        ("Galop", e(Genre::Galop, 1, 8, 4, 8, 4)),
    ]
};

/// Force de chaque cran, rangée comme la manette l'attend.
pub fn zones(mode: u8, force: [u8; 10]) -> Brut {
    let (mut on, mut v) = (0u16, 0u32);
    for (i, f) in force.iter().enumerate().filter(|x| *x.1 > 0) {
        on |= 1 << i;
        v |= ((*f as u32 - 1) & 7) << (3 * i);
    }
    let mut e = [0; 11];
    e[0] = mode;
    e[1..3].copy_from_slice(&on.to_le_bytes());
    e[3..7].copy_from_slice(&v.to_le_bytes());
    e
}

/// Effet qui va d'un cran à un autre.
pub fn entre(mode: u8, debut: u8, fin: u8, reste: &[u8]) -> Brut {
    let a = debut.min(8);
    let z = (1u16 << a | 1 << fin.clamp(a + 1, 9)).to_le_bytes();
    let mut e = [0; 11];
    (e[0], e[1], e[2]) = (mode, z[0], z[1]);
    e[3..3 + reste.len()].copy_from_slice(reste);
    e
}

pub const LIBRE: Brut = [5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Modes que les jeux emploient. Les autres servent au réglage d'usine : jamais envoyés.
pub fn connu(b: &Brut) -> bool {
    matches!(b[0], 0 | 1 | 2 | 5 | 6 | 0x21 | 0x22 | 0x23 | 0x25 | 0x26 | 0x27)
}

impl Effet {
    pub fn fix(&mut self) {
        self.debut = self.debut.min(9);
        self.fin = self.fin.min(9);
        self.force = self.force.clamp(1, 8);
        self.force_fin = self.force_fin.clamp(1, 8);
        self.frequence = self.frequence.max(1);
        self.brut = self.brut.filter(|b| self.genre == Genre::Jeu && connu(b));
        if self.genre == Genre::Jeu && self.brut.is_none() {
            self.genre = Genre::Libre;
        }
    }

    /// Un effet pris à un jeu. Rien si la gâchette était libre.
    pub fn capture(b: Brut) -> Option<Self> {
        (connu(&b) && !matches!(b[0], 0 | 5)).then(|| Self { genre: Genre::Jeu, brut: Some(b), ..Default::default() })
    }

    pub fn encode(&self) -> Brut {
        let s = self.force.clamp(1, 8);
        let t = self.force_fin.clamp(1, 8);
        match self.genre {
            Genre::Libre => LIBRE,
            Genre::Jeu => self.brut.filter(connu).unwrap_or(LIBRE),
            Genre::Resistance | Genre::Pente => zones(0x21, self.curve()),
            Genre::Detente => {
                let a = self.debut.clamp(2, 7);
                entre(0x25, a, self.fin.clamp(a + 1, 8), &[s - 1])
            }
            Genre::Arc => entre(0x22, self.debut, self.fin, &[s - 1 | (t - 1) << 3, 0]),
            Genre::Vibration => {
                let mut e = zones(0x26, self.curve());
                e[9] = self.frequence.max(1);
                e
            }
            // Deux coups aux tiers de la période.
            Genre::Galop => entre(0x23, self.debut, self.fin, &[4 << 3 | 2, self.frequence.clamp(1, 16)]),
            Genre::Mitraillette => entre(0x27, self.debut, self.fin, &[(t - 1) << 3 | (s - 1), self.frequence.clamp(1, 40), 1]),
        }
    }

    /// Force à chaque cran, pour le dessin.
    pub fn curve(&self) -> [u8; 10] {
        if let (Genre::Jeu, Some(b)) = (self.genre, self.brut) {
            let on = u16::from_le_bytes([b[1], b[2]]);
            return match b[0] {
                0x21 | 0x26 => {
                    let v = u32::from_le_bytes([b[3], b[4], b[5], b[6]]);
                    std::array::from_fn(|i| if on >> i & 1 != 0 { (v >> (3 * i) & 7) as u8 + 1 } else { 0 })
                }
                0x22 | 0x23 | 0x25 | 0x27 => {
                    let (a, z) = (on.trailing_zeros(), 15 - on.leading_zeros().min(15));
                    std::array::from_fn(|i| if (a..=z).contains(&(i as u32)) { (b[3] & 7) + 1 } else { 0 })
                }
                // Anciens modes : début et force sur 255.
                _ => std::array::from_fn(|i| if i * 255 / 10 >= b[1] as usize { (b[if b[0] == 1 { 2 } else { 3 }] / 32).max(1) } else { 0 }),
            };
        }
        let s = self.force.clamp(1, 8);
        let t = self.force_fin.clamp(1, 8);
        std::array::from_fn(|i| {
            let i = i as u8;
            match self.genre {
                Genre::Libre | Genre::Jeu => 0,
                Genre::Resistance | Genre::Vibration => if i >= self.debut.min(9) { s } else { 0 },
                Genre::Pente => {
                    let a = self.debut.min(8);
                    let b = self.fin.clamp(a + 1, 9);
                    if i < a {
                        0
                    } else if i >= b {
                        t
                    } else {
                        (s as f32 + (t as f32 - s as f32) * (i - a) as f32 / (b - a) as f32).round_ties_even() as u8
                    }
                }
                _ => if (self.debut..=self.fin.max(self.debut + 1)).contains(&i) { s } else { 0 },
            }
        })
    }

    pub fn summary(&self) -> String {
        let (a, b, s, t) = (self.debut * 10, self.fin * 10, self.force, self.force_fin);
        match self.genre {
            Genre::Libre => "Libre".into(),
            Genre::Jeu => format!("Pris à un jeu : {}", self.brut.map_or("rien", |b| describe(&b)).to_lowercase()),
            Genre::Resistance => format!("Résistance dès {a} %, force {s}"),
            Genre::Pente => format!("Pente de {a} à {b} %, force {s} à {t}"),
            Genre::Detente => format!("Détente de {a} à {b} %, force {s}"),
            Genre::Arc => format!("Arc de {a} à {b} %, force {s}, claque {t}"),
            Genre::Vibration => format!("Vibration dès {a} %, {} Hz", self.frequence),
            Genre::Galop => format!("Galop de {a} à {b} %"),
            Genre::Mitraillette => format!("Mitraillette de {a} à {b} %, {} Hz", self.frequence),
        }
    }
}

/// Ce qu'un jeu ou un mod fait ressentir, d'après son message.
pub fn describe(e: &Brut) -> &'static str {
    match e[0] {
        0x21 | 1 => "résistance",
        0x25 | 2 => "détente",
        0x22 => "arc",
        0x23 => "galop",
        0x26 | 6 => "vibration",
        0x27 => "mitraillette",
        0 | 5 => "libre",
        _ => "effet particulier",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Octets attendus : sortie de TriggerEffect.Encode de ZerkSense5 pour les mêmes réglages.
    #[test]
    fn octets_des_effets() {
        let e = |genre, debut, fin, force, force_fin, frequence| Effet { genre, debut, fin, force, force_fin, frequence, brut: None }.encode();
        assert_eq!(e(Genre::Resistance, 2, 0, 5, 0, 0), [0x21, 0xFC, 0x03, 0x00, 0x49, 0x92, 0x24, 0, 0, 0, 0]);
        assert_eq!(e(Genre::Detente, 2, 6, 5, 0, 0), [0x25, 0x44, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(e(Genre::Arc, 1, 7, 5, 8, 0), [0x22, 0x82, 0, 0x3C, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(e(Genre::Vibration, 9, 0, 8, 0, 30), [0x26, 0, 2, 0, 0, 0, 0x38, 0, 0, 30, 0]);
        assert_eq!(e(Genre::Libre, 0, 0, 0, 0, 0), LIBRE);
        assert_eq!(Effet { genre: Genre::Pente, debut: 2, fin: 6, force: 1, force_fin: 8, frequence: 0, brut: None }.curve(), [0, 0, 1, 3, 4, 6, 8, 8, 8, 8]);
    }

    #[test]
    fn effet_pris_a_un_jeu() {
        let f = Effet { genre: Genre::Detente, debut: 2, fin: 6, force: 5, ..Default::default() };
        let c = Effet::capture(f.encode()).unwrap();
        assert_eq!((c.encode(), c.curve()), (f.encode(), f.curve()));
        let p = Effet { genre: Genre::Pente, debut: 2, fin: 6, force: 1, force_fin: 8, ..Default::default() };
        assert_eq!(Effet::capture(p.encode()).unwrap().curve(), p.curve());
        assert!(Effet::capture(LIBRE).is_none());
        // Un fichier modifié ne peut pas faire passer un message inconnu.
        let mut x = Effet { genre: Genre::Jeu, brut: Some([0xFC; 11]), ..Default::default() };
        assert_eq!(x.encode(), LIBRE);
        x.fix();
        assert_eq!((x.genre, x.brut), (Genre::Libre, None));
        let t = toml::to_string(&c).unwrap();
        assert_eq!(toml::from_str::<Effet>(&t).unwrap(), c, "{t}");
    }

    #[test]
    fn jamais_de_valeur_folle() {
        for (genre, ..) in Genre::ALL {
            for v in [0u8, 1, 9, 200, 255] {
                let mut f = Effet { genre, debut: v, fin: v, force: v, force_fin: v, frequence: v, brut: None };
                f.fix();
                let e = f.encode();
                assert!(e[2] <= 3, "{genre:?} {v} {e:?}");
                assert!(!f.summary().is_empty());
            }
        }
    }
}
