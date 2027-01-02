//! LampArray : la norme ouverte d'éclairage HID (page 0x59), celle de l'éclairage
//! dynamique de Windows. Un appareil qui la suit décrit lui-même ses lumières :
//! nombre, position, usage. Aucun pilote particulier n'est nécessaire.
//!
//! Tout passe par des messages « feature », en petit-boutiste, et rien n'est enregistré.
//! Référence : HID Usage Tables 1.5, section 26, et OpenRGB (GPL-2.0-or-later).

use super::{key, Ctx, Entry};
use crate::color::Rgb;
use crate::device::*;
use crate::guard::{self, Rules, Way};
use crate::transport::{Sim, Transport};

pub const PAGE: u16 = 0x59;
const ATTRIBUTES: usize = 0;
const REQUEST: usize = 1;
const RESPONSE: usize = 2;
const UPDATE: usize = 3;
const CONTROL: usize = 4;
/// Usage HID de chaque message et sa taille d'après la norme.
const REPORTS: [(u32, usize); 5] = [(0x02, 22), (0x20, 2), (0x22, 28), (0x50, 50), (0x70, 1)];
const PER_UPDATE: usize = 8;
const MAX_LAMPS: usize = 1024;

pub fn catalog() -> Vec<Entry> {
    vec![Entry { pid: None, open: Box::new(open), ..Entry::new(0, 0, "Appareil LampArray", (-1, PAGE, 1), |_| Err(DeviceError::Unsupported)) }]
}

/// Trouve l'identifiant de chaque message dans le descripteur.
fn reports(d: &[u8]) -> Option<[u8; 5]> {
    let mut found = [0u8; 5];
    let (mut page, mut usage, mut id) = (0u32, 0u32, 0u8);
    // Usage de chaque collection ouverte : l'identifiant du message vient avant ou après.
    let mut stack: Vec<u32> = vec![];
    let mut i = 0;
    while i < d.len() {
        let n = [0usize, 1, 2, 4][(d[i] & 3) as usize];
        let v = d.get(i + 1..i + 1 + n)?.iter().rev().fold(0u32, |a, b| a << 8 | *b as u32);
        let mut note = |u: u32, id: u8| {
            if let (Some(k), true) = (REPORTS.iter().position(|r| PAGE as u32 == u >> 16 && r.0 == u & 0xFFFF), id != 0) {
                found[k] = id;
            }
        };
        match d[i] & 0xFC {
            0x04 => page = v,
            0x08 => usage = if n == 4 { v } else { page << 16 | v },
            0xA0 => {
                stack.push(usage);
                note(usage, id);
            }
            0xC0 => {
                stack.pop();
                id = 0;
            }
            0x84 => {
                id = v as u8;
                if let Some(u) = stack.last() {
                    note(*u, id);
                }
            }
            _ => {}
        }
        i += 1 + n;
    }
    found.iter().all(|r| *r != 0).then_some(found)
}

/// Vérifie, sans rien envoyer, que l'appareil suit bien la norme.
pub fn check(d: Option<Vec<u8>>) -> Result<usize, String> {
    let d = d.ok_or("l'appareil n'a pas donné sa liste de messages")?;
    let ids = reports(&d).ok_or("messages de la norme LampArray incomplets")?;
    let a = guard::parse_descriptor(&d);
    for (id, (_, size)) in ids.iter().zip(REPORTS) {
        match a.get(&(Way::Feature, *id)) {
            Some(n) if *n >= size => {}
            Some(n) => return Err(format!("message {id:02X} : {n} octets au lieu de {size}")),
            None => return Err(format!("message {id:02X} non déclaré par l'appareil")),
        }
    }
    Ok(REPORTS.len())
}

fn open(c: &Ctx) -> Res<Vec<Box<dyn Device>>> {
    check(c.descriptor.clone()).map_err(DeviceError::Protocol)?;
    let ids = c.descriptor.as_deref().and_then(reports).ok_or(DeviceError::Unsupported)?;
    // Seulement trois messages peuvent être envoyés : demander, colorer, prendre ou rendre la main.
    let rules = Rules::Lamp([REQUEST, UPDATE, CONTROL].map(|k| (ids[k], REPORTS[k].1)).as_slice().into());
    let vid_pid = key(c.vid, c.pid);
    Ok(vec![Box::new(LampArray::open((c.transport)(rules)?, ids, vid_pid, c.product)?)])
}

pub struct LampArray {
    t: Box<dyn Transport>,
    ids: [u8; 5],
    desc: DeviceDesc,
    host: bool,
}

impl LampArray {
    fn get<const N: usize>(t: &mut dyn Transport, id: u8) -> Res<[u8; N]> {
        // Certains systèmes exigent la place du plus grand message.
        let mut b = [0u8; 65];
        b[0] = id;
        let n = t.get_feature(&mut b)?;
        if n < N {
            return Err(DeviceError::Protocol(format!("réponse de {n} octets au lieu de {N}")));
        }
        Ok(b[1..=N].try_into().unwrap())
    }

    pub fn open(mut t: Box<dyn Transport>, ids: [u8; 5], key: String, product: &str) -> Res<Self> {
        let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let a = Self::get::<22>(&mut *t, ids[ATTRIBUTES])?;
        let count = u16_at(&a, 0) as usize;
        let (w, h, kind, interval) = (u32_at(&a, 2).max(1) as f32, u32_at(&a, 6).max(1) as f32, u32_at(&a, 14), u32_at(&a, 18));
        if count == 0 || count > MAX_LAMPS {
            return Err(DeviceError::Protocol(format!("nombre de lumières incroyable ({count})")));
        }
        t.feature(&[ids[REQUEST], 0, 0])?;
        let mut leds = vec![];
        for i in 0..count {
            // L'appareil passe tout seul à la lumière suivante.
            let r = Self::get::<28>(&mut *t, ids[RESPONSE])?;
            if u16_at(&r, 0) as usize != i {
                return Err(DeviceError::Protocol("les lumières ne sont pas décrites dans l'ordre".into()));
            }
            leds.push(Led { x: (u32_at(&r, 2) as f32 / w).min(1.0), y: (u32_at(&r, 6) as f32 / h).min(1.0), name: format!("Lumière {}", i + 1) });
        }
        let kind = match kind {
            1 => DeviceKind::Keyboard,
            2 => DeviceKind::Mouse,
            0x0B => DeviceKind::Headset,
            _ => DeviceKind::Other,
        };
        let name = if product.is_empty() { "Appareil LampArray" } else { product };
        // Une image complète = un message par groupe de huit lumières.
        let packets = count.div_ceil(PER_UPDATE) as u32;
        let fps = (1_000_000 / interval.max(1)).clamp(2, 30).min((400 / packets).max(5));
        Ok(Self {
            t,
            ids,
            host: false,
            desc: DeviceDesc {
                key,
                name: name.into(),
                vendor: String::new(),
                kind,
                layout: Layout::Points { ratio: (w / h).clamp(0.4, 4.0) },
                leds,
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: false,
                sound: false,
                fps,
            },
        })
    }
}

impl Device for LampArray {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        if !self.host {
            self.t.feature(&[self.ids[CONTROL], 0])?;
            self.host = true;
        }
        let n = colors.len().min(self.desc.leds.len());
        for (k, part) in colors[..n].chunks(PER_UPDATE).enumerate() {
            let mut b = [0u8; 51];
            // Le dernier message affiche tout d'un coup.
            let last = (k + 1) * PER_UPDATE >= n;
            b[..3].copy_from_slice(&[self.ids[UPDATE], part.len() as u8, last as u8]);
            for (i, c) in part.iter().enumerate() {
                b[3 + i * 2..5 + i * 2].copy_from_slice(&((k * PER_UPDATE + i) as u16).to_le_bytes());
                b[19 + i * 4..23 + i * 4].copy_from_slice(&[c.r, c.g, c.b, 0xFF]);
            }
            self.t.feature(&b)?;
        }
        Ok(())
    }

    fn release(&mut self) {
        let _ = self.t.feature(&[self.ids[CONTROL], 1]);
    }
}

/// Faux appareil : `n` lumières en cercle.
pub fn simulated(n: u16) -> Sim {
    let mut d = vec![0x05, 0x59, 0x09, 0x01, 0xA1, 0x01, 0x15, 0, 0x26, 255, 0, 0x75, 8];
    for (id, (usage, size)) in (1u8..).zip([REPORTS[0], REPORTS[1], REPORTS[2], REPORTS[3], (0x60, 10), REPORTS[4]]) {
        d.extend([0x85, id, 0x09, usage as u8, 0xA1, 0x02, 0x95, size as u8, 0x09, 0x03, 0xB1, 0x02, 0xC0]);
    }
    d.push(0xC0);
    let mut s = Sim::new(|_| None);
    s.descriptor = Some(d);
    let mut a = vec![1u8];
    a.extend(n.to_le_bytes());
    for v in [120_000u32, 60_000, 20_000, 4, 10_000] {
        a.extend(v.to_le_bytes());
    }
    s.reply(a);
    for i in 0..n {
        let t = i as f32 / n as f32 * std::f32::consts::TAU;
        let mut r = vec![3u8];
        r.extend(i.to_le_bytes());
        for v in [(60_000.0 + 60_000.0 * t.cos()) as u32, (30_000.0 + 30_000.0 * t.sin()) as u32, 0, 1000, 1] {
            r.extend(v.to_le_bytes());
        }
        r.extend([255, 255, 255, 1, 1, 0]);
        s.reply(r);
    }
    s
}

pub fn demo() -> Vec<Box<dyn Device>> {
    let s = std::cell::RefCell::new(Some(simulated(24)));
    let descriptor = s.borrow().as_ref().and_then(|s| s.descriptor.clone());
    let c = Ctx { path: "", nth: 0,
        vid: 0x1209,
        pid: 0x0059,
        product: "Anneau LampArray",
        descriptor,
        transport: &|rules| Ok(Box::new(guard::Guard::new(Box::new(s.borrow_mut().take().ok_or(DeviceError::Timeout)?), rules))),
        second: &|_, _| None,
    };
    open(&c).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::tests::{col, reference};
    use crate::guard::Guard;

    #[test]
    fn identique_a_openrgb() {
        let want = &reference(include_str!("../../tests/reference/normes.txt"))["lamparray"];
        let mut s = simulated(19);
        let log = crate::transport::Log::default();
        s.trace = Some(log.clone());
        let d = s.descriptor.clone().unwrap();
        assert_eq!(check(Some(d.clone())), Ok(5));
        let ids = reports(&d).unwrap();
        assert_eq!(ids, [1, 2, 3, 4, 6]);
        let rules = Rules::Lamp([REQUEST, UPDATE, CONTROL].map(|k| (ids[k], REPORTS[k].1)).as_slice().into());
        let take = || std::mem::take(&mut *log.lock().unwrap());
        let mut l = LampArray::open(Box::new(Guard::new(Box::new(s), rules)), ids, "x".into(), "").unwrap();
        assert_eq!(l.desc.leds.len(), 19);
        assert_eq!((l.desc.leds[0].x, l.desc.leds[0].y), (1.0, 0.5));
        assert_eq!(take(), want[0].1);
        let mut got = vec![];
        for s in 0..2 {
            l.write_leds(&(0..19).map(|i| col(i + s * 100)).collect::<Vec<_>>()).unwrap();
            got.extend(take());
        }
        l.release();
        got.extend(take());
        assert_eq!(got, want[1..].iter().flat_map(|s| s.1.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn refuse_un_descripteur_incomplet() {
        let mut d = simulated(3).descriptor.unwrap();
        assert!(check(Some(vec![])).is_err());
        assert!(check(None).is_err());
        let at = d.windows(2).position(|w| w == [0x95, 50]).unwrap();
        d[at + 1] = 20; // message de couleurs trop court
        assert!(check(Some(d)).is_err());
    }
}
