//! Logitech G : protocole HID++ 2.0.
//!
//! OpenPeriph demande à chaque appareil ce qu'il sait faire. Un modèle absent de la
//! liste fonctionne donc aussi, par câble ou derrière un récepteur sans fil.
//!
//! Un message fait 20 octets : `[0x11, appareil, index, (fonction << 4) | logiciel, 16 paramètres]`.
//! Chaque fonctionnalité a un identifiant fixe, mais son *index* change d'une
//! souris à l'autre : on le demande à la fonctionnalité racine (index 0).
//!
//! Références : OpenRGB (GPL-2.0-or-later) et libratbag (MIT).

use super::{key, steelseries as ss, Ctx, Entry};
use crate::color::Rgb;
use crate::device::*;
use crate::guard::Rules;
use crate::transport::{Sim, Transport};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const VID: u16 = 0x046D;
const WIRED: u8 = 0xFF;
const SW_ID: u8 = 0x0B;

const F_NAME: u16 = 0x0005;
const F_COLOR: u16 = 0x8070;
/// Éclairage par zones des modèles récents.
const F_COLOR2: u16 = 0x8071;
/// Éclairage touche par touche : claviers récents, puis anciens.
const F_KEYS: u16 = 0x8081;
const F_KEYS_OLD: u16 = 0x8080;
const F_PROFILES: u16 = 0x8101;
const F_DPI: u16 = 0x2201;
const F_RATE: u16 = 0x8060;
const F_ONBOARD: u16 = 0x8100;

const MODE_ONBOARD: u8 = 1;
const MODE_HOST: u8 = 2;
const FX_FIXED: u16 = 0x0001;

pub struct MouseSpec {
    pub pid: u16,
    pub name: &'static str,
    pub iface: i32,
}

pub const MICE: &[MouseSpec] = &[
    MouseSpec { pid: 0xC332, name: "Logitech G502 Proteus Spectrum", iface: 1 },
    MouseSpec { pid: 0xC08B, name: "Logitech G502 HERO", iface: 1 },
    MouseSpec { pid: 0xC08D, name: "Logitech G502 Lightspeed (câble)", iface: -1 },
    MouseSpec { pid: 0xC083, name: "Logitech G403 Prodigy", iface: 1 },
    MouseSpec { pid: 0xC082, name: "Logitech G403 Wireless (câble)", iface: 1 },
    MouseSpec { pid: 0xC087, name: "Logitech G703 (câble)", iface: 1 },
    MouseSpec { pid: 0xC090, name: "Logitech G703 HERO (câble)", iface: -1 },
    MouseSpec { pid: 0xC081, name: "Logitech G900 (câble)", iface: 1 },
    MouseSpec { pid: 0xC086, name: "Logitech G903 (câble)", iface: 1 },
    MouseSpec { pid: 0xC091, name: "Logitech G903 HERO (câble)", iface: 2 },
    MouseSpec { pid: 0xC088, name: "Logitech G Pro Wireless (câble)", iface: 2 },
];

/// Récepteurs sans fil connus. Les Unifying et Bolt acceptent six appareils.
const RECEIVERS: &[u16] = &[0xC52B, 0xC52F, 0xC531, 0xC532, 0xC537, 0xC539, 0xC53A, 0xC541, 0xC545, 0xC547, 0xC548];
const SIX_SLOTS: &[u16] = &[0xC52B, 0xC532, 0xC548];

pub fn catalog() -> Vec<Entry> {
    let mut v: Vec<Entry> = MICE
        .iter()
        .map(|m| Entry::new(VID, m.pid, m.name, (m.iface, 0xFF00, 2), move |t| Ok(Box::new(Logi::open(t, WIRED, key(VID, m.pid), Some(m.name))?) as _)))
        .collect();
    // Tous les autres : page FF00 (souris, récepteurs) ou FF43 (claviers et casques filaires).
    for (page, usage) in [(0xFF00, 2), (0xFF43, 0)] {
        v.push(Entry { pid: None, open: Box::new(discover), ..Entry::new(VID, 0, "Logitech", (-1, page, usage), |_| Err(DeviceError::Unsupported)) });
    }
    v
}

/// Nom affiché avant que l'appareil ne soit ouvert.
pub fn label(pid: u16, product: &str) -> String {
    match RECEIVERS.contains(&pid) {
        true => "Récepteur sans fil Logitech".into(),
        false if product.is_empty() => format!("Logitech {pid:04X}"),
        false => brand(product),
    }
}

fn brand(name: &str) -> String {
    let name = name.trim();
    if name.to_lowercase().starts_with("logitech") { name.into() } else { format!("Logitech {name}") }
}

/// Modèle inconnu : essaie le câble, puis chaque place du récepteur.
fn discover(c: &Ctx) -> Res<Vec<Box<dyn Device>>> {
    let receiver = RECEIVERS.contains(&c.pid);
    let mut err = DeviceError::Protocol("aucun appareil ne répond derrière le récepteur. Bouge la souris ou appuie sur une touche, puis relance la détection".into());
    if !receiver {
        match Logi::open((c.transport)(Rules::Hidpp(WIRED))?, WIRED, key(VID, c.pid), None) {
            Ok(mut d) => {
                if matches!(d.lights, Lights::Keys { feature: F_KEYS_OLD, .. }) {
                    let i = d.h.feature(F_KEYS_OLD)?.unwrap_or(0);
                    d.long = (c.second)(0x12, Rules::KeysOld(WIRED, i));
                }
                return Ok(vec![Box::new(d)]);
            }
            Err(DeviceError::Unsupported) => return Err(DeviceError::Unsupported),
            Err(e) => err = e,
        }
    }
    let slots: &[u8] = if SIX_SLOTS.contains(&c.pid) { &[1, 2, 3, 4, 5, 6] } else if c.pid == 0xC53A { &[1, 7] } else { &[1, 2] };
    let mut v: Vec<Box<dyn Device>> = vec![];
    for i in slots {
        if let Ok(d) = Logi::open((c.transport)(Rules::Hidpp(*i))?, *i, format!("{}-{i}", key(VID, c.pid)), None) {
            v.push(Box::new(d));
        }
    }
    if v.is_empty() { Err(err) } else { Ok(v) }
}

type Params = [u8; 16];

struct Hidpp {
    t: Box<dyn Transport>,
    index: u8,
    cache: HashMap<u16, Option<u8>>,
}

impl Hidpp {
    fn request(&mut self, index: u8, function: u8, params: &[u8]) -> Res<Params> {
        let mut pkt = [0u8; 20];
        pkt[..4].copy_from_slice(&[0x11, self.index, index, (function << 4) | SW_ID]);
        pkt[4..4 + params.len()].copy_from_slice(params);
        self.t.write(&pkt)?;

        let end = Instant::now() + Duration::from_millis(300);
        let mut b = [0u8; 20];
        let mut misses = 0;
        while Instant::now() < end && misses < 6 {
            let n = self.t.read(&mut b, 50)?;
            if n < 6 {
                misses += 1;
                continue;
            }
            if b[1] != self.index {
                continue;
            }
            if (b[2] == 0xFF || b[2] == 0x8F) && b[3] == index && b[4] == pkt[3] {
                return Err(DeviceError::Protocol(format!("l'appareil a refusé la commande (code {:#04x})", b[5])));
            }
            if b[0] == 0x11 && b[2] == index && b[3] == pkt[3] {
                return Ok(b[4..].try_into().unwrap());
            }
        }
        Err(DeviceError::Timeout)
    }

    fn feature(&mut self, id: u16) -> Res<Option<u8>> {
        if let Some(c) = self.cache.get(&id) {
            return Ok(*c);
        }
        let i = self.request(0, 0, &id.to_be_bytes())?[0];
        let i = (i != 0).then_some(i);
        self.cache.insert(id, i);
        Ok(i)
    }

    /// Fonction déjà trouvée, sans rien demander.
    fn has(&self, id: u16) -> bool {
        matches!(self.cache.get(&id), Some(Some(_)))
    }

    fn call(&mut self, id: u16, function: u8, params: &[u8]) -> Res<Params> {
        let i = self.feature(id)?.ok_or(DeviceError::Unsupported)?;
        self.request(i, function, params)
    }
}

impl Hidpp {
    fn name(&mut self) -> Res<String> {
        let n = self.call(F_NAME, 0, &[])?[0].min(48) as usize;
        let mut b = vec![];
        while b.len() < n {
            let p = self.call(F_NAME, 1, &[b.len() as u8])?;
            b.extend_from_slice(&p);
        }
        b.truncate(n);
        b.retain(|c| (32..127).contains(c));
        if b.is_empty() { Err(DeviceError::Unsupported) } else { Ok(String::from_utf8_lossy(&b).trim().into()) }
    }

    /// Zones de couleur : (numéro, effet « couleur fixe », emplacement).
    fn zones(&mut self) -> Res<Option<(u16, Vec<(u8, u8, u16)>)>> {
        let (feature, count) = if self.feature(F_COLOR2)?.is_some() {
            (F_COLOR2, self.call(F_COLOR2, 0, &[0xFF, 0xFF, 0])?[2])
        } else if self.feature(F_COLOR)?.is_some() {
            (F_COLOR, self.call(F_COLOR, 0, &[])?[0])
        } else {
            return Ok(None);
        };
        let new = feature == F_COLOR2;
        let mut v = vec![];
        for z in 0..count.min(8) {
            let info = if new { self.call(feature, 0, &[z, 0xFF])? } else { self.call(feature, 1, &[z])? };
            let (place, effects) = if new { (be(&info, 2), info[4]) } else { (be(&info, 1), info[3]) };
            let mut fx = 1;
            for i in 0..effects.min(16) {
                if be(&self.call(feature, if new { 0 } else { 2 }, &[z, i])?, 2) == FX_FIXED {
                    fx = i;
                    break;
                }
            }
            v.push((z, fx, place));
        }
        Ok(Some((feature, v)))
    }

    /// Touches éclairées des claviers récents : trois pages de 112 bits.
    fn keys2(&mut self) -> Res<Vec<u8>> {
        let mut v = vec![];
        for page in 0..3u16 {
            let p = self.call(F_KEYS, 0, &[0, page as u8, 0])?;
            let bits = (0..112u16).filter(|b| p[2 + *b as usize / 8] & 1 << (b % 8) != 0);
            v.extend(bits.map(|b| page * 112 + b).filter(|z| (1..=255).contains(z)).map(|z| z as u8));
        }
        Ok(v)
    }
}

/// Claviers anciens (G810, G513, G Pro…) : les codes USB des touches. Une touche absente
/// du modèle est ignorée par le clavier.
fn keys_old() -> impl Iterator<Item = u8> {
    (0x04..=0x65).chain(0xE0..=0xE7)
}

fn be(p: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([p[i], p[i + 1]])
}

// ---------------------------------------------------------- Mémoire interne
//
// Le secteur 0 est la table des profils ; les profils suivent aux secteurs 1, 2…
// Les profils d'usine, en lecture seule, commencent au secteur 0x0101.
// Disposition d'un profil (libratbag, `hidpp20_internal_profile`) :
//   0 fréquence · 1 DPI par défaut · 2 DPI « sniper » · 3 à 12 cinq DPI ·
//   32 à 95 seize boutons de 4 octets · … · deux derniers octets : CRC

const OFF_DPI: usize = 3;
const OFF_BUTTONS: usize = 32;
const ROM: u16 = 0x0101;

fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFF, |c: u16, b| {
        (0..8).fold(c ^ (*b as u16) << 8, |c, _| if c & 0x8000 != 0 { c << 1 ^ 0x1021 } else { c << 1 })
    })
}

fn crc_ok(d: &[u8]) -> bool {
    d.len() > 2 && crc(&d[..d.len() - 2]) == be(d, d.len() - 2)
}

fn seal(d: &mut [u8]) {
    let n = d.len() - 2;
    let c = crc(&d[..n]);
    d[n..].copy_from_slice(&c.to_be_bytes());
}

fn decode(b: [u8; 4]) -> Action {
    match b {
        [0x80, 1, h, l] if u16::from_be_bytes([h, l]).is_power_of_two() => Action::Mouse(u16::from_be_bytes([h, l]).trailing_zeros() as u8 + 1),
        [0x80, 2, mods, key] => Action::Key { mods, key },
        [0x80, 3, h, l] => Action::Media(u16::from_be_bytes([h, l])),
        [0x90, f, 0 | 0xFF, 0 | 0xFF] => Action::Special(f),
        [0xFF, ..] => Action::Disabled,
        r => Action::Raw(r),
    }
}

fn encode(a: Action) -> [u8; 4] {
    match a {
        Action::Mouse(n) => {
            let [h, l] = (1u16 << (n.clamp(1, 16) - 1)).to_be_bytes();
            [0x80, 1, h, l]
        }
        Action::Key { mods, key } => [0x80, 2, mods, key],
        Action::Media(c) => {
            let [h, l] = c.to_be_bytes();
            [0x80, 3, h, l]
        }
        Action::Special(f) => [0x90, f, 0, 0],
        Action::Disabled => [0xFF; 4],
        Action::Raw(r) => r,
    }
}

struct Memory {
    size: usize,
    buttons: usize,
    profiles: u8,
}

impl Hidpp {
    fn memory(&mut self) -> Res<Memory> {
        let i = self.call(F_ONBOARD, 0, &[])?;
        let size = be(&i, 7) as usize;
        // Tout format inconnu est refusé : on n'écrit jamais à l'aveugle.
        if i[0] != 1 || !(2..=5).contains(&i[1]) || i[2] != 1 || !(250..=256).contains(&size) || i[3] == 0 {
            return Err(DeviceError::Protocol(format!("mémoire de souris non reconnue ({:02X} {:02X} {:02X}, {size} octets)", i[0], i[1], i[2])));
        }
        Ok(Memory { size, buttons: i[5].min(16) as usize, profiles: i[3] })
    }

    fn read_sector(&mut self, sector: u16, size: usize) -> Res<Vec<u8>> {
        let mut d = vec![0u8; size];
        let mut off = 0;
        while off < size {
            // La souris refuse de lire au-delà de la fin : le dernier bloc recule.
            let o = off.min(size - 16);
            let [a, b] = sector.to_be_bytes();
            let [c, e] = (o as u16).to_be_bytes();
            let r = self.call(F_ONBOARD, 5, &[a, b, c, e])?;
            d[o..o + 16].copy_from_slice(&r);
            off += 16;
        }
        Ok(d)
    }

    fn write_sector(&mut self, sector: u16, d: &[u8]) -> Res<()> {
        if sector > 0xFF {
            return Err(DeviceError::Protocol("secteur en lecture seule".into()));
        }
        let [a, b] = sector.to_be_bytes();
        let [c, e] = (d.len() as u16).to_be_bytes();
        self.call(F_ONBOARD, 6, &[a, b, 0, 0, c, e])?;
        for part in d.chunks(16) {
            let mut p = [0u8; 16];
            p[..part.len()].copy_from_slice(part);
            self.call(F_ONBOARD, 7, &p)?;
        }
        self.call(F_ONBOARD, 8, &[])?;
        if self.read_sector(sector, d.len())? != d {
            return Err(DeviceError::Protocol("la relecture ne correspond pas à ce qui a été écrit".into()));
        }
        Ok(())
    }
}

/// Modifie seulement les boutons et les DPI ; le reste du secteur est conservé.
fn patch(p: &Onboard) -> Vec<u8> {
    let mut d = p.raw.clone();
    for (i, a) in p.buttons.iter().enumerate() {
        // Une fonction inchangée garde ses octets exacts.
        let at = OFF_BUTTONS + i * 4;
        if decode(d[at..at + 4].try_into().unwrap()) != *a {
            d[at..at + 4].copy_from_slice(&encode(*a));
        }
    }
    for (i, v) in p.dpi.iter().enumerate() {
        d[OFF_DPI + i * 2..OFF_DPI + 2 + i * 2].copy_from_slice(&v.to_le_bytes());
    }
    (d[1], d[2]) = (p.default_dpi, p.shift_dpi);
    seal(&mut d);
    d
}

/// Relit une copie de sécurité (numéro de secteur, puis contenu exact).
pub fn from_backup(b: &[u8], buttons: usize) -> Option<Onboard> {
    let raw = b.get(2..)?;
    (raw.len() >= 48 + buttons * 4 && crc_ok(raw)).then(|| parse(raw.to_vec(), u16::from_be_bytes([b[0], b[1]]), buttons as _))
}

fn parse(raw: Vec<u8>, sector: u16, buttons: usize) -> Onboard {
    let le = |i: usize| u16::from_le_bytes([raw[i], raw[i + 1]]);
    Onboard {
        sector,
        buttons: (0..buttons).map(|i| decode(raw[OFF_BUTTONS + i * 4..OFF_BUTTONS + 4 + i * 4].try_into().unwrap())).collect(),
        dpi: std::array::from_fn(|i| le(OFF_DPI + i * 2)),
        default_dpi: raw[1],
        shift_dpi: raw[2],
        raw,
    }
}

enum Lights {
    None,
    /// Zone et numéro de son effet « couleur fixe ».
    Zones { feature: u16, fixed: Vec<(u8, u8)> },
    /// Numéro de chaque touche chez Logitech, et lumière du clavier commun.
    Keys { feature: u16, map: Vec<(u8, usize)>, last: Vec<Rgb> },
}

/// Un appareil Logitech, quel que soit le modèle.
pub struct Logi {
    h: Hidpp,
    desc: DeviceDesc,
    lights: Lights,
    changed_mode: bool,
    /// Prise de contrôle à compléter après la première image (modèles récents).
    first: bool,
    /// Canal des messages de 64 octets (claviers anciens).
    long: Option<Box<dyn Transport>>,
}

/// Les modèles récents numérotent les touches d'après leur code USB, décalé de 3.
fn key_code(zone: u8) -> Option<u8> {
    match zone {
        // Touche Menu : à la place de la touche SteelSeries du clavier commun.
        98 => Some(0xF0),
        1..=97 => Some(zone + 3),
        104..=111 => Some(zone - 104 + 0xE0),
        _ => None,
    }
}

/// Lumière du clavier commun pour chaque numéro ; logo et touches G suivent Échap.
fn key_map(ids: &[u8]) -> Vec<(u8, usize)> {
    let esc = ss::led_of(0x29).unwrap_or(0);
    ids.iter().map(|z| (*z, key_code(*z).and_then(ss::led_of).unwrap_or(esc))).collect()
}

impl Logi {
    pub fn open(t: Box<dyn Transport>, index: u8, key: String, name: Option<&str>) -> Res<Self> {
        let mut h = Hidpp { t, index, cache: HashMap::new() };
        // Une première requête sans réponse = mauvaise interface ou appareil endormi.
        h.feature(F_COLOR)?;
        let (own, sort) = match name {
            Some(_) => (None, 3),
            None => (h.name().ok(), h.call(F_NAME, 2, &[]).map_or(3, |p| p[0])),
        };
        let kind = match sort {
            0 | 2 => DeviceKind::Keyboard,
            3..=5 => DeviceKind::Mouse,
            8 => DeviceKind::Headset,
            14 => DeviceKind::Speaker,
            15 => DeviceKind::Microphone,
            _ => DeviceKind::Other,
        };

        let (mut leds, mut layout) = (vec![], Layout::Zones);
        let mut lights = Lights::None;
        let ids = h.keys2().unwrap_or_default();
        // Le premier bit annonce les touches ordinaires.
        let old = ids.is_empty() && h.call(F_KEYS_OLD, 0, &[]).is_ok_and(|p| p[1] & 1 != 0);
        if !ids.is_empty() || old {
            let (feature, map, tkl) = if old {
                let short = own.as_ref().is_some_and(|n| ["PRO", "TKL", "G410"].iter().any(|s| n.to_uppercase().contains(s)));
                (F_KEYS_OLD, keys_old().filter_map(|k| Some((k, ss::led_of(if k == 0x65 { 0xF0 } else { k })?))).collect(), short)
            } else {
                let map = key_map(&ids);
                let tkl = !map.iter().any(|m| Some(m.1) == ss::led_of(0x59));
                (F_KEYS, map, tkl)
            };
            let board = crate::clavier::apex(tkl);
            (leds, layout) = (board.leds.clone(), Layout::Keys(board));
            lights = Lights::Keys { feature, map, last: vec![] };
        } else if let Some((feature, zones)) = h.zones()? {
            for (_, _, place) in &zones {
                // Enceintes : 1 avant gauche, 2 avant droite, 3 arrière gauche, 4 arrière droite.
                if kind == DeviceKind::Speaker {
                    let (l, front) = (place % 2 == 1, *place < 3);
                    let name = format!("{} {}", if front { "Avant" } else { "Arrière" }, if l { "gauche" } else { "droite" });
                    leds.push(Led { x: if l { 0.15 } else { 0.85 }, y: if front { 0.95 } else { 0.35 }, name });
                    continue;
                }
                let (name, x, y) = match (place, kind) {
                    (1, DeviceKind::Mouse) => ("Molette et DPI", 0.45, 0.25),
                    (1, _) => ("Principale", 0.3, 0.5),
                    (2, _) => ("Logo", 0.5, 0.75),
                    (3, _) => ("Côté gauche", 0.1, 0.5),
                    (4, _) => ("Côté droit", 0.9, 0.5),
                    _ => ("Zone", 0.5, 0.5),
                };
                leds.push(Led { x, y, name: name.into() });
            }
            if !zones.is_empty() {
                lights = Lights::Zones { feature, fixed: zones.iter().map(|z| (z.0, z.1)).collect() };
            }
        }

        let dpi = Self::read_dpi(&mut h).ok();
        let (rates, rate) = Self::read_rates(&mut h).unwrap_or_default();
        let host_mode = h.call(F_ONBOARD, 2, &[]).ok().map(|p| p[0] == MODE_HOST);
        if matches!(lights, Lights::None) && dpi.is_none() {
            return Err(DeviceError::Unsupported);
        }

        let mut d = Self {
            h,
            lights,
            changed_mode: false,
            first: false,
            long: None,
            desc: DeviceDesc {
                key,
                name: name.map(String::from).or(own.map(|n| brand(&n))).unwrap_or("Logitech".into()),
                vendor: "Logitech".into(),
                kind,
                layout,
                leds,
                dpi,
                rates,
                rate,
                host_mode,
                screen: false,
                sound: false,
                fps: 20,
            },
        };
        d.claim()?;
        Ok(d)
    }

    /// Comme OpenRGB : l'appareil arrête ses propres animations tant qu'OpenPeriph est
    /// ouvert. Rien n'est enregistré.
    fn claim(&mut self) -> Res<()> {
        if matches!(self.lights, Lights::None) {
            return Ok(());
        }
        if self.h.feature(F_COLOR2)?.is_some() {
            self.h.call(F_COLOR2, 5, &[1, 3, 6])?;
            self.h.call(F_COLOR2, 8, &[1, 1])?;
            if self.h.feature(F_PROFILES)?.is_some() {
                self.h.call(F_PROFILES, 6, &[5])?;
            } else if self.h.feature(F_ONBOARD)?.is_some() {
                self.h.call(F_ONBOARD, 1, &[MODE_HOST])?;
                self.changed_mode = true;
            }
            self.first = true;
            // Touche par touche : les zones s'éteignent pour ne pas recouvrir les touches.
            if let Lights::Keys { feature: F_KEYS, .. } = self.lights {
                for (z, _, _) in self.h.zones()?.map(|z| z.1).unwrap_or_default() {
                    self.h.call(F_COLOR2, 1, &[z, 0])?;
                }
            }
        } else if self.h.feature(F_COLOR)?.is_some() && !matches!(self.lights, Lights::Keys { feature: F_KEYS_OLD, .. }) {
            self.h.call(F_COLOR, 8, &[1, 1])?;
        }
        Ok(())
    }

    fn read_dpi(h: &mut Hidpp) -> Res<DpiInfo> {
        let list = h.call(F_DPI, 1, &[0])?;
        let (mut min, mut max, mut step) = (u16::MAX, 0, 0);
        let mut i = 1;
        while i + 1 < list.len() && be(&list, i) != 0 {
            let v = be(&list, i);
            if v > 0xE000 {
                step = v - 0xE000;
            } else {
                min = min.min(v);
                max = max.max(v);
            }
            i += 2;
        }
        if max == 0 {
            return Err(DeviceError::Protocol("liste de DPI vide".into()));
        }
        let current = be(&h.call(F_DPI, 2, &[0])?, 1);
        Ok(DpiInfo { min, max, step: step.max(1), current })
    }

    fn read_rates(h: &mut Hidpp) -> Res<(Vec<u16>, u16)> {
        let flags = h.call(F_RATE, 0, &[])?[0];
        let rates = (0..8).filter(|b| flags & (1 << b) != 0).map(|b| 1000 / (b + 1)).rev().collect();
        let ms = h.call(F_RATE, 1, &[])?[0].max(1);
        Ok((rates, 1000 / ms as u16))
    }
}

impl Logi {
    fn save(&mut self, p: &Onboard) -> Res<Onboard> {
        let bad = |m: &str| Err(DeviceError::Protocol(m.into()));
        let m = self.h.memory()?;
        if p.raw.len() != m.size || p.sector == 0 || p.sector > m.profiles as u16 {
            return bad("ce profil ne vient pas de cette souris");
        }
        if !p.buttons.contains(&Action::Mouse(1)) {
            return bad("garde au moins un bouton pour le clic gauche");
        }
        let dpi_ok = self.desc.dpi.as_ref().is_none_or(|d| p.dpi.iter().all(|v| *v == 0 || (d.min..=d.max).contains(v)));
        if !dpi_ok || p.default_dpi > 4 || p.dpi[p.default_dpi as usize] == 0 {
            return bad("DPI hors des limites de la souris");
        }
        if self.desc.host_mode == Some(true) {
            self.set_host_mode(false)?;
        }
        let before = self.h.read_sector(p.sector, m.size)?;
        let new = patch(p);
        if new != before {
            if let Err(e) = self.h.write_sector(p.sector, &new) {
                if crc_ok(&before) {
                    let _ = self.h.write_sector(p.sector, &before);
                }
                return Err(e);
            }
        }
        // Table des profils absente ou illisible : on la crée avec ce seul profil.
        let table = self.h.read_sector(0, m.size)?;
        let listed = crc_ok(&table) && table[..m.size - 2].chunks(4).take(m.profiles as usize).any(|e| e.len() == 4 && be(e, 0) == p.sector && e[2] != 0);
        if !listed {
            let mut t = vec![0xFF; m.size];
            for i in 0..m.profiles as usize {
                let n = i as u16 + 1;
                t[i * 4..i * 4 + 4].copy_from_slice(&[0, n as u8, (n == p.sector) as u8, 0]);
            }
            let e = m.profiles as usize * 4;
            t[e..e + 4].copy_from_slice(&[0xFF, 0xFF, 0, 0]);
            seal(&mut t);
            self.h.write_sector(0, &t)?;
        }
        self.h.call(F_ONBOARD, 3, &[0, p.sector as u8])?;
        if let Some(d) = &mut self.desc.dpi {
            if let Ok(r) = self.h.call(F_DPI, 2, &[0]) {
                d.current = be(&r, 1);
            }
        }
        Ok(parse(new, p.sector, m.buttons))
    }
}

impl Device for Logi {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        match &mut self.lights {
            Lights::None => {}
            Lights::Zones { feature, fixed } => {
                let f = if *feature == F_COLOR { 3 } else { 1 };
                for ((z, fx), c) in fixed.iter().zip(colors) {
                    // Paramètre 12 à 0 : couleur en mémoire vive seulement. À 1, l'appareil
                    // écrirait dans sa mémoire flash à chaque image et l'userait.
                    let mut p = [*z, *fx, c.r, c.g, c.b, 0, 0, 0, 0, 0, 0, 0, 0];
                    if *feature == F_COLOR2 && (c.r, c.g, c.b) != (0, 0, 0) {
                        p[5] = 2;
                    }
                    self.h.call(*feature, f, &p)?;
                }
            }
            Lights::Keys { feature, map, last } => {
                let same = last.as_slice() == colors;
                let todo: Vec<(u8, Rgb)> = map.iter().filter(|(_, l)| same || last.get(*l) != colors.get(*l)).filter_map(|(z, l)| Some((*z, *colors.get(*l)?))).collect();
                last.clear();
                if *feature == F_KEYS {
                    for part in todo.chunks(4) {
                        let p: Vec<u8> = part.iter().flat_map(|(z, c)| [*z, c.r, c.g, c.b]).collect();
                        self.h.call(F_KEYS, 1, &p)?;
                    }
                    self.h.call(F_KEYS, 7, &[])?;
                } else {
                    let i = self.h.feature(F_KEYS_OLD)?.ok_or(DeviceError::Unsupported)?;
                    let t = self.long.as_mut().ok_or(DeviceError::Protocol("canal des touches introuvable".into()))?;
                    for part in todo.chunks(14) {
                        let mut b = [0u8; 64];
                        b[..8].copy_from_slice(&[0x12, self.h.index, i, 0x30 | SW_ID, 0, 1, 0, part.len() as u8]);
                        for (n, (z, c)) in part.iter().enumerate() {
                            b[8 + n * 4..12 + n * 4].copy_from_slice(&[*z, c.r, c.g, c.b]);
                        }
                        t.write(&b)?;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    self.h.call(F_KEYS_OLD, 5, &[])?;
                }
                *last = colors.to_vec();
            }
        }
        if std::mem::take(&mut self.first) {
            let _ = self.h.call(F_COLOR2, 5, &[1, 3, 5]);
        }
        Ok(())
    }

    fn set_dpi(&mut self, dpi: u16) -> Res<u16> {
        let [a, b] = dpi.to_be_bytes();
        self.h.call(F_DPI, 3, &[0, a, b])?;
        let now = be(&self.h.call(F_DPI, 2, &[0])?, 1);
        if let Some(d) = &mut self.desc.dpi {
            d.current = now;
        }
        Ok(now)
    }

    fn set_rate(&mut self, hz: u16) -> Res<u16> {
        self.h.call(F_RATE, 2, &[(1000 / hz.max(1)) as u8])?;
        let now = 1000 / self.h.call(F_RATE, 1, &[])?[0].max(1) as u16;
        self.desc.rate = now;
        Ok(now)
    }

    fn set_host_mode(&mut self, on: bool) -> Res<()> {
        self.h.call(F_ONBOARD, 1, &[if on { MODE_HOST } else { MODE_ONBOARD }])?;
        self.changed_mode = on;
        self.desc.host_mode = Some(on);
        Ok(())
    }

    fn read_onboard(&mut self) -> Res<Onboard> {
        let m = self.h.memory()?;
        // La G502 HERO compte ses profils à partir de 1.
        let cur = self.h.call(F_ONBOARD, 4, &[])?;
        let user = if cur[0] == 0 && (1..=m.profiles).contains(&cur[1]) { cur[1] as u16 } else { 1 };
        let d = self.h.read_sector(user, m.size)?;
        if crc_ok(&d) {
            return Ok(parse(d, user, m.buttons));
        }
        // Aucun profil enregistré : on part de celui d'usine.
        let d = self.h.read_sector(ROM, m.size)?;
        if d.iter().all(|b| *b == d[0]) {
            return Err(DeviceError::Protocol("aucun profil lisible dans la souris".into()));
        }
        Ok(parse(d, user, m.buttons))
    }

    fn write_onboard(&mut self, p: &Onboard) -> Res<Onboard> {
        self.h.t.unlock(true);
        let r = self.save(p);
        self.h.t.unlock(false);
        r
    }

    fn release(&mut self) {
        if !matches!(self.lights, Lights::None) {
            if self.h.has(F_COLOR2) {
                let _ = self.h.call(F_COLOR2, 5, &[1, 0, 0]);
            } else if !matches!(self.lights, Lights::Keys { feature: F_KEYS_OLD, .. }) {
                let _ = self.h.call(F_COLOR, 8, &[0, 0]);
            }
            if self.h.has(F_PROFILES) {
                let _ = self.h.call(F_PROFILES, 6, &[3]);
            }
        }
        if self.changed_mode {
            let _ = self.set_host_mode(false);
        }
    }
}

/// Fausse G502 HERO.
pub fn simulated() -> Sim {
    simulated_with(true)
}

/// `saved` : la souris contient déjà un profil enregistré (sinon, seulement celui d'usine).
pub fn simulated_with(saved: bool) -> Sim {
    let (mut dpi, mut ms, mut mode) = (1600u16, 1u8, MODE_ONBOARD);
    const SIZE: usize = 255;
    let mut factory = vec![0xFFu8; SIZE];
    factory[..13].copy_from_slice(&[1, 1, 0, 0x20, 3, 0x40, 6, 0x80, 12, 0, 25, 0, 50]);
    let b = [
        Action::Mouse(1), Action::Mouse(2), Action::Mouse(3), Action::Mouse(4), Action::Mouse(5), Action::Special(7),
        Action::Special(4), Action::Special(3), Action::Special(10), Action::Special(1), Action::Special(2),
    ];
    for (i, a) in b.iter().enumerate() {
        factory[32 + i * 4..36 + i * 4].copy_from_slice(&encode(*a));
    }
    seal(&mut factory);
    let mut mem: HashMap<u16, Vec<u8>> = HashMap::from([(ROM, factory.clone())]);
    if saved {
        mem.insert(1, factory);
        let mut t = vec![0xFFu8; SIZE];
        t[..8].copy_from_slice(&[0, 1, 1, 0, 0xFF, 0xFF, 0, 0]);
        seal(&mut t);
        mem.insert(0, t);
    }
    let (mut at, mut buf, mut cur) = (0u16, Vec::new(), 1u8);
    Sim::new(move |q| {
        let mut r = vec![0u8; 20];
        r[..4].copy_from_slice(&q[..4]);
        let p = &q[4..];
        match (q[2], q[3] >> 4) {
            (0, 0) => {
                r[4] = match be(p, 0) {
                    F_COLOR => 2,
                    F_DPI => 3,
                    F_RATE => 4,
                    F_ONBOARD => 5,
                    _ => 0,
                }
            }
            (2, 0) => r[4] = 2,
            (2, 1) => r[4..8].copy_from_slice(&[p[0], 0, p[0] + 1, 4]),
            (2, 2) => r[4..8].copy_from_slice(&[p[0], p[1], 0, p[1]]),
            (3, 1) => r[4..11].copy_from_slice(&[0, 0, 100, 0xE0, 50, 0x64, 0x00]),
            (3, 2) => r[5..7].copy_from_slice(&dpi.to_be_bytes()),
            (3, 3) => dpi = be(p, 1),
            (4, 0) => r[4] = 0b1000_1011,
            (4, 1) => r[4] = ms,
            (4, 2) => ms = p[0],
            (5, 0) => r[4..14].copy_from_slice(&[1, 2, 1, 5, 1, 11, 16, 0, SIZE as u8, 0]),
            (5, 3) => cur = p[1],
            (5, 4) => r[5] = cur,
            (5, 5) => {
                let (s, o) = (be(p, 0), be(p, 2) as usize);
                if o + 16 > SIZE {
                    r[2..6].copy_from_slice(&[0xFF, q[2], q[3], 2]);
                } else {
                    r[4..].copy_from_slice(&mem.get(&s).cloned().unwrap_or(vec![0xFF; SIZE])[o..o + 16]);
                }
            }
            (5, 6) => (at, buf) = (be(p, 0), vec![]),
            (5, 7) => buf.extend_from_slice(p),
            (5, 8) => {
                buf.truncate(SIZE);
                mem.insert(at, std::mem::take(&mut buf));
            }
            (5, 1) => mode = p[0],
            (5, 2) => r[4] = mode,
            _ => {}
        }
        Some(r)
    })
}

/// Faux appareils récents : 1 = souris à trois zones (8071), 2 = clavier (8081),
/// 3 = clavier ancien (8080). Le même existe en C++ dans le banc de comparaison.
#[cfg(test)]
pub fn simulated_modern(kind: usize) -> Sim {
    const TAB: [[u16; 10]; 4] = [
        [0; 10],
        [0, 1, 0x8071, 0x2201, 0, 0x8100, 5, 0, 0, 0],
        [0, 1, 0x8071, 0, 0, 0x8100, 5, 0x8081, 0, 0],
        [0, 1, 0, 0, 0, 0, 5, 0, 0x8080, 0x8070],
    ];
    Sim::new(move |q| {
        if q[0] != 0x11 {
            return None;
        }
        let mut r = vec![0u8; 20];
        r[..4].copy_from_slice(&q[..4]);
        let a = &q[4..];
        match (q[2], q[3] >> 4) {
            (0, 0) => r[4] = TAB[kind].iter().position(|f| *f != 0 && *f == be(a, 0)).unwrap_or(0) as u8,
            (2, 0) => {
                r[4..6].copy_from_slice(&a[..2]);
                match a[..2] {
                    [0xFF, _] => r[6] = if kind == 1 { 3 } else { 1 },
                    [z, 0xFF] => r[7..9].copy_from_slice(&[z + 1, 2]),
                    [_, i] => r[7] = i,
                    _ => {}
                }
            }
            (3, 1) => r[4..11].copy_from_slice(&[0, 0, 100, 0xE0, 50, 0x64, 0x00]),
            (5, 2) => r[4] = 1,
            (6, 0) => r[4] = 4,
            (6, 1) => r[4..8].copy_from_slice(b"TEST"),
            (6, 2) => r[4] = if kind == 1 { 3 } else { 0 },
            (7, 0) => (0..112).filter(|b| matches!(a[1] as usize * 112 + b, 1..=98 | 104..=111)).for_each(|b| r[6 + b / 8] |= 1 << (b % 8)),
            (8, 0) => (r[5], r[8], r[10]) = (1, 1, 120),
            _ => {}
        }
        Some(r)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ouvre(t: Box<dyn Transport>) -> Res<Logi> {
        Logi::open(t, WIRED, key(VID, 0xC08B), Some("Logitech G502 HERO"))
    }

    #[test]
    fn lit_les_capacites() {
        let m = ouvre(Box::new(simulated())).unwrap();
        assert_eq!(m.desc.leds.len(), 2);
        assert_eq!(m.desc.dpi, Some(DpiInfo { min: 100, max: 25600, step: 50, current: 1600 }));
        assert_eq!(m.desc.rates, vec![125, 250, 500, 1000]);
        assert_eq!(m.desc.host_mode, Some(false));
    }

    #[test]
    fn couleurs_sans_ecrire_en_flash() {
        let (s, log) = simulated().logged();
        let mut m = ouvre(Box::new(s)).unwrap();
        log.lock().unwrap().clear();
        m.write_leds(&[Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)]).unwrap();
        let l = log.lock().unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(&l[0][..9], &[0x11, 0xFF, 2, 0x3B, 0, 1, 1, 2, 3]);
        assert_eq!(&l[1][..9], &[0x11, 0xFF, 2, 0x3B, 1, 1, 4, 5, 6]);
        assert!(l.iter().all(|p| p[4 + 12] == 0), "aucune écriture en mémoire flash");
    }

    #[test]
    fn dpi_frequence_et_mode() {
        let (s, log) = simulated().logged();
        let mut m = ouvre(Box::new(s)).unwrap();
        assert_eq!(m.set_dpi(3200), Ok(3200));
        assert_eq!(m.set_rate(500), Ok(500));
        m.set_host_mode(true).unwrap();
        log.lock().unwrap().clear();
        m.release();
        let l = log.lock().unwrap();
        assert_eq!(&l[0][..6], &[0x11, 0xFF, 2, 0x8B, 0, 0]);
        assert_eq!(&l[1][..5], &[0x11, 0xFF, 5, 0x1B, MODE_ONBOARD]);
    }

    #[test]
    fn crc_de_reference() {
        // Valeur connue de CRC-16/CCITT-FALSE
        assert_eq!(crc(b"123456789"), 0x29B1);
    }

    #[test]
    fn memoire_lire_modifier_relire() {
        for saved in [true, false] {
            let mut m = ouvre(Box::new(simulated_with(saved))).unwrap();
            let mut p = m.read_onboard().unwrap();
            assert_eq!(p.buttons.len(), 11);
            assert_eq!(p.dpi, [800, 1600, 3200, 6400, 12800]);
            let avant = p.raw.clone();
            p.buttons[8] = Action::Key { mods: 1, key: 0x06 };
            p.buttons[5] = Action::Media(0xCD);
            p.dpi[0] = 400;
            m.write_onboard(&p).unwrap();
            let q = m.read_onboard().unwrap();
            assert_eq!((q.buttons.clone(), q.dpi, q.sector), (p.buttons.clone(), p.dpi, 1));
            // Rien d'autre n'a bougé que les deux boutons, un DPI et le CRC
            let diff: Vec<usize> = (0..255).filter(|i| avant[*i] != q.raw[*i]).collect();
            assert!(diff.iter().all(|i| (3..5).contains(i) || (52..56).contains(i) || (64..68).contains(i) || *i >= 253), "{diff:?}");
            // Restaurer la copie remet tout à l'identique
            m.write_onboard(&parse(avant.clone(), 1, 11)).unwrap();
            assert_eq!(m.read_onboard().unwrap().raw, avant);
        }
    }

    #[test]
    fn memoire_refuse_le_dangereux() {
        let (s, log) = simulated().logged();
        let mut m = ouvre(Box::new(s)).unwrap();
        let p = m.read_onboard().unwrap();
        log.lock().unwrap().clear();
        let essai = |f: &dyn Fn(&mut Onboard)| {
            let mut q = p.clone();
            f(&mut q);
            q
        };
        assert!(m.write_onboard(&essai(&|q| q.buttons[0] = Action::Disabled)).is_err());
        assert!(m.write_onboard(&essai(&|q| q.dpi[1] = 60000)).is_err());
        assert!(m.write_onboard(&essai(&|q| q.sector = 0)).is_err());
        assert!(m.write_onboard(&essai(&|q| { q.raw.pop(); })).is_err());
        assert!(log.lock().unwrap().iter().all(|p| !matches!((p[2], p[3] >> 4), (5, 6..=8))), "aucune écriture");
    }

    #[test]
    fn actions_aller_retour() {
        for a in [Action::Mouse(1), Action::Mouse(5), Action::Key { mods: 5, key: 0x3A }, Action::Media(0xE9), Action::Special(3), Action::Disabled, Action::Raw([0, 7, 0, 32])] {
            assert_eq!(decode(encode(a)), a);
        }
    }

    /// Comparaison avec le contrôleur générique d'OpenRGB (LogitechHIDPP20Controller).
    #[test]
    fn modeles_inconnus_identiques_a_openrgb() {
        use crate::guard::Guard;
        let reference = crate::drivers::tests::reference(include_str!("../../tests/reference/normes.txt"));
        let col = crate::drivers::tests::col;
        for (kind, index) in [(1, 0xFF), (1, 1), (2, 0xFF), (2, 1), (3, 0xFF)] {
            let log = crate::transport::Log::default();
            let mut sim = simulated_modern(kind);
            sim.trace = Some(log.clone());
            // Le numéro de logiciel (demi-octet bas) est propre à chacun, et OpenRGB raccourcit
            // les messages de trois octets sous Linux.
            let norm = |v: Vec<Vec<u8>>| -> Vec<Vec<u8>> {
                v.into_iter()
                    .map(|mut m| {
                        m[4] &= 0xF0;
                        if m[1] == 0x10 {
                            m[1] = 0x11;
                            m.resize(21, 0);
                        }
                        m
                    })
                    .collect()
            };
            let take = || norm(std::mem::take(&mut *log.lock().unwrap()));
            let mut d = Logi::open(Box::new(Guard::new(Box::new(sim), Rules::Hidpp(index))), index, "x".into(), None).unwrap();
            assert_eq!(d.desc.name, "Logitech TEST");
            // Les questions (fonction 0) n'ont aucun effet.
            let mut start: Vec<_> = take().into_iter().filter(|m| m[3] != 0 && !(m[3] == 2 && m[4] == 0)).collect();
            if kind == 3 {
                let mut long = Sim::silent();
                long.trace = Some(log.clone());
                d.long = Some(Box::new(Guard::new(Box::new(long), Rules::KeysOld(index, 8))));
            }
            let want = &reference[&format!("hidpp/{kind}/{index:02x}")];
            // Écarts voulus : OpenRGB règle aussi les délais de veille, et demande de garder
            // l'extinction des zones et la première touche. OpenPeriph ne garde jamais rien.
            let claim: Vec<_> = norm(want[0].1.clone())
                .into_iter()
                .filter(|m| !(m[3] == 2 && m[4] == 0x70) && m[3] != 7)
                .map(|mut m| {
                    if m[3] == 2 && m[4] == 0x10 {
                        m[17] = 0;
                    }
                    m
                })
                .collect();
            start.drain(..start.len().saturating_sub(claim.len()));
            assert_eq!(start, claim, "{kind} prise de contrôle");
            for s in 0..2 {
                let mut c = vec![Rgb::BLACK; d.desc.leds.len()];
                match &d.lights {
                    Lights::Keys { map, .. } => map.iter().for_each(|(z, l)| c[*l] = col(*z as usize + s * 1000)),
                    _ => c.iter_mut().enumerate().for_each(|(i, c)| *c = col(i + s * 10)),
                }
                d.write_leds(&c).unwrap();
                assert_eq!(take(), norm(want[1 + s].1.clone()), "{kind} couleurs");
            }
            d.release();
            let end = norm(want[3].1.clone()).into_iter().filter(|m| !(kind == 3 && m[3] == 9)).collect::<Vec<_>>();
            assert_eq!(take(), end, "{kind} fermeture");
        }
    }

    #[test]
    fn erreurs() {
        let mute = ouvre(Box::new(Sim::silent()));
        assert_eq!(mute.err(), Some(DeviceError::Timeout));
        let refus = Sim::new(|q| {
            let mut r = vec![0x11, 0xFF, 0xFF, q[2], q[3], 5];
            r.resize(20, 0);
            Some(r)
        });
        assert!(matches!(ouvre(Box::new(refus)).err(), Some(DeviceError::Protocol(_))));
    }
}
