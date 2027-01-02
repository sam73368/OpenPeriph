//! Viser en bougeant la manette. Calibrage d'usine, dérive corrigée quand elle est posée.

use super::entree::{Bouton, Brut};
use super::Reglages;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Non,
    Souris,
    /// Ajouté au stick droit ; demande la manette virtuelle.
    Stick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Quand {
    Toujours,
    #[default]
    Tenu,
    SaufTenu,
    Bascule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Axe {
    /// Tourner la manette, comme un volant posé à plat.
    #[default]
    Lacet,
    /// La pencher sur le côté.
    Roulis,
    Deux,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visee {
    pub mode: Mode,
    pub quand: Quand,
    pub bouton: Bouton,
    pub axe: Axe,
    /// Pixels par degré.
    pub vitesse: u8,
    pub inverse: bool,
}

impl Default for Visee {
    fn default() -> Self {
        Self { mode: Mode::Non, quand: Quand::Tenu, bouton: Bouton::L2, axe: Axe::Lacet, vitesse: 15, inverse: false }
    }
}

pub struct Gyro {
    bias: [f64; 3],
    scale: [f64; 3],
    drift: [f64; 3],
    accel: Option<[f64; 3]>,
    stamp: Option<u32>,
    still: f64,
    frac: (f64, f64),
    toggled: bool,
    held: bool,
    pub engaged: bool,
}

fn i16_at(s: &[u8], o: usize) -> f64 {
    i16::from_le_bytes([s[o], s[o + 1]]) as f64
}

impl Gyro {
    /// `calib` : réponse au message 05, sans son numéro.
    pub fn new(calib: Option<&[u8]>) -> Self {
        let mut g = Self { bias: [0.0; 3], scale: [1.0 / 16.384; 3], drift: [0.0; 3], accel: None, stamp: None, still: 0.0, frac: (0.0, 0.0), toggled: false, held: false, engaged: false };
        if let Some(c) = calib.filter(|c| c.len() >= 22) {
            let speed = i16_at(c, 18) + i16_at(c, 20);
            let span: [f64; 3] = std::array::from_fn(|i| i16_at(c, 6 + i * 4) - i16_at(c, 8 + i * 4));
            if speed > 0.0 && span.iter().all(|x| x.abs() >= 1000.0) {
                for i in 0..3 {
                    (g.bias[i], g.scale[i]) = (i16_at(c, i * 2), speed / span[i].abs());
                }
            }
        }
        g
    }

    fn active(&mut self, v: &Visee, held: u64) -> bool {
        let down = held & v.bouton.mask() != 0;
        if down && !self.held {
            self.toggled = !self.toggled;
        }
        self.held = down;
        match v.quand {
            Quand::Toujours => true,
            Quand::Tenu => down,
            Quand::SaufTenu => !down,
            Quand::Bascule => self.toggled,
        }
    }

    /// Déplacement de la souris. En mode stick, `s` est modifié.
    pub fn step(&mut self, s: &mut Brut, held: u64, r: &Reglages) -> (i32, i32) {
        let v = &r.visee;
        if v.mode == Mode::Non {
            (self.engaged, self.stamp) = (false, None);
            return (0, 0);
        }
        let stamp = u32::from_le_bytes([s[27], s[28], s[29], s[30]]);
        let dt = self.stamp.map_or(0.0, |l| (stamp.wrapping_sub(l) as f64 / 3e6).min(0.05));
        self.stamp = Some(stamp);
        let mut rate: [f64; 3] = std::array::from_fn(|i| (i16_at(s, 15 + i * 2) - self.bias[i]) * self.scale[i]);
        self.track(s, &rate, dt);
        for i in 0..3 {
            rate[i] -= self.drift[i];
        }
        self.engaged = self.active(v, held);
        if !self.engaged || dt == 0.0 {
            self.frac = (0.0, 0.0);
            return (0, 0);
        }
        let [pitch, yaw, roll] = rate;
        let mut h = match v.axe {
            Axe::Lacet => -yaw,
            Axe::Roulis => -roll,
            Axe::Deux => -yaw - roll,
        };
        let mut up = if v.inverse { -pitch } else { pitch };
        // Les tremblements de la main sont adoucis.
        let mag = h.hypot(up);
        if mag < 1.5 {
            h *= mag / 1.5;
            up *= mag / 1.5;
        }
        let k = v.vitesse.clamp(1, 50) as f64;
        if v.mode == Mode::Souris {
            self.frac.0 += h * dt * k;
            self.frac.1 -= up * dt * k;
            let (x, y) = (self.frac.0.trunc(), self.frac.1.trunc());
            self.frac.0 -= x;
            self.frac.1 -= y;
            return (x as i32, y as i32);
        }
        let (gx, gy) = (h * k / 600.0, up * k / 600.0);
        let g = gx.hypot(gy);
        if g >= 1e-4 {
            let m = (0.15 + 0.85 * g.min(1.0)) / g;
            let add = |b: u8, d: f64| (128.0 + ((b as f64 - 128.0) / 127.0 + d).clamp(-1.0, 1.0) * 127.0).round().clamp(0.0, 255.0) as u8;
            s[2] = add(s[2], gx * m);
            s[3] = add(s[3], -gy * m);
        }
        (0, 0)
    }

    /// Posée sans bouger une seconde : ce que le capteur mesure encore est son erreur.
    fn track(&mut self, s: &Brut, rate: &[f64; 3], dt: f64) {
        let a: [f64; 3] = std::array::from_fn(|i| i16_at(s, 21 + i * 2));
        let Some(avg) = &mut self.accel else {
            self.accel = Some(a);
            return;
        };
        let g = avg.iter().map(|x| x * x).sum::<f64>().sqrt();
        let mut steady = g > 1.0;
        for i in 0..3 {
            steady &= (a[i] - avg[i]).abs() <= 0.03 * g && (rate[i] - self.drift[i]).abs() <= 1.5;
            avg[i] += (a[i] - avg[i]) * (dt * 4.0).min(1.0);
        }
        self.still = if steady { self.still + dt } else { 0.0 };
        if self.still >= 1.0 {
            for i in 0..3 {
                self.drift[i] += (rate[i] - self.drift[i]) * (dt / 2.0).min(1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manette::entree::repos;

    fn turn(mode: Mode, quand: Quand, held: u64, raw: i16) -> (i32, Brut) {
        let r = Reglages { visee: Visee { mode, quand, ..Default::default() }, ..Default::default() };
        let mut g = Gyro::new(None);
        let (mut x, mut s) = (0, repos());
        for i in 0..250u32 {
            s = repos();
            s[17..19].copy_from_slice(&raw.to_le_bytes());
            s[27..31].copy_from_slice(&(i * 12_000).to_le_bytes());
            x += g.step(&mut s, held, &r).0;
        }
        (x, s)
    }

    /// 90 degrés par seconde pendant une seconde, à 15 pixels par degré.
    #[test]
    fn un_quart_de_tour() {
        let raw = (-90.0 * 16.384) as i16;
        let x = turn(Mode::Souris, Quand::Toujours, 0, raw).0;
        assert!((1320..=1380).contains(&x), "{x}");
        assert_eq!(turn(Mode::Souris, Quand::Tenu, 0, raw).0, 0);
        assert!(turn(Mode::Souris, Quand::Tenu, Bouton::L2.mask(), raw).0 > 1300);
        assert_eq!(turn(Mode::Non, Quand::Toujours, 0, raw).0, 0);
        let (x, s) = turn(Mode::Stick, Quand::Toujours, 0, raw);
        assert!(x == 0 && s[2] == 255 && s[3] == 128, "{x} {:?}", &s[..4]);
    }

    #[test]
    fn la_derive_disparait() {
        let r = Reglages { visee: Visee { mode: Mode::Souris, quand: Quand::Toujours, vitesse: 50, ..Default::default() }, ..Default::default() };
        let mut g = Gyro::new(None);
        let mut moved = 0;
        for i in 0..250 * 15u32 {
            let mut s = repos();
            s[17..19].copy_from_slice(&16i16.to_le_bytes());
            s[27..31].copy_from_slice(&(i * 12_000).to_le_bytes());
            let d = g.step(&mut s, 0, &r).0.abs();
            if i > 250 * 12 {
                moved += d;
            }
        }
        assert_eq!(moved, 0);
    }
}
