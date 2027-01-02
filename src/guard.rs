//! Le garde-fou : dernière barrière avant l'USB.
//!
//! 1. L'appareil publie lui-même la liste des messages qu'il accepte (son
//!    « descripteur HID »). OpenPeriph la lit et n'envoie rien qui n'y figure pas.
//! 2. Seules les commandes de la liste ci-dessous passent. Tout le reste est
//!    bloqué, surtout ce qui écrirait dans une mémoire permanente, même si un
//!    pilote d'OpenPeriph se trompe.
//! 3. Un appareil décrit par un fichier ne peut recevoir que les messages exacts
//!    de ce fichier : seuls les octets de couleur peuvent varier.

use crate::device::{DeviceError, Res};
use crate::transport::Transport;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Way {
    Write,
    Feature,
}

/// Taille en octets (sans l'identifiant) de chaque message que l'appareil accepte.
pub type Accepted = HashMap<(Way, u8), usize>;

/// Lit un descripteur HID (norme USB HID 1.11, section 6.2.2).
pub fn parse_descriptor(d: &[u8]) -> Accepted {
    let mut out: HashMap<(Way, u8), usize> = HashMap::new();
    let (mut size, mut count, mut id) = (0usize, 0usize, 0u8);
    let mut stack = vec![];
    let mut i = 0;
    while i < d.len() {
        let head = d[i];
        if head == 0xFE {
            i += 3 + *d.get(i + 1).unwrap_or(&0) as usize;
            continue;
        }
        let n = [0usize, 1, 2, 4][(head & 3) as usize];
        let v = d.get(i + 1..i + 1 + n).unwrap_or(&[]).iter().rev().fold(0usize, |a, b| a << 8 | *b as usize);
        match head & 0xFC {
            0x74 => size = v,
            0x94 => count = v,
            0x84 => id = v as u8,
            0xA4 => stack.push((size, count, id)),
            0xB4 => {
                if let Some(s) = stack.pop() {
                    (size, count, id) = s;
                }
            }
            0x90 => *out.entry((Way::Write, id)).or_default() += size.min(64) * count.min(8192),
            0xB0 => *out.entry((Way::Feature, id)).or_default() += size.min(64) * count.min(8192),
            _ => {}
        }
        i += 1 + n;
    }
    out.values_mut().for_each(|bits| *bits = bits.div_ceil(8));
    out
}

fn starts(d: &[u8], p: &[u8]) -> bool {
    d.starts_with(p)
}

/// Commandes permises, par fabricant. `d[0]` est l'identifiant du message.
pub fn allowed(vid: u16, way: Way, d: &[u8], unlocked: bool) -> bool {
    use Way::*;
    match (vid, way) {
        // SteelSeries : Apex (couleurs, écran, retour à l'éclairage du clavier) et QcK
        (0x1038, Feature) => d[0] == 0 && matches!(d[1], 0x3A | 0x40 | 0x61 | 0x4B | 0x0E),
        (0x1038, Write) => match d[0] {
            0 => matches!(d[1], 0x3B | 0x41 | 0x0D) && d[2..].iter().all(|b| *b == 0),
            // Arctis 5, lumières. « 06 09 » enregistrerait dans le casque : absent, donc bloqué.
            6 => starts(d, &[6, 0x81, 0x43, 1, 0x22]) || starts(d, &[6, 0x81, 0x43, 1, 0x23]) || (starts(d, &[6, 0x8A, 0x42, 0, 0x20]) && matches!(d[5], 0x41 | 0x60 | 0x05)),
            // Arctis 5, puce audio : cinq bandes de l'égaliseur, retour de voix, application
            4 => {
                (starts(d, &[4, 0x40, 0x0B, 0x10]) && matches!(d[4], 0x20 | 0x2B | 0x36 | 0x41 | 0x4C) && d[15] == 3)
                    || (starts(d, &[4, 0x40, 2, 0x12, 0xC6]) && d[5] < 0x80)
                    || starts(d, &[4, 0x40, 1, 0x11, 0x54, 0x9B])
            }
            _ => false,
        },
        // Razer : classe et numéro de commande. Le premier argument à 1 enregistrerait dans l'appareil.
        (0x1532, Feature) => match (d[7], d[8]) {
            (0x0F, 0x02..=0x04) => d[9] == 0,
            (0x03, 0x0A) => d[9] == 5 && d[10] == 0,
            (0x03, 0x0B) => d[9] == 0xFF,
            (0x03, 0x0C) => d[9] == 0,
            (0x03, 0x03) => d[9] == 0,
            (0x00, 0x04) => matches!(d[9], 0 | 3),
            // DPI et fréquence : lire est permis. Régler est gardé par la souris, donc
            // seulement quand l'utilisateur vient de changer la valeur.
            (0x04, 0x81 | 0x85 | 0x86) | (0x00, 0x85 | 0xC0) => true,
            // Paliers du bouton de DPI : un à cinq
            (0x04, 0x06) => unlocked && d[6] == 0x26 && d[9] == 1 && matches!(d[11], 1..=5) && (1..=d[11]).contains(&d[10]),
            (0x04, 0x05) => unlocked && d[6] == 7 && d[9] <= 1,
            (0x04, 0x01) => unlocked && d[6] == 3,
            (0x00, 0x05) => unlocked && d[6] == 1 && matches!(d[9], 1 | 2 | 8),
            (0x00, 0x40) => unlocked && d[6] == 2 && d[9] <= 1 && d[10].is_power_of_two(),
            _ => false,
        },
        // Corsair, ASUS… : voir les pilotes par fichier, comparés octet par octet.
        // Gigabyte : 5E (enregistrer), 47 (persistance), 33 et 34 (calibration) sont absents
        // DualSense : état (câble, Bluetooth), vibrations et son. Aucun message de configuration.
        (0x054C, Write) => matches!((d[0], d.len()), (2, 48) | (0x31, 78) | (0x32, 142) | (0x39, 547)),
        (0x048D, Feature) => d[0] == 0xCC && matches!((d[1], d[2]), (0x20..=0x28, _) | (0x31 | 0x32 | 0x48 | 0x60, 0)),
        _ => false,
    }
}

/// HID++ : l'index d'une fonction change d'une souris à l'autre. Le garde-fou
/// apprend la table en écoutant les réponses de la souris.
fn allowed_hidpp(d: &[u8], index: u8, names: &HashMap<u8, u16>, unlocked: bool) -> bool {
    if d.len() != 20 || d[0] != 0x11 || d[1] != index {
        return false;
    }
    let (f, p) = (d[3] >> 4, &d[4..]);
    if d[2] == 0 {
        return f == 0;
    }
    match (names.get(&d[2]), f) {
        // Couleurs : le paramètre 12 (« garder après l'arrêt ») doit rester à 0
        (Some(0x8070), 0..=2 | 8) => true,
        (Some(0x8070), 3) => p[5..].iter().all(|b| *b == 0),
        // Couleurs, souris et claviers récents : « garder après l'arrêt » reste à 0 aussi.
        // La configuration permanente (3) et les délais de veille (7) sont absents.
        (Some(0x8071), 0) => true,
        (Some(0x8071), 1) => p[12..].iter().all(|b| *b == 0),
        (Some(0x8071), 5) => p[0] == 1 && matches!(p[1], 0 | 3) && p[2] <= 6,
        (Some(0x8071), 8) => p[..2] == [1, 1] && p[2..].iter().all(|b| *b == 0),
        (Some(0x8101), 6) => matches!(p[0], 3 | 5) && p[1..].iter().all(|b| *b == 0),
        // Couleur de chaque touche : envoi et affichage. Rien n'est enregistré.
        (Some(0x8081), 0 | 1 | 7) => true,
        (Some(0x8080), 0..=2 | 5) => true,
        // Nom et type de l'appareil
        (Some(0x0005), 0..=2) => true,
        (Some(0x2201), 1..=3) => true,
        (Some(0x8060), 0..=2) => true,
        // Annonce des boutons : compter, commencer, arrêter. Les réaffecter (4) est absent.
        (Some(0x8110), 0..=2) => true,
        // Témoins de DPI : lire, prendre la main, éteindre ou allumer. Le réglage gardé
        // par la souris (7) ne passe qu'après confirmation.
        (Some(0x1300), 0..=2 | 4 | 6) => true,
        (Some(0x1300), 3) => p[0] <= 1 && p[1..].iter().all(|b| *b == 0),
        (Some(0x1300), 5) => p[1] == 0 && matches!(p[2], 1 | 2) && p[5..].iter().all(|b| *b == 0),
        (Some(0x1300), 7) => unlocked && matches!(p[1], 1 | 2 | 4) && p[2..].iter().all(|b| *b == 0),
        // Mémoire interne : lire est toujours permis, écrire seulement après confirmation
        (Some(0x8100), 0..=2 | 4 | 5) => true,
        (Some(0x8100), 3 | 7 | 8) => unlocked,
        (Some(0x8100), 6) => unlocked && p[0] == 0 && p[1] <= 5,
        _ => false,
    }
}

/// Ce qu'un appareil a le droit de recevoir.
#[derive(Clone)]
pub enum Rules {
    /// Liste de commandes d'un fabricant.
    Vendor(u16),
    /// Logitech : numéro de l'appareil (FF par câble, 1 à 6 derrière un récepteur).
    Hidpp(u8),
    /// Logitech, second canal : seulement les couleurs des touches (appareil, index de la fonction).
    KeysOld(u8, u8),
    /// Norme LampArray : les quatre messages d'éclairage de la norme et leur taille.
    Lamp(Arc<[(u8, usize)]>),
    /// Messages exacts d'un fichier.
    File(Arc<[Model]>),
}

/// Un message permis : chaque octet est fixe, sauf ceux où `mask` vaut 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub way: Way,
    pub bytes: Vec<u8>,
    pub mask: Vec<u8>,
}

impl Model {
    fn fits(&self, way: Way, d: &[u8]) -> bool {
        self.way == way && self.bytes.len() == d.len() && d.iter().zip(&self.bytes).zip(&self.mask).all(|((a, b), m)| a & m == b & m)
    }
}

pub struct Guard {
    inner: Box<dyn Transport>,
    rules: Rules,
    accepted: Option<Accepted>,
    unlocked: bool,
    names: HashMap<u8, u16>,
    asked: Option<u16>,
}

impl Guard {
    pub fn new(inner: Box<dyn Transport>, rules: Rules) -> Self {
        let accepted = inner.descriptor().map(|d| parse_descriptor(&d));
        Self { inner, rules, accepted, unlocked: false, names: HashMap::new(), asked: None }
    }

    fn check(&mut self, way: Way, d: &[u8]) -> Res<()> {
        let head = |n: usize| d.iter().take(n).map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
        let ok = match &self.rules {
            // Au moins 16 octets : les règles peuvent lire les premiers sans déborder.
            Rules::Vendor(v) => d.len() >= 16 && allowed(*v, way, d, self.unlocked),
            Rules::Hidpp(i) => way == Way::Write && allowed_hidpp(d, *i, &self.names, self.unlocked),
            Rules::KeysOld(i, f) => way == Way::Write && d.len() == 64 && d[..3] == [0x12, *i, *f] && d[3] >> 4 == 3 && d[4..7] == [0, 1, 0] && d[7] <= 14,
            Rules::Lamp(ids) => way == Way::Feature && !d.is_empty() && ids.contains(&(d[0], d.len() - 1)),
            Rules::File(m) => m.iter().any(|m| m.fits(way, d)),
        };
        if !ok {
            return Err(DeviceError::Blocked(format!("commande hors de la liste permise ({})", head(12))));
        }
        if let Some(a) = &self.accepted {
            match a.get(&(way, d[0])) {
                None => return Err(DeviceError::Blocked(format!("l'appareil ne déclare pas accepter le message {:02X}", d[0]))),
                Some(n) if d.len() - 1 > *n => return Err(DeviceError::Blocked(format!("message {:02X} de {} octets, l'appareil en accepte {n}", d[0], d.len() - 1))),
                _ => {}
            }
        }
        if matches!(self.rules, Rules::Hidpp(_)) && d[2] == 0 {
            self.asked = Some(u16::from_be_bytes([d[4], d[5]]));
        }
        Ok(())
    }
}

impl Transport for Guard {
    fn write(&mut self, data: &[u8]) -> Res<()> {
        self.check(Way::Write, data)?;
        self.inner.write(data)
    }
    fn feature(&mut self, data: &[u8]) -> Res<()> {
        self.check(Way::Feature, data)?;
        self.inner.feature(data)
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> Res<usize> {
        self.inner.get_feature(buf)
    }
    fn read(&mut self, buf: &mut [u8], timeout_ms: i32) -> Res<usize> {
        let n = self.inner.read(buf, timeout_ms)?;
        // Réponse à « où est la fonction X ? » : on note l'index.
        let Rules::Hidpp(index) = self.rules else { return Ok(n) };
        if n >= 5 && buf[0] == 0x11 && buf[1] == index && buf[2] == 0 && buf[3] >> 4 == 0 && buf[4] != 0 {
            if let Some(id) = self.asked.take() {
                self.names.insert(buf[4], id);
            }
        }
        Ok(n)
    }
    fn unlock(&mut self, on: bool) {
        self.unlocked = on;
        self.inner.unlock(on);
    }
    fn descriptor(&self) -> Option<Vec<u8>> {
        self.inner.descriptor()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Sim;

    #[test]
    fn descripteur() {
        // Message 6 en sortie (36 octets), message 4 en sortie (38), message sans numéro en « feature » (642)
        let d = [
            0x06, 0, 0xFF, 0x09, 1, 0xA1, 1, 0x85, 6, 0x75, 8, 0x95, 36, 0x91, 2, 0xA4, 0x85, 4, 0x95, 38, 0x91, 2, 0xB4, 0x95, 2, 0x91, 2, 0xC0, //
        ];
        let a = parse_descriptor(&d);
        assert_eq!((a[&(Way::Write, 6)], a[&(Way::Write, 4)]), (38, 38));
        let a = parse_descriptor(&[0x75, 8, 0x96, 0x82, 0x02, 0xB1, 2, 0x95, 64, 0x91, 2]);
        assert_eq!((a[&(Way::Feature, 0)], a[&(Way::Write, 0)]), (642, 64));
        // Des octets au hasard ne font jamais planter la lecture.
        let mut x = 1u32;
        for n in 0..500 {
            let v: Vec<u8> = (0..n % 90).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect();
            parse_descriptor(&v);
        }
    }

    #[test]
    fn commandes_dangereuses_bloquees() {
        let pad = |b: &[u8], n: usize| { let mut v = b.to_vec(); v.resize(n, 0); v };
        let blocked = |vid, way, d: Vec<u8>| {
            let (s, log) = Sim::silent().logged();
            let mut g = Guard::new(Box::new(s), if vid == 0x046D { Rules::Hidpp(0xFF) } else { Rules::Vendor(vid) });
            let r = if way == Way::Write { g.write(&d) } else { g.feature(&d) };
            assert!(matches!(r, Err(DeviceError::Blocked(_))), "{vid:04x} {:02x?}", &d[..8]);
            assert!(log.lock().unwrap().is_empty());
        };
        blocked(0x1038, Way::Write, pad(&[6, 9], 39)); // enregistrer dans le casque
        blocked(0x1038, Way::Write, pad(&[4, 0x40, 0x0B, 0x10, 0x20], 39)); // filtre incomplet
        blocked(0x1038, Way::Write, pad(&[4, 0x40, 1, 0x11, 0x55, 1], 39)); // registre inconnu
        for c in 0..=255u8 {
            if ![0x3A, 0x40, 0x61, 0x4B, 0x0E].contains(&c) {
                blocked(0x1038, Way::Feature, pad(&[0, c], 643));
            }
            if !(0x20..=0x28).contains(&c) && ![0x31, 0x32, 0x48, 0x60].contains(&c) {
                blocked(0x048D, Way::Feature, pad(&[0xCC, c], 64)); // dont 5E, 47, 33, 34
            }
        }
        let mut r = pad(&[0], 91);
        (r[7], r[8], r[9]) = (0x0F, 0x02, 1); // effet Razer enregistré
        blocked(0x1532, Way::Feature, r);
        blocked(0x046D, Way::Write, pad(&[0x11, 0xFF, 5, 0x6B], 20)); // fonction inconnue
        blocked(0x046D, Way::Write, pad(&[0x10, 0xFF, 0x81, 0xF1], 20)); // mise à jour du micrologiciel
        blocked(0x1234, Way::Write, pad(&[0], 64)); // marque inconnue
        // Souris Logitech : réaffecter les boutons, effets inconnus et réglage gardé des témoins
        let names = HashMap::from([(6, 0x8110), (7, 0x1300)]);
        let ok = |d: &[u8], open| allowed_hidpp(&pad(d, 20), 0xFF, &names, open);
        assert!(ok(&[0x11, 0xFF, 7, 0x5B, 1, 0, 2, 0, 0xFF], false) && ok(&[0x11, 0xFF, 6, 0x1B], false) && ok(&[0x11, 0xFF, 7, 0x7B, 1, 2], true));
        for d in [&[0x11, 0xFF, 6, 0x4B, 1][..], &[0x11, 0xFF, 7, 0x5B, 1, 0, 0x80], &[0x11, 0xFF, 7, 0x7B, 1, 2], &[0x11, 0xFF, 7, 0x3B, 2]] {
            assert!(!ok(d, false), "{d:02x?}");
        }
    }

    #[test]
    fn refuse_ce_que_l_appareil_ne_declare_pas() {
        let mut s = Sim::silent();
        s.descriptor = Some(vec![0x75, 8, 0x95, 64, 0x91, 2]); // seulement un message de sortie
        let mut g = Guard::new(Box::new(s), Rules::Vendor(0x1038));
        let mut d = vec![0u8; 643];
        d[1] = 0x3A;
        assert!(matches!(g.feature(&d), Err(DeviceError::Blocked(_))));
        let mut d = vec![0u8; 65];
        d[1] = 0x3B;
        assert!(g.write(&d).is_ok());
        d.push(0);
        assert!(g.write(&d).is_err(), "trop long");
    }
}
