//! Cartes mères Gigabyte à puce RGB Fusion 2 reliée par USB (ex. X570 Aorus Elite).
//! Porté d'OpenRGB (jackun, megadjc, GPL-2.0-or-later).
//!
//! Seules les couleurs en mémoire vive sont changées. La commande 0x5E, qui
//! écrit dans la mémoire flash de la puce, n'est volontairement pas portée.

use super::{key, Entry};
use crate::color::Rgb;
use crate::device::*;
use crate::transport::Transport;

const VID: u16 = 0x048D;
const ID: u8 = 0xCC;
const LEN: usize = 64;
pub const PIDS: [u16; 2] = [0x8297, 0x5702];

/// Zones de chaque modèle : « 0=I/O Cover;1=LED_CPU|X570 AORUS ELITE,… ».
const TABLE: &str = include_str!("gigabyte_zones.txt");

/// Une zone : numéro matériel, nom, position sur la carte.
#[derive(Debug, Clone, PartialEq)]
struct Zone {
    id: u8,
    name: String,
    x: f32,
    y: f32,
}

fn models() -> impl Iterator<Item = (&'static str, &'static str)> {
    TABLE.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('|')).flat_map(|(z, m)| m.split(',').map(move |m| (m, z)))
}

/// Les BIOS écrivent parfois « -CF » à la fin du nom.
fn plain(m: &str) -> String {
    let m = m.trim().to_uppercase();
    m.strip_suffix("-CF").unwrap_or(&m).trim().into()
}

/// Nom et place d'une zone d'OpenRGB, en français.
fn french(n: &str) -> (String, f32, f32) {
    let (base, place) = n.split_once(" (").unwrap_or((n, ""));
    let (place, y) = match place.trim_end_matches(')').trim_start_matches("Right Side").trim_start_matches(", ") {
        "Top" => (" (haut)", 0.12),
        "Top Middle" => (" (milieu haut)", 0.32),
        "Bottom Middle" => (" (milieu bas)", 0.6),
        "Bottom" => (" (bas)", 0.8),
        _ => ("", 0.5),
    };
    let strip = |n: &str| n.replace('/', " et ").replace("LED_C1 et LED_C2", "LED_C1 et C2");
    match base {
        "I/O Cover" => (format!("Cache des ports arrière{place}"), 0.1, if place.is_empty() { 0.2 } else { 0.05 + y * 0.45 }),
        "LED_CPU" => ("Ventilateur du processeur".into(), 0.45, 0.3),
        "PCI-E Accent" => ("Accent PCI-E".into(), 0.5, 0.65),
        "Chipset Accent" => ("Radiateur du chipset".into(), 0.72, 0.75),
        "RAM Accent" | "RAM Cover" => ("Mémoire vive".into(), 0.75, 0.3),
        "Board Accent" => (format!("Bord droit{place}"), 0.96, y),
        "Aorus Logo" => ("Logo Aorus".into(), 0.72, 0.72),
        "D_LED2" | "D_LED2 + Aux" | "ARGB_V2_2" => (format!("Bande adressable {}", strip(base)), 0.7, 0.95),
        b if b.starts_with("D_LED") || b.starts_with("ARGB") => (format!("Bande adressable {}", strip(b)), 0.7, 0.05),
        b if b.starts_with("LED_C") => (format!("Band{} RVB ({})", if b.contains('/') { "es" } else { "e" }, strip(b)), 0.9, 0.5),
        b => match b.strip_suffix(" Logo") {
            Some(l) => (format!("Logo {l}"), 0.15, 0.85),
            None => (b.into(), 0.5, 0.5),
        },
    }
}

/// Zones de ce modèle. Modèle inconnu : celles de la X570 Aorus, les plus courantes.
fn zones(model: &str) -> Vec<Zone> {
    let of = |m: &str| models().find(|x| plain(x.0) == m).map(|x| x.1);
    let line = of(&plain(model)).or_else(|| of("X570 AORUS ELITE")).unwrap_or_default();
    let mut v: Vec<Zone> = line
        .split(';')
        .filter_map(|z| z.split_once('='))
        .filter_map(|(i, n)| {
            let (name, x, y) = french(n);
            Some(Zone { id: i.parse().ok().filter(|i| *i < 8)?, name, x, y })
        })
        .collect();
    v.sort_by_key(|z| z.id);
    v.dedup_by_key(|z| z.id);
    v
}

/// Les zones de cette carte mère sont-elles connues ?
pub fn known(model: &str) -> bool {
    models().any(|x| plain(x.0) == plain(model))
}

/// Carte mère de ce PC, si c'est une Gigabyte : le modèle écrit par le BIOS.
fn here() -> String {
    let (maker, model) = crate::platform::board();
    if maker.to_lowercase().contains("gigabyte") { model } else { String::new() }
}

fn title(model: &str) -> String {
    let m = model.trim().trim_end_matches("-CF");
    if m.is_empty() { "Carte mère Gigabyte".into() } else { format!("Gigabyte {m}") }
}

pub fn catalog() -> Vec<Entry> {
    let m = here();
    PIDS.iter()
        .map(|&pid| {
            let m = m.clone();
            Entry::new(VID, pid, &title(&m), (-1, 0xFF89, 0xCC), move |t| Ok(Box::new(Board::open(t, pid, &m)?) as _))
        })
        .collect()
}

/// Fiche de chaque carte mère dont les zones sont connues.
pub fn showcase() -> impl Iterator<Item = DeviceDesc> {
    models().map(|(m, _)| describe(m, PIDS[0], &zones(m)))
}

fn describe(model: &str, pid: u16, zones: &[Zone]) -> DeviceDesc {
    DeviceDesc {
        key: key(VID, pid),
        name: title(model),
        vendor: "Gigabyte".into(),
        kind: DeviceKind::Motherboard,
        layout: Layout::Zones,
        leds: zones.iter().map(|z| Led { x: z.x, y: z.y, name: z.name.clone() }).collect(),
        dpi: None,
        rates: vec![],
        rate: 0,
        host_mode: None,
        mouse: Default::default(),
        screen: false,
        sound: false,
        fps: 10,
    }
}

pub struct Board {
    t: Box<dyn Transport>,
    zones: Vec<u8>,
    desc: DeviceDesc,
}

impl Board {
    /// `model` : nom écrit par le BIOS, vide s'il est inconnu.
    pub fn open(t: Box<dyn Transport>, pid: u16, model: &str) -> Res<Self> {
        let z = zones(model);
        let mut d = Self { t, zones: z.iter().map(|z| z.id).collect(), desc: describe(model, pid, &z) };
        d.cmd(0x60, 0, 0)?;
        let mut info = [0u8; LEN];
        info[0] = ID;
        let n = d.t.get_feature(&mut info)?;
        if n < 40 {
            return Err(DeviceError::Protocol("la puce RGB Fusion n'a pas répondu".into()));
        }
        if info[11] & 0x02 != 0 {
            d.cmd(0x48, 0, 0)?; // rend la main au pilote plutôt qu'à l'éclairage dynamique de Windows
        }
        for r in 0x20..=0x27 {
            d.cmd(r, 0, 0)?;
        }
        d.cmd(0x28, 0xFF, 0)?;
        d.cmd(0x31, 0, 0)?; // pas de mode « rythme »
        d.cmd(0x32, 0, 0)?; // les bandes adressables suivent une couleur unie
        Ok(d)
    }

    fn cmd(&mut self, a: u8, b: u8, c: u8) -> Res<()> {
        let mut p = [0u8; LEN];
        p[..4].copy_from_slice(&[ID, a, b, c]);
        self.t.feature(&p)
    }
}

impl Device for Board {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        let mut mask = 0u8;
        for (led, c) in self.zones.clone().into_iter().zip(colors) {
            let mut p = [0u8; LEN];
            p[0] = ID;
            p[1] = 0x20 + led;
            p[2] = 1 << led;
            p[11] = 1; // couleur fixe
            p[12] = 0xFF; // luminosité
            p[14..17].copy_from_slice(&[c.b, c.g, c.r]);
            self.t.feature(&p)?;
            mask |= 1 << led;
        }
        self.cmd(0x28, mask, 0)
    }
}

/// Fausse carte mère.
pub fn simulated() -> crate::transport::Sim {
    crate::transport::Sim::new(|q| (q[1] == 0x60).then(|| vec![ID; LEN]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octet_par_octet_et_jamais_la_flash() {
        let (s, log) = simulated().logged();
        let mut b = Board::open(Box::new(s), 0x8297, "X570 AORUS ELITE").unwrap();
        log.lock().unwrap().iter().for_each(|p| assert_eq!((p.len(), p[0]), (64, ID)));
        let start = log.lock().unwrap().len();
        b.write_leds(&[Rgb::new(1, 2, 3); 6]).unwrap();
        b.release();
        let l = log.lock().unwrap();
        assert_eq!(l.len(), start + 7);
        assert_eq!(&l[start + 1][..17], &[ID, 0x21, 2, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0, 3, 2, 1]);
        assert_eq!(&l[start + 6][..3], &[ID, 0x28, 0b0111_1011]);
        // 0x5E (enregistrer), 0x33 (calibration), 0x47 (persistance) : jamais envoyés
        assert!(l.iter().all(|p| ![0x5E, 0x33, 0x34, 0x47].contains(&p[1])));
    }

    #[test]
    fn zones_du_bon_modele() {
        let ids = |m: &str| zones(m).iter().map(|z| z.id).collect::<Vec<_>>();
        assert_eq!(ids("X570 AORUS ELITE"), [0, 1, 3, 4, 5, 6]);
        assert_eq!(zones("X570 AORUS ELITE")[0].name, "Cache des ports arrière");
        assert_eq!(zones("X570 AORUS ELITE")[3].name, "Bandes RVB (LED_C1 et C2)");
        assert_eq!(zones("carte inventée"), zones("X570 AORUS ELITE"));
        assert!(known("x570 aorus elite-CF") && !known("carte inventée") && !known(""));
        assert_eq!((title(""), title("X570 AORUS ELITE")), ("Carte mère Gigabyte".into(), "Gigabyte X570 AORUS ELITE".into()));
        assert!(models().count() > 350);
        for (m, _) in models() {
            let z = zones(m);
            assert!(!z.is_empty(), "{m}");
            assert!(z.iter().all(|z| !["Cover", "Right", "Side", "I/O", "LED_CPU"].iter().any(|w| z.name.contains(w))), "{m} {z:?}");
        }
    }
}
