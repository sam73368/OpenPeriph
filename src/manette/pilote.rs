//! La manette vue par le reste d'OpenPeriph : un appareil avec une lumière.

use super::entree;
use super::lien::{Fausse, Manette};
use super::{service, MODELES, SONY};
use crate::color::Rgb;
use crate::device::*;
use crate::drivers::{key, Ctx, Entry};
use crate::guard::{parse_descriptor, Rules, Way};
use std::sync::Arc;

pub struct DualSense {
    desc: DeviceDesc,
    m: Arc<Manette>,
    envois: u32,
}

fn describe(key: String, pid: u16) -> DeviceDesc {
    DeviceDesc {
        key,
        name: format!("PlayStation {}", MODELES.iter().find(|m| m.0 == pid).map_or("DualSense", |m| m.1)),
        vendor: "Sony".into(),
        kind: DeviceKind::Gamepad,
        layout: Layout::Zones,
        leds: vec![Led { x: 0.5, y: 0.3, name: "Barre lumineuse".into() }],
        dpi: None,
        rates: vec![],
        rate: 0,
        host_mode: None,
        mouse: Default::default(),
        screen: false,
        sound: false,
        fps: 30,
    }
}

/// Bluetooth ou câble, d'après les messages que la manette accepte.
pub fn check(d: Option<Vec<u8>>) -> Result<usize, String> {
    let a = parse_descriptor(&d.ok_or("la manette n'a pas donné sa liste de messages")?);
    let has = |id: u8, n: usize| a.get(&(Way::Write, id)).is_some_and(|x| *x >= n);
    if has(0x31, 77) && has(0x32, 141) {
        Ok(2)
    } else if has(2, 47) {
        Ok(1)
    } else {
        Err("la manette ne déclare pas les messages prévus".into())
    }
}

fn open(c: &Ctx) -> Res<Vec<Box<dyn Device>>> {
    let cable = match check(c.descriptor.clone()) {
        Ok(n) => n == 1,
        // Une fiche du catalogue n'a pas de vrai canal : aucun fil n'est lancé.
        Err(_) if c.descriptor.is_none() && c.path.is_empty() => return Ok(vec![Box::new(Fiche(describe(key(c.vid, c.pid), c.pid)))]),
        Err(e) => return Err(DeviceError::Protocol(e)),
    };
    let rules = || (c.transport)(Rules::Vendor(SONY));
    let k = if c.nth == 0 { key(c.vid, c.pid) } else { format!("{}-{}", key(c.vid, c.pid), c.nth + 1) };
    let m = Manette::open(k.clone(), c.pid == MODELES[1].0, cable, c.path.into(), rules()?, rules()?);
    service::add(&m);
    Ok(vec![Box::new(DualSense { desc: describe(k, c.pid), m, envois: 0 })])
}

pub fn catalog() -> Vec<Entry> {
    MODELES
        .iter()
        .map(|(pid, name)| {
            let mut e = Entry::new(SONY, *pid, &format!("PlayStation {name}"), (-1, 1, 5), |_| Err(DeviceError::Unsupported));
            e.open = Box::new(open);
            e
        })
        .collect()
}

/// Manette fictive du mode démo.
pub fn simulated(pid: u16) -> Box<dyn Device> {
    let k = key(SONY, pid);
    let w = crate::guard::Guard::new(Box::new(Fausse::new(false)), Rules::Vendor(SONY));
    let m = Manette::open(k.clone(), pid == MODELES[1].0, false, String::new(), Box::new(Fausse::new(false)), Box::new(w));
    service::add(&m);
    Box::new(DualSense { desc: describe(k, pid), m, envois: 0 })
}

impl Device for DualSense {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }
    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        // Les premières images reprennent aussi la barre à l'animation bleue de la connexion.
        let first = self.envois < 3;
        self.envois += 1;
        self.m.colorer(colors.first().copied().unwrap_or_default(), first)
    }
    fn refresh(&mut self) {
        self.envois = 0;
    }
    fn health(&self) -> Option<String> {
        let v = self.m.vue();
        let s = v.sante?;
        Some(format!("{}, {} messages par seconde, batterie {} %", if v.cable { "par câble" } else { "en Bluetooth" }, v.debit, s.batterie))
    }
    fn trace(&self) -> Option<String> {
        Some(format!("dernier état : {:02X?}\nmanette virtuelle : {:?}", &self.m.vue().etat[..entree::LEN], super::virtuel::statut()))
    }
    fn release(&mut self) {
        self.m.close();
    }
}

impl Drop for DualSense {
    fn drop(&mut self) {
        self.m.close();
    }
}

struct Fiche(DeviceDesc);
impl Device for Fiche {
    fn desc(&self) -> &DeviceDesc {
        &self.0
    }
    fn write_leds(&mut self, _: &[Rgb]) -> Res<()> {
        Ok(())
    }
}
