//! Pilotes par fichier : un appareil simple se décrit en quelques lignes de texte.
//!
//! Les marques livrées avec OpenPeriph (`pilotes/*.toml`) utilisent ce format ; leurs
//! messages ont été relevés en faisant tourner OpenRGB sur un faux USB, puis comparés
//! octet par octet. L'utilisateur peut ajouter ses propres fichiers.
//!
//! Le garde-fou ne laisse passer que les messages exacts du fichier : seuls les
//! octets de couleur et la somme de contrôle peuvent varier.

use super::{key, Entry};
use crate::color::Rgb;
use crate::clavier;
use crate::device::*;
use crate::guard::{Model, Rules, Way};
use crate::transport::Transport;
use serde::Deserialize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    appareil: Vec<Def>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Def {
    nom: String,
    #[serde(default)]
    marque: String,
    #[serde(rename = "type")]
    kind: Kind,
    modele: Vec<ModelId>,
    /// Nom de chaque lumière, dans l'ordre des numéros.
    lumieres: Vec<String>,
    /// Place de chaque lumière : [gauche-droite, haut-bas], de 0 à 1.
    #[serde(default)]
    places: Vec<[f32; 2]>,
    /// Renvoyer l'image au moins à cette cadence (ms), sinon l'appareil reprend ses couleurs.
    #[serde(default)]
    maintien: u64,
    #[serde(default)]
    ouverture: Vec<Msg>,
    image: Vec<Msg>,
    #[serde(default)]
    fermeture: Vec<Msg>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Souris,
    Clavier,
    Casque,
    Tapis,
    Enceinte,
    Micro,
    Autre,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelId {
    vid: u16,
    pid: u16,
    nom: Option<String>,
    interface: Option<i32>,
    #[serde(default)]
    page: u16,
    #[serde(default)]
    usage: u16,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Send {
    /// Message de sortie ordinaire.
    Sortie,
    /// Message de réglage (« feature report »).
    Reglage,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Msg {
    envoi: Send,
    /// Longueur totale, identifiant compris.
    taille: usize,
    /// Premiers octets, en hexadécimal ; le reste vaut 0. Le premier est l'identifiant (00 s'il n'y en a pas).
    octets: String,
    #[serde(default)]
    couleurs: Vec<Colors>,
    somme: Option<Sum>,
    /// Attente après l'envoi, en millisecondes.
    #[serde(default)]
    pause: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Colors {
    /// Place du premier octet de couleur dans le message.
    octet: usize,
    /// Lettres R, G, B dans l'ordre ; « x » saute un octet.
    #[serde(default = "rgb")]
    ordre: String,
    /// Écart entre deux lumières ; par défaut, la longueur de `ordre`.
    pas: Option<usize>,
    /// Numéros des lumières, dans l'ordre : « 0-15 » ou « 3,7,1 ».
    lampes: String,
}

fn rgb() -> String {
    "RGB".into()
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Sum {
    #[serde(rename = "type")]
    kind: SumKind,
    /// Où écrire le résultat.
    octet: usize,
    /// Premier et dernier octets additionnés.
    de: usize,
    a: usize,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum SumKind {
    /// Somme sur un octet.
    Somme8,
    /// Somme sur deux octets, le plus petit d'abord.
    Somme16,
    Xor,
}

/// Message prêt à remplir.
struct Ready {
    way: Way,
    base: Vec<u8>,
    /// (octet, lumière, composante)
    colors: Vec<(usize, usize, u8)>,
    sum: Option<Sum>,
    pause: u64,
}

impl Ready {
    fn new(m: &Msg, lamps: usize) -> Result<Self, String> {
        if !(2..=4096).contains(&m.taille) {
            return Err(format!("taille de message impossible ({})", m.taille));
        }
        if m.pause > 500 {
            return Err("une pause ne peut pas dépasser 500 ms".into());
        }
        let mut base = m
            .octets
            .split_whitespace()
            .map(|h| u8::from_str_radix(h, 16).map_err(|_| format!("« {h} » n'est pas un octet en hexadécimal")))
            .collect::<Result<Vec<u8>, _>>()?;
        if base.is_empty() || base.len() > m.taille {
            return Err(format!("{} octets donnés pour un message de {}", base.len(), m.taille));
        }
        base.resize(m.taille, 0);
        let mut colors = vec![];
        for c in &m.couleurs {
            let step = c.pas.unwrap_or(c.ordre.len());
            for (i, lamp) in list(&c.lampes)?.into_iter().enumerate() {
                if lamp >= lamps {
                    return Err(format!("la lumière {lamp} n'existe pas ({lamps} lumières)"));
                }
                for (k, ch) in c.ordre.chars().enumerate() {
                    let ch = match ch.to_ascii_uppercase() {
                        'R' => 0,
                        'G' | 'V' => 1,
                        'B' => 2,
                        'X' => continue,
                        o => return Err(format!("« {o} » : l'ordre des couleurs s'écrit avec R, G, B et x")),
                    };
                    let at = c.octet + i * step + k;
                    if at == 0 || at >= m.taille {
                        return Err(format!("l'octet de couleur {at} sort du message de {} octets", m.taille));
                    }
                    colors.push((at, lamp, ch));
                }
            }
        }
        if let Some(s) = m.somme {
            if s.octet + (s.kind == SumKind::Somme16) as usize >= m.taille || s.octet == 0 || s.a >= m.taille || s.de > s.a {
                return Err("la somme de contrôle sort du message".into());
            }
        }
        Ok(Self { way: if m.envoi == Send::Sortie { Way::Write } else { Way::Feature }, base, colors, sum: m.somme, pause: m.pause })
    }

    fn fill(&self, colors: &[Rgb], map: &[usize]) -> Vec<u8> {
        let mut b = self.base.clone();
        for (at, lamp, ch) in &self.colors {
            let c = map.get(*lamp).and_then(|l| colors.get(*l)).copied().unwrap_or(Rgb::BLACK);
            b[*at] = [c.r, c.g, c.b][*ch as usize];
        }
        if let Some(s) = self.sum {
            let part = &b[s.de..=s.a];
            match s.kind {
                SumKind::Somme8 => b[s.octet] = part.iter().fold(0, |a: u8, x| a.wrapping_add(*x)),
                SumKind::Xor => b[s.octet] = part.iter().fold(0, |a, x| a ^ x),
                SumKind::Somme16 => {
                    let v = part.iter().map(|x| *x as u16).fold(0u16, u16::wrapping_add).to_le_bytes();
                    b[s.octet..s.octet + 2].copy_from_slice(&v);
                }
            }
        }
        b
    }

    fn model(&self) -> Model {
        let mut mask = vec![0xFF; self.base.len()];
        self.colors.iter().for_each(|c| mask[c.0] = 0);
        if let Some(s) = self.sum {
            mask[s.octet] = 0;
            if s.kind == SumKind::Somme16 {
                mask[s.octet + 1] = 0;
            }
        }
        Model { way: self.way, bytes: self.base.clone(), mask }
    }
}

/// « 0-3,8 » → 0, 1, 2, 3, 8
fn list(s: &str) -> Result<Vec<usize>, String> {
    let n = |x: &str| x.trim().parse::<usize>().map_err(|_| format!("« {x} » n'est pas un numéro de lumière"));
    let mut v = vec![];
    for p in s.split(',') {
        match p.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (n(a)?, n(b)?);
                if a > b || b - a > 4096 {
                    return Err(format!("« {p} » : suite de lumières impossible"));
                }
                v.extend(a..=b);
            }
            None => v.push(n(p)?),
        }
    }
    Ok(v)
}

struct Program {
    vendor: String,
    kind: DeviceKind,
    lamps: Vec<String>,
    places: Vec<[f32; 2]>,
    open: Vec<Ready>,
    frame: Vec<Ready>,
    close: Vec<Ready>,
    keep: Option<Duration>,
    rules: Arc<[Model]>,
}

impl Program {
    fn new(d: &Def) -> Result<Self, String> {
        let n = d.lumieres.len();
        if n == 0 || n > 2048 {
            return Err("il faut entre 1 et 2048 lumières".into());
        }
        if !d.places.is_empty() && d.places.len() != n {
            return Err(format!("{} places pour {n} lumières", d.places.len()));
        }
        let all = |m: &[Msg]| m.iter().map(|m| Ready::new(m, n)).collect::<Result<Vec<_>, _>>();
        let (open, frame, close) = (all(&d.ouverture)?, all(&d.image)?, all(&d.fermeture)?);
        if frame.iter().all(|m| m.colors.is_empty()) {
            return Err("aucune couleur dans l'image".into());
        }
        if open.len() + frame.len() + close.len() > 500 {
            return Err("trop de messages".into());
        }
        if open.iter().chain(&close).any(|m| !m.colors.is_empty()) {
            return Err("les couleurs vont seulement dans l'image".into());
        }
        let rules = open.iter().chain(&frame).chain(&close).map(Ready::model).collect();
        let kind = match d.kind {
            Kind::Souris => DeviceKind::Mouse,
            Kind::Clavier => DeviceKind::Keyboard,
            Kind::Casque => DeviceKind::Headset,
            Kind::Tapis => DeviceKind::Mousepad,
            Kind::Enceinte => DeviceKind::Speaker,
            Kind::Micro => DeviceKind::Microphone,
            Kind::Autre => DeviceKind::Other,
        };
        let keep = match d.maintien {
            0 => None,
            30..=10_000 => Some(Duration::from_millis(d.maintien)),
            n => return Err(format!("maintien de {n} ms : il faut entre 30 et 10 000")),
        };
        Ok(Self { vendor: d.marque.clone(), kind, lamps: d.lumieres.clone(), places: d.places.clone(), open, frame, close, keep, rules })
    }

    /// Messages envoyés : type, identifiant et plus grande taille.
    fn sends(&self) -> Vec<(Way, u8, usize)> {
        let mut v: Vec<(Way, u8, usize)> = vec![];
        for m in self.rules.iter() {
            let n = m.bytes.len() - 1;
            match v.iter_mut().find(|x| (x.0, x.1) == (m.way, m.bytes[0])) {
                Some(x) => x.2 = x.2.max(n),
                None => v.push((m.way, m.bytes[0], n)),
            }
        }
        v
    }

    /// Place des zones d'un clavier, quand leur nom la dit.
    fn zones(&self, leds: &[Led]) -> Vec<Led> {
        let at = |n: &str| match n {
            "QWERTY" => Some((0.33, 0.6)),
            "TenKey" => Some((0.91, 0.6)),
            "FunctionKeys" => Some((0.33, 0.0)),
            "MXKeys" => Some((0.74, 0.5)),
            "Logo" => Some((0.74, 0.0)),
            _ => None,
        };
        leds.iter().zip(&self.lamps).map(|(l, n)| at(n).map_or(l.clone(), |(x, y)| Led { x, y, name: l.name.clone() })).collect()
    }

    /// Lumières affichées, disposition, et lumière affichée de chaque lampe.
    fn layout(&self, model: &str) -> (Vec<Led>, Layout, Vec<usize>) {
        let n = self.lamps.len();
        if self.kind == DeviceKind::Keyboard {
            if let Some((board, map)) = clavier::plan(model, &self.lamps) {
                return (board.leds.clone(), Layout::Keys(board), map);
            }
        }
        let t = |i: usize| if n < 2 { 0.5 } else { i as f32 / (n - 1) as f32 };
        let leds: Vec<Led> = (0..n)
            .map(|i| {
                let (x, y) = match (self.places.get(i), self.kind) {
                    (Some(p), _) => (p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)),
                    (None, DeviceKind::Mousepad) if n > 4 => super::razer::around(t(i)),
                    (None, DeviceKind::Mouse) => (0.5, t(i)),
                    _ => (t(i), 0.5),
                };
                Led { x, y, name: self.lamps[i].trim_start_matches("Key: ").into() }
            })
            .collect();
        match self.kind {
            DeviceKind::Mouse if self.places.is_empty() => return (crate::formes::mouse_leds(&self.lamps), Layout::Zones, (0..n).collect()),
            DeviceKind::Headset => return (crate::formes::headset_leds(n), Layout::Zones, (0..n).collect()),
            DeviceKind::Microphone if self.places.is_empty() => {
                let leds = leds.into_iter().map(|l| Led { x: 0.5, y: l.x, ..l }).collect();
                return (leds, Layout::Zones, (0..n).collect());
            }
            _ => {}
        }
        let zoned = if self.kind == DeviceKind::Keyboard && n <= 12 { Some(self.zones(&leds)) } else { None };
        let leds: Vec<Led> = zoned.unwrap_or(leds);
        let layout = match (self.places.is_empty(), self.kind) {
            (_, DeviceKind::Keyboard) if n <= 12 => Layout::Keys(clavier::zones(model, leds.clone())),
            (_, DeviceKind::Speaker | DeviceKind::Microphone) => Layout::Zones,
            (false, _) => Layout::Points { ratio: if self.kind == DeviceKind::Keyboard { 3.0 } else { 1.5 } },
            (true, DeviceKind::Keyboard | DeviceKind::Other) => Layout::Grid { rows: 1, cols: n },
            _ => Layout::Zones,
        };
        (leds, layout, (0..n).collect())
    }
}

pub struct Described {
    t: Box<dyn Transport>,
    p: Arc<Program>,
    desc: DeviceDesc,
    map: Vec<usize>,
}

impl Described {
    fn open(t: Box<dyn Transport>, p: Arc<Program>, key: String, name: &str) -> Res<Self> {
        let (leds, layout, map) = p.layout(name);
        // Une image complète doit avoir le temps de partir : environ 1,5 ms par message.
        let cost: f32 = p.frame.iter().map(|m| m.pause as f32 + 1.5 * m.base.len().div_ceil(65) as f32).sum();
        let mut d = Self {
            t,
            map,
            desc: DeviceDesc {
                key,
                name: name.into(),
                vendor: p.vendor.clone(),
                kind: p.kind,
                layout,
                leds,
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: false,
                sound: false,
                fps: (700.0 / cost).clamp(4.0, 30.0) as u32,
            },
            p,
        };
        let p = d.p.clone();
        d.send(&p.open, &[])?;
        Ok(d)
    }

    fn send(&mut self, list: &[Ready], colors: &[Rgb]) -> Res<()> {
        for m in list {
            let b = m.fill(colors, &self.map);
            match m.way {
                Way::Write => self.t.write(&b)?,
                Way::Feature => self.t.feature(&b)?,
            }
            if m.pause > 0 {
                std::thread::sleep(Duration::from_millis(m.pause));
            }
        }
        Ok(())
    }
}

impl Device for Described {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        let p = self.p.clone();
        self.send(&p.frame, colors)
    }

    fn keep(&self) -> Option<Duration> {
        self.p.keep
    }

    fn release(&mut self) {
        let p = self.p.clone();
        let _ = self.send(&p.close, &[]);
    }
}

/// Lit un fichier de pilotes. `file` : nom du fichier de l'utilisateur, sinon pilote livré.
fn parse(text: &str, file: Option<&str>) -> Result<Vec<Entry>, String> {
    let f: File = toml::from_str(text).map_err(|e: toml::de::Error| {
        let line = e.span().map_or(1, |s| text[..s.start.min(text.len())].matches('\n').count() + 1);
        format!("ligne {line} : {}", e.message())
    })?;
    let mut v = vec![];
    for d in f.appareil {
        let p = Arc::new(Program::new(&d).map_err(|e| format!("{} : {e}", d.nom))?);
        for m in &d.modele {
            if file.is_some() {
                refuse(m, &p).map_err(|e| format!("{} : {e}", d.nom))?;
            }
            let (p, k, name) = (p.clone(), key(m.vid, m.pid), m.nom.clone().unwrap_or(d.nom.clone()));
            let at = (m.interface.unwrap_or(-1), m.page, m.usage);
            let (sends, title) = (p.sends(), name.clone());
            v.push(Entry {
                open: Box::new(move |c| Ok(vec![Box::new(Described::open((c.transport)(Rules::File(p.rules.clone()))?, p.clone(), k.clone(), &name)?)])),
                sends,
                file: file.map(String::from),
                ..Entry::new(m.vid, m.pid, &title, at, |_| Err(DeviceError::Unsupported))
            });
        }
    }
    Ok(v)
}

/// Commandes d'enregistrement ou de mise à jour connues : interdites, même dans un fichier.
fn refuse(m: &ModelId, p: &Program) -> Result<(), String> {
    if m.vid == super::logitech::VID {
        return Err("les appareils Logitech ont leur propre pilote, qui évite d'user leur mémoire. Un fichier n'est pas permis".into());
    }
    for x in p.rules.iter() {
        let b = |i: usize| x.bytes.get(i).copied().unwrap_or(0);
        let bad = match m.vid {
            0x1038 | 0x1532 | 0x048D => x.bytes.len() < 16 || !crate::guard::allowed(m.vid, x.way, &x.bytes, false),
            0x0B05 => b(1) == 0x50,                  // ASUS : enregistrer
            // HyperX : enregistrer
            0x0951 | 0x03F0 => b(1) == 0xDE || (b(1), b(2)) == (4, 0x53) || matches!((b(0), b(1)), (0x44, 3 | 4) | (0x40 | 0x42, _)),
            0x1B1C => b(1) == 0x07 && b(2) == 0x0A,  // Corsair : micrologiciel
            _ => false,
        };
        if bad {
            return Err(format!("la commande {:02X} {:02X} {:02X} n'est pas permise pour cette marque", b(0), b(1), b(2)));
        }
    }
    Ok(())
}

include!("integres.rs");

/// Pilotes livrés avec OpenPeriph.
pub fn catalog() -> Vec<Entry> {
    BUILTIN.iter().flat_map(|(n, t)| parse(t, None).unwrap_or_else(|e| panic!("{n} : {e}"))).collect()
}

/// Résultat de la lecture d'un fichier de l'utilisateur.
#[derive(Debug, Clone, PartialEq)]
pub struct FileInfo {
    pub name: String,
    /// Noms des appareils, ou raison du refus.
    pub result: Result<Vec<String>, String>,
}

/// Fichiers ajoutés par l'utilisateur.
pub fn user(dir: &Path) -> (Vec<Entry>, Vec<FileInfo>) {
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"))).collect();
    files.sort();
    let (mut v, mut info) = (vec![], vec![]);
    for f in files.into_iter().take(100) {
        let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
        let r = std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| parse(&t, Some(&name)));
        info.push(FileInfo { name, result: r.as_ref().map(|v| v.iter().map(|e| e.name.clone()).collect()).map_err(Clone::clone) });
        v.extend(r.unwrap_or_default());
    }
    (v, info)
}

pub const EXAMPLE: &str = include_str!("../../pilotes/exemple.txt");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::{tests, Ctx};
    use crate::guard::Guard;
    use crate::transport::{Log, Sim};
    use std::cell::RefCell;

    fn ouvre(e: &Entry, s: Sim) -> Res<Box<dyn Device>> {
        let s = RefCell::new(Some(s));
        let c = Ctx { path: "", nth: 0,
            vid: e.vid,
            pid: e.pid.unwrap(),
            product: "",
            descriptor: None,
            transport: &|r| Ok(Box::new(Guard::new(Box::new(s.borrow_mut().take().unwrap()), r))),
            second: &|_, _| None,
        };
        Ok((e.open)(&c)?.remove(0))
    }

    /// Chaque pilote livré envoie les mêmes octets que le vrai code d'OpenRGB.
    #[test]
    fn toutes_les_marques_identiques_a_openrgb() {
        let reference = tests::reference(include_str!("../../tests/reference/marques.txt"));
        let all = catalog();
        let mut n = 0;
        for (k, steps) in &reference {
            let e = all.iter().find(|e| format!("{}:{}:{:x}:{:x}", key(e.vid, e.pid.unwrap()), e.iface, e.page, e.usage) == *k).unwrap_or_else(|| panic!("{k} absent"));
            let mut s = Sim::silent();
            let log = Log::default();
            s.trace = Some(log.clone());
            let take = || std::mem::take(&mut *log.lock().unwrap());
            let mut d = ouvre(e, s).unwrap();
            assert_eq!(take(), steps[0].1, "{k} {} ouverture", e.name);
            // Retrouve la lampe d'origine derrière chaque lumière affichée.
            for (f, step) in steps[1..3].iter().enumerate() {
                let p = parse_program(e);
                let (leds, _, map) = p.layout(&e.name);
                let mut c = vec![Rgb::BLACK; leds.len()];
                // Deux lampes qui partagent une lumière affichée ne peuvent pas différer : la dernière gagne.
                map.iter().enumerate().for_each(|(i, l)| c[*l] = tests::col(i + f * 1000));
                d.write_leds(&c).unwrap();
                let got = take();
                let direct: Vec<Vec<u8>> = {
                    let c: Vec<Rgb> = (0..p.lamps.len()).map(|i| tests::col(i + f * 1000)).collect();
                    let id: Vec<usize> = (0..c.len()).collect();
                    p.frame.iter().map(|m| [&[if m.way == Way::Write { b'w' } else { b'f' }], m.fill(&c, &id).as_slice()].concat()).collect()
                };
                assert_eq!(direct, step.1, "{k} {} image", e.name);
                assert_eq!(got.len(), step.1.len());
                assert!(got.iter().zip(&step.1).all(|(a, b)| a.len() == b.len()));
            }
            d.release();
            assert_eq!(take(), steps[3].1, "{k} {} fermeture", e.name);
            n += 1;
        }
        println!("{n} pilotes comparés, {} modèles", all.len());
        assert!(n > 150);
    }

    /// Micros et casques écrits à la main : les images sont celles du vrai code d'OpenRGB.
    #[test]
    fn micros_et_casques_identiques_a_openrgb() {
        let all = catalog();
        let reference = tests::reference(include_str!("../../tests/reference/son.txt"));
        for (k, steps) in &reference {
            let e = all.iter().find(|e| format!("{}:{}:{:x}:{:x}", key(e.vid, e.pid.unwrap()), e.iface, e.page, e.usage) == *k).unwrap_or_else(|| panic!("{k} absent"));
            let p = parse_program(e);
            let id: Vec<usize> = (0..p.lamps.len()).collect();
            // Les oreilles de chat passent en dernier dans l'appli, en premier dans l'appareil.
            let real = |i: usize| if k.starts_with("1532:0554") { (i + 2) % 4 } else { i };
            for (f, step) in steps.iter().enumerate() {
                let c: Vec<Rgb> = id.iter().map(|i| tests::col(real(*i) + f * 1000)).collect();
                let got: Vec<Vec<u8>> = p.frame.iter().map(|m| [&[if m.way == Way::Write { b'w' } else { b'f' }], m.fill(&c, &id).as_slice()].concat()).collect();
                assert_eq!(got, step.1, "{k} {}", e.name);
            }
        }
        assert_eq!(reference.len(), 20);
    }

    /// Messages relevés dans les projets ouverts cités en tête du fichier.
    #[test]
    fn arena_seiren_et_quadcast_2() {
        let all = catalog();
        let sent = |name: &str| {
            let e = all.iter().find(|e| e.name == name).unwrap();
            let (s, log) = Sim::silent().logged();
            let mut d = ouvre(e, s).unwrap();
            let n = d.desc().leds.len();
            d.write_leds(&(0..n).map(|i| Rgb::new(i as u8 + 1, 0, 0xA0)).collect::<Vec<_>>()).unwrap();
            let l = log.lock().unwrap().clone();
            (l, d.keep())
        };
        let (l, _) = sent("SteelSeries Arena 7");
        assert_eq!((l.len(), l[0].len()), (1, 64));
        assert_eq!(&l[0][..28], &[6, 0xA1, 1, 0, 0xA0, 1, 0x1E, 10, 2, 0, 0xA0, 1, 0x1E, 10, 3, 0, 0xA0, 1, 0x1E, 10, 4, 0, 0xA0, 1, 0x1E, 10, 0x0F, 0]);
        let (l, _) = sent("Razer Seiren V3 Chroma");
        assert_eq!(&l[0][..17], &[7, 0, 0x1F, 0, 0, 0, 0x35, 0x0F, 3, 0, 0, 0, 0, 15, 1, 0, 0xA0]);
        assert_eq!((l[0].len(), l[0][62]), (64, l[0][3..62].iter().fold(0, |a, b| a ^ b)));
        let (l, keep) = sent("HyperX QuadCast 2 S");
        assert_eq!((l.len(), &l[0][..4], keep), (7, &[0x44, 1, 6, 0][..], Some(Duration::from_millis(900))));
        assert_eq!((&l[6][..7], l[6][4 + 7 * 3], l[6][4 + 8 * 3]), (&[0x44, 2, 5, 0, 101, 0, 0xA0][..], 108, 0));
        assert_eq!(sent("HyperX QuadCast S").1, Some(Duration::from_millis(45)));
    }

    fn parse_program(e: &Entry) -> Program {
        for (_, t) in BUILTIN {
            let f: File = toml::from_str(t).unwrap();
            for d in &f.appareil {
                if d.modele.iter().any(|m| (m.vid, Some(m.pid), m.interface.unwrap_or(-1), m.page, m.usage) == (e.vid, e.pid, e.iface, e.page, e.usage)) {
                    return Program::new(d).unwrap();
                }
            }
        }
        panic!("{}", e.name)
    }

    #[test]
    fn claviers_reconnus_touche_par_touche() {
        let c = catalog();
        let e = c.iter().find(|e| e.name.contains("Strix Flare")).or(c.iter().find(|e| e.name.contains("K70 RGB"))).unwrap();
        let p = parse_program(e);
        let (leds, layout, map) = p.layout(&e.name);
        assert!(matches!(layout, Layout::Keys(_)), "{}", e.name);
        let a = p.lamps.iter().position(|l| l == "Key: A").unwrap();
        assert_eq!(leds[map[a]].name, "A");
    }

    #[test]
    fn exemple_valide_et_limite() {
        let v = parse(EXAMPLE, Some("exemple.toml")).unwrap();
        assert_eq!((v.len(), v[0].name.as_str(), v[0].file.as_deref()), (1, "Mon tapis lumineux", Some("exemple.toml")));
        let (s, log) = Sim::silent().logged();
        let mut d = ouvre(&v[0], s).unwrap();
        d.write_leds(&[Rgb::new(1, 2, 3), Rgb::new(4, 5, 6), Rgb::new(7, 8, 9)]).unwrap();
        let l = log.lock().unwrap();
        assert_eq!((l.len(), &l[0][..4], &l[1][..14]), (2, &[0, 4, 0xF2, 0][..], &[0, 0x81, 1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0][..]));
        // Le garde-fou n'accepte que ces deux messages.
        let p = Program::new(&toml::from_str::<File>(EXAMPLE).unwrap().appareil[0]).unwrap();
        let mut g = Guard::new(Box::new(Sim::silent()), Rules::File(p.rules.clone()));
        let mut m = l[1].clone();
        assert!(Transport::feature(&mut g, &m).is_ok());
        assert!(Transport::write(&mut g, &m).is_err(), "autre type d'envoi");
        m[40] = 1;
        assert!(Transport::feature(&mut g, &m).is_err(), "octet fixe modifié");
    }

    #[test]
    fn fichiers_fautifs_refuses() {
        let ko = |from: &str, to: &str| {
            assert!(EXAMPLE.contains(from), "{from}");
            parse(&EXAMPLE.replacen(from, to, 1), Some("x")).err().unwrap_or_else(|| panic!("accepté : {to}"))
        };
        ko("0-2", "0-3");
        ko("0-2", "0-99999999999");
        ko("octet = 2,", "octet = 64,");
        ko("\"00 81\"", "\"00 8G\"");
        ko("taille = 65", "taille = 1");
        ko("pause = 5 ", "pause = 5000 ");
        ko("pause = 5 ", "pose = 5 ");
        assert!(ko("0x1234", "0x046D").contains("Logitech"));
        assert!(ko("0x1234", "0x1038").contains("pas permise"));
        assert!(parse(&EXAMPLE.replacen("0x1234", "0x0B05", 1).replacen("00 04 F2", "00 50 55", 1), Some("x")).is_err());
        assert!(parse("n'importe quoi", Some("x")).is_err());
    }
}
