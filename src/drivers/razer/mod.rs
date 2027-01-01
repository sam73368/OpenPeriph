//! Appareils Razer Chroma. Chaque commande est un rapport de 90 octets avec
//! une somme de contrôle. Porté d'OpenRGB (Adam Honse, GPL-2.0-or-later),
//! lui-même basé sur OpenRazer.

mod souris;
mod table;

use super::{key, Entry};
use crate::color::Rgb;
use crate::device::*;
use crate::transport::Transport;
use souris::MouseSpec;
use table::RAZER;

pub const VID: u16 = 0x1532;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Matrix {
    Standard,
    Extended,
    Linear,
}

pub struct RazerSpec {
    pub pid: u16,
    pub name: &'static str,
    pub kind: DeviceKind,
    pub matrix: Matrix,
    pub txid: u8,
    pub led: u8,
    pub rows: u8,
    pub cols: u8,
    pub iface: i32,
    pub page: u16,
    pub usage: u16,
}

/// Ces appareils doivent d'abord passer en mode logiciel.
const NEEDS_SOFTWARE_MODE: &[u16] = &[0x0068, 0x0F07, 0x0F26];

pub fn spec(pid: u16) -> Option<&'static RazerSpec> {
    RAZER.iter().find(|s| s.pid == pid)
}

pub fn catalog() -> Vec<Entry> {
    RAZER
        .iter()
        .map(|s| Entry::new(VID, s.pid, s.name, (s.iface, s.page, s.usage), move |t| Ok(Box::new(Razer::open(t, s)?) as _)))
        .collect()
}

/// Les barres de son mettent les mêmes messages dans une enveloppe numérotée.
pub fn report_id(pid: u16) -> u8 {
    if matches!(pid, 0x0532 | 0x054A) { 7 } else { 0 }
}

/// Rapport complet : 1 octet d'identifiant HID (0) + 90 octets.
fn report(txid: u8, class: u8, id: u8, size: u8, args: &[u8]) -> [u8; 91] {
    let mut r = [0u8; 91];
    r[2] = txid;
    r[6] = size;
    r[7] = class;
    r[8] = id;
    r[9..9 + args.len()].copy_from_slice(args);
    r[89] = r[3..89].iter().fold(0, |a, b| a ^ b);
    r
}

/// Nom de chaque lumière du modèle, case par case. Vide si OpenRGB ne le documente pas.
fn names(s: &RazerSpec) -> Vec<String> {
    let mut v = vec![String::new(); s.rows as usize * s.cols as usize];
    let id = format!("{:04X}", s.pid);
    let line = include_str!("touches.txt").lines().filter(|l| !l.starts_with('#')).find_map(|l| l.split_once('|').filter(|x| x.0.split(',').any(|p| p == id)));
    for (i, n) in line.map_or("", |x| x.1).split(';').filter_map(|c| c.split_once('=')) {
        if let Some(x) = i.parse::<usize>().ok().and_then(|i| v.get_mut(i)) {
            *x = n.replace("PV", ";");
        }
    }
    v
}

/// Ce qu'on affiche : type, disposition, lumières, et la lumière affichée de chaque case.
fn picture(s: &'static RazerSpec) -> (DeviceKind, Layout, Vec<Led>, Vec<usize>) {
    let (rows, cols) = (s.rows as usize, s.cols as usize);
    let n = rows * cols;
    let names = names(s);
    let laptop = s.name.starts_with("Razer Blade") || s.name.starts_with("Razer Book");
    let kind = if laptop { DeviceKind::Keyboard } else { s.kind };
    let same: Vec<usize> = (0..n).collect();
    let at = |i: usize, n: usize| if n < 2 { 0.5 } else { i as f32 / (n - 1) as f32 };
    let grid = || -> Vec<Led> {
        (0..n)
            .map(|i| {
                let (x, y) = if s.kind == DeviceKind::Mousepad && cols > 4 { around(at(i % cols, cols)) } else { (at(i % cols, cols), at(i / cols, rows)) };
                Led { x, y, name: format!("Lumière {}", i + 1) }
            })
            .collect()
    };
    match kind {
        DeviceKind::Keyboard => {
            if let Some((board, map)) = crate::clavier::plan(s.name, &names) {
                return (kind, Layout::Keys(board), board.leds.clone(), map);
            }
            let leds = grid();
            (kind, Layout::Keys(crate::clavier::zones(s.name, leds.clone())), leds, same)
        }
        DeviceKind::Mouse => (kind, Layout::Zones, crate::formes::mouse_leds(&names), same),
        DeviceKind::Headset => (kind, Layout::Zones, crate::formes::headset_leds(n), same),
        DeviceKind::Mousepad => (kind, Layout::Zones, grid(), same),
        // Matrice de 8 sur 8, envoyée en quatre rangées de seize.
        DeviceKind::Microphone => {
            let led = |i: usize| Led { x: at(i % 8, 8), y: at(i / 8, 8), name: format!("Rang {}, {}", i / 8 + 1, i % 8 + 1) };
            (kind, Layout::Grid { rows: 8, cols: 8 }, (0..n).map(led).collect(), same)
        }
        DeviceKind::Speaker => (kind, Layout::Zones, crate::formes::speaker_leds(&names, cols), same),
        _ => (kind, Layout::Grid { rows, cols }, grid(), same),
    }
}

pub struct Razer {
    t: Box<dyn Transport>,
    mouse: Option<&'static MouseSpec>,
    s: &'static RazerSpec,
    desc: DeviceDesc,
    /// Lumière affichée derrière chaque case envoyée à l'appareil.
    pub map: Vec<usize>,
}

impl Razer {
    pub fn open(t: Box<dyn Transport>, s: &'static RazerSpec) -> Res<Self> {
        let (kind, layout, leds, map) = picture(s);
        let mut d = Self {
            t,
            mouse: souris::MICE.iter().find(|m| m.pid == s.pid),
            s,
            map,
            desc: DeviceDesc {
                key: key(VID, s.pid),
                name: s.name.into(),
                vendor: "Razer".into(),
                kind,
                layout,
                leds,
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: false,
                sound: false,
                fps: if s.rows > 2 { 20 } else { 30 },
            },
        };
        if NEEDS_SOFTWARE_MODE.contains(&s.pid) {
            d.send(0x00, 0x04, 2, &[0x03, 0])?;
        }
        // Luminosité matérielle au maximum : OpenPeriph gère la sienne.
        let args = [0, s.led, 0xFF];
        match s.matrix {
            Matrix::Extended => d.send(0x0F, 0x04, 3, &args)?,
            _ => d.send(0x03, 0x03, 3, &args)?,
        }
        // Lecture seule : une souris muette garde simplement ses réglages cachés.
        if let Some(m) = d.mouse {
            if let Ok(current) = d.read_dpi(m) {
                d.desc.dpi = Some(DpiInfo { min: 100, max: m.dpi_max, step: 50, current });
                // Les anciens modèles refusent : leur bouton garde ses paliers d'usine.
                if let Ok((v, _)) = d.read_levels(m) {
                    (d.desc.mouse.levels, d.desc.mouse.store) = (v, true);
                }
                if m.rate_max > 0 {
                    if let Ok(hz) = d.read_rate(m) {
                        d.desc.rate = hz;
                        d.desc.rates = RATES.iter().map(|r| r.0).filter(|r| *r <= m.rate_max).collect();
                    }
                }
            }
        }
        Ok(d)
    }

    fn send(&mut self, class: u8, id: u8, size: u8, args: &[u8]) -> Res<()> {
        let mut r = report(self.s.txid, class, id, size, args);
        r[0] = report_id(self.s.pid);
        self.t.feature(&r)
    }
}

/// Fréquence, code des anciens modèles (0 = impossible), code des modèles récents.
const RATES: [(u16, u8, u8); 6] = [(125, 8, 0x40), (500, 2, 0x10), (1000, 1, 0x08), (2000, 0, 0x04), (4000, 0, 0x02), (8000, 0, 0x01)];

impl Razer {
    /// Pose une question et attend la réponse, comme OpenRazer.
    fn ask(&mut self, txid: u8, class: u8, id: u8, size: u8, args: &[u8]) -> Res<[u8; 80]> {
        self.t.feature(&report(txid, class, id, size, args))?;
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(4));
            let mut b = [0u8; 91];
            if self.t.get_feature(&mut b)? < 90 {
                return Err(DeviceError::Timeout);
            }
            match b[1] {
                // Occupée, ou réponse d'une autre question
                0 | 1 => continue,
                2 if (b[7], b[8]) == (class, id) => return Ok(b[9..89].try_into().unwrap()),
                2 => continue,
                4 => return Err(DeviceError::Timeout),
                _ => return Err(DeviceError::Protocol("la souris a refusé la commande".into())),
            }
        }
        Err(DeviceError::Timeout)
    }

    fn read_dpi(&mut self, m: &MouseSpec) -> Res<u16> {
        let r = self.ask(m.txid, 0x04, 0x85, 7, &[0])?;
        match u16::from_be_bytes([r[1], r[2]]) {
            d if (50..=50_000).contains(&d) => Ok(d),
            d => Err(DeviceError::Protocol(format!("DPI illisible ({d})"))),
        }
    }

    /// Paliers du bouton de DPI, et numéro de celui en cours (à partir de 1).
    fn read_levels(&mut self, m: &MouseSpec) -> Res<(Vec<u16>, u8)> {
        let r = self.ask(m.txid, 0x04, 0x86, 0x26, &[1])?;
        let v: Vec<u16> = (0..r[2].min(5) as usize).map(|i| u16::from_be_bytes([r[4 + i * 7], r[5 + i * 7]])).collect();
        if v.is_empty() || v.iter().any(|d| !(50..=50_000).contains(d)) {
            return Err(DeviceError::Protocol("paliers de DPI illisibles".into()));
        }
        Ok((v, r[1]))
    }

    fn read_rate(&mut self, m: &MouseSpec) -> Res<u16> {
        let r = if m.rate_new { self.ask(m.rate_txid, 0x00, 0xC0, 1, &[])?[1] } else { self.ask(m.rate_txid, 0x00, 0x85, 1, &[])?[0] };
        let found = RATES.iter().find(|x| r != 0 && r == if m.rate_new { x.2 } else { x.1 });
        found.map(|x| x.0).ok_or(DeviceError::Protocol("fréquence illisible".into()))
    }

    /// La souris garde ces deux réglages : le garde-fou ne s'ouvre que le temps de l'envoi.
    fn set(&mut self, txid: u8, class: u8, id: u8, size: u8, args: &[u8]) -> Res<()> {
        self.t.unlock(true);
        let r = self.ask(txid, class, id, size, args);
        self.t.unlock(false);
        r.map(|_| ())
    }
}

/// La bande lumineuse d'un tapis en fait le tour : haut droit, puis bas, puis haut gauche.
pub fn around(t: f32) -> (f32, f32) {
    // côté droit (0.75), bas (1), côté gauche (0.75)
    let p = t * 2.5;
    if p < 0.75 {
        (1.0, 0.25 + p)
    } else if p < 1.75 {
        (1.0 - (p - 0.75), 1.0)
    } else {
        (0.0, 1.0 - (p - 1.75))
    }
}

impl Device for Razer {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        let cols = self.s.cols as usize;
        let last = self.s.cols - 1;
        let colors: Vec<Rgb> = self.map.iter().map(|m| colors.get(*m).copied().unwrap_or_default()).collect();
        for (row, line) in colors.chunks(cols).take(self.s.rows as usize).enumerate() {
            let rgb = line.iter().flat_map(|c| [c.r, c.g, c.b]);
            let n = (line.len() * 3) as u8;
            let row = row as u8;
            let (class, id, size, head): (u8, u8, u8, Vec<u8>) = match self.s.matrix {
                Matrix::Standard => (0x03, 0x0B, n + 4, vec![0xFF, row, 0, last]),
                Matrix::Extended => (0x0F, 0x03, n + 5, vec![0, 0, row, 0, last]),
                Matrix::Linear => (0x03, 0x0C, 0x32, vec![0, last]),
            };
            let args: Vec<u8> = head.into_iter().chain(rgb).collect();
            self.send(class, id, size, &args)?;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        match self.s.matrix {
            Matrix::Extended => self.send(0x0F, 0x02, 0x0C, &[0, 0, 0x08]),
            _ => self.send(0x03, 0x0A, 2, &[0x05, 0]),
        }
    }

    fn set_dpi(&mut self, dpi: u16) -> Res<u16> {
        let m = self.mouse.ok_or(DeviceError::Unsupported)?;
        let dpi = dpi.clamp(100, m.dpi_max);
        // Déjà la bonne valeur : rien à enregistrer dans la souris.
        if self.read_dpi(m)? != dpi {
            let [a, b] = dpi.to_be_bytes();
            self.set(m.txid, 0x04, 0x05, 7, &[1, a, b, a, b, 0, 0])?;
        }
        let now = self.read_dpi(m)?;
        if let Some(d) = &mut self.desc.dpi {
            d.current = now;
        }
        Ok(now)
    }

    fn look(&mut self) -> Res<()> {
        let now = self.read_dpi(self.mouse.ok_or(DeviceError::Unsupported)?)?;
        if let Some(d) = &mut self.desc.dpi {
            d.current = now;
        }
        Ok(())
    }

    fn write_levels(&mut self, v: &[u16]) -> Res<()> {
        let m = self.mouse.filter(|_| self.desc.mouse.store).ok_or(DeviceError::Unsupported)?;
        let v: Vec<u16> = v.iter().take(5).map(|d| (*d).clamp(100, m.dpi_max)).collect();
        if v.is_empty() {
            return Err(DeviceError::Protocol("garde au moins un palier".into()));
        }
        let now = self.read_dpi(m)?;
        let at = (0..v.len()).min_by_key(|i| v[*i].abs_diff(now)).unwrap_or(0) as u8 + 1;
        // Comme OpenRazer : mémoire, palier en cours, nombre, puis numéro, X, Y et deux zéros.
        let mut args = vec![1, at, v.len() as u8];
        for (i, d) in v.iter().enumerate() {
            let [a, b] = d.to_be_bytes();
            args.extend([i as u8, a, b, a, b, 0, 0]);
        }
        self.set(m.txid, 0x04, 0x06, 0x26, &args)?;
        let got = self.read_levels(m)?.0;
        self.desc.mouse.levels = got.clone();
        self.look()?;
        if got == v { Ok(()) } else { Err(DeviceError::Protocol("la souris n'a pas gardé ces paliers".into())) }
    }

    fn set_rate(&mut self, hz: u16) -> Res<u16> {
        let m = self.mouse.filter(|m| m.rate_max >= hz).ok_or(DeviceError::Unsupported)?;
        let x = RATES.iter().find(|x| x.0 == hz && (m.rate_new || x.1 != 0)).ok_or(DeviceError::Unsupported)?;
        if self.read_rate(m)? != hz {
            if m.rate_new {
                self.set(m.rate_txid, 0x00, 0x40, 2, &[0, x.2])?;
                if m.rate_again != 0 {
                    self.set(m.rate_again, 0x00, 0x40, 2, &[1, x.2])?;
                }
            } else {
                self.set(m.rate_txid, 0x00, 0x05, 1, &[x.1])?;
            }
        }
        self.desc.rate = self.read_rate(m)?;
        Ok(self.desc.rate)
    }

    fn release(&mut self) {
        if NEEDS_SOFTWARE_MODE.contains(&self.s.pid) {
            let _ = self.send(0x00, 0x04, 2, &[0, 0]);
        }
    }
}

/// Fausse souris : garde le DPI et la fréquence.
#[cfg(test)]
pub fn simulated_mouse() -> crate::transport::Sim {
    let (mut dpi, mut rate, mut rate2) = ([6u8, 0x40], 2u8, 0x10u8);
    let mut levels = vec![1u8, 2, 2, 0, 3, 0x20, 3, 0x20, 0, 0, 1, 6, 0x40, 6, 0x40, 0, 0];
    crate::transport::Sim::new(move |q| {
        let mut r = q.to_vec();
        r[1] = 2;
        match (q[7], q[8]) {
            (4, 0x85) => r[10..12].copy_from_slice(&dpi),
            (4, 5) => dpi = [q[10], q[11]],
            (4, 0x86) => r[9..9 + levels.len()].copy_from_slice(&levels),
            (4, 6) => levels = q[9..9 + 38].to_vec(),
            (0, 0x85) => r[9] = rate,
            (0, 5) => rate = q[9],
            (0, 0xC0) => r[10] = rate2,
            (0, 0x40) => rate2 = q[10],
            _ => return None,
        }
        Some(r)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Sim;

    /// Octets attendus : calculés avec les fonctions d'OpenRazer (razerchromacommon.c).
    #[test]
    fn dpi_et_frequence() {
        use crate::guard::{Guard, Rules};
        for m in souris::MICE {
            let (s, log) = simulated_mouse().logged();
            let mut d = Razer::open(Box::new(Guard::new(Box::new(s), Rules::Vendor(VID))), spec(m.pid).unwrap()).unwrap();
            assert_eq!(d.desc.dpi, Some(DpiInfo { min: 100, max: m.dpi_max, step: 50, current: 1600 }));
            let sets = |l: &crate::transport::Log| l.lock().unwrap().iter().filter(|q| matches!((q[7], q[8]), (4, 5) | (0, 5 | 0x40))).cloned().collect::<Vec<_>>();
            assert!(sets(&log).is_empty(), "ouvrir ne change rien");
            assert_eq!(d.set_dpi(1600), Ok(1600));
            assert!(sets(&log).is_empty(), "même valeur : rien n'est envoyé");
            assert_eq!(d.set_dpi(3200), Ok(3200));
            let q = &sets(&log)[0];
            assert_eq!(&q[..16], &[0, 0, m.txid, 0, 0, 0, 7, 4, 5, 1, 0x0C, 0x80, 0x0C, 0x80, 0, 0]);
            assert_eq!(q[89], 7 ^ 4 ^ 5 ^ 1);
            // Paliers du bouton : razer_chroma_misc_set_dpi_stages(VARSTORE, 3, 2, …)
            assert_eq!(d.desc.mouse.levels, vec![800, 1600]);
            d.write_levels(&[400, 3200, 6400]).unwrap();
            assert_eq!(d.desc.mouse.levels, vec![400, 3200, 6400]);
            let q = log.lock().unwrap().iter().rfind(|q| (q[7], q[8]) == (4, 6)).cloned().unwrap();
            assert_eq!(&q[6..26], &[0x26, 4, 6, 1, 2, 3, 0, 1, 0x90, 1, 0x90, 0, 0, 1, 0x0C, 0x80, 0x0C, 0x80, 0, 0]);
            if m.rate_max > 0 {
                assert_eq!(d.set_rate(1000), Ok(1000));
                let n = if m.rate_again != 0 { 3 } else { 2 };
                assert_eq!(sets(&log).len(), n);
                assert_eq!(d.set_rate(d.desc.rates.last().copied().unwrap()), Ok(m.rate_max));
            }
        }
        // Le garde-fou refuse le même message en dehors d'un réglage demandé.
        let mut g = Guard::new(Box::new(Sim::silent()), Rules::Vendor(VID));
        assert!(crate::transport::Transport::feature(&mut g, &report(0x1F, 4, 5, 7, &[1, 3, 0x20, 3, 0x20])).is_err());
        assert!(crate::transport::Transport::feature(&mut g, &report(0x1F, 4, 6, 0x26, &[1, 1, 1, 0, 3, 0x20, 3, 0x20])).is_err());
    }

    #[test]
    fn tous_les_appareils_tiennent_dans_un_rapport() {
        for s in RAZER {
            let mut d = Razer::open(Box::new(Sim::silent()), s).unwrap();
            let n = d.desc.leds.len();
            d.write_leds(&vec![Rgb::WHITE; n]).unwrap();
        }
    }

    #[test]
    fn goliathus_octet_par_octet() {
        let (s, log) = Sim::silent().logged();
        let mut d = Razer::open(Box::new(s), spec(0x0C01).unwrap()).unwrap();
        log.lock().unwrap().clear();
        d.write_leds(&[Rgb::new(0x10, 0x20, 0x40)]).unwrap();
        let l = log.lock().unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].len(), 91);
        // identifiant, état, transaction, 2 octets restants, protocole, taille, classe, commande
        assert_eq!(&l[0][..9], &[0, 0, 0x3F, 0, 0, 0, 8, 0x0F, 0x03]);
        assert_eq!(&l[0][9..17], &[0, 0, 0, 0, 0, 0x10, 0x20, 0x40]);
        assert_eq!(l[0][89], 8 ^ 0x0F ^ 0x03 ^ 0x10 ^ 0x20 ^ 0x40);
        assert_eq!(&l[1][6..12], &[0x0C, 0x0F, 0x02, 0, 0, 0x08]);
    }
}
