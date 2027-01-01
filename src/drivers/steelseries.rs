//! Claviers SteelSeries Apex, casque Arctis 5 et tapis QCK Prism.
//! Porté d'OpenRGB (Eric Samuelson, Florian Heilmann, Joseph East, Filipe S.,
//! Morgan Guimard, Edbgon et contributeurs, GPL-2.0-or-later).

use super::arctis_eq as eq;
use super::{key, Entry};
use crate::color::Rgb;
use crate::device::*;
use crate::transport::Transport;
use std::time::{Duration, Instant};

pub const VID: u16 = 0x1038;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gen {
    One,
    Two,
    Three,
}

pub struct ApexSpec {
    pub pid: u16,
    pub name: &'static str,
    pub tkl: bool,
    pub gen: Gen,
}

pub const APEX: &[ApexSpec] = &[
    ApexSpec { pid: 0x161C, name: "SteelSeries Apex 5", tkl: false, gen: Gen::One },
    ApexSpec { pid: 0x1612, name: "SteelSeries Apex 7", tkl: false, gen: Gen::One },
    ApexSpec { pid: 0x1618, name: "SteelSeries Apex 7 TKL", tkl: true, gen: Gen::One },
    ApexSpec { pid: 0x1610, name: "SteelSeries Apex Pro", tkl: false, gen: Gen::One },
    ApexSpec { pid: 0x1628, name: "SteelSeries Apex Pro TKL 2023", tkl: true, gen: Gen::Two },
    ApexSpec { pid: 0x1642, name: "SteelSeries Apex Pro TKL Gen 3", tkl: true, gen: Gen::Three },
];

const QCK: &[(u16, &str)] = &[
    (0x150A, "SteelSeries QcK Prism M"),
    (0x150D, "SteelSeries QcK Prism XL"),
    (0x151E, "SteelSeries QcK Prism XL Destiny"),
    (0x1520, "SteelSeries QcK Prism XL Lightfall"),
    (0x1514, "SteelSeries QcK Prism XL Neon Rider"),
    (0x151C, "SteelSeries QcK Prism XL Neo Noir"),
    (0x1516, "SteelSeries QcK Prism 3XL"),
    (0x1518, "SteelSeries QcK Prism 4XL"),
    (0x151A, "SteelSeries QcK Prism 5XL"),
];

pub fn catalog() -> Vec<Entry> {
    let mut v: Vec<Entry> = APEX.iter().map(|s| Entry::new(VID, s.pid, s.name, (1, 0, 0), move |t| Ok(Box::new(Apex::open(t, s)?) as _))).collect();
    for pid in [0x1250, 0x12AA] {
        v.push(Entry { audio: Some(0x04), ..Entry::new(VID, pid, "SteelSeries Arctis 5", (5, 0, 0), move |t| Ok(Box::new(Arctis5::open(t, pid)?) as _)) });
    }
    v.extend(QCK.iter().map(|(pid, name)| Entry::new(VID, *pid, name, (0, 0, 0), move |t| Ok(Box::new(Qck::open(t, *pid, name)) as _))));
    v
}

/// Codes des touches, dans l'ordre où le clavier les attend.
#[rustfmt::skip]
const KEY_CODES: [u8; 112] = [
    0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13,
    0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23,
    0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x32, 0x33, 0x34,
    0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44,
    0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x50, 0x51, 0x52, 0x64, 0xE0,
    0xE1, 0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xF0, 0x31, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0x53, 0x54,
    0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x61, 0x62, 0x63, 0xFB,
];

/// Lumière d'une touche, d'après son code HID.
pub fn led_of(code: u8) -> Option<usize> {
    KEY_CODES.iter().position(|c| *c == code)
}

/// Code HID de la touche éclairée par cette lumière.
pub fn code_of(led: usize) -> u8 {
    KEY_CODES.get(led).copied().unwrap_or(0)
}

/// Une touche dessinée : lumière, étiquette, position et taille en « unités » de touche.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub led: usize,
    pub label: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const KB_W: f32 = 22.5;
pub const KB_W_TKL: f32 = 18.25;
pub const KB_H: f32 = 6.25;

/// Disposition ANSI (`iso` ajoute la touche à gauche du W et déplace le « \ »).
pub fn keys(tkl: bool, iso: bool) -> Vec<Key> {
    let mut v = Vec::new();
    let mut row = |mut x: f32, y: f32, ks: &[(usize, &'static str, f32)]| {
        for &(led, label, w) in ks {
            if led != usize::MAX {
                v.push(Key { led, label, x, y, w, h: 1.0 });
            }
            x += w;
        }
    };
    const N: usize = usize::MAX;
    #[rustfmt::skip]
    let main = {
        row(0.0, 0.0, &[(37, "Esc", 1.0), (N, "", 1.0),
            (53, "F1", 1.0), (54, "F2", 1.0), (55, "F3", 1.0), (56, "F4", 1.0), (N, "", 0.5),
            (57, "F5", 1.0), (58, "F6", 1.0), (59, "F7", 1.0), (60, "F8", 1.0), (N, "", 0.5),
            (61, "F9", 1.0), (62, "F10", 1.0), (63, "F11", 1.0), (64, "F12", 1.0), (N, "", 0.25),
            (65, "Impr", 1.0), (66, "Défil", 1.0), (67, "Pause", 1.0)]);
        row(0.0, 1.25, &[(48, "`", 1.0), (26, "1", 1.0), (27, "2", 1.0), (28, "3", 1.0), (29, "4", 1.0),
            (30, "5", 1.0), (31, "6", 1.0), (32, "7", 1.0), (33, "8", 1.0), (34, "9", 1.0), (35, "0", 1.0),
            (41, "-", 1.0), (42, "=", 1.0), (38, "Retour", 2.0), (N, "", 0.25),
            (68, "Inser", 1.0), (69, "Début", 1.0), (70, "Pg ↑", 1.0)]);
        row(0.0, 2.25, &[(39, "Tab", 1.5), (16, "Q", 1.0), (22, "W", 1.0), (4, "E", 1.0), (17, "R", 1.0),
            (19, "T", 1.0), (24, "Y", 1.0), (20, "U", 1.0), (8, "I", 1.0), (14, "O", 1.0), (15, "P", 1.0),
            (43, "[", 1.0), (44, "]", 1.0)]);
        row(15.25, 2.25, &[(71, "Suppr", 1.0), (72, "Fin", 1.0), (73, "Pg ↓", 1.0)]);
        row(0.0, 3.25, &[(52, "Verr. maj", 1.75), (0, "A", 1.0), (18, "S", 1.0), (3, "D", 1.0), (5, "F", 1.0),
            (6, "G", 1.0), (7, "H", 1.0), (9, "J", 1.0), (10, "K", 1.0), (11, "L", 1.0), (46, ";", 1.0),
            (47, "'", 1.0)]);
        row(0.0, 5.25, &[(79, "Ctrl", 1.25), (82, "Win", 1.25), (81, "Alt", 1.25), (40, "Espace", 6.25),
            (85, "Alt", 1.25), (86, "Win", 1.25), (87, "SS", 1.25), (83, "Ctrl", 1.25), (N, "", 0.25),
            (75, "←", 1.0), (76, "↓", 1.0), (74, "→", 1.0)]);
        row(16.25, 4.25, &[(77, "↑", 1.0)]);
        let z = [(25, "Z", 1.0), (23, "X", 1.0), (2, "C", 1.0), (21, "V", 1.0), (1, "B", 1.0), (13, "N", 1.0),
            (12, "M", 1.0), (49, ",", 1.0), (50, ".", 1.0), (51, "/", 1.0), (84, "Maj", 2.75)];
        row(2.25, 4.25, &z);
        if iso {
            row(13.75, 2.25, &[(36, "Entrée", 1.25)]);
            row(12.75, 3.25, &[(45, "\\", 1.0)]);
            row(0.0, 4.25, &[(80, "Maj", 1.25), (78, "«", 1.0)]);
        } else {
            row(13.5, 2.25, &[(88, "\\", 1.5)]);
            row(12.75, 3.25, &[(36, "Entrée", 2.25)]);
            row(0.0, 4.25, &[(80, "Maj", 2.25)]);
        }
        if !tkl {
            row(18.5, 1.25, &[(94, "Num", 1.0), (95, "/", 1.0), (96, "*", 1.0), (97, "-", 1.0)]);
            row(18.5, 2.25, &[(106, "7", 1.0), (107, "8", 1.0), (108, "9", 1.0), (98, "+", 1.0)]);
            row(18.5, 3.25, &[(103, "4", 1.0), (104, "5", 1.0), (105, "6", 1.0)]);
            row(18.5, 4.25, &[(100, "1", 1.0), (101, "2", 1.0), (102, "3", 1.0), (99, "Ent", 1.0)]);
            row(18.5, 5.25, &[(109, "0", 2.0), (110, ".", 1.0)]);
        }
    };
    let _: () = main;
    for k in &mut v {
        if k.led == 98 || k.led == 99 {
            k.h = 2.0;
        }
    }
    v
}

/// Les 112 lumières d'un clavier complet. Sert aussi aux claviers des autres marques.
pub fn key_leds(tkl: bool) -> Vec<Led> {
    let width = if tkl { KB_W_TKL } else { KB_W };
    // Les lumières sans touche visible (touche multimédia, touches régionales)
    // restent dans le coin supérieur droit, là où se trouve la touche multimédia.
    let mut leds: Vec<Led> = (0..KEY_CODES.len()).map(|_| Led { x: 0.95, y: 0.0, name: String::new() }).collect();
    for iso in [true, false] {
        for k in keys(tkl, iso) {
            leds[k.led] = Led { x: (k.x + k.w / 2.0) / width, y: (k.y + k.h / 2.0) / KB_H, name: k.label.into() };
        }
    }
    leds
}

pub struct Apex {
    t: Box<dyn Transport>,
    gen: Gen,
    desc: DeviceDesc,
}

impl Apex {
    pub fn open(t: Box<dyn Transport>, s: &ApexSpec) -> Res<Self> {
        let leds = key_leds(s.tkl);
        let mut d = Self {
            t,
            gen: s.gen,
            desc: DeviceDesc {
                key: key(VID, s.pid),
                name: s.name.into(),
                vendor: "SteelSeries".into(),
                kind: DeviceKind::Keyboard,
                layout: Layout::Keys(crate::clavier::apex(s.tkl)),
                leds,
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: s.gen == Gen::One,
                sound: false,
                fps: 30,
            },
        };
        if s.gen == Gen::Three {
            let mut b = [0u8; 65];
            b[1] = 0x4B;
            d.t.feature(&b)?;
        }
        Ok(d)
    }
}

impl Device for Apex {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        let mut b = [0u8; 643];
        b[1] = if self.gen == Gen::One { 0x3A } else { 0x40 };
        b[2] = KEY_CODES.len() as u8;
        for (i, (code, c)) in KEY_CODES.iter().zip(colors).enumerate() {
            b[3 + i * 4..7 + i * 4].copy_from_slice(&[*code, c.r, c.g, c.b]);
        }
        self.t.feature(&b)
    }

    /// Commande 0x61 suivie des 640 octets de l'image (protocole décrit par apex-tux).
    fn draw_screen(&mut self, bits: &ScreenBits) -> Res<()> {
        if !self.desc.screen {
            return Err(DeviceError::Unsupported);
        }
        let mut b = [0u8; 643];
        b[1] = 0x61;
        b[2..642].copy_from_slice(bits);
        self.t.feature(&b)
    }

    fn release(&mut self) {
        let mut b = [0u8; 65];
        b[1] = if self.gen == Gen::Three { 0x41 } else { 0x3B };
        let _ = self.t.write(&b);
    }
}

pub struct Arctis5 {
    t: Box<dyn Transport>,
    desc: DeviceDesc,
    last: [Option<Rgb>; 2],
    /// Deuxième canal du casque : la puce audio.
    audio: Option<Box<dyn Transport>>,
    /// Ce que la puce a reçu (`None` : jamais touchée).
    sound: Option<Sound>,
    tune: Tune,
    /// Prochaine image : renvoi complet, une oreille à la fois.
    careful: bool,
    /// Oreille servie en premier : elle change à chaque image groupée.
    turn: bool,
    talk: Talk,
}

/// Les réponses du casque aux deux questions posées avant chaque image.
/// Elles arrivent quand il a fini le travail précédent : les attendre évite de le noyer.
#[derive(Default)]
struct Talk {
    images: u32,
    missed: u32,
    /// Silences de suite.
    silent: u32,
    ms: f32,
    /// Réponses différentes reçues (l'état de la puce des lumières), pour le diagnostic.
    seen: Vec<Vec<u8>>,
}

impl Talk {
    const WAIT: Duration = Duration::from_millis(60);
    /// Un casque muet n'est plus attendu, sauf de temps en temps.
    fn listen(&self) -> bool {
        self.silent < 5 || self.images % 200 == 0
    }
}

/// Pause entre deux messages d'un envoi de contrôle.
const GAP: Duration = Duration::from_millis(10);
/// La plus faible lumière possible.
const GLOW: Rgb = Rgb::new(0, 0, 1);

impl Arctis5 {
    pub fn open(t: Box<dyn Transport>, pid: u16) -> Res<Self> {
        Ok(Self {
            t,
            last: [None; 2],
            audio: None,
            sound: None,
            tune: Tune::default(),
            careful: false,
            turn: true,
            talk: Talk::default(),
            desc: DeviceDesc {
                key: key(VID, pid),
                name: "SteelSeries Arctis 5".into(),
                vendor: "SteelSeries".into(),
                kind: DeviceKind::Headset,
                layout: Layout::Zones,
                leds: vec![
                    Led { x: 0.0, y: 0.5, name: "Gauche".into() },
                    Led { x: 1.0, y: 0.5, name: "Droite".into() },
                ],
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: false,
                sound: false,
                // Neuf messages par image. Le moteur ralentit de lui-même si le casque ne suit pas.
                fps: 30,
            },
        })
    }

    fn send(&mut self, head: &[u8]) -> Res<()> {
        let mut b = [0u8; 37];
        b[0] = 0x06;
        b[1..1 + head.len()].copy_from_slice(head);
        self.t.write(&b)
    }

    /// Une oreille : la couleur, son numéro, puis le rangement. Chaque message part vers la puce des lumières
    /// par un lien interne assez lent ; `gap` lui laisse le temps de finir.
    fn store(&mut self, z: u8, c: Rgb, gap: Duration) -> Res<()> {
        self.send(&[0x8A, 0x42, 0, 0x20, 0x41, 0, c.r, c.g, c.b, 0xFF, 0x32, 0xC8, 0xC8])?;
        std::thread::sleep(gap);
        self.send(&[0x8A, 0x42, 0, 0x20, 0x41, 0x08, z, 0x01])?;
        std::thread::sleep(gap);
        self.send(&[0x8A, 0x42, 0, 0x20, 0x60, z])?;
        std::thread::sleep(gap);
        Ok(())
    }

    fn apply(&mut self) -> Res<()> {
        self.send(&[0x8A, 0x42, 0, 0x20, 0x05])
    }

    /// Envoi de contrôle : une oreille à la fois, sans se presser.
    fn careful(&mut self, z: u8, c: Rgb) -> Res<()> {
        self.ready()?;
        let (gap, times) = if c == Rgb::BLACK && self.tune.off == Off::Lent { (GAP * 4, 2) } else { (GAP, 1) };
        std::thread::sleep(gap);
        // Avant le noir, une lueur presque invisible : si le casque ignorait le noir pur, il s'arrêterait là
        // au lieu de garder sa dernière couleur.
        let steps: &[Rgb] = match (c == Rgb::BLACK, self.tune.off) {
            (true, Off::Lueur) => &[GLOW],
            (true, _) => &[GLOW, c],
            _ => &[c],
        };
        for _ in 0..times {
            for s in steps {
                self.store(z, *s, gap)?;
                self.apply()?;
                std::thread::sleep(gap);
            }
        }
        Ok(())
    }

    /// Pose les deux questions que pose aussi le logiciel d'origine, puis attend les réponses (message 07).
    fn ready(&mut self) -> Res<()> {
        let mut b = [0u8; 64];
        // Les réponses en retard ne comptent pas.
        for _ in 0..64 {
            if !matches!(self.t.read(&mut b, 0), Ok(n) if n > 0) {
                break;
            }
        }
        let listen = self.talk.listen();
        self.talk.images = self.talk.images.wrapping_add(1);
        let t0 = Instant::now();
        self.send(&[0x81, 0x43, 0x01, 0x22])?;
        self.send(&[0x81, 0x43, 0x01, 0x23])?;
        if !listen {
            return Ok(());
        }
        let mut got = 0;
        while got < 2 {
            let left = Talk::WAIT.saturating_sub(t0.elapsed()).as_millis() as i32;
            if left == 0 {
                break;
            }
            match self.t.read(&mut b, left) {
                Ok(0) | Err(_) => break,
                Ok(n) if b[0] == 0x07 => {
                    got += 1;
                    let r = b[..n.min(8)].to_vec();
                    if self.talk.seen.len() < 8 && !self.talk.seen.contains(&r) {
                        self.talk.seen.push(r);
                    }
                }
                Ok(_) => {}
            }
        }
        if got == 2 {
            self.talk.silent = 0;
            self.talk.ms += (t0.elapsed().as_secs_f32() * 1000.0 - self.talk.ms) * 0.1;
        } else {
            self.talk.silent = self.talk.silent.saturating_add(1);
            self.talk.missed += 1;
        }
        Ok(())
    }
}

impl Device for Arctis5 {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        let mut ears: Vec<(usize, Rgb)> = colors.iter().copied().enumerate().take(2).filter(|(z, c)| self.last[*z] != Some(*c)).collect();
        if ears.is_empty() {
            return Ok(());
        }
        let careful = std::mem::take(&mut self.careful);
        if !careful && !self.tune.split {
            // Si « appliquer » ne servait que la dernière oreille, chacune aurait quand même son tour.
            self.turn = !self.turn;
            if self.turn {
                ears.reverse();
            }
        }
        // Un envoi coupé en route sera refait en entier.
        ears.iter().for_each(|(z, _)| self.last[*z] = None);
        for (i, (zone, c)) in ears.iter().enumerate() {
            let z = *zone as u8;
            if careful {
                self.careful(z, *c)?;
                continue;
            }
            if i == 0 || self.tune.split {
                self.ready()?;
            }
            let c = if *c == Rgb::BLACK && self.tune.off == Off::Lueur { GLOW } else { *c };
            self.store(z, c, Duration::from_millis(self.tune.gap as u64))?;
            // Appliquer une seule fois, quand les deux oreilles sont prêtes : elles changent ensemble.
            if self.tune.split || i + 1 == ears.len() {
                self.apply()?;
            }
        }
        ears.iter().for_each(|(z, c)| self.last[*z] = Some(*c));
        Ok(())
    }

    fn refresh(&mut self) {
        self.last = [None; 2];
        self.careful = true;
    }

    fn set_tune(&mut self, t: Tune) {
        self.tune = t;
        // L'image suivante repart en entier, avec la nouvelle façon.
        self.last = [None; 2];
    }

    fn health(&self) -> Option<String> {
        let t = &self.talk;
        Some(if t.images == 0 {
            "aucune image envoyée".into()
        } else if t.missed >= t.images.min(5) && t.ms == 0.0 {
            format!("ne répond pas ({} images)", t.images)
        } else {
            format!("répond en {:.1} ms, {} sur {} images", t.ms, crate::sante::many(t.missed as usize, "silence", "silences"), t.images)
        })
    }

    fn trace(&self) -> Option<String> {
        let c = |c: Option<Rgb>| c.map_or("?".into(), |c| format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b));
        Some(format!("dernières couleurs={} {} réglage={:?} réponses={:02X?}", c(self.last[0]), c(self.last[1]), self.tune, self.talk.seen))
    }

    fn attach_audio(&mut self, t: Box<dyn Transport>) {
        self.audio = Some(t);
        self.desc.sound = true;
    }

    fn set_sound(&mut self, s: &Sound) -> Res<()> {
        let want = if s.on { *s } else { Sound { on: false, ..Default::default() } };
        // Jamais activé : on n'envoie rien du tout.
        if self.sound.is_none() && !want.on {
            return Ok(());
        }
        let old = self.sound;
        let t = self.audio.as_mut().ok_or(DeviceError::Unsupported)?;
        let mut send = |d: &[u8]| {
            let mut b = [0u8; 39];
            b[..d.len()].copy_from_slice(d);
            t.write(&b)
        };
        let mut changed = false;
        for (i, g) in want.bands.iter().enumerate() {
            if old.is_none_or(|o| o.bands[i] != *g) {
                send(&eq::band_message(i, *g))?;
                changed = true;
            }
        }
        // Retour de voix : remis à zéro seulement si OpenPeriph l'avait changé.
        let was = old.and_then(|o| o.sidetone);
        if want.sidetone != was {
            send(&eq::sidetone_message(want.sidetone.unwrap_or(0.0)))?;
            changed = true;
        }
        if changed {
            send(&eq::COMMIT)?;
        }
        self.sound = Some(want);
        Ok(())
    }

    fn release(&mut self) {
        // Le son redevient neutre à la fermeture.
        let _ = self.set_sound(&Sound::default());
    }
}

pub struct Qck {
    t: Box<dyn Transport>,
    desc: DeviceDesc,
}

impl Qck {
    fn open(t: Box<dyn Transport>, pid: u16, name: &str) -> Self {
        Self {
            t,
            desc: DeviceDesc {
                key: key(VID, pid),
                name: name.into(),
                vendor: "SteelSeries".into(),
                kind: DeviceKind::Mousepad,
                layout: Layout::Zones,
                leds: vec![
                    Led { x: 0.5, y: 1.0, name: "Bas".into() },
                    Led { x: 0.5, y: 0.0, name: "Haut".into() },
                ],
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: false,
                sound: false,
                fps: 20,
            },
        }
    }
}

impl Device for Qck {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, c: &[Rgb]) -> Res<()> {
        let mut b = [0u8; 525];
        b[1] = 0x0E;
        b[3] = 0x02;
        b[0x05..0x0B].copy_from_slice(&[c[0].r, c[0].g, c[0].b, 0xFF, 0x32, 0xC8]);
        b[0x0E] = 0x01;
        b[0x11..0x17].copy_from_slice(&[c[1].r, c[1].g, c[1].b, 0xFF, 0x32, 0xC8]);
        b[0x19] = 0x01;
        b[0x1A] = 0x01;
        b[0x1C] = 0x01;
        self.t.feature(&b)?;
        let mut a = [0u8; 65];
        a[1] = 0x0D;
        self.t.write(&a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Sim;

    #[test]
    fn apex5_octet_par_octet() {
        let (s, log) = Sim::silent().logged();
        let mut k = Apex::open(Box::new(s), &APEX[0]).unwrap();
        let mut c = vec![Rgb::BLACK; 112];
        c[0] = Rgb::new(9, 8, 7);
        c[111] = Rgb::new(1, 2, 3);
        k.write_leds(&c).unwrap();
        k.release();
        let l = log.lock().unwrap();
        assert_eq!(l[0].len(), 643);
        assert_eq!(&l[0][..7], &[0, 0x3A, 112, 0x04, 9, 8, 7]);
        assert_eq!(&l[0][447..451], &[0xFB, 1, 2, 3]);
        assert_eq!((l[1].len(), l[1][1]), (65, 0x3B));
    }

    #[test]
    fn ecran_octet_par_octet() {
        let (s, log) = Sim::silent().logged();
        let mut k = Apex::open(Box::new(s), &APEX[0]).unwrap();
        let mut img = [0u8; 640];
        (img[0], img[639]) = (0x80, 0x01);
        k.draw_screen(&img).unwrap();
        let l = log.lock().unwrap();
        assert_eq!((l[0].len(), &l[0][..3]), (643, &[0u8, 0x61, 0x80][..]));
        assert_eq!(&l[0][641..], &[0x01, 0]);
    }

    #[test]
    fn arctis5_n_envoie_que_les_changements() {
        let (s, log) = Sim::silent().logged();
        let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
        let (a, b) = (Rgb::new(1, 2, 3), Rgb::new(4, 5, 6));
        h.write_leds(&[a, a]).unwrap();
        assert_eq!(log.lock().unwrap().len(), 9);
        h.write_leds(&[a, a]).unwrap();
        assert_eq!(log.lock().unwrap().len(), 9);
        h.write_leds(&[a, b]).unwrap();
        let l = log.lock().unwrap();
        assert_eq!(l.len(), 15);
        assert!(l.iter().all(|p| p.len() == 37 && p[0] == 6));
        assert_eq!(&l[11][..14], &[6, 0x8A, 0x42, 0, 0x20, 0x41, 0, 4, 5, 6, 0xFF, 0x32, 0xC8, 0xC8]);
        assert_eq!(&l[12][..9], &[6, 0x8A, 0x42, 0, 0x20, 0x41, 8, 1, 1]);
    }

    /// Faux casque : il range les couleurs comme le vrai semble le faire, et peut perdre un message.
    /// `joint` : « appliquer » sert les deux oreilles, sinon seulement la dernière rangée.
    fn casque(joint: bool, lose: Option<usize>, answers: bool) -> (Sim, std::sync::Arc<std::sync::Mutex<Vec<[Rgb; 2]>>>) {
        let shown = std::sync::Arc::new(std::sync::Mutex::new(vec![[Rgb::BLACK; 2]]));
        let out = shown.clone();
        let (mut buf, mut stored, mut last, mut n) = ([0u8; 16], [Rgb::BLACK; 2], 0usize, 0usize);
        let s = Sim::new(move |d| {
            n += 1;
            if Some(n - 1) == lose {
                return None;
            }
            match (d[1], d[5]) {
                (0x81, _) => return answers.then(|| vec![7, 0x81, 0]),
                (0x8A, 0x41) => {
                    let o = d[6] as usize;
                    buf[o..o + 8].copy_from_slice(&d[7..15]);
                }
                (0x8A, 0x60) => {
                    last = d[6] as usize;
                    stored[buf[8] as usize] = Rgb::new(buf[0], buf[1], buf[2]);
                }
                (0x8A, 0x05) => {
                    let mut s = out.lock().unwrap();
                    let mut now = *s.last().unwrap();
                    if joint { now = stored } else { now[last] = stored[last] }
                    s.push(now);
                }
                _ => panic!("{d:02X?}"),
            }
            None
        });
        (s, shown)
    }

    #[test]
    fn les_deux_oreilles_changent_ensemble() {
        let c = |i: u8| [Rgb::new(i, 0, 1), Rgb::new(i, 0, 2)];
        let (s, shown) = casque(true, None, true);
        let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
        for i in 1..20 {
            h.write_leds(&c(i)).unwrap();
        }
        let s = shown.lock().unwrap();
        assert_eq!(s.len(), 20, "une seule application par image");
        assert!(s[1..].iter().enumerate().all(|(i, f)| *f == c(i as u8 + 1)), "jamais une oreille en avance sur l'autre");
        assert!(h.health().unwrap().starts_with("répond en"), "{:?}", h.health());
        assert_eq!(h.talk.missed, 0);
    }

    #[test]
    fn aucune_oreille_oubliee_meme_si_appliquer_n_en_sert_qu_une() {
        let c = |i: u8| [Rgb::new(i, 0, 1), Rgb::new(i, 0, 2)];
        let (s, shown) = casque(false, None, true);
        let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
        for i in 1..20 {
            h.write_leds(&c(i)).unwrap();
            let now = *shown.lock().unwrap().last().unwrap();
            assert!(i < 2 || now.iter().all(|x| x.r + 1 >= i), "une image de retard au plus : {now:?}");
        }
        // Couleur arrêtée : le renvoi de contrôle remet les deux d'accord.
        h.refresh();
        h.write_leds(&c(19)).unwrap();
        assert_eq!(*shown.lock().unwrap().last().unwrap(), c(19));
    }

    #[test]
    fn un_message_perdu_se_repare() {
        let c = [Rgb::new(9, 0, 1), Rgb::new(9, 0, 2)];
        for lose in 0..9 {
            let (s, shown) = casque(true, Some(lose), false);
            let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
            h.write_leds(&c).unwrap();
            h.refresh();
            h.write_leds(&c).unwrap();
            assert_eq!(*shown.lock().unwrap().last().unwrap(), c, "message {lose} perdu");
        }
    }

    /// Un casque occupé un moment après chaque message, et qui rate ce qui arrive trop tôt.
    #[test]
    fn un_casque_deborde_finit_eteint() {
        for ignore_noir in [false, true] {
            let ears = std::sync::Arc::new(std::sync::Mutex::new([Rgb::new(200, 0, 0); 2]));
            let out = ears.clone();
            let (mut color, mut zone, mut stored) = (Rgb::BLACK, 0usize, [Rgb::new(200, 0, 0); 2]);
            let mut free = Instant::now();
            let s = Sim::new(move |d| {
                let late = Instant::now() < free;
                free = Instant::now() + Duration::from_millis(4);
                if late {
                    return None;
                }
                match (d[1], d[5], d[6]) {
                    (0x8A, 0x41, 0) => color = Rgb::new(d[7], d[8], d[9]),
                    (0x8A, 0x41, _) => zone = d[7] as usize,
                    (0x8A, 0x60, _) if !(ignore_noir && color == Rgb::BLACK) => stored[zone] = color,
                    (0x8A, 0x05, _) => *out.lock().unwrap() = stored,
                    _ => {}
                }
                None
            });
            let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
            h.write_leds(&[Rgb::BLACK; 2]).unwrap();
            assert_eq!(*ears.lock().unwrap(), [Rgb::new(200, 0, 0); 2], "l'envoi rapide se perd : c'est le défaut signalé");
            h.refresh();
            h.write_leds(&[Rgb::BLACK; 2]).unwrap();
            assert_eq!(*ears.lock().unwrap(), [if ignore_noir { GLOW } else { Rgb::BLACK }; 2]);
        }
    }

    #[test]
    fn trois_facons_d_eteindre() {
        let last = |off: Off| {
            let (s, shown) = casque(true, None, true);
            let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
            h.set_tune(Tune { off, ..Default::default() });
            h.write_leds(&[Rgb::WHITE; 2]).unwrap();
            h.refresh();
            h.write_leds(&[Rgb::BLACK; 2]).unwrap();
            let s = shown.lock().unwrap();
            (s.len(), *s.last().unwrap())
        };
        // Départ, blanc, puis : lueur et noir par oreille, le double si c'est lent, la lueur seule sinon.
        assert_eq!(last(Off::Normal), (6, [Rgb::BLACK; 2]));
        assert_eq!(last(Off::Lent), (10, [Rgb::BLACK; 2]));
        assert_eq!(last(Off::Lueur), (4, [GLOW; 2]));
    }

    #[test]
    fn un_casque_muet_n_est_plus_attendu() {
        let (s, _) = casque(true, None, false);
        let mut h = Arctis5::open(Box::new(s), 0x12AA).unwrap();
        for i in 0..50 {
            h.write_leds(&[Rgb::new(i, 1, 1), Rgb::new(i, 2, 2)]).unwrap();
        }
        assert_eq!(h.talk.missed, 5);
        assert!(h.health().unwrap().starts_with("ne répond pas"));
    }

    #[test]
    fn son_du_casque() {
        let (a, _) = Sim::silent().logged();
        let (b, log) = Sim::silent().logged();
        let mut h = Arctis5::open(Box::new(a), 0x12AA).unwrap();
        assert_eq!(h.set_sound(&Sound { on: true, ..Default::default() }), Err(DeviceError::Unsupported));
        h.attach_audio(Box::new(crate::guard::Guard::new(Box::new(b), crate::guard::Rules::Vendor(VID))));
        // Tant que l'égaliseur n'est pas activé, la puce n'est jamais touchée.
        h.set_sound(&Sound::default()).unwrap();
        assert_eq!(log.lock().unwrap().len(), 0);
        let mut s = Sound { on: true, bands: [4.0, 0.0, 0.0, 2.0, 0.0], sidetone: None };
        h.set_sound(&s).unwrap();
        assert_eq!(log.lock().unwrap().len(), 6, "cinq bandes, puis application");
        s.bands[1] = -3.0;
        h.set_sound(&s).unwrap();
        s.sidetone = Some(0.5);
        h.set_sound(&s).unwrap();
        h.set_sound(&s).unwrap();
        {
            let l = log.lock().unwrap();
            assert_eq!(l.len(), 10);
            assert!(l.iter().all(|m| m.len() == 39));
            assert_eq!(l[6][..5], [4, 0x40, 0x0B, 0x10, 0x2B]);
            assert_eq!(l[8][..7], [4, 0x40, 2, 0x12, 0xC6, 0x3F, 0xFF]);
            assert_eq!(l[9][..6], eq::COMMIT);
        }
        // À la fermeture, tout redevient neutre.
        h.release();
        let l = log.lock().unwrap();
        assert_eq!(l.len(), 15);
        assert_eq!(l[10][5..15], [0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn disposition_sans_chevauchement() {
        for (tkl, iso, n) in [(false, false, 104), (false, true, 105), (true, false, 87), (true, true, 88)] {
            let k = keys(tkl, iso);
            assert_eq!(k.len(), n, "tkl={tkl} iso={iso}");
            let w = if tkl { KB_W_TKL } else { KB_W };
            for (i, a) in k.iter().enumerate() {
                assert!(a.x + a.w <= w + 0.01 && a.y + a.h <= KB_H + 0.01, "{a:?}");
                for b in &k[i + 1..] {
                    assert_ne!(a.led, b.led);
                    let o = a.x + 0.01 < b.x + b.w && b.x + 0.01 < a.x + a.w && a.y + 0.01 < b.y + b.h && b.y + 0.01 < a.y + a.h;
                    assert!(!o, "{a:?} chevauche {b:?}");
                }
            }
        }
    }
}
