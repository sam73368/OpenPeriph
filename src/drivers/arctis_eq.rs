//! Égaliseur intégré de l'Arctis 5 (puce Conexant CX20892).
//!
//! La puce attend les coefficients de cinq filtres, calculés par l'ordinateur, puis
//! une commande d'application. Protocole décrit par Linux-Arctis-Manager (GPL-3.0)
//! et openSteel (MIT) ; formules : « Audio EQ Cookbook » de Robert Bristow-Johnson.
//! La puce oublie tout quand le casque est débranché.

use std::f64::consts::TAU;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Low,
    Peak,
    High,
}

/// Forme, fréquence, largeur, adresse dans la puce.
///
/// SteelSeries place les basses à 62,5 Hz, mais les nombres de 16 bits de la puce y sont trop
/// grossiers : le résultat s'écarte alors de plusieurs décibels. À 125 Hz, l'écart tombe sous 1 dB.
const BANDS: [(Shape, f64, f64, u8); 5] =
    [(Shape::Low, 125.0, 0.707, 0x20), (Shape::Peak, 250.0, 0.8, 0x2B), (Shape::Peak, 1000.0, 0.8, 0x36), (Shape::Peak, 3600.0, 0.7, 0x41), (Shape::High, 12000.0, 0.707, 0x4C)];
pub const NAMES: [&str; 5] = ["Basses", "250 Hz", "1 kHz", "3,6 kHz", "Aigus"];
const FS: f64 = 48000.0;
/// La puce accepte ±12 dB ; OpenPeriph s'arrête à ±9 pour ménager l'oreille et éviter la saturation.
pub const LIMIT: f32 = 9.0;

/// b0, b1, b2, a1, a2 (a0 = 1).
fn biquad(band: usize, gain: f32) -> [f64; 5] {
    let (shape, f0, q, _) = BANDS[band];
    let g = if gain.is_finite() { gain.clamp(-LIMIT, LIMIT) as f64 } else { 0.0 };
    if g == 0.0 {
        return [1.0, 0.0, 0.0, 0.0, 0.0];
    }
    let (s, c) = (TAU * f0 / FS).sin_cos();
    let alpha = s / (2.0 * q);
    let a = 10f64.powf(g / 40.0);
    let k = 2.0 * a.sqrt() * alpha;
    let (b0, b1, b2, a0, a1, a2) = match shape {
        Shape::Peak => (1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a),
        Shape::Low => (
            a * ((a + 1.0) - (a - 1.0) * c + k),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - k),
            (a + 1.0) + (a - 1.0) * c + k,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - k,
        ),
        Shape::High => (
            a * ((a + 1.0) + (a - 1.0) * c + k),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - k),
            (a + 1.0) - (a - 1.0) * c + k,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - k,
        ),
    };
    [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
}

fn q15(v: f64) -> i16 {
    (v * 32768.0 + 0.5).floor().clamp(-32767.0, 32767.0) as i16
}

/// Le filtre arrondi reste-t-il stable ? (pôles à l'intérieur du cercle unité)
fn stable(a1: i16, a2: i16) -> bool {
    // z² − 2·a1·z − 2·a2, avec les valeurs de la puce ramenées à ±1 : critère de Jury
    let (p, q) = (-2.0 * a1 as f64 / 32768.0, -2.0 * a2 as f64 / 32768.0);
    q.abs() < 1.0 && p.abs() < 1.0 + q
}

/// Ce que la puce applique vraiment avec ces nombres entiers.
fn applied(q: &[i16; 5]) -> [f64; 5] {
    let v = |i: usize| q[i] as f64 / 16384.0;
    [v(0), v(1), v(2), -v(3), -v(4)]
}

/// Arrondit le filtre pour la puce. Dans les basses, un arrondi ordinaire déforme la
/// courbe : on essaie les valeurs voisines et on garde la plus fidèle, toujours stable.
fn quantize(band: usize, gain: f32) -> [i16; 5] {
    let c = biquad(band, gain);
    let q = [q15(c[0] / 2.0), q15(c[1] / 2.0), q15(c[2] / 2.0), q15(c[3] / -2.0), q15(c[4] / -2.0)];
    if gain == 0.0 || !gain.is_finite() {
        return q;
    }
    let freqs: [f64; 20] = std::array::from_fn(|i| 20.0 * 1000f64.powf(i as f64 / 19.0));
    let want = freqs.map(|f| gain_db(&c, f));
    let n: i16 = if band == 0 { 4 } else { 1 };
    let mut best = ([16384, 0, 0, 0, 0], f64::MAX);
    for da1 in -n..=n {
        for da2 in -n..=n {
            if !stable(q[3] + da1, q[4] + da2) {
                continue;
            }
            for db0 in -n..=n {
                for db1 in -n..=n {
                    for r in -1..=1 {
                        // b2 compense b0 et b1 : la somme des trois fixe le niveau des basses.
                        let t = [q[0].saturating_add(db0), q[1].saturating_add(db1), q[2].saturating_add(r - db0 - db1), q[3] + da1, q[4] + da2];
                        let a = applied(&t);
                        let mut worst = 0.0f64;
                        for (f, w) in freqs.iter().zip(&want) {
                            worst = worst.max((gain_db(&a, *f) - w).abs());
                            if worst >= best.1 {
                                break;
                            }
                        }
                        if worst < best.1 {
                            best = (t, worst);
                        }
                    }
                }
            }
        }
    }
    best.0
}

/// Message de 16 octets pour une bande.
pub fn band_message(band: usize, gain: f32) -> [u8; 16] {
    let mut m = [0u8; 16];
    m[..5].copy_from_slice(&[0x04, 0x40, 0x0B, 0x10, BANDS[band].3]);
    for (i, v) in quantize(band, gain).iter().enumerate() {
        m[5 + i * 2..7 + i * 2].copy_from_slice(&v.to_be_bytes());
    }
    m[15] = 0x03;
    m
}

pub const COMMIT: [u8; 6] = [0x04, 0x40, 0x01, 0x11, 0x54, 0x9B];

pub fn sidetone_message(level: f32) -> [u8; 7] {
    let v = (level.clamp(0.0, 1.0) * 32767.0) as u16;
    [0x04, 0x40, 0x02, 0x12, 0xC6, (v >> 8) as u8, v as u8]
}

/// Gain total en décibels à la fréquence `f`, pour dessiner la courbe.
pub fn response(bands: &[f32; 5], f: f32) -> f32 {
    (0..5).map(|b| gain_db(&biquad(b, bands[b]), f as f64)).sum::<f64>() as f32
}

fn gain_db(c: &[f64; 5], f: f64) -> f64 {
    let w = TAU * f / FS;
    let mag = |k0: f64, k1: f64, k2: f64| (k0 + k1 * w.cos() + k2 * (2.0 * w).cos()).powi(2) + (k1 * w.sin() + k2 * (2.0 * w).sin()).powi(2);
    10.0 * (mag(c[0], c[1], c[2]) / mag(1.0, c[3], c[4])).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refait le chemin inverse : des octets reçus par la puce au filtre qu'elle applique.
    fn decode(m: &[u8; 16]) -> [f64; 5] {
        let v = |i: usize| i16::from_be_bytes([m[5 + i * 2], m[6 + i * 2]]) as f64 / 32768.0;
        [v(0) * 2.0, v(1) * 2.0, v(2) * 2.0, v(3) * -2.0, v(4) * -2.0]
    }

    #[test]
    fn les_octets_donnent_la_courbe_demandee() {
        for b in 0..5 {
            for step in -18..=18 {
                let g = step as f32 * 0.5;
                let m = band_message(b, g);
                assert_eq!((&m[..4], m[4], m[15]), (&[4u8, 0x40, 0x0B, 0x10][..], BANDS[b].3, 3));
                let c = decode(&m);
                // Le gain voulu, à l'endroit voulu
                let at = match BANDS[b].0 {
                    Shape::Peak => BANDS[b].1,
                    Shape::Low => 20.0,
                    Shape::High => 23900.0,
                };
                let got = gain_db(&c, at);
                assert!((got - g as f64).abs() < 0.8, "bande {b}, {g} dB : {got:.2}");
                // Le filtre arrondi suit le filtre exact partout, et n'amplifie jamais plus que demandé
                for i in 0..120 {
                    let f = 20.0 * 1000f64.powf(i as f64 / 119.0);
                    let (x, y) = (gain_db(&c, f), gain_db(&biquad(b, g), f));
                    assert!((x - y).abs() < 0.8, "bande {b}, {g} dB à {f:.0} Hz : {x:.2} au lieu de {y:.2}");
                    assert!(x < g.max(0.0) as f64 + 1.0);
                }
                // Réponse à une impulsion : s'éteint, donc aucun sifflement possible
                let (mut x1, mut x2, mut y1, mut y2, mut tail) = (0.0, 0.0, 0.0, 0.0, 0.0f64);
                for n in 0..48000 {
                    let x = if n == 0 { 1.0 } else { 0.0 };
                    let y = c[0] * x + c[1] * x1 + c[2] * x2 - c[3] * y1 - c[4] * y2;
                    (x2, x1, y2, y1) = (x1, x, y1, y);
                    if n > 40000 {
                        tail = tail.max(y.abs());
                    }
                }
                assert!(tail < 1e-9, "bande {b}, {g} dB");
            }
        }
    }

    #[test]
    fn neutre_et_bornes() {
        // b0 = 0,5 en Q15 et rien d'autre : le son passe tel quel
        assert_eq!(band_message(2, 0.0)[5..15], [0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(band_message(0, 99.0), band_message(0, LIMIT));
        assert_eq!(band_message(0, f32::NAN), band_message(0, 0.0));
        assert_eq!(sidetone_message(1.0)[5..], [0x7F, 0xFF]);
        assert_eq!(sidetone_message(-1.0)[5..], [0, 0]);
        assert!(response(&[0.0; 5], 1000.0).abs() < 1e-6);
    }
}
