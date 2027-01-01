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

/// Numéro matériel, nom, position dans le boîtier (disposition 15 d'OpenRGB : X570 Aorus).
const ZONES: [(u8, &str, f32, f32); 6] = [
    (0, "Cache des ports arrière", 0.1, 0.2),
    (1, "Ventilateur du processeur", 0.45, 0.3),
    (3, "Accent PCI-E", 0.5, 0.65),
    (4, "Bandes RVB (LED_C1 et C2)", 0.9, 0.5),
    (5, "Bande adressable D_LED1", 0.7, 0.05),
    (6, "Bande adressable D_LED2", 0.7, 0.95),
];

pub fn catalog() -> Vec<Entry> {
    PIDS.iter()
        .map(|&pid| Entry::new(VID, pid, "Carte mère Gigabyte", (-1, 0xFF89, 0xCC), move |t| Ok(Box::new(Board::open(t, pid)?) as _)))
        .collect()
}

pub struct Board {
    t: Box<dyn Transport>,
    desc: DeviceDesc,
}

impl Board {
    pub fn open(t: Box<dyn Transport>, pid: u16) -> Res<Self> {
        let mut d = Self {
            t,
            desc: DeviceDesc {
                key: key(VID, pid),
                name: "Carte mère Gigabyte".into(),
                vendor: "Gigabyte".into(),
                kind: DeviceKind::Motherboard,
                layout: Layout::Zones,
                leds: ZONES.iter().map(|z| Led { x: z.2, y: z.3, name: z.1.into() }).collect(),
                dpi: None,
                rates: vec![],
                rate: 0,
                host_mode: None,
                mouse: Default::default(),
                screen: false,
                sound: false,
                fps: 10,
            },
        };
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
        for ((led, ..), c) in ZONES.iter().zip(colors) {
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
        let mut b = Board::open(Box::new(s), 0x8297).unwrap();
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
}
