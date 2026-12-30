//! Testeur de touches. Il réunit ce que voient les deux portes d'entrée de Windows : l'écoute du
//! clavier, et la lecture brute, qui connaît l'appareil et voit aussi les touches hors norme.
//!
//! Tout reste en mémoire, seulement pendant un test, et disparaît en quittant la page.

#![cfg_attr(not(windows), allow(dead_code))]

use crate::keymap;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub enum Raw {
    /// Vu par l'écoute du clavier. Muette quand la fenêtre d'OpenPeriph est au premier plan et lit en brut.
    Hook { vk: u16, scan: u16, ext: bool, down: bool, injected: bool },
    /// Lecture brute d'un clavier. `dev` : « 1038:161C », vide si inconnu.
    Key { dev: String, vk: u16, scan: u16, ext: bool, down: bool },
    /// Message d'une touche hors clavier : multimédia (page 0x0C) ou propre à la marque.
    Hid { dev: String, page: u16, usage: u16, data: Vec<u8> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub at: Instant,
    /// Code de la touche ; 0 pour un signal hors clavier.
    pub code: u16,
    pub vk: u16,
    pub scan: u16,
    pub ext: bool,
    pub hits: u32,
    pub dev: String,
    pub signal: String,
    /// Windows l'a vue enfoncée : aucun logiciel ne l'a retenue.
    pub hook: bool,
    pub raw: bool,
    pub injected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    Good,
    /// Le clavier l'envoie, mais Windows ne la voit jamais enfoncée.
    Stolen,
    /// Vue une seule fois, trop brièvement pour conclure.
    Again,
    /// Un logiciel l'a fabriquée.
    Injected,
    /// Hors du clavier standard : utilisable, mais impossible à bloquer.
    Special,
    /// Trop tôt pour conclure.
    Wait,
}

const TOGETHER: Duration = Duration::from_millis(200);
const MAX: usize = 30;

#[derive(Default)]
pub struct Probe {
    pub rows: VecDeque<Row>,
    /// Appareils qui parlent sans arrêt : leurs messages ne sont pas des touches.
    pub muted: Vec<String>,
    last: HashMap<String, (Vec<u8>, Instant)>,
    rate: HashMap<String, (Instant, u32)>,
    held: Vec<(u16, bool)>,
}

/// Source d'un signal : appareil et groupe de touches.
pub fn source(dev: &str, page: u16, usage: u16) -> String {
    format!("{dev}:{page:04X}:{usage:04X}")
}

/// Nom complet d'un signal, tel qu'il est enregistré. `None` si tout est relâché.
pub fn signal(dev: &str, page: u16, usage: u16, data: &[u8]) -> Option<String> {
    // Le premier octet est le numéro du message, pas une touche.
    if data.len() < 2 || data[1..].iter().all(|b| *b == 0) {
        return None;
    }
    let end = data.iter().rposition(|b| *b != 0).map_or(1, |i| i + 1);
    Some(format!("{}={}", source(dev, page, usage), data[..end].iter().map(|b| format!("{b:02X}")).collect::<String>()))
}

/// Groupe de touches à écouter pour un signal enregistré.
pub fn group(signal: &str) -> Option<(u16, u16)> {
    let mut p = signal.split('=').next()?.rsplit(':');
    let usage = u16::from_str_radix(p.next()?, 16).ok()?;
    Some((u16::from_str_radix(p.next()?, 16).ok()?, usage))
}

fn media(code: u16) -> bool {
    (0xA6..=0xB7).contains(&code)
}

impl Probe {
    pub fn push(&mut self, e: Raw, now: Instant) {
        match e {
            Raw::Hook { vk, scan, ext, down, injected } => self.key(keymap::code(vk, scan, ext), (vk, scan, ext), down, None, injected, now),
            // Le début d'une séquence longue : la vraie touche suit.
            Raw::Key { vk: 0xFF, .. } => {}
            Raw::Key { dev, vk, scan, ext, down } => self.key(keymap::code(vk, scan, ext), (vk, scan, ext), down, Some(dev), false, now),
            Raw::Hid { dev, page, usage, data } => self.hid(dev, page, usage, data, now),
        }
    }

    fn key(&mut self, code: u16, (vk, scan, ext): (u16, u16, bool), down: bool, dev: Option<String>, injected: bool, now: Instant) {
        let from = (code, dev.is_some());
        if !down {
            self.held.retain(|h| *h != from);
            return;
        }
        if self.held.contains(&from) {
            return; // répétition automatique
        }
        self.held.push(from);
        let raw = dev.is_some();
        // L'autre porte vient-elle d'annoncer le même appui ?
        let near = |r: &&mut Row| now.saturating_duration_since(r.at) < TOGETHER;
        if let Some(r) = self.rows.iter_mut().filter(near).find(|r| r.code == code && if raw { r.hook && !r.raw } else { r.raw && !r.hook }) {
            r.hook |= !raw;
            r.raw |= raw;
            r.injected |= injected;
            if let Some(d) = dev.filter(|d| !d.is_empty()) {
                r.dev = d;
            }
            return;
        }
        // Une touche multimédia arrive aussi comme signal : c'est le même appui.
        if let Some(r) = self.rows.iter_mut().filter(near).find(|r| media(code) && r.code == 0 && r.signal.contains(":000C:")) {
            (r.code, r.vk, r.scan, r.ext, r.hook, r.raw) = (code, vk, scan, ext, !raw, raw);
            return;
        }
        self.add(Row { at: now, code, vk, scan, ext, hits: 1, dev: dev.unwrap_or_default(), signal: String::new(), hook: !raw, raw, injected });
    }

    fn hid(&mut self, dev: String, page: u16, usage: u16, data: Vec<u8>, now: Instant) {
        let from = source(&dev, page, usage);
        if self.muted.contains(&from) {
            return;
        }
        let r = self.rate.entry(from.clone()).or_insert((now, 0));
        if now.saturating_duration_since(r.0) > Duration::from_secs(2) {
            *r = (now, 0);
        }
        r.1 += 1;
        if r.1 > 40 {
            self.rows.retain(|x| x.code != 0 || !x.signal.starts_with(&from));
            self.muted.push(from);
            return;
        }
        let same = self.last.insert(from, (data.clone(), now)).is_some_and(|(d, at)| d == data && now.saturating_duration_since(at) < TOGETHER);
        let Some(signal) = signal(&dev, page, usage, &data) else { return };
        if same {
            return;
        }
        if page == 0x0C {
            if let Some(r) = self.rows.iter_mut().find(|r| media(r.code) && now.saturating_duration_since(r.at) < TOGETHER) {
                (r.signal, r.dev) = (signal, dev);
                return;
            }
        }
        self.add(Row { at: now, code: 0, vk: 0, scan: 0, ext: false, hits: 1, dev, signal, hook: false, raw: true, injected: false });
    }

    /// Demande à Windows si les touches qui viennent d'arriver sont bien enfoncées.
    pub fn confirm(&mut self, down: &dyn Fn(u16) -> bool) {
        for r in self.rows.iter_mut().filter(|r| r.code != 0 && !r.hook && self.held.contains(&(r.code, true))) {
            r.hook = r.code >= keymap::UNKNOWN || down(r.code & 0xFF);
        }
    }

    /// La même touche remonte en tête plutôt que de remplir la liste.
    fn add(&mut self, mut r: Row) {
        if let Some(i) = self.rows.iter().position(|x| x.code == r.code && (r.code != 0 || x.signal == r.signal)) {
            if let Some(old) = self.rows.remove(i) {
                r.hits = old.hits + 1;
                r.hook |= old.hook;
                r.raw |= old.raw;
                if r.dev.is_empty() {
                    r.dev = old.dev;
                }
                if r.signal.is_empty() {
                    r.signal = old.signal;
                }
            }
        }
        // Un appareil bavard ne doit pas chasser les vraies touches.
        if let Some((from, _)) = r.signal.split_once('=').filter(|_| r.code == 0) {
            let old: Vec<usize> = self.rows.iter().enumerate().filter(|(_, x)| x.code == 0 && x.signal.starts_with(from)).map(|x| x.0).skip(5).collect();
            for i in old.into_iter().rev() {
                self.rows.remove(i);
            }
        }
        self.rows.push_front(r);
        self.rows.truncate(MAX);
    }
}

impl Row {
    pub fn verdict(&self, now: Instant) -> Verdict {
        match (self.code, self.hook) {
            (0, _) => Verdict::Special,
            (_, true) if self.injected && !self.raw => Verdict::Injected,
            (_, true) => Verdict::Good,
            _ if now.saturating_duration_since(self.at) < TOGETHER * 2 => Verdict::Wait,
            _ if self.hits < 3 => Verdict::Again,
            _ => Verdict::Stolen,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "1038:161C";

    fn hook(vk: u16, scan: u16, down: bool) -> Raw {
        Raw::Hook { vk, scan, ext: false, down, injected: false }
    }
    fn key(vk: u16, scan: u16, down: bool) -> Raw {
        Raw::Key { dev: DEV.into(), vk, scan, ext: false, down }
    }
    fn hid(page: u16, data: &[u8]) -> Raw {
        Raw::Hid { dev: DEV.into(), page, usage: 1, data: data.into() }
    }

    #[test]
    fn pause_vue_par_les_deux_portes() {
        let (mut p, t) = (Probe::default(), Instant::now());
        let ms = |n| t + Duration::from_millis(n);
        // La lecture brute annonce Pause en deux morceaux.
        for (n, e) in [(0, hook(0x13, 0x45, true)), (1, key(0x13, 0x1D, true)), (2, key(0xFF, 0x45, true)), (60, hook(0x13, 0x45, true)), (90, hook(0x13, 0x45, false)), (91, key(0x13, 0x1D, false))] {
            p.push(e, ms(n));
        }
        assert_eq!(p.rows.len(), 1);
        let r = &p.rows[0];
        assert_eq!((r.code, r.hits, r.dev.as_str(), r.verdict(ms(100))), (0x13, 1, DEV, Verdict::Good));
        p.push(hook(0x13, 0x45, true), ms(900));
        assert_eq!((p.rows.len(), p.rows[0].hits, p.rows[0].dev.as_str()), (1, 2, DEV));
    }

    #[test]
    fn touche_retenue_ou_fabriquee() {
        let (mut p, t) = (Probe::default(), Instant::now());
        p.push(key(0x13, 0x1D, true), t);
        assert_eq!(p.rows[0].verdict(t), Verdict::Wait);
        let at = |n| t + Duration::from_secs(n);
        assert_eq!(p.rows[0].verdict(at(1)), Verdict::Again, "un seul appui bref ne prouve rien");
        for n in 1..3 {
            p.push(key(0x13, 0x1D, false), at(n));
            p.push(key(0x13, 0x1D, true), at(n));
            p.confirm(&|_| false);
        }
        assert_eq!(p.rows[0].verdict(at(9)), Verdict::Stolen);
        // Windows la voit enfoncée une fois : plus aucun doute, même ensuite.
        p.confirm(&|vk| vk == 0x13);
        p.push(key(0x13, 0x1D, false), at(10));
        p.push(key(0x13, 0x1D, true), at(11));
        assert_eq!(p.rows[0].verdict(at(20)), Verdict::Good);
        p.push(Raw::Hook { vk: 0x41, scan: 0x1E, ext: false, down: true, injected: true }, t);
        assert_eq!(p.rows[0].verdict(t), Verdict::Injected);
    }

    #[test]
    fn signaux_de_la_marque() {
        let (mut p, t) = (Probe::default(), Instant::now());
        let ms = |n| t + Duration::from_millis(n);
        p.push(hid(0xFFC0, &[1, 0, 0x42, 0, 0]), t);
        p.push(hid(0xFFC0, &[1, 0, 0, 0, 0]), ms(80));
        assert_eq!((p.rows.len(), p.rows[0].signal.as_str(), p.rows[0].verdict(ms(900))), (1, "1038:161C:FFC0:0001=010042", Verdict::Special));
        assert_eq!(group(&p.rows[0].signal), Some((0xFFC0, 1)));
        // Une touche multimédia n'apparaît qu'une fois, dans les deux ordres possibles.
        p.push(hid(0x0C, &[2, 0xCD, 0]), ms(1000));
        p.push(hook(0xB3, 0, true), ms(1010));
        p.push(hook(0xAF, 0, true), ms(2000));
        p.push(hid(0x0C, &[2, 0xE9, 0]), ms(2010));
        assert_eq!(p.rows.iter().map(|r| r.code).collect::<Vec<_>>(), [0xAF, 0xB3, 0]);
        // Un appareil bavard n'est pas une touche.
        for i in 0..60u8 {
            p.push(hid(0xFF00, &[9, i + 1]), ms(3000 + i as u64 * 10));
        }
        assert_eq!((p.muted.len(), p.rows.len()), (1, 3));
        assert_eq!(signal(DEV, 1, 1, &[7]), None);
    }
}
