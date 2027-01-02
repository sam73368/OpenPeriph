//! Tout ce qui dépend du système. OpenPeriph vise Windows ; ailleurs, des
//! remplaçants simples permettent de développer et de tester l'interface.

#[cfg(windows)]
#[allow(non_snake_case)]
mod win;
#[cfg(windows)]
pub use self::win::*;
#[cfg(windows)]
#[allow(non_snake_case, non_upper_case_globals)]
mod materiel;
#[cfg(windows)]
pub use self::materiel::*;
#[cfg(windows)]
#[allow(non_snake_case, non_upper_case_globals)]
mod lire;
#[cfg(windows)]
pub use self::lire::read_screen;
#[cfg(windows)]
#[allow(non_snake_case, non_upper_case_globals)]
mod manette;
#[cfg(windows)]
pub use self::manette::*;
#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use self::other::*;

/// Un réglage de webcam (luminosité, zoom, mise au point…).
#[derive(Debug, Clone, PartialEq)]
pub struct CamControl {
    pub name: &'static str,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default: i32,
    pub value: i32,
    pub auto: bool,
    pub can_auto: bool,
    pub can_manual: bool,
    /// Choix à montrer au lieu d'un curseur. `value` est alors leur numéro, ou -1 si la caméra ne le dit pas.
    pub choices: &'static [&'static str],
    pub note: &'static str,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Camera {
    pub name: String,
    pub controls: Vec<CamControl>,
}

/// Ce que Windows annonce sur le PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Power {
    /// Fermeture de session, arrêt ou redémarrage.
    End,
    Sleep,
    Wake,
    Lock,
    Unlock,
}

/// Une date passée, à l'heure du PC.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Local {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// Date et heure locales.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Now {
    /// 0 = dimanche.
    pub weekday: u32,
    pub day: u32,
    pub month: u32,
    pub hour: u32,
    pub minute: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disk {
    pub name: String,
    pub used: u64,
    pub total: u64,
}

/// Une application qui joue du son.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    /// Ses programmes ouverts, et la sortie qui lui est réservée (identifiant).
    pub pids: Vec<u32>,
    pub out: Option<String>,
}

/// Image de la webcam, en RVB.
#[derive(Clone, Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// Une sortie ou une entrée audio.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub input: bool,
    pub default: bool,
    pub volume: f32,
    pub muted: bool,
    /// Niveau sonore du moment (0..1).
    pub peak: f32,
}

/// Résume une liste d'appareils (identifiant de branchement, nom) en un nombre.
/// L'ordre donné par Windows ne compte pas.
#[cfg_attr(not(windows), allow(dead_code))]
fn signature(mut list: Vec<(usize, String)>) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    list.sort();
    let mut h = DefaultHasher::new();
    list.hash(&mut h);
    h.finish()
}

/// Tour de tête du test 3D : canal 7.1, nom, angle en degrés (0 = devant).
pub const TOUR: [(usize, &str, f32); 7] =
    [(2, "devant", 0.0), (1, "devant à droite", 30.0), (7, "à droite", 90.0), (5, "derrière à droite", 145.0), (4, "derrière à gauche", 215.0), (6, "à gauche", 270.0), (0, "devant à gauche", 330.0)];
#[cfg_attr(not(windows), allow(dead_code))]
/// Échantillons par position (0,55 s à 48 kHz).
pub const STEP: usize = 26_400;

/// Bruit doux du test 3D : trois petites rafales par position, jamais fort.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Default)]
pub struct Noise {
    seed: u32,
    low: f32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Noise {
    pub fn fill(&mut self, t: &mut usize, out: &mut [f32]) {
        for f in out.chunks_mut(8) {
            f.fill(0.0);
            let (i, k) = (*t / STEP, *t % STEP);
            *t += 1;
            let Some(ch) = TOUR.get(i).map(|x| x.0) else { continue };
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (self.seed >> 8) as f32 / 8_388_608.0 - 1.0;
            self.low += (white - self.low) * 0.45;
            let b = (k % (STEP / 4)) as f32 / (STEP / 4) as f32;
            let env = if k / (STEP / 4) < 3 { (b * 40.0).min(1.0) * (-b * 6.0).exp() } else { 0.0 };
            f[ch] = self.low * env * 0.22;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echange_d_appareils() {
        let v = |l: &[(usize, &str)]| signature(l.iter().map(|x| (x.0, x.1.to_string())).collect());
        let base = v(&[(1, "clavier"), (2, "souris A")]);
        assert_eq!(base, v(&[(2, "souris A"), (1, "clavier")]), "l'ordre ne compte pas");
        assert_ne!(base, v(&[(1, "clavier"), (2, "souris B")]), "même nombre, autre modèle");
        assert_ne!(base, v(&[(1, "clavier"), (3, "souris A")]), "même modèle, rebranché");
        assert_ne!(base, v(&[(1, "clavier")]));
    }

    #[test]
    fn test_3d_doux_et_au_bon_endroit() {
        let (mut n, mut t) = (Noise::default(), 0);
        let mut b = vec![9.0; STEP * 8 * (TOUR.len() + 1)];
        n.fill(&mut t, &mut b);
        assert!(b.iter().all(|v| v.abs() < 0.25));
        for (i, (ch, ..)) in TOUR.iter().enumerate() {
            let part = &b[i * STEP * 8..(i + 1) * STEP * 8];
            for c in 0..8 {
                let e: f32 = part.chunks(8).map(|f| f[c] * f[c]).sum();
                assert_eq!(e > 1.0, c == *ch, "position {i}, canal {c} : {e}");
            }
        }
        assert!(b[TOUR.len() * STEP * 8..].iter().all(|v| *v == 0.0));
    }
}

/// Programme ouvert. Nom et chemin en minuscules ; chemin vide si Windows le cache.
pub struct Proc {
    pub pid: u32,
    pub exe: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Kill {
    Closed,
    /// Déjà fermé, ou ce n'est plus le même programme.
    Gone,
    Denied,
}
