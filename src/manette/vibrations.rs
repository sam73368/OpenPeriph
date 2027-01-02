//! Vibrations haute définition : 3 000 échantillons par seconde et par côté.

use serde::{Deserialize, Serialize};

pub const RATE: usize = 3000;
pub const AUDIO: usize = 48_000;
const DECIM: usize = AUDIO / RATE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Non,
    /// Le jeu au premier plan, tant qu'il ne joue pas ses propres vibrations.
    #[default]
    Jeu,
    /// Le jeu au premier plan, même par-dessus ses propres vibrations.
    Toujours,
    /// Tout ce que joue le PC.
    Tout,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Son {
    pub source: Source,
    /// Force, en pourcentage (0 à 200).
    pub force: u16,
    /// Garde ce qui est plus grave que cette fréquence, en hertz.
    pub grave: u16,
    /// Ignore ce qui est plus faible (0 à 30).
    pub seuil: u8,
    /// Retombée, en millisecondes.
    pub douceur: u16,
    /// Seulement les chocs, pas les sons continus.
    pub chocs: bool,
    /// Joue le son lui-même dans les poignées, jusqu'à 1 300 Hz. Pour la musique.
    pub complet: bool,
}

impl Default for Son {
    fn default() -> Self {
        Self { source: Source::Jeu, force: 100, grave: 120, seuil: 5, douceur: 80, chocs: false, complet: false }
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    k: [f64; 5],
    z: [f64; 2],
}

impl Biquad {
    fn new(hz: f64, high: bool) -> Self {
        let w = std::f64::consts::TAU * hz / AUDIO as f64;
        let (c, a) = (w.cos(), w.sin() * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + a;
        let b1 = if high { -(1.0 + c) } else { 1.0 - c };
        Self { k: [b1.abs() / 2.0 / a0, b1 / a0, b1.abs() / 2.0 / a0, -2.0 * c / a0, (1.0 - a) / a0], z: [0.0; 2] }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.k[0] * x + self.z[0];
        self.z[0] = self.k[1] * x - self.k[3] * y + self.z[1];
        self.z[1] = self.k[2] * x - self.k[4] * y;
        y
    }
}

/// Un côté de la manette.
#[derive(Clone, Default)]
struct Cote {
    low: [Biquad; 2],
    full: [Biquad; 5],
    env: f64,
    fast: f64,
    slow: f64,
}

fn coef(ms: f64) -> f64 {
    1.0 - (-1000.0 / (ms * AUDIO as f64)).exp()
}

fn follow(e: &mut f64, x: f64, attack: f64, release: f64) {
    *e += (x - *e) * if x > *e { attack } else { release };
}

/// Transforme le son en vibrations.
pub struct Ecoute {
    cotes: [Cote; 2],
    cut: u16,
    tick: usize,
    phase: f64,
    /// Force du moment (0..1).
    pub level: f32,
}

impl Default for Ecoute {
    fn default() -> Self {
        let mut c = Cote::default();
        c.full = std::array::from_fn(|i| if i == 0 { Biquad::new(30.0, true) } else { Biquad::new(1300.0, false) });
        Self { cotes: [c.clone(), c], cut: 0, tick: 0, phase: 0.0, level: 0.0 }
    }
}

impl Ecoute {
    /// `stereo` : gauche et droite en alternance, 48 kHz. Ajoute les échantillons produits à `out`.
    pub fn feed(&mut self, stereo: &[f32], r: &Son, out: &mut Vec<[f32; 2]>) {
        let cut = r.grave.clamp(30, 250);
        if cut != self.cut {
            self.cut = cut;
            self.cotes.iter_mut().for_each(|c| c.low = [Biquad::new(cut as f64, false); 2]);
        }
        let gate = r.seuil.min(30) as f64 / 1000.0;
        let force = r.force.min(200) as f64 / 100.0;
        let (attack, release) = (coef(3.0), if r.complet { coef(60.0) } else { coef(r.douceur.clamp(20, 400) as f64) });
        let (hit, mean) = (coef(30.0), coef(300.0));
        let mut level = 0f32;
        for f in stereo.chunks_exact(2) {
            let mut v = [0.0; 2];
            for (c, (x, v)) in self.cotes.iter_mut().zip(f.iter().zip(&mut v)) {
                let x = *x as f64;
                if r.complet {
                    *v = c.full.iter_mut().fold(x, |x, b| b.run(x));
                    follow(&mut c.env, v.abs(), attack, release);
                } else {
                    let mut y = c.low.iter_mut().fold(x, |x, b| b.run(x)).abs();
                    if r.chocs {
                        follow(&mut c.fast, y, attack, hit);
                        c.slow += (c.fast - c.slow) * mean;
                        y = (c.fast - c.slow * 1.15).max(0.0) * 2.5;
                    }
                    follow(&mut c.env, y, attack, release);
                }
            }
            self.tick += 1;
            if self.tick < DECIM {
                continue;
            }
            self.tick = 0;
            let carrier = self.phase.sin();
            self.phase = (self.phase + std::f64::consts::TAU * 90.0 / RATE as f64) % std::f64::consts::TAU;
            let o: [f32; 2] = std::array::from_fn(|i| {
                let env = self.cotes[i].env;
                if r.complet {
                    let open = if gate <= 0.0 { 1.0 } else { ((env - gate) / gate).clamp(0.0, 1.0) };
                    let y = (v[i] * force * 2.0 * open).tanh() as f32;
                    level = level.max(y.abs());
                    y
                } else {
                    let y = ((env - gate).max(0.0) * force * 6.0).min(1.0);
                    level = level.max(y as f32);
                    (y * carrier) as f32
                }
            });
            out.push(o);
        }
        self.level = level;
    }
}

/// Deux moteurs classiques, joués en haute définition.
#[derive(Default)]
pub struct Moteurs {
    amp: [f64; 2],
    phase: [f64; 2],
}

impl Moteurs {
    pub fn active(&self, want: [u8; 2]) -> bool {
        want != [0, 0] || self.amp.iter().any(|a| *a > 0.002)
    }
    /// `want` : lourd, léger.
    pub fn render(&mut self, want: [u8; 2], force: f32, out: &mut [[f32; 2]]) {
        for o in out {
            let mut w = [0.0; 2];
            for i in 0..2 {
                self.amp[i] += (want[i] as f64 / 255.0 - self.amp[i]) * 0.07;
                w[i] = self.phase[i].sin() * self.amp[i];
                self.phase[i] = (self.phase[i] + std::f64::consts::TAU * [60.0, 160.0][i] / RATE as f64) % std::f64::consts::TAU;
            }
            o[0] += ((w[0] + w[1] * 0.3) * force as f64) as f32;
            o[1] += ((w[1] + w[0] * 0.3) * force as f64) as f32;
        }
        for i in 0..2 {
            if want[i] == 0 && self.amp[i] < 0.002 {
                self.amp[i] = 0.0;
            }
        }
    }
}

/// Échantillons en octets signés, comme la manette les attend.
pub fn octets(v: &[[f32; 2]]) -> Vec<u8> {
    v.iter().flatten().map(|x| (x * 127.0).clamp(-127.0, 127.0) as i8 as u8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(hz: f64, r: &Son) -> (f32, usize) {
        let s: Vec<f32> = (0..AUDIO).flat_map(|i| [((i as f64 * std::f64::consts::TAU * hz / AUDIO as f64).sin() * 0.3) as f32; 2]).collect();
        let (mut e, mut o) = (Ecoute::default(), vec![]);
        for c in s.chunks(960) {
            e.feed(c, r, &mut o);
        }
        (o[RATE / 2..].iter().flatten().fold(0f32, |a, b| a.max(b.abs())), o.len())
    }

    #[test]
    fn les_basses_vibrent_pas_les_aigus() {
        let r = Son::default();
        let (low, n) = play(60.0, &r);
        assert_eq!(n, RATE);
        assert!(low > 0.5, "{low}");
        assert!(play(3000.0, &r).0 < 0.02);
        let c = Son { complet: true, ..r };
        assert!(play(400.0, &c).0 > 0.3 && play(6000.0, &c).0 < 0.05);
    }

    #[test]
    fn silence_et_bornes() {
        let (mut e, mut o) = (Ecoute::default(), vec![]);
        e.feed(&[0.0; 9600], &Son::default(), &mut o);
        assert!(o.iter().flatten().all(|v| *v == 0.0));
        o.clear();
        e.feed(&[9.0; 9600], &Son { force: 200, ..Default::default() }, &mut o);
        assert!(o.iter().flatten().all(|v| v.abs() <= 1.0));
        assert_eq!(octets(&[[1.0, -2.0]]), [127, 129]);
    }

    #[test]
    fn les_moteurs_s_arretent() {
        let mut m = Moteurs::default();
        let mut b = [[0.0; 2]; 64];
        m.render([255, 0], 1.0, &mut b);
        assert!(b.iter().any(|v| v[0].abs() > 0.5) && m.active([0, 0]));
        for _ in 0..10 {
            m.render([0, 0], 1.0, &mut [[0.0; 2]; 64]);
        }
        assert!(!m.active([0, 0]));
    }
}
