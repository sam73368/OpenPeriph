//! Un module par marque. `detect` associe chaque périphérique USB à son pilote.

pub mod arctis_eq;
pub mod fichier;
pub mod gigabyte;
pub mod gpu;
pub mod lamparray;
pub mod logitech;
pub mod razer;
pub mod reseau;
pub mod steelseries;

use crate::device::{Device, Res};
use crate::guard::{self, Guard, Rules, Way};
use crate::manette::SONY;
use crate::transport::{Hid, Sim, Transport};
use std::collections::{HashMap, HashSet};

/// Ce qu'il faut pour ouvrir un appareil.
pub struct Ctx<'a> {
    pub vid: u16,
    pub pid: u16,
    /// Nom que l'appareil se donne.
    pub product: &'a str,
    pub descriptor: Option<Vec<u8>>,
    /// Chemin de l'appareil dans le système ; vide pour un faux canal.
    pub path: &'a str,
    /// Combien d'appareils du même modèle sont déjà ouverts.
    pub nth: usize,
    /// Ouvre le canal, toujours derrière le garde-fou.
    pub transport: &'a dyn Fn(Rules) -> Res<Box<dyn Transport>>,
    /// Ouvre l'autre canal du même appareil : celui qui accepte ce message.
    pub second: &'a dyn Fn(u8, Rules) -> Option<Box<dyn Transport>>,
}

pub type Open = Box<dyn Fn(&Ctx) -> Res<Vec<Box<dyn Device>>> + Send + Sync>;

pub struct Entry {
    pub vid: u16,
    /// `None` : tous les modèles qui suivent la même norme.
    pub pid: Option<u16>,
    pub name: String,
    /// Interface USB (-1 = n'importe laquelle), page et usage HID (0 = ignorés).
    pub iface: i32,
    pub page: u16,
    pub usage: u16,
    pub open: Open,
    /// Message que doit accepter le canal audio du même appareil.
    pub audio: Option<u8>,
    /// Messages prévus, pour les pilotes par fichier.
    pub sends: Vec<(Way, u8, usize)>,
    /// Fichier ajouté par l'utilisateur : personne n'a vérifié ce pilote.
    pub file: Option<String>,
}

impl Entry {
    /// Appareil d'un modèle précis, ouvert par un pilote écrit dans OpenPeriph.
    pub fn new(vid: u16, pid: u16, name: &str, at: (i32, u16, u16), open: impl Fn(Box<dyn Transport>) -> Res<Box<dyn Device>> + Send + Sync + 'static) -> Self {
        let rules = rules_of(vid);
        Self {
            vid,
            pid: Some(pid),
            name: name.into(),
            iface: at.0,
            page: at.1,
            usage: at.2,
            open: Box::new(move |c| Ok(vec![open((c.transport)(rules.clone())?)?])),
            audio: None,
            sends: vec![],
            file: None,
        }
    }

    fn matches(&self, d: &hidapi::DeviceInfo) -> bool {
        (self.vid == 0 || self.vid == d.vendor_id())
            && self.pid.is_none_or(|p| p == d.product_id())
            && (self.iface < 0 || d.interface_number() < 0 || d.interface_number() == self.iface)
            && (self.page == 0 || d.usage_page() == 0 && self.pid.is_some() || (d.usage_page() == self.page && (self.usage == 0 || d.usage() == self.usage)))
    }

    fn trust(&self) -> Trust {
        match (&self.file, self.pid) {
            (Some(f), _) => Trust::File(f.clone()),
            (None, Some(_)) => Trust::Compared,
            (None, None) if self.page == lamparray::PAGE => Trust::Standard("la norme LampArray"),
            (None, None) => Trust::Standard("le protocole commun des Logitech G"),
        }
    }

    fn label(&self, d: &hidapi::DeviceInfo) -> String {
        let product = d.product_string().unwrap_or("").trim();
        match self.pid {
            Some(_) => self.name.clone(),
            None if self.vid == logitech::VID => logitech::label(d.product_id(), product),
            None if product.is_empty() => self.name.clone(),
            None => product.into(),
        }
    }
}

/// Tous les appareils pris en charge. Les pilotes précis passent avant les normes.
pub fn catalog() -> Vec<Entry> {
    let mut v = steelseries::catalog();
    v.extend(razer::catalog());
    v.extend(gigabyte::catalog());
    v.extend(crate::manette::pilote::catalog());
    v.extend(fichier::catalog());
    v.extend(logitech::catalog());
    v.extend(lamparray::catalog());
    v
}

#[derive(Debug, Clone, Default)]
pub struct HidLine {
    pub id: String,
    pub text: String,
    pub supported: bool,
}

/// Appareil reconnu, mais que l'utilisateur n'a pas encore approuvé.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub key: String,
    pub name: String,
    /// Les messages qu'OpenPeriph enverrait sont-ils bien déclarés par l'appareil ?
    pub check: Result<usize, String>,
    pub trust: Trust,
}

/// D'où vient la façon de parler à cet appareil.
#[derive(Debug, Clone, PartialEq)]
pub enum Trust {
    /// Modèle connu, octets comparés à OpenRGB.
    Compared,
    /// Norme ou protocole commun : ce modèle précis n'a pas été vérifié.
    Standard(&'static str),
    /// Fichier ajouté par l'utilisateur.
    File(String),
    /// Carte graphique reconnue par ses identifiants ; sa puce est vérifiée avant toute couleur.
    Card,
}

#[derive(Default)]
pub struct Found {
    pub devices: Vec<Box<dyn Device>>,
    pub pending: Vec<Pending>,
    pub errors: Vec<String>,
    pub hid: Vec<HidLine>,
    /// Cartes graphiques NVIDIA du PC, avec ou sans lumières connues.
    pub cards: Vec<gpu::Card>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Permit {
    Ignore,
    /// Regarder sans rien envoyer.
    Look,
    Use,
}

/// Messages envoyés à chaque famille : type, identifiant, taille sans l'identifiant.
fn needs(e: &Entry) -> Vec<(Way, u8, usize)> {
    if !e.sends.is_empty() {
        return e.sends.clone();
    }
    match (e.vid, e.audio) {
        (0x1038, Some(_)) => vec![(Way::Write, 6, 36)],
        (0x1038, None) if e.iface == 1 => vec![(Way::Feature, 0, 642), (Way::Write, 0, 64)],
        (0x1038, None) => vec![(Way::Feature, 0, 524), (Way::Write, 0, 64)],
        (0x1532, _) => vec![(Way::Feature, razer::report_id(e.pid.unwrap_or(0)), 90)],
        (0x048D, _) => vec![(Way::Feature, 0xCC, 63)],
        (0x046D, _) => vec![(Way::Write, 0x11, 19)],
        _ => vec![],
    }
}

/// Compare ce qu'OpenPeriph enverrait à ce que l'appareil déclare accepter.
fn check(needs: &[(Way, u8, usize)], d: Option<Vec<u8>>) -> Result<usize, String> {
    let a = guard::parse_descriptor(&d.ok_or("l'appareil n'a pas donné sa liste de messages")?);
    for (way, id, n) in needs {
        match a.get(&(*way, *id)) {
            None => return Err(format!("message {id:02X} non déclaré par l'appareil")),
            Some(max) if n > max => return Err(format!("message {id:02X} : {n} octets prévus, {max} acceptés")),
            _ => {}
        }
    }
    Ok(needs.len())
}

/// Cherche les appareils USB, puis les cartes graphiques.
pub fn detect(catalog: &[Entry], permit: &dyn Fn(u16, u16) -> Permit) -> Found {
    let mut f = detect_usb(catalog, permit);
    gpu::detect(&mut f, permit);
    f
}

fn detect_usb(catalog: &[Entry], permit: &dyn Fn(u16, u16) -> Permit) -> Found {
    let mut f = Found::default();
    let api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            f.errors.push(format!("Accès USB impossible : {e}"));
            return f;
        }
    };
    let raw = |d: &hidapi::DeviceInfo| d.open_device(&api).ok().and_then(|h| Hid(h).descriptor());
    let accepted = |d: &hidapi::DeviceInfo| raw(d).map(|d| guard::parse_descriptor(&d));
    let exact: HashSet<(u16, u16)> = catalog.iter().filter_map(|e| Some((e.vid, e.pid?))).collect();
    let mut opened = HashSet::new();
    let mut failed: HashMap<(u16, u16), String> = HashMap::new();
    for d in api.device_list() {
        let id = (d.vendor_id(), d.product_id());
        // Une norme ne sert que si aucun pilote précis ne connaît ce modèle.
        let entry = catalog.iter().find(|e| e.matches(d) && (e.pid.is_some() || !exact.contains(&id)));
        let known = entry.is_some() || exact.contains(&id);
        // Pour les appareils connus, la liste des messages acceptés aide au diagnostic.
        let list = known.then(|| accepted(d)).flatten().map(|a| {
            let mut v: Vec<String> = a.iter().map(|((w, id), n)| format!("{}{id:02X}:{n}", if *w == Way::Write { "w" } else { "f" })).collect();
            v.sort();
            v.join(" ")
        });
        f.hid.push(HidLine {
            id: format!("{:04X}:{:04X}", id.0, id.1),
            text: format!(
                "interface {}  page {:04X}  usage {:04X}  {} {}  {}",
                d.interface_number(),
                d.usage_page(),
                d.usage(),
                d.manufacturer_string().unwrap_or("").trim(),
                d.product_string().unwrap_or("").trim(),
                list.unwrap_or_default()
            ),
            supported: known,
        });
        let Some(e) = entry else { continue };
        let p = permit(id.0, id.1);
        // Notre propre manette virtuelle n'est pas une nouvelle manette.
        if id.0 == SONY && crate::platform::virtual_device(d.path().to_str().unwrap_or("")) {
            continue;
        }
        // Deux manettes du même modèle peuvent servir ensemble.
        if p == Permit::Ignore || opened.contains(&id) && id.0 != SONY {
            continue;
        }
        if p == Permit::Look {
            let c = d.open_device(&api).map_err(|x| x.to_string()).and_then(|h| {
                let r = Hid(h).descriptor();
                if e.page == lamparray::PAGE { lamparray::check(r) } else if e.vid == SONY { crate::manette::pilote::check(r) } else { check(&needs(e), r) }
            });
            // Une norme a reconnu une interface sans rapport : rien à proposer.
            if e.pid.is_none() && c.is_err() {
                continue;
            }
            let new = Pending { key: key(id.0, id.1), name: e.label(d), check: c, trust: e.trust() };
            match f.pending.iter_mut().find(|p| p.key == new.key) {
                Some(old) if old.check.is_err() => *old = new,
                Some(_) => {}
                None => f.pending.push(new),
            }
            continue;
        }
        let base_key = key(id.0, id.1);
        let ctx = Ctx {
            path: d.path().to_str().unwrap_or("?"),
            nth: f.devices.iter().filter(|x| base(&x.desc().key) == base_key).count(),
            vid: id.0,
            pid: id.1,
            product: d.product_string().unwrap_or("").trim(),
            descriptor: raw(d),
            transport: &|rules| {
                let h = d.open_device(&api).map_err(|x| crate::device::DeviceError::Hid(x.to_string()))?;
                Ok(Box::new(Guard::new(Box::new(Hid(h)), rules)))
            },
            // Deuxième canal : même appareil, celui qui déclare accepter ce message.
            second: &|report, rules| {
                let found = api
                    .device_list()
                    .filter(|x| (x.vendor_id(), x.product_id()) == id)
                    .find(|x| accepted(x).and_then(|a| a.get(&(Way::Write, report)).copied()).is_some_and(|n| n >= 38))?;
                Some(Box::new(Guard::new(Box::new(Hid(found.open_device(&api).ok()?)), rules)))
            },
        };
        // Pilote par fichier : l'interface doit déclarer tous les messages prévus.
        if !e.sends.is_empty() {
            if let Err(x) = check(&e.sends, ctx.descriptor.clone()) {
                failed.insert(id, format!("{} : {x}", e.label(d)));
                continue;
            }
        }
        match (e.open)(&ctx) {
            Ok(v) => {
                for mut dev in v {
                    if let Some(t) = e.audio.and_then(|a| (ctx.second)(a, Rules::Vendor(e.vid))) {
                        dev.attach_audio(t);
                    }
                    f.devices.push(dev);
                }
                opened.insert(id);
            }
            Err(crate::device::DeviceError::Unsupported) if e.pid.is_none() => {}
            Err(x) => {
                failed.insert(id, format!("{} : {x}", e.label(d)));
            }
        }
    }
    // Une interface a pu échouer avant qu'une autre réussisse : ce n'est plus une erreur.
    f.errors.extend(failed.into_iter().filter(|(id, _)| !opened.contains(id)).map(|x| x.1));
    f.hid.sort_by(|a, b| b.supported.cmp(&a.supported).then(a.id.cmp(&b.id)));
    f
}

fn rules_of(vid: u16) -> Rules {
    if vid == logitech::VID { Rules::Hidpp(0xFF) } else { Rules::Vendor(vid) }
}

/// Appareils simulés pour le mode démo. Ils passent par le garde-fou, comme les vrais.
pub fn demo() -> Vec<Box<dyn Device>> {
    let g = |s: Sim, vid: u16| -> Box<dyn Transport> { Box::new(Guard::new(Box::new(s), rules_of(vid))) };
    let mut arctis = steelseries::Arctis5::open(g(Sim::silent(), 0x1038), 0x12AA).unwrap();
    arctis.attach_audio(g(Sim::silent(), 0x1038));
    vec![
        Box::new(steelseries::Apex::open(g(Sim::silent(), 0x1038), &steelseries::APEX[0]).unwrap()),
        Box::new(logitech::Logi::open(g(logitech::simulated(), 0x046D), 0xFF, key(0x046D, 0xC08B), Some("Logitech G502 HERO")).unwrap()),
        Box::new(arctis),
        Box::new(razer::Razer::open(g(Sim::silent(), 0x1532), razer::spec(0x0C04).unwrap()).unwrap()),
        Box::new(gigabyte::Board::open(g(gigabyte::simulated(), 0x048D), 0x8297, "X570 AORUS ELITE").unwrap()),
    ]
}

/// Le modèle, branché sur un faux canal muet.
fn simulate(e: &Entry) -> Vec<Box<dyn Device>> {
    let Some(pid) = e.pid else { return vec![] };
    let open = |r: Rules| -> Res<Box<dyn Transport>> { Ok(Box::new(Guard::new(Box::new(Sim::silent()), r))) };
    (e.open)(&Ctx { vid: e.vid, pid, product: &e.name, descriptor: None, path: "", nth: 0, transport: &open, second: &|_, _| None }).unwrap_or_default()
}

/// Fiche de chaque modèle pris en charge, ouverte sur un faux canal : rien ne touche au matériel.
pub fn showcase() -> Vec<crate::device::DeviceDesc> {
    let mut v = vec![];
    for e in catalog() {
        v.extend(simulate(&e).iter().map(|d| d.desc().clone()));
    }
    for m in logitech::MICE {
        if let Ok(d) = logitech::Logi::open(Box::new(logitech::simulated()), 0xFF, key(logitech::VID, m.pid), Some(m.name)) {
            v.push(d.desc().clone());
        }
    }
    v.extend(gpu::showcase());
    v.extend(gigabyte::showcase());
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v.dedup_by(|a, b| a.name == b.name);
    v
}

/// Le mode démo accepte tout, sauf si on veut voir l'essai guidé (OPENPERIPH_ESSAI=1).
pub fn detect_demo(permit: &dyn Fn(u16, u16) -> Permit) -> Found {
    let mut f = Found { devices: demo(), ..Default::default() };
    // Montre aussi un appareil d'une norme (OPENPERIPH_NORMES=1).
    if std::env::var_os("OPENPERIPH_NORMES").is_some() {
        f.devices.extend(lamparray::demo());
    }
    // Pour voir d'autres modèles sur le bureau : OPENPERIPH_AVEC="1038:1a00,03f0:02b5"
    for k in std::env::var("OPENPERIPH_AVEC").unwrap_or_default().split(',').filter(|k| !k.is_empty()) {
        // « 10de:1e84 », ou « 10de:1e84/1458:4008 » pour une marque précise.
        let (id, sub) = k.split_once('/').unwrap_or((k, ""));
        if let Some(m) = gpu::CARDS.iter().find(|m| key(gpu::VID, m.dev) == id && (sub.is_empty() || key(m.sub.0, m.sub.1) == sub)) {
            f.cards.push(gpu::Card { name: m.name.split_once(' ').map_or(m.name, |x| x.1).into(), dev: m.dev, sub: m.sub });
            f.devices.push(gpu::simulated(m));
        } else if let Some(m) = crate::manette::MODELES.iter().find(|m| key(SONY, m.0) == k) {
            f.devices.push(crate::manette::pilote::simulated(m.0));
        } else if let Some(e) = catalog().iter().find(|e| e.pid.is_some_and(|p| key(e.vid, p) == k)) {
            f.devices.extend(simulate(e));
        }
    }
    if std::env::var_os("OPENPERIPH_ESSAI").is_some() {
        f.devices.retain(|d| {
            let k = &d.desc().key;
            let id = |s: &str| u16::from_str_radix(s, 16).unwrap_or(0);
            let ok = permit(id(&k[..4]), id(&k[5..])) == Permit::Use;
            if !ok {
                let trust = if k.starts_with("1209") { Trust::Standard("la norme LampArray") } else if k.starts_with("10de") { Trust::Card } else { Trust::Compared };
                f.pending.push(Pending { key: k.clone(), name: d.desc().name.clone(), check: Ok(2), trust });
            }
            ok
        });
    }
    f
}

/// Clé de l'autorisation : les appareils d'un récepteur (« 046d:c539-1 ») la partagent.
pub fn base(key: &str) -> &str {
    key.split('-').next().unwrap_or(key)
}

pub fn key(vid: u16, pid: u16) -> String {
    format!("{vid:04x}:{pid:04x}")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::color::Rgb;

    /// Couleur numéro `i` des bancs de comparaison.
    pub fn col(i: usize) -> Rgb {
        Rgb::new((i * 37 + 11) as u8, (i * 91 + 5) as u8, (i * 151 + 200) as u8)
    }

    type Steps = Vec<(String, Vec<Vec<u8>>)>;

    /// Lit une trace d'OpenRGB : appareil -> étapes -> messages.
    pub fn reference(text: &str) -> std::collections::BTreeMap<String, Steps> {
        let mut out = std::collections::BTreeMap::new();
        let mut cur = String::new();
        for l in text.lines() {
            if let Some(k) = l.strip_prefix("= ") {
                cur = k.into();
                out.insert(cur.clone(), Steps::new());
            } else if let Some(n) = l.strip_prefix("# ") {
                out.get_mut(&cur).unwrap().push((n.into(), vec![]));
            } else {
                let p: Vec<&str> = l.split(' ').collect();
                let mut m = vec![p[0].as_bytes()[0]];
                m.extend((0..p[2].len()).step_by(2).map(|i| u8::from_str_radix(&p[2][i..i + 2], 16).unwrap()));
                m.resize(p[1].parse::<usize>().unwrap() + 1, 0);
                out.get_mut(&cur).unwrap().last_mut().unwrap().1.push(m);
            }
        }
        out
    }

    #[test]
    fn catalogue_sans_doublons() {
        let c = catalog();
        let mut s = HashSet::new();
        let mut at = HashSet::new();
        for (e, p) in c.iter().filter_map(|e| Some((e, e.pid?))) {
            assert!(at.insert((e.vid, p, e.iface, e.page, e.usage)), "doublon {:04x}:{p:04x}", e.vid);
            s.insert((e.vid, p));
        }
        assert!(c.len() > 200, "{}", c.len());
        for (v, p) in [(0x046D, 0xC08B), (0x1038, 0x161C), (0x1038, 0x1250), (0x1038, 0x12AA), (0x1532, 0x0C01), (0x048D, 0x8297)] {
            assert!(s.contains(&(v, p)), "{v:04x}:{p:04x} manquant");
        }
    }

    /// Rejoue la trace produite par le vrai code d'OpenRGB, compilé et branché sur un
    /// faux USB (voir tests/reference/LISEZMOI.md), et exige les mêmes octets.
    #[test]
    fn identique_a_openrgb() {
        let reference = reference(include_str!("../../tests/reference/openrgb.txt"));
        let part = |k: &str, n: &str| -> Vec<Vec<Vec<u8>>> { reference[k].iter().filter(|s| s.0 == n).map(|s| s.1.clone()).collect() };
        let run = |sim: Sim, vid: u16, open: &dyn Fn(Box<dyn Transport>) -> Box<dyn Device>, frames: Vec<Vec<Rgb>>| {
            let mut sim = sim;
            let log = crate::transport::Log::default();
            sim.trace = Some(log.clone());
            let take = || std::mem::take(&mut *log.lock().unwrap());
            let mut d = open(Box::new(Guard::new(Box::new(sim), rules_of(vid))));
            let start = take();
            let f: Vec<_> = frames.iter().map(|c| { d.write_leds(c).unwrap(); take() }).collect();
            d.release();
            (start, f, take())
        };
        let mut checked = 0;

        for s in steelseries::APEX {
            let k = format!("1038:{:04x}", s.pid);
            let c = |o: usize| (0..112).map(|i| col(i + o)).collect::<Vec<_>>();
            let (start, f, end) = run(Sim::silent(), 0x1038, &|t| Box::new(steelseries::Apex::open(t, s).unwrap()), vec![c(0), c(1000)]);
            // OpenRGB demande en plus la luminosité et la version ; OpenPeriph n'en a pas besoin.
            let mut want = part(&k, "ouverture").remove(0);
            want.retain(|m| m[0] == b'f');
            assert_eq!(start, want, "{k} ouverture");
            assert_eq!(f, part(&k, "couleurs"), "{k}");
            assert_eq!(end, part(&k, "fermeture")[0], "{k} fermeture");
            checked += 1;
        }
        for pid in [0x1250, 0x12AA] {
            let k = format!("1038:{pid:04x}");
            let (start, f, _) = run(Sim::silent(), 0x1038, &|t| { let mut d = steelseries::Arctis5::open(t, pid).unwrap(); d.set_tune(crate::device::Tune { split: true, ..Default::default() }); Box::new(d) }, vec![vec![col(0), col(1)], vec![col(10), col(11)]]);
            assert!(start.is_empty());
            assert_eq!(f, part(&k, "couleurs"), "{k}");
            checked += 1;
        }
        for pid in gigabyte::PIDS {
            for flag in [0u8, 2] {
                let k = format!("048d:{pid:04x}/{flag}");
                let sim = Sim::new(move |q| (q[1] == 0x60).then(|| { let mut r = vec![0u8; 64]; (r[0], r[11]) = (0xCC, flag); r }));
                let c = |o: usize| (0..6).map(|i| col(i + o)).collect::<Vec<_>>();
                let (start, f, _) = run(sim, 0x048D, &|t| Box::new(gigabyte::Board::open(t, pid, "").unwrap()), vec![c(0), c(50)]);
                assert_eq!(start, part(&k, "ouverture")[0], "{k} ouverture");
                assert_eq!(f, part(&k, "couleurs"), "{k}");
                checked += 1;
            }
        }
        for m in &logitech::MICE[..2] {
            let k = format!("046d:{:04x}", m.pid);
            let c = |o: usize| (0..2).map(|i| col(i + o)).collect::<Vec<_>>();
            let (start, f, end) = run(logitech::simulated(), 0x046D, &|t| Box::new(logitech::Logi::open(t, 0xFF, k.clone(), Some(m.name)).unwrap()), vec![c(0), c(10)]);
            // Le dernier demi-octet du 4e octet identifie le logiciel : chacun a le sien.
            // Boutons, témoins et mémoire (autres numéros) sont en plus : OpenRGB n'y touche pas.
            let mask = |v: &[Vec<u8>]| v.iter().filter(|p| p[3] == 2).map(|p| { let mut p = p.clone(); p[4] &= 0xF0; p }).collect::<Vec<_>>();
            assert_eq!(mask(&start).pop(), mask(&part(&k, "mode direct")[0]).pop(), "{k}");
            for (a, b) in f.iter().zip(part(&k, "couleurs")) {
                assert_eq!(mask(a), mask(&b), "{k}");
            }
            assert_eq!(mask(&end), mask(&part(&k, "mode souris")[0]), "{k}");
            checked += 1;
        }
        let mut different = vec![];
        for (k, steps) in reference.iter().filter(|r| r.0.starts_with("1532")) {
            let Some(s) = razer::spec(u16::from_str_radix(&k[5..], 16).unwrap()) else { continue };
            let n = s.rows as usize * s.cols as usize;
            let (start, f, _) = run(Sim::silent(), 0x1532, &|t| {
                let mut d = razer::Razer::open(t, s).unwrap();
                // On compare case par case : l'ordre d'affichage n'entre pas en jeu.
                d.map = (0..n).collect();
                Box::new(d)
            }, vec![(0..n).map(col).collect()]);
            let want: Vec<_> = steps.iter().flat_map(|s| s.1.clone()).collect();
            let got: Vec<_> = start.into_iter().filter(|m| m[8] != 0 && m[9] != 0x85).chain(f.into_iter().flatten()).collect();
            if got != want {
                different.push(format!("{k} {} : {} messages au lieu de {}", s.name, got.len(), want.len()));
            } else {
                checked += 1;
            }
        }
        assert!(different.is_empty(), "{} identiques, différents :\n{}", checked, different.join("\n"));
        println!("{checked} appareils identiques");
        assert!(checked > 180, "{checked}");
    }

    /// Chaque modèle a un dessin complet : lumières placées, touches à leur place, sans chevauchement.
    #[test]
    fn chaque_modele_a_son_dessin() {
        let all = showcase();
        assert!(all.len() > 350, "{}", all.len());
        let (mut boards, mut known) = (0, 0);
        for d in &all {
            assert!(d.leds.iter().all(|l| (0.0..=1.0).contains(&l.x) && (0.0..=1.0).contains(&l.y)), "{}", d.name);
            let crate::device::Layout::Keys(b) = d.layout else { continue };
            boards += 1;
            known += b.each as usize;
            for iso in [false, true] {
                let k = b.keys(iso);
                assert!(k.len() >= 15, "{} : {} touches", d.name, k.len());
                for (i, a) in k.iter().enumerate() {
                    assert!(a.led < d.leds.len(), "{} {}", d.name, a.label);
                    assert!(a.x >= -0.01 && a.y >= -0.01 && a.x + a.w <= b.w + 0.01 && a.y + a.h <= b.h + 0.01, "{} : {} dépasse", d.name, a.label);
                    for z in &k[i + 1..] {
                        let (w, h) = ((a.x + a.w).min(z.x + z.w) - a.x.max(z.x), (a.y + a.h).min(z.y + z.h) - a.y.max(z.y));
                        assert!(w < 0.02 || h < 0.02, "{} : {} et {} se chevauchent", d.name, a.label, z.label);
                    }
                }
            }
        }
        println!("{} modèles, {boards} claviers dessinés, {known} avec leur disposition documentée", all.len());
    }

    #[test]
    fn appareils_demo_acceptent_leurs_couleurs() {
        for mut d in demo() {
            let n = d.desc().leds.len();
            assert!(n > 0);
            d.write_leds(&vec![crate::color::Rgb::WHITE; n]).unwrap();
            d.release();
        }
    }
}
