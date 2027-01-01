//! Lumières des cartes graphiques NVIDIA. La puce d'éclairage est sur un petit bus interne de la
//! carte, qu'on atteint par le pilote NVIDIA déjà installé : aucun pilote spécial n'est ajouté.
//! Porté d'OpenRGB (GPL-2.0-or-later), échanges comparés dans `tests/reference/gpu.txt`.
//!
//! Trois protections : seulement les cartes dont les quatre identifiants sont connus ; la puce
//! doit d'abord répondre comme prévu ; et `Fence` ne laisse passer que les registres de couleur.
//! Les commandes qui enregistrent dans la carte n'existent pas ici, et `Fence` les refuserait.

#[cfg(windows)]
pub mod nvapi;
mod table;

use super::key;
use crate::color::Rgb;
use crate::device::*;
use std::time::{Duration, Instant};
pub use table::CARDS;

pub const VID: u16 = 0x10DE;

/// Famille de puce d'éclairage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Msi,
    Evga,
    Fusion,
    Fusion2,
    Aura,
    Palit,
    Zotac,
    Colorful,
}

/// Une carte connue, reconnue par ses identifiants exacts.
#[derive(Debug, PartialEq)]
pub struct Model {
    pub dev: u16,
    /// Fabricant de la carte, et son numéro de modèle à lui.
    pub sub: (u16, u16),
    pub chip: Chip,
    pub addr: u8,
    pub name: &'static str,
}

/// Une carte graphique présente dans le PC, connue ou non.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Card {
    /// Nom donné par NVIDIA : « GeForce RTX 2070 SUPER ».
    pub name: String,
    pub dev: u16,
    pub sub: (u16, u16),
}

impl Card {
    pub fn models(&self) -> impl Iterator<Item = &'static Model> + '_ {
        CARDS.iter().filter(|m| (m.dev, m.sub) == (self.dev, self.sub))
    }
    pub fn known(&self) -> Option<&'static Model> {
        self.models().next()
    }
    pub fn maker(&self) -> Option<&'static str> {
        maker(self.sub.0)
    }
    /// « 1458:4008 » : ce qu'il faut pour ajouter un modèle.
    pub fn id(&self) -> String {
        format!("{:04X}:{:04X}", self.sub.0, self.sub.1)
    }
}

/// Marque de la carte, d'après son identifiant PCI.
pub fn maker(id: u16) -> Option<&'static str> {
    Some(match id {
        0x1043 => "ASUS",
        0x10B0 => "Gainward",
        0x10DE => "NVIDIA",
        0x1458 => "Gigabyte",
        0x1462 => "MSI",
        0x1569 => "Palit",
        0x196E => "PNY",
        0x19DA => "ZOTAC",
        0x1B4C => "GALAX ou KFA2",
        0x3842 => "EVGA",
        0x7377 => "Colorful",
        0x1028 => "Dell",
        0x103C => "HP",
        0x17AA => "Lenovo",
        0x1025 => "Acer",
        0x1849 => "ASRock",
        _ => return None,
    })
}

/// Le bus interne d'une carte. Sans registre, les octets partent ou reviennent tels quels.
pub trait Bus: Send {
    fn write(&mut self, addr: u8, reg: Option<u8>, data: &[u8]) -> Res<()>;
    fn read(&mut self, addr: u8, reg: Option<u8>, n: usize) -> Res<Vec<u8>>;
}

/// Ne laisse passer que la bonne adresse et les commandes de couleur de cette famille.
struct Fence {
    bus: Box<dyn Bus>,
    chip: Chip,
    addr: u8,
    /// Fusion : octets encore attendus par la commande en cours.
    left: u8,
}

impl Fence {
    fn allowed(&mut self, reg: Option<u8>, d: &[u8]) -> bool {
        match (self.chip, reg, d) {
            // 3F enregistrerait dans la carte.
            (Chip::Msi, Some(0x22), [v]) => (1..=0x20).contains(v),
            (Chip::Msi, Some(0x36), [v]) => *v <= 100,
            (Chip::Msi, Some(0x26 | 0x30..=0x32), [_]) => true,
            // 1F et 23 enregistreraient.
            (Chip::Evga, Some(0x0E), [v]) => matches!(v, 0xE5 | 0xE9 | 0xF5 | 0xF9 | 0xF0 | 0xE0),
            (Chip::Evga, Some(0x08), [1]) => true,
            (Chip::Evga, Some(0x60), [v]) => matches!(v, 0 | 1 | 0x0F | 0x22),
            (Chip::Evga, Some(0x6C..=0x73), [_]) => true,
            // 0E enregistrerait.
            (Chip::Aura, Some(4..=6), [_]) => true,
            (Chip::Aura, Some(7), [v]) => *v <= 4,
            (Chip::Palit, Some(0x60), [v]) => matches!(v, 0..=2 | 0x22),
            (Chip::Palit, Some(0x6C..=0x6F), [_]) => true,
            (Chip::Palit, Some(0xE0), [v]) => *v < 5,
            // Un octet à la fois : la commande, puis ses valeurs. AA enregistrerait.
            (Chip::Fusion, None, [v]) => {
                if self.left > 0 {
                    self.left -= 1;
                    return true;
                }
                let ok = matches!(v, 0x40 | 0x88 | 0xAB);
                if ok {
                    self.left = fusion_len(self.addr) - 1;
                }
                ok
            }
            (Chip::Fusion2, None, [0xAB, rest @ ..]) => rest == [0; 7],
            (Chip::Fusion2, None, [0x40 | 0x88 | 0xB0 | 0xB1, rest @ ..]) => rest.len() == 7,
            (Chip::Zotac, None, [0xA0, a, m, .., s]) => d.len() == 8 && matches!((a, m), (0, 0..=4) | (0xF1, 1)) && *s <= 9,
            // 88 au lieu de 08 enregistrerait.
            (Chip::Colorful, None, [0x08, 0, 0x20, 0x10, ..]) => d.len() == 8,
            _ => false,
        }
    }

    fn write(&mut self, reg: Option<u8>, d: &[u8]) -> Res<()> {
        if !self.allowed(reg, d) {
            return Err(DeviceError::Blocked(format!("commande hors de la liste permise ({reg:02X?} {d:02X?})")));
        }
        let r = self.bus.write(self.addr, reg, d);
        if r.is_err() {
            self.left = 0;
        }
        r
    }

    fn set(&mut self, reg: u8, v: u8) -> Res<()> {
        self.write(Some(reg), &[v])
    }

    fn get(&mut self, reg: u8) -> Res<u8> {
        self.bus.read(self.addr, Some(reg), 1)?.first().copied().ok_or(DeviceError::Timeout)
    }

    fn raw(&mut self, n: usize) -> Res<Vec<u8>> {
        self.bus.read(self.addr, None, n)
    }
}

/// À l'adresse 62, chaque commande fait huit octets au lieu de quatre.
fn fusion_len(addr: u8) -> u8 {
    if addr == 0x62 { 8 } else { 4 }
}

/// Une couleur qui ne bouge plus n'est renvoyée que de loin en loin : chaque message occupe un
/// peu la carte graphique.
const AGAIN: Duration = Duration::from_secs(30);

pub struct Gpu {
    f: Fence,
    desc: DeviceDesc,
    /// Réglages trouvés en arrivant, rendus en partant.
    before: Vec<(u8, u8)>,
    started: bool,
    last: Option<(Vec<Rgb>, Instant)>,
}

fn describe(m: &Model, key: String) -> DeviceDesc {
    let led = |x: f32, y: f32, n: &str| Led { x, y, name: n.into() };
    DeviceDesc {
        key,
        name: m.name.into(),
        vendor: m.name.split(' ').next().unwrap_or("NVIDIA").into(),
        kind: DeviceKind::Gpu,
        layout: Layout::Zones,
        leds: if m.chip == Chip::Fusion2 {
            (0..5).map(|i| led(0.1 + i as f32 * 0.2, 0.5, &format!("Zone {}", i + 1))).collect()
        } else {
            vec![led(0.5, 0.5, "Carte graphique")]
        },
        dpi: None,
        rates: vec![],
        rate: 0,
        host_mode: None,
        mouse: Default::default(),
        screen: false,
        sound: false,
        fps: if m.chip == Chip::Fusion2 { 4 } else { 6 },
    }
}

impl Gpu {
    /// Essaie chaque puce possible de cette carte. Aucune couleur n'est changée ici.
    pub fn open(card: &Card, key: String, bus: impl Fn() -> Box<dyn Bus>) -> Res<Self> {
        let mut err = DeviceError::Unsupported;
        for m in card.models() {
            match Self::try_model(m, key.clone(), bus()) {
                Ok(d) => return Ok(d),
                Err(e) => err = e,
            }
        }
        Err(err)
    }

    fn try_model(m: &Model, key: String, bus: Box<dyn Bus>) -> Res<Self> {
        let mut f = Fence { bus, chip: m.chip, addr: m.addr, left: 0 };
        probe(&mut f)?;
        let regs: &[u8] = match m.chip {
            Chip::Msi => &[0x36, 0x26, 0x30, 0x31, 0x32, 0x22],
            Chip::Evga => &[0x60, 0x6C, 0x6D, 0x6E, 0x6F, 0x70, 0x71, 0x72, 0x73],
            Chip::Aura => &[4, 5, 6, 7],
            Chip::Palit => &[0x6C, 0x6D, 0x6E, 0x6F, 0x60, 0xE0],
            _ => &[],
        };
        let mut before = vec![];
        for r in regs {
            before.push((*r, f.get(*r)?));
        }
        Ok(Self { f, desc: describe(m, key), before, started: false, last: None })
    }

    fn evga(&mut self, body: impl FnOnce(&mut Fence) -> Res<()>) -> Res<()> {
        for v in [0xE5, 0xE9, 0xF5, 0xF9] {
            self.f.set(0x0E, v)?;
        }
        let r = body(&mut self.f);
        self.f.set(0x08, 1)?;
        self.f.set(0x0E, 0xF0)?;
        self.f.set(0x0E, 0xE0)?;
        r
    }

    fn stream(&mut self, d: [u8; 4]) -> Res<()> {
        for i in 0..fusion_len(self.f.addr) as usize {
            self.f.write(None, &[d.get(i).copied().unwrap_or(0)])?;
        }
        Ok(())
    }

    /// Passe en couleur fixe, pleine luminosité.
    fn start(&mut self) -> Res<()> {
        match self.f.chip {
            Chip::Msi => {
                self.f.set(0x36, 100)?;
                self.f.set(0x22, 0x13)
            }
            Chip::Evga => self.evga(|f| {
                f.set(0x60, 1)?;
                evga_color(f, 0x6C, Rgb::BLACK)
            }),
            Chip::Fusion => self.stream([0x88, 1, 0, 0x63]),
            Chip::Aura => self.f.set(7, 1),
            _ => Ok(()),
        }
    }

    fn paint(&mut self, colors: &[Rgb]) -> Res<()> {
        let c = colors.first().copied().unwrap_or_default();
        let (r, g, b) = (c.r, c.g, c.b);
        match self.f.chip {
            Chip::Msi => [(0x26, 0), (0x30, r), (0x31, g), (0x32, b)].into_iter().try_for_each(|(k, v)| self.f.set(k, v)),
            Chip::Evga => self.evga(|f| {
                evga_color(f, 0x6C, c)?;
                evga_color(f, 0x70, Rgb::BLACK)
            }),
            Chip::Fusion => self.stream([0x40, r, g, b]),
            Chip::Aura => [(4, r), (5, g), (6, b)].into_iter().try_for_each(|(k, v)| self.f.set(k, v)),
            Chip::Palit => [(0xE0, 0), (0x60, 1), (0x6C, r), (0x6E, b), (0x6D, g), (0x6F, 0xFF)].into_iter().try_for_each(|(k, v)| self.f.set(k, v)),
            Chip::Zotac => {
                self.f.write(None, &[0xA0, 0, 0, r, g, b, 0, 0])?;
                // Sans cette relecture, la puce se bloque en changeant de mode.
                self.f.raw(32).map(|_| ())
            }
            Chip::Colorful => {
                let mut d = [0x08, 0, 0x20, 0x10, r, g, b, 0];
                d[7] = d.iter().fold(1u8, |a, x| a.wrapping_add(*x)).wrapping_neg();
                self.f.write(None, &d)
            }
            Chip::Fusion2 => {
                let at = |i: usize| colors.get(i).copied().unwrap_or_default();
                // OpenRGB envoie les zones une à une : la couleur de la deuxième n'est connue
                // qu'au deuxième passage. Ici, les deux partent ensemble, dès le premier.
                let (a, m, z) = (at(0), at(1), at(2));
                for i in 0..5u8 {
                    self.f.write(None, &[0x88, 1, 0, 0x63, 0, i + 1, 0, 0])?;
                    let c = at(i as usize);
                    let d = match i {
                        0 | 1 => [0xB0, 1, a.r, a.g, a.b, m.r, m.g, m.b],
                        2 => [0xB1, 1, z.r, z.g, z.b, 0, 0, 0],
                        _ => [0x40, c.r, c.g, c.b, i + 1, 0, 0, 0],
                    };
                    self.f.write(None, &d)?;
                }
                Ok(())
            }
        }
    }
}

fn evga_color(f: &mut Fence, at: u8, c: Rgb) -> Res<()> {
    [c.r, c.g, c.b, 0x64].into_iter().zip(at..).try_for_each(|(v, r)| f.set(r, v))
}

/// La puce attendue est-elle bien là ? Chaque famille a sa réponse. Sinon, on ne touche à rien.
fn probe(f: &mut Fence) -> Res<()> {
    let odd = |v: &[u8]| Err(DeviceError::Protocol(format!("la puce d'éclairage n'a pas répondu comme prévu ({v:02X?}), rien n'a été changé")));
    match f.chip {
        Chip::Msi => match f.get(0x22)? {
            1..=0x20 => Ok(()),
            v => odd(&[v]),
        },
        Chip::Evga => match f.get(0x60)? {
            0 | 1 | 0x0F | 0x22 => Ok(()),
            v => odd(&[v]),
        },
        Chip::Aura => match (f.get(0x20)?, f.get(0x21)?) {
            (0x15, 0x89) => Ok(()),
            (a, b) => odd(&[a, b]),
        },
        Chip::Palit => match (f.get(0)?, f.get(0xE0)?) {
            (0, 0..=4) => Ok(()),
            (a, b) => odd(&[a, b]),
        },
        Chip::Fusion => {
            for i in 0..fusion_len(f.addr) {
                f.write(None, &[if i == 0 { 0xAB } else { 0 }])?;
            }
            let mut v = vec![];
            for _ in 0..4 {
                v.extend(f.raw(1)?);
            }
            if v.len() == 4 && v[0] == 0xAB && matches!(v[1], 0x10 | 0x11 | 0x12 | 0x14) { Ok(()) } else { odd(&v) }
        }
        Chip::Fusion2 => {
            f.write(None, &[0xAB, 0, 0, 0, 0, 0, 0, 0])?;
            let v = f.raw(4)?;
            // Que des AB : le bus renvoie notre question en écho, ce n'est pas la puce.
            if v.len() == 4 && v[0] == 0xAB && v[1..] != [0xAB; 3] { Ok(()) } else { odd(&v) }
        }
        Chip::Zotac => f.write(None, &[0xA0, 0xF1, 1, 0, 0, 0, 0, 0]),
        Chip::Colorful => {
            let v = f.raw(0x1B)?;
            if v.iter().any(|b| !matches!(b, 0 | 0xFF)) { Ok(()) } else { odd(&v[..v.len().min(8)]) }
        }
    }
}

impl Device for Gpu {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        if self.last.as_ref().is_some_and(|(c, t)| c == colors && t.elapsed() < AGAIN) {
            return Ok(());
        }
        self.last = None;
        if !self.started {
            self.start()?;
            self.started = true;
        }
        self.paint(colors)?;
        self.last = Some((colors.to_vec(), Instant::now()));
        Ok(())
    }

    /// La carte retrouve ce qu'elle affichait avant, quand sa puce sait le dire.
    fn release(&mut self) {
        if !self.started {
            return;
        }
        let back = self.before.clone();
        let put = |f: &mut Fence| back.iter().try_for_each(|(r, v)| f.set(*r, *v));
        let _ = if self.f.chip == Chip::Evga { self.evga(put) } else { put(&mut self.f) };
    }
}

/// De quoi ouvrir le bus d'une carte.
type Open = Box<dyn Fn() -> Box<dyn Bus>>;

/// Cartes présentes dans le PC.
#[cfg(windows)]
fn list() -> Vec<(Card, Open)> {
    nvapi::cards()
        .into_iter()
        .map(|(c, h)| {
            let open: Open = Box::new(move || Box::new(nvapi::NvBus(h)));
            (c, open)
        })
        .collect()
}

#[cfg(not(windows))]
fn list() -> Vec<(Card, Open)> {
    vec![]
}

/// Ajoute les cartes graphiques à la détection : même essai de six secondes que les autres.
pub fn detect(f: &mut super::Found, permit: &dyn Fn(u16, u16) -> super::Permit) {
    add(f, permit, list());
}

fn add(f: &mut super::Found, permit: &dyn Fn(u16, u16) -> super::Permit, cards: Vec<(Card, Open)>) {
    for (i, (c, bus)) in cards.into_iter().enumerate() {
        f.hid.push(super::HidLine { id: key(VID, c.dev).to_uppercase(), text: format!("carte graphique  {}  {} ({})", c.name, c.maker().unwrap_or("marque inconnue"), c.id()), supported: c.known().is_some() });
        f.cards.push(c.clone());
        let Some(m) = c.known() else { continue };
        let k = if i == 0 { key(VID, c.dev) } else { format!("{}-{}", key(VID, c.dev), i + 1) };
        match permit(VID, c.dev) {
            super::Permit::Ignore => {}
            super::Permit::Look => {
                let k = super::base(&k).to_string();
                if !f.pending.iter().any(|p| p.key == k) {
                    f.pending.push(super::Pending { key: k, name: m.name.into(), check: Ok(0), trust: super::Trust::Card });
                }
            }
            super::Permit::Use => match Gpu::open(&c, k, bus) {
                Ok(d) => f.devices.push(Box::new(d)),
                Err(e) => f.errors.push(format!("{} : {e}", m.name)),
            },
        }
    }
}

/// Fiches de toutes les cartes connues, pour le catalogue.
pub fn showcase() -> impl Iterator<Item = DeviceDesc> {
    CARDS.iter().map(|m| describe(m, key(VID, m.dev)))
}

/// Fausse carte : répond comme une vraie et garde ses registres.
pub struct FakeBus {
    chip: Chip,
    regs: std::collections::HashMap<u8, u8>,
    answers: std::collections::VecDeque<u8>,
    log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl FakeBus {
    pub fn new(chip: Chip) -> Self {
        let regs = match chip {
            Chip::Msi => vec![(0x22, 8), (0x36, 60), (0x30, 9)],
            Chip::Evga => vec![(0x60, 0x0F)],
            Chip::Aura => vec![(0x20, 0x15), (0x21, 0x89), (7, 4)],
            _ => vec![],
        };
        Self { chip, regs: regs.into_iter().collect(), answers: Default::default(), log: Default::default() }
    }
}

impl Bus for FakeBus {
    fn write(&mut self, addr: u8, reg: Option<u8>, d: &[u8]) -> Res<()> {
        let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
        self.log.lock().unwrap().push(match reg {
            Some(r) => format!("w {addr:02x} {r:02x} {hex}"),
            None => format!("w {addr:02x} - {hex}"),
        });
        match (reg, d.first()) {
            (Some(r), Some(v)) => {
                self.regs.insert(r, *v);
            }
            (None, Some(0xAB)) => self.answers = [0xAB, 0x11, 0x52, 3].into(),
            _ => {}
        }
        Ok(())
    }
    fn read(&mut self, _: u8, reg: Option<u8>, n: usize) -> Res<Vec<u8>> {
        Ok(match reg {
            Some(r) => vec![self.regs.get(&r).copied().unwrap_or(0)],
            None if self.chip == Chip::Colorful => vec![7; n],
            None => (0..n).map(|_| self.answers.pop_front().unwrap_or(0)).collect(),
        })
    }
}

/// Une carte fictive de ce modèle.
pub fn simulated(m: &'static Model) -> Box<dyn Device> {
    let card = Card { name: m.name.into(), dev: m.dev, sub: m.sub };
    Box::new(Gpu::open(&card, key(VID, m.dev), || Box::new(FakeBus::new(m.chip))).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Found, Permit};
    use std::collections::HashMap;

    fn col(i: usize) -> Rgb {
        Rgb::new((i * 37 + 11) as u8, (i * 91 + 5) as u8, (i * 151 + 200) as u8)
    }

    fn open(chip: Chip, addr: u8) -> (Gpu, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let b = FakeBus::new(chip);
        let log = b.log.clone();
        let m = Model { dev: 1, sub: (1, 1), chip, addr, name: "Test" };
        let d = Gpu::try_model(&m, "x".into(), Box::new(b)).unwrap();
        log.lock().unwrap().clear();
        (d, log)
    }

    /// Mêmes échanges, dans le même ordre, que le vrai code d'OpenRGB (outils/banc_gpu.cpp).
    #[test]
    fn identique_a_openrgb() {
        let mut want: HashMap<&str, Vec<Vec<String>>> = HashMap::new();
        let mut cur = "";
        for l in include_str!("../../../tests/reference/gpu.txt").lines() {
            if let Some(n) = l.strip_prefix("= ") {
                cur = n;
            } else if l.starts_with('#') {
                want.entry(cur).or_default().push(vec![]);
            } else {
                want.get_mut(cur).unwrap().last_mut().unwrap().push(l.into());
            }
        }
        for (name, chip, addr) in [("Msi", Chip::Msi, 0x68), ("Evga", Chip::Evga, 0x49), ("Fusion", Chip::Fusion, 0x47), ("Fusion/62", Chip::Fusion, 0x62), ("Aura", Chip::Aura, 0x2A), ("Palit", Chip::Palit, 0x49), ("Zotac", Chip::Zotac, 0x49), ("Colorful", Chip::Colorful, 0x50), ("Fusion2", Chip::Fusion2, 0x50)] {
            let (mut d, log) = open(chip, addr);
            let w = &want[name];
            for s in 0..2 {
                let c: Vec<Rgb> = (0..d.desc.leds.len()).map(|i| col(s * 10 + i)).collect();
                d.write_leds(&c).unwrap();
                let got = std::mem::take(&mut *log.lock().unwrap());
                let mut w = if s == 0 { [w[0].clone(), w[1].clone()].concat() } else { w[2].clone() };
                if chip == Chip::Fusion2 {
                    // Écart voulu : la couleur de la deuxième zone part dès le premier message.
                    w[1] = w[3].clone();
                }
                assert_eq!(got, w, "{name} {s}");
                d.write_leds(&c).unwrap();
                assert!(log.lock().unwrap().is_empty(), "{name} : rien pour une couleur qui ne change pas");
            }
        }
    }

    #[test]
    fn rend_la_carte_comme_avant() {
        for chip in [Chip::Msi, Chip::Evga, Chip::Aura, Chip::Palit] {
            let (mut d, log) = open(chip, 0x49);
            let regs: Vec<u8> = d.before.iter().map(|x| x.0).collect();
            let old = d.before.clone();
            d.release();
            assert!(log.lock().unwrap().is_empty(), "sans rien avoir changé, rien à rendre");
            d.write_leds(&[Rgb::new(1, 2, 3)]).unwrap();
            d.release();
            let now: Vec<_> = regs.iter().map(|r| (*r, d.f.get(*r).unwrap())).collect();
            assert_eq!(now, old, "{chip:?}");
        }
    }

    /// Aucune commande d'enregistrement ne passe, quelle que soit la famille.
    #[test]
    fn jamais_la_memoire_de_la_carte() {
        let fence = |chip| Fence { bus: Box::new(FakeBus::new(chip)), chip, addr: 0x49, left: 0 };
        let blocked = |chip, reg, d: &[u8]| assert!(matches!(fence(chip).write(reg, d), Err(DeviceError::Blocked(_))), "{chip:?} {reg:02X?} {d:02X?}");
        blocked(Chip::Msi, Some(0x3F), &[1]);
        blocked(Chip::Evga, Some(0x1F), &[0xE5]);
        blocked(Chip::Evga, Some(0x23), &[0xE5]);
        blocked(Chip::Aura, Some(0x0E), &[1]);
        blocked(Chip::Fusion, None, &[0xAA]);
        blocked(Chip::Fusion2, None, &[0xAA, 0, 0, 0, 0, 0, 0, 0]);
        blocked(Chip::Colorful, None, &[0x88, 2, 0x32, 2, 1, 2, 3, 4]);
        // Ventilateurs, tensions et tout le reste : aucun registre hors de la couleur.
        for chip in [Chip::Msi, Chip::Evga, Chip::Aura, Chip::Palit, Chip::Fusion, Chip::Fusion2, Chip::Zotac, Chip::Colorful] {
            let open: Vec<u8> = (0..=255).filter(|r| fence(chip).write(Some(*r), &[1]).is_ok()).collect();
            assert!(open.len() <= 12, "{chip:?} {open:02X?}");
        }
        // Une couleur qui vaut AA n'est pas une commande.
        let mut f = fence(Chip::Fusion);
        for v in [0x40, 0xAA, 0xAA, 0xAA] {
            f.write(None, &[v]).unwrap();
        }
        assert!(f.write(None, &[0xAA]).is_err());
    }

    #[test]
    fn une_puce_inattendue_reste_intacte() {
        for chip in [Chip::Msi, Chip::Aura] {
            let mut b = FakeBus::new(chip);
            b.regs.clear();
            let log = b.log.clone();
            let m = Model { dev: 1, sub: (1, 1), chip, addr: 0x68, name: "Test" };
            assert!(Gpu::try_model(&m, "x".into(), Box::new(b)).is_err());
            assert!(log.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn reconnait_la_marque_exacte() {
        let card = |sub| Card { name: "NVIDIA GeForce RTX 2070 SUPER".into(), dev: 0x1E84, sub };
        let bus = |chip| -> Open { Box::new(move || Box::new(FakeBus::new(chip))) };
        // Un modèle sans lumières connues est nommé, mais jamais touché.
        let mut f = Found::default();
        add(&mut f, &|_, _| Permit::Use, vec![(card((0x3842, 0x3071)), bus(Chip::Evga))]);
        assert!(f.devices.is_empty() && f.pending.is_empty() && f.errors.is_empty());
        assert_eq!((f.cards[0].maker(), f.cards[0].id().as_str()), (Some("EVGA"), "3842:3071"));
        // Une carte connue attend d'abord son essai.
        let mut f = Found::default();
        add(&mut f, &|_, _| Permit::Look, vec![(card((0x1462, 0x373E)), bus(Chip::Msi))]);
        assert_eq!((f.pending[0].key.as_str(), f.pending[0].name.as_str()), ("10de:1e84", "MSI GeForce RTX 2070 SUPER Gaming X"));
        let mut f = Found::default();
        add(&mut f, &|_, _| Permit::Use, vec![(card((0x1458, 0x4008)), bus(Chip::Fusion))]);
        assert_eq!(f.devices[0].desc().name, "Gigabyte GeForce RTX 2070 SUPER Gaming OC 3X");
    }

    #[test]
    fn table_coherente() {
        assert!(CARDS.len() > 350, "{}", CARDS.len());
        for m in CARDS {
            assert!((8..0x78).contains(&m.addr) && !m.name.is_empty());
            drop(simulated(m));
        }
    }
}
