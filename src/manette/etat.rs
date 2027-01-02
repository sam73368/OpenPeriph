//! Messages envoyés à une DualSense : couleur, gâchettes, vibrations, voyants.
//! Le contenu est le même par câble et en Bluetooth ; seule l'enveloppe change.
//! Porté de ZerkSense5 (MIT, florinp93), d'après DS5Dongle.

use crate::color::Rgb;

pub const SIZE: usize = 63;
/// Partie utile du message par câble.
pub const USB: usize = 47;

/// Un changement d'état. Chaque réglage a son drapeau : ce qui n'est pas demandé ne bouge pas.
#[derive(Clone, PartialEq)]
pub struct Etat(pub [u8; SIZE]);

impl Default for Etat {
    fn default() -> Self {
        Self([0; SIZE])
    }
}

impl std::fmt::Debug for Etat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02X?}", &self.0[..USB])
    }
}

impl Etat {
    pub(super) fn flag(mut self, byte: usize, bit: u8) -> Self {
        self.0[byte] |= 1 << bit;
        self
    }
    pub(super) fn put(mut self, byte: usize, v: u8) -> Self {
        self.0[byte] = v;
        self
    }
    pub(super) fn has(&self, byte: usize, bit: u8) -> bool {
        self.0[byte] >> bit & 1 != 0
    }
    pub(super) fn drop(&mut self, byte: usize, bit: u8) {
        self.0[byte] &= !(1 << bit);
    }
    /// Ne demande aucun changement.
    pub fn silent(&self) -> bool {
        self.0[0] == 0 && self.0[1] == 0 && self.0[38] == 0
    }
    pub fn empty(&self) -> bool {
        self.0.iter().all(|b| *b == 0)
    }
    pub fn color(self, c: Rgb) -> Self {
        self.flag(1, 2).put(44, c.r).put(45, c.g).put(46, c.b)
    }
    /// Reprend la barre lumineuse à l'animation de connexion, à pleine lumière.
    pub fn take_light(self) -> Self {
        self.flag(38, 0).flag(38, 1).put(41, 2).put(42, 0)
    }
    /// Cinq petits voyants blancs sous le pavé tactile.
    pub fn players(self, pattern: u8) -> Self {
        self.flag(1, 4).put(43, pattern & 0x1F)
    }
    /// Voyant du micro : 0 éteint, 1 allumé, 2 clignotant.
    pub fn mic_light(self, mode: u8) -> Self {
        self.flag(1, 0).put(8, mode.min(2))
    }
    /// `side` : 0 gauche, 1 droite.
    pub fn trigger(mut self, side: usize, effect: &[u8; 11]) -> Self {
        let at = Self::trigger_at(side);
        self.0[at..at + 11].copy_from_slice(effect);
        self.flag(0, if side == 0 { 3 } else { 2 })
    }
    pub fn trigger_at(side: usize) -> usize {
        if side == 0 { 21 } else { 10 }
    }
    /// Force maximale des gâchettes, de 0 (pleine) à 10.
    pub fn reduce(self, by: u8) -> Self {
        self.flag(1, 6).put(36, by.min(10) << 4)
    }

    /// Enveloppe Bluetooth courte.
    pub fn report31(&self) -> Vec<u8> {
        let mut p = vec![0u8; 78];
        (p[0], p[2]) = (0x31, 0x10);
        p[3..3 + SIZE].copy_from_slice(&self.0);
        p
    }
    /// Message par câble.
    pub fn report02(&self) -> Vec<u8> {
        [&[2u8][..], &self.0[..USB]].concat()
    }
}

/// Une trame de vibrations haute définition, en Bluetooth : 32 ou 64 échantillons par côté, à 3 kHz.
pub fn haptics(samples: &[u8], counter: &mut u8, buffer: u8, micro: bool) -> Vec<u8> {
    let double = samples.len() == 128;
    let mut p = vec![0u8; 142];
    (p[0], p[2], p[3], p[4]) = (0x32, 0x91, 4, 0b0110_0110 | micro as u8);
    (p[5], p[6], p[7]) = (buffer, buffer, *counter);
    *counter = counter.wrapping_add(1 + double as u8);
    (p[8], p[9]) = (0x92 | (double as u8) << 6, 64);
    p[10..10 + samples.len()].copy_from_slice(samples);
    p
}

/// Deux trames de vibrations et deux trames de son pour le haut-parleur ou le casque.
pub fn sound(samples: &[u8; 128], speaker: &[[u8; 200]; 2], counter: &mut u8, buffer: u8, casque: bool, micro: bool) -> Vec<u8> {
    let mut p = vec![0u8; 547];
    (p[0], p[2], p[3], p[4]) = (0x39, 0x91, 6, 0b0111_1110 | micro as u8);
    p[5..9].fill(buffer);
    *counter = counter.wrapping_add(2);
    (p[9], p[10], p[11]) = (*counter, 0xD2, 64);
    p[12..140].copy_from_slice(samples);
    (p[140], p[141]) = (if casque { 0xD6 } else { 0xD3 }, 200);
    p[142..342].copy_from_slice(&speaker[0]);
    p[342..542].copy_from_slice(&speaker[1]);
    p
}

/// Ouvre ou ferme le micro de la manette.
pub fn micro(ouvert: bool) -> Vec<u8> {
    let mut p = vec![0u8; 142];
    (p[0], p[2], p[3], p[4]) = (0x32, 0x91, 1, 2 | ouvert as u8);
    p
}

/// Numéro de suite et somme de contrôle : sans elle, la manette ignore le message.
pub fn seal(p: &mut [u8], seq: &mut u8) {
    p[1] = p[1] & 0x0F | *seq << 4;
    *seq = (*seq + 1) & 0x0F;
    let n = p.len() - 4;
    let c = crc(0xEADA_2D49, &p[..n]);
    p[n..].copy_from_slice(&c.to_le_bytes());
}

pub fn crc(seed: u32, d: &[u8]) -> u32 {
    !d.iter().fold(!seed, |mut c, b| {
        c ^= *b as u32;
        for _ in 0..8 {
            c = c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
        c
    })
}

/// Le Bluetooth perd parfois un message : un changement est répété un court instant, puis de
/// loin en loin. Un état déjà connu n'encombre pas la liaison.
#[derive(Default)]
pub struct Repeats(std::collections::HashMap<(u8, u8, u8), Entry>);

struct Entry {
    last: Vec<u8>,
    changed: u64,
    sent: u64,
    dirty: bool,
}

impl Repeats {
    /// `now` en millisecondes.
    pub fn should_send(&mut self, e: &Etat, now: u64) -> bool {
        let kind = (e.0[0], e.0[1], e.0[38]);
        let same = self.0.get(&kind).is_some_and(|x| !x.dirty && x.last == e.0);
        if same {
            let x = self.0.get_mut(&kind).unwrap();
            let go = now - x.changed < 100 || now - x.sent >= 250;
            if go {
                x.sent = now;
            }
            return go;
        }
        self.0.insert(kind, Entry { last: e.0.to_vec(), changed: now, sent: now, dirty: false });
        for (k, x) in &mut self.0 {
            if *k != kind && (k.0 & kind.0 | k.1 & kind.1 | k.2 & kind.2) != 0 {
                x.dirty = true;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La somme du Bluetooth est un CRC-32 ordinaire commencé par l'octet A2.
    #[test]
    fn somme_de_controle() {
        assert_eq!(crc(0, b"123456789"), 0xCBF4_3926);
        assert_eq!(crc(0xEADA_2D49, b"abc"), crc(0, b"\xA2abc"));
    }

    #[test]
    fn places_des_reglages() {
        let e = Etat::default().color(Rgb::new(1, 2, 3)).players(0x15).mic_light(1);
        assert_eq!((e.0[1], &e.0[44..47], e.0[43], e.0[8]), (0b0001_0101, &[1u8, 2, 3][..], 0x15, 1));
        let p = e.report31();
        assert_eq!((p.len(), p[0], p[2], p[3 + 44]), (78, 0x31, 0x10, 1));
        assert_eq!((e.report02().len(), e.report02()[45]), (48, 1));
        let t = Etat::default().trigger(0, &[5; 11]).trigger(1, &[9; 11]);
        assert_eq!((t.0[0], t.0[21], t.0[31], t.0[10], t.0[20]), (0b1100, 5, 5, 9, 9));
    }

    #[test]
    fn repete_puis_se_tait() {
        let mut r = Repeats::default();
        let a = Etat::default().color(Rgb::new(1, 0, 0));
        assert!(r.should_send(&a, 1000) && r.should_send(&a, 1050));
        assert!(!r.should_send(&a, 1150) && r.should_send(&a, 1310));
        // Un autre message qui touche aux mêmes réglages oblige à redire le premier.
        assert!(r.should_send(&Etat::default().color(Rgb::new(2, 0, 0)).players(1), 1320));
        assert!(r.should_send(&a, 1330));
    }
}
