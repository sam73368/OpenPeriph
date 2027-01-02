//! Les trois manettes que Windows peut croire branchées par câble. Porté de ZerkSense5 (MIT, florinp93).

use super::descripteurs as d;
use super::usbip::Appareil;
use crate::color::Rgb;
use crate::manette::entree::{self, Brut};
use crate::manette::etat::Etat;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ce que le jeu demande, et que la vraie manette doit faire.
pub trait Vraie: Send + Sync {
    /// Réponse de la manette à une lecture, sans le numéro du message.
    fn donnees(&self, id: u8) -> Option<Vec<u8>>;
    /// Réglage demandé par Windows : volume, micro coupé.
    fn regle(&self, e: Etat);
    /// Message complet d'un jeu fait pour la DualSense.
    fn jeu(&self, e: Etat);
    /// Moteurs classiques : lourd, léger.
    fn moteurs(&self, lourd: u8, leger: u8);
    fn lumiere(&self, c: Rgb);
    fn joueur(&self, n: u8);
    /// Quatre canaux à 48 kHz : haut-parleur, puis poignées.
    fn joue(&self, s: &[[f32; 4]]);
    fn haut_parleur(&self, ouvert: bool);
    fn micro(&self, ouvert: bool);
    /// Prochains échantillons du micro.
    fn parle(&self, out: &mut [i16]);
}

/// Une manette virtuelle, prête à être branchée.
pub trait Manette: Appareil {
    /// Traduit l'état de la vraie manette. Point d'accès et message.
    fn etat(&self, s: &Brut) -> (u8, Vec<u8>);
}

fn hash(s: &str) -> u32 {
    s.chars().fold(2_166_136_261, |h, c| (h ^ c as u32).wrapping_mul(16_777_619))
}

/// Texte USB : la langue pour le numéro 0.
fn texte(list: &[&str], i: u8) -> Option<Vec<u8>> {
    if i == 0 {
        return Some(vec![4, 3, 9, 4]);
    }
    let s: Vec<u8> = list.get(i as usize - 1)?.encode_utf16().flat_map(u16::to_le_bytes).collect();
    Some([&[2 + s.len() as u8, 3][..], &s].concat())
}

struct Demande {
    genre: u8,
    cible: u8,
    sens: bool,
    quoi: u8,
    valeur: u16,
    index: u16,
}

fn lire(s: &[u8; 8]) -> Demande {
    Demande { genre: s[0] >> 5 & 3, cible: s[0] & 0x1F, sens: s[0] & 0x80 != 0, quoi: s[1], valeur: u16::from_le_bytes([s[2], s[3]]), index: u16::from_le_bytes([s[4], s[5]]) }
}

fn manette_hid(q: &Demande, rapport: &'static [u8], config: &'static [u8], hid: std::ops::Range<usize>) -> Option<Vec<u8>> {
    match q.valeur >> 8 {
        0x22 => Some(rapport.to_vec()),
        0x21 => Some(config[hid].to_vec()),
        _ => None,
    }
}

// ——— DualSense ———

const TAIRE: (usize, u8) = (1, 1);

pub struct DualSense {
    m: Arc<dyn Vraie>,
    dernier: Mutex<[u8; 64]>,
    alt: Mutex<[u8; 4]>,
    muet: Mutex<[bool; 2]>,
    volume: Mutex<[i16; 2]>,
    coupe: AtomicBool,
    presse: AtomicBool,
}

impl DualSense {
    pub fn new(m: Arc<dyn Vraie>) -> Self {
        let mut r = [0; 64];
        r[..9].copy_from_slice(&[1, 0x7F, 0x7D, 0x7F, 0x7E, 0, 0, 0, 8]);
        Self { m, dernier: Mutex::new(r), alt: Mutex::default(), muet: Mutex::default(), volume: Mutex::new([0, 48 * 256]), coupe: AtomicBool::new(false), presse: AtomicBool::new(false) }
    }

    /// Drapeau et bits des sons coupés.
    fn silences(&self, e: Etat) -> Etat {
        let m = *lock(&self.muet);
        let mut e = e.flag(TAIRE.0, TAIRE.1);
        for (bit, on) in [(4, self.coupe.load(Relaxed) || m[1]), (5, m[0]), (6, m[0])] {
            if on {
                e = e.flag(9, bit);
            }
        }
        e
    }

    fn norme(&self, q: &Demande) -> Option<Vec<u8>> {
        match q.quoi {
            0 => Some(vec![(q.cible == 0) as u8, 0]),
            1 | 3 | 5 | 9 => Some(vec![]),
            8 => Some(vec![1]),
            10 => Some(vec![lock(&self.alt)[(q.index as usize & 0xFF).min(3)]]),
            11 => {
                let (i, a) = (q.index as usize & 0xFF, q.valeur as u8);
                *lock(&self.alt).get_mut(i)? = a;
                match i {
                    1 => {
                        self.m.haut_parleur(a != 0);
                        if a != 0 {
                            let v = niveau(lock(&self.volume)[0]);
                            self.m.regle(self.silences(Etat::default().flag(0, 4).flag(0, 5).put(4, v).put(5, v)));
                        }
                    }
                    2 => self.m.micro(a != 0),
                    _ => {}
                }
                Some(vec![])
            }
            6 if q.cible == 1 => manette_hid(q, d::DS_RAPPORT, d::DS_CONFIG, 204..213),
            6 => match (q.valeur >> 8, q.valeur as u8) {
                (1, _) => Some(d::DS_APPAREIL.to_vec()),
                (2, _) => Some(d::DS_CONFIG.to_vec()),
                (3, i) => texte(&["Sony Interactive Entertainment", "DualSense Wireless Controller"], i),
                _ => None,
            },
            _ => None,
        }
    }

    fn hid(&self, q: &Demande, data: &[u8]) -> Option<Vec<u8>> {
        let id = q.valeur as u8;
        match (q.quoi, q.valeur >> 8) {
            (1, 1) => Some(lock(&self.dernier).to_vec()),
            (1, 3) => Some([&[id][..], &self.m.donnees(id)?].concat()),
            (9, t) => {
                if t == 2 && id == 2 && data.len() > 1 {
                    self.sortie(3, data);
                }
                // Les écritures en mémoire (profils d'une Edge, calibrage) ne passent pas.
                (t != 3 || !matches!(id, 0x80 | 0x60..=0x62)).then(Vec::new)
            }
            (10 | 11, _) => Some(vec![]),
            (2, _) => Some(vec![0]),
            (3, _) => Some(vec![1]),
            _ => None,
        }
    }

    fn son(&self, q: &Demande, data: &[u8]) -> Option<Vec<u8>> {
        let (quoi, qui) = (q.valeur >> 8, q.index >> 8);
        let i = match qui {
            2 => 0,
            5 => 1,
            _ => return None,
        };
        match (q.quoi, quoi) {
            (1, 1) if !data.is_empty() => {
                lock(&self.muet)[i] = data[0] != 0;
                self.m.regle(self.silences(Etat::default()));
                Some(vec![])
            }
            (1, 2) if data.len() >= 2 => {
                let v = i16::from_le_bytes([data[0], data[1]]);
                lock(&self.volume)[i] = v;
                let e = Etat::default();
                self.m.regle(if i == 0 { e.flag(0, 4).flag(0, 5).put(4, niveau(v)).put(5, niveau(v)) } else { e.flag(0, 6).put(6, (v as f32 / 256.0).clamp(0.0, 64.0) as u8) });
                Some(vec![])
            }
            (1, _) => None,
            (_, 1) => Some(vec![lock(&self.muet)[i] as u8]),
            (r, 2) => {
                let v: i16 = match (r, i) {
                    (0x81, _) => lock(&self.volume)[i],
                    (0x82, 0) => -25600,
                    (0x83, 1) => 0x3000,
                    (0x82 | 0x83, _) => 0,
                    (0x84, 0) => 0x100,
                    (0x84, _) => 0x7A,
                    _ => return None,
                };
                Some(v.to_le_bytes().to_vec())
            }
            _ => None,
        }
    }
}

/// Décibels de Windows vers le volume de la manette.
fn niveau(v: i16) -> u8 {
    (100.0 + v as f32 / 256.0).clamp(0.0, 100.0) as u8
}

impl Manette for DualSense {
    fn etat(&self, s: &Brut) -> (u8, Vec<u8>) {
        let p = s[9] & 4 != 0;
        if p && !self.presse.swap(p, Relaxed) {
            let c = !self.coupe.fetch_xor(true, Relaxed);
            self.m.regle(self.silences(Etat::default().mic_light(c as u8)));
        }
        self.presse.store(p, Relaxed);
        let mut r = [0u8; 64];
        r[0] = 1;
        r[1..].copy_from_slice(s);
        // Branchée par câble, données et courant.
        r[54] |= 0x18;
        *lock(&self.dernier) = r;
        (4, r.to_vec())
    }
}

impl Appareil for DualSense {
    fn ids(&self) -> [u16; 3] {
        [0x054C, 0x0CE6, 0x0100]
    }
    fn interfaces(&self) -> &'static [[u8; 3]] {
        &[[1, 1, 0], [1, 2, 0], [1, 2, 0], [3, 0, 0]]
    }
    fn controle(&self, s: &[u8; 8], data: &[u8]) -> Option<Vec<u8>> {
        let q = lire(s);
        match (q.genre, q.cible, q.index as u8) {
            (0, ..) => self.norme(&q),
            (1, 1, 3) => self.hid(&q, data),
            (1, 1, 0) => self.son(&q, data),
            // Cadence du son : 48 kHz.
            (1, 2, _) => Some(if q.sens { vec![0x80, 0xBB, 0] } else { vec![] }),
            _ => None,
        }
    }
    fn sortie(&self, ep: u8, data: &[u8]) {
        if ep == 3 && data.len() > 1 && data[0] == 2 {
            let mut e = Etat::default();
            let n = (data.len() - 1).min(e.0.len());
            e.0[..n].copy_from_slice(&data[1..1 + n]);
            self.m.jeu(e);
        }
    }
    fn cadence(&self, ep: u8) -> bool {
        matches!(ep, 1 | 2)
    }
    fn son_sortie(&self, data: &[u8]) {
        if lock(&self.alt)[1] != 0 {
            let f = |b: &[u8], i: usize| i16::from_le_bytes([b[i * 2], b[i * 2 + 1]]) as f32 / 32768.0;
            let s: Vec<[f32; 4]> = data.chunks_exact(8).map(|b| std::array::from_fn(|i| f(b, i))).collect();
            self.m.joue(&s);
        }
    }
    fn son_taille(&self) -> usize {
        192
    }
    fn son_entree(&self, data: &mut [u8]) {
        let mut b = [0i16; 48];
        let n = (data.len() / 4).min(48);
        self.m.parle(&mut b[..n]);
        if !self.coupe.load(Relaxed) {
            for (o, v) in data.chunks_exact_mut(4).zip(b) {
                let [x, y] = v.to_le_bytes();
                o.copy_from_slice(&[x, y, x, y]);
            }
        }
    }
    fn debranchee(&self) {
        *lock(&self.alt) = [0; 4];
        self.m.haut_parleur(false);
        self.m.micro(false);
    }
}

// ——— DualShock 4 ———

pub struct DualShock4 {
    m: Arc<dyn Vraie>,
    adresse: [u8; 6],
    dernier: Mutex<Vec<u8>>,
    suite: Mutex<(u8, u8, [u8; 4])>,
}

impl DualShock4 {
    pub fn new(m: Arc<dyn Vraie>, pc: &str) -> Self {
        let h = hash(pc).to_le_bytes();
        Self { m, adresse: [h[0], h[1], h[2], h[3], 0x5A, 0x1C], dernier: Mutex::new(ds4_repos()), suite: Mutex::default() }
    }

    fn calibrage(&self) -> Vec<u8> {
        let mut c = vec![0u8; 37];
        c[0] = 2;
        match self.m.donnees(5).filter(|b| b.len() >= 34) {
            // Les mêmes mesures, dans l'ordre d'une DualShock 4.
            Some(b) => {
                for (to, from, n) in [(1, 0, 6), (7, 6, 2), (9, 10, 2), (11, 14, 2), (13, 8, 2), (15, 12, 2), (17, 16, 2), (19, 18, 16)] {
                    c[to..to + n].copy_from_slice(&b[from..from + n]);
                }
                c[35] = 0x0C;
            }
            None => c[1..].copy_from_slice(d::DS4_CALIBRAGE),
        }
        c
    }

    fn message(&self, b: &[u8]) {
        if b.len() < 11 || b[0] != 5 {
            return;
        }
        if b[1] & 1 != 0 {
            self.m.moteurs(b[5], b[4]);
        }
        if b[1] & 2 != 0 {
            self.m.lumiere(Rgb::new(b[6], b[7], b[8]));
        }
    }

    fn lecture(&self, id: u8) -> Option<Vec<u8>> {
        match id {
            0x02 => Some(self.calibrage()),
            0xA3 => Some([&[0xA3][..], d::DS4_MICROLOGICIEL].concat()),
            0x12 => Some([&[0x12][..], &self.adresse, &[8, 0x25, 0, 0, 0, 0, 0, 0, 0]].concat()),
            0x81 => Some([&[0x81][..], &self.adresse].concat()),
            _ => None,
        }
    }
}

fn ds4_repos() -> Vec<u8> {
    let mut r = vec![0u8; 64];
    r[..6].copy_from_slice(&[1, 0x80, 0x80, 0x80, 0x80, 8]);
    (r[35], r[39]) = (0x80, 0x80);
    r
}

fn ds4_rapport(s: &Brut, suite: u8, doigts: u8) -> Vec<u8> {
    let mut r = vec![0u8; 64];
    r[0] = 1;
    r[1..5].copy_from_slice(&s[..4]);
    (r[5], r[6], r[7], r[8], r[9]) = (s[7], s[8], s[9] & 3 | suite << 2, s[4], s[5]);
    let t = u32::from_le_bytes([s[27], s[28], s[29], s[30]]) / 16;
    r[10..12].copy_from_slice(&(t as u16).to_le_bytes());
    r[13..25].copy_from_slice(&s[15..27]);
    let (etat, niveau) = (s[52] >> 4, (s[52] & 15).min(10));
    let cable = matches!(etat, 1 | 2);
    r[30] = if etat == 2 { 11 } else { niveau } | (cable as u8) << 4 | (s[53] & 1) << 5 | (s[53] >> 1 & 1) << 6;
    (r[33], r[34]) = (1, doigts);
    for f in 0..2 {
        let (a, o) = (&s[32 + f * 4..36 + f * 4], 35 + f * 4);
        // Le pavé de la DualShock 4 a moins de lignes.
        let y = (a[2] as u32 >> 4 | (a[3] as u32) << 4) * 943 / entree::TOUCH_H as u32;
        let y = y.min(942);
        r[o..o + 4].copy_from_slice(&[a[0], a[1], a[2] & 15 | (y as u8 & 15) << 4, (y >> 4) as u8]);
    }
    r
}

impl Manette for DualShock4 {
    fn etat(&self, s: &Brut) -> (u8, Vec<u8>) {
        let mut n = lock(&self.suite);
        if s[32..36] != n.2 {
            n.2.copy_from_slice(&s[32..36]);
            n.1 = n.1.wrapping_add(1);
        }
        let r = ds4_rapport(s, n.0, n.1);
        n.0 = (n.0 + 1) & 0x3F;
        *lock(&self.dernier) = r.clone();
        (4, r)
    }
}

impl Appareil for DualShock4 {
    fn ids(&self) -> [u16; 3] {
        [0x054C, 0x09CC, 0x0100]
    }
    fn interfaces(&self) -> &'static [[u8; 3]] {
        &[[3, 0, 0]]
    }
    fn controle(&self, s: &[u8; 8], data: &[u8]) -> Option<Vec<u8>> {
        let q = lire(s);
        match (q.genre, q.cible, q.quoi, q.valeur >> 8) {
            (1, 1, 1, 1) => Some(lock(&self.dernier).clone()),
            (1, 1, 1, 3) => self.lecture(q.valeur as u8),
            (1, 1, 9, t) => {
                if t == 2 {
                    self.message(data);
                }
                Some(vec![])
            }
            (1, 1, 10 | 11, _) => Some(vec![]),
            (1, 1, 2, _) => Some(vec![0]),
            (1, 1, 3, _) => Some(vec![1]),
            (0, _, 0, _) => Some(vec![0, 0]),
            (0, _, 1 | 3 | 5 | 9 | 11, _) => Some(vec![]),
            (0, _, 8, _) => Some(vec![1]),
            (0, _, 10, _) => Some(vec![0]),
            (0, 1, 6, _) => manette_hid(&q, d::DS4_RAPPORT, d::DS4_CONFIG, 18..27),
            (0, _, 6, 1) => Some(d::DS4_APPAREIL.to_vec()),
            (0, _, 6, 2) => Some(d::DS4_CONFIG.to_vec()),
            (0, _, 6, 3) => texte(&["Sony Interactive Entertainment", "Wireless Controller"], q.valeur as u8),
            _ => None,
        }
    }
    fn sortie(&self, ep: u8, data: &[u8]) {
        if ep == 3 {
            self.message(data);
        }
    }
    fn debranchee(&self) {
        self.m.moteurs(0, 0);
    }
}

// ——— Xbox 360 ———

pub struct Xbox360 {
    m: Arc<dyn Vraie>,
    serie: String,
    dernier: Mutex<Vec<u8>>,
}

impl Xbox360 {
    pub fn new(m: Arc<dyn Vraie>, pc: &str) -> Self {
        Self { m, serie: format!("OP{}", &format!("{:08X}", hash(pc))[..6]), dernier: Mutex::new(xbox_rapport(None)) }
    }
}

fn xbox_rapport(s: Option<&Brut>) -> Vec<u8> {
    let mut r = vec![0u8; 20];
    r[1] = 20;
    let Some(s) = s else { return r };
    let (h, a, b) = (s[7] & 15, s[8], s[9]);
    let bits = |l: &[bool]| l.iter().enumerate().fold(0u8, |m, (i, on)| m | (*on as u8) << i);
    let on = |v: u8, i: u8| v >> i & 1 != 0;
    // Haut, bas, gauche, droite, menu, retour, sticks enfoncés.
    r[2] = bits(&[matches!(h, 7 | 0 | 1), matches!(h, 3..=5), matches!(h, 5..=7), matches!(h, 1..=3), on(a, 5), on(a, 4), on(a, 6), on(a, 7)]);
    // LB, RB, guide, rien, A, B, X, Y.
    r[3] = bits(&[on(a, 0), on(a, 1), on(b, 0), false, on(s[7], 5), on(s[7], 6), on(s[7], 4), on(s[7], 7)]);
    (r[4], r[5]) = (s[4], s[5]);
    for i in 0..4 {
        let v = s[i] as i32 * 257 - 32768;
        let v = if i % 2 == 1 { -1 - v } else { v };
        r[6 + i * 2..8 + i * 2].copy_from_slice(&(v as i16).to_le_bytes());
    }
    r
}

impl Manette for Xbox360 {
    fn etat(&self, s: &Brut) -> (u8, Vec<u8>) {
        let r = xbox_rapport(Some(s));
        *lock(&self.dernier) = r.clone();
        (1, r)
    }
}

impl Appareil for Xbox360 {
    fn ids(&self) -> [u16; 3] {
        [0x045E, 0x028E, 0x0114]
    }
    fn interfaces(&self) -> &'static [[u8; 3]] {
        &[[0xFF, 0x5D, 1], [0xFF, 0x5D, 3], [0xFF, 0x5D, 2], [0xFF, 0xFD, 0x13]]
    }
    fn controle(&self, s: &[u8; 8], _: &[u8]) -> Option<Vec<u8>> {
        let q = lire(s);
        match (q.genre, q.quoi, q.valeur >> 8) {
            (1, 1, _) => Some(lock(&self.dernier).clone()),
            (0, 0, _) => Some(vec![if q.cible == 0 { 2 } else { 0 }, 0]),
            (0, 1 | 3 | 5 | 9 | 11, _) => Some(vec![]),
            (0, 8, _) => Some(vec![1]),
            (0, 10, _) => Some(vec![0]),
            (0, 6, 1) => Some(d::XBOX_APPAREIL.to_vec()),
            (0, 6, 2) => Some(d::XBOX_CONFIG.to_vec()),
            (0, 6, 3) => texte(&["©Microsoft Corporation", "Controller", &self.serie, "Xbox Security Method 3, Version 1.00, © 2005 Microsoft Corporation. All rights reserved."], q.valeur as u8),
            _ => None,
        }
    }
    fn sortie(&self, ep: u8, b: &[u8]) {
        match b {
            [0, 8, _, lourd, leger, ..] if ep == 2 => self.m.moteurs(*lourd, *leger),
            [1, 3, n, ..] if ep == 2 => self.m.joueur(match n {
                6..=9 => n - 5,
                2..=5 => n - 1,
                _ => 0,
            }),
            _ => {}
        }
    }
    fn debranchee(&self) {
        self.m.moteurs(0, 0);
    }
}
