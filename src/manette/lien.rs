//! La liaison avec une manette : un fil lit, un fil envoie, un fil joue les vibrations.

use super::entree::{self, Brut, Courant, Sante};
use super::etat::{self, Etat};
use super::gachettes::{self, LIBRE};
use super::touches::{Mapper, Sortie};
use super::vibrations::{self, Moteurs, RATE};
use super::{Barre, Reglages, Voyant};
use crate::color::Rgb;
use crate::device::{DeviceError, Res};
use crate::transport::Transport;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ce que l'interface montre.
#[derive(Debug, Clone)]
pub struct Vue {
    pub key: String,
    pub edge: bool,
    pub cable: bool,
    pub etat: Brut,
    pub sante: Option<Sante>,
    /// Messages reçus par seconde.
    pub debit: u16,
    pub visee: bool,
    pub pave: bool,
    /// Force des vibrations en cours (0..1).
    pub vibre: f32,
    pub couleur: Rgb,
    /// Un mod DSX commande les gâchettes.
    pub gachettes_mod: [Option<&'static str>; 2],
    pub voyants: u8,
}

struct Recu {
    etat: Brut,
    sante: Option<Sante>,
    last: Option<Instant>,
    count: u32,
    since: Instant,
    debit: u16,
    visee: bool,
    pave: bool,
}

#[derive(Default)]
struct File {
    etats: VecDeque<Etat>,
    sons: VecDeque<Vec<u8>>,
    /// Redit une fois un peu plus tard : le Bluetooth perd parfois un message.
    redire: Vec<(Instant, Etat)>,
    busy: bool,
}

/// Ce qu'un mod DSX impose, par-dessus les réglages.
#[derive(Default, Clone)]
pub struct Mods {
    pub gachettes: [Option<gachettes::Brut>; 2],
    pub couleur: Option<Rgb>,
    pub joueurs: Option<u8>,
    pub micro: Option<u8>,
}

/// Échantillons en attente pour les poignées.
#[derive(Default)]
struct Ronde {
    buf: VecDeque<[f32; 2]>,
}

pub struct Manette {
    pub key: String,
    pub edge: bool,
    pub cable: bool,
    /// Chemin de l'appareil, pour trouver sa carte son par câble.
    pub chemin: String,
    /// Adresse Bluetooth, pour l'éteindre.
    pub adresse: Option<u64>,
    /// Hors de l'essai : les réglages s'appliquent et les boutons agissent.
    active: AtomicBool,
    arret: AtomicBool,
    perdue: AtomicBool,
    refus: Mutex<Option<String>>,
    file: Mutex<File>,
    reveil: Condvar,
    recu: Mutex<Recu>,
    reglages: Mutex<Arc<Reglages>>,
    pub mods: Mutex<Mods>,
    pose: Mutex<Etat>,
    couleur: Mutex<Rgb>,
    ronde: Mutex<Ronde>,
    moteurs: Mutex<[u8; 2]>,
    /// Fin d'un essai de vibration ou de gâchette.
    essai: Mutex<[Option<Instant>; 3]>,
    niveau: AtomicU32,
    voyants: AtomicU16,
    /// Vers la carte son de la manette, par câble.
    vers_cable: Mutex<VecDeque<[f32; 2]>>,
    pub sorties: Mutex<Vec<Sortie>>,
}

/// Durée d'un essai de vibration.
const ESSAI: Duration = Duration::from_millis(700);
const TRAME: usize = 64;

impl Manette {
    /// `lit` et `ecrit` sont deux accès au même appareil.
    pub fn open(key: String, edge: bool, cable: bool, chemin: String, lit: Box<dyn Transport>, mut ecrit: Box<dyn Transport>) -> Arc<Self> {
        // Cette lecture fait aussi passer le Bluetooth en mode complet.
        let calib = feature(&mut *ecrit, 0x05, 41);
        let adresse = feature(&mut *ecrit, 0x09, 20).filter(|b| b.len() >= 6).map(|b| b[..6].iter().rev().fold(0u64, |a, x| a << 8 | *x as u64));
        let m = Arc::new(Self {
            key,
            edge,
            cable,
            chemin,
            adresse,
            active: AtomicBool::new(false),
            arret: AtomicBool::new(false),
            perdue: AtomicBool::new(false),
            refus: Mutex::new(None),
            file: Mutex::default(),
            reveil: Condvar::new(),
            recu: Mutex::new(Recu { etat: entree::repos(), sante: None, last: None, count: 0, since: Instant::now(), debit: 0, visee: false, pave: false }),
            reglages: Mutex::default(),
            mods: Mutex::default(),
            pose: Mutex::default(),
            couleur: Mutex::new(Rgb::BLACK),
            ronde: Mutex::default(),
            moteurs: Mutex::default(),
            essai: Mutex::default(),
            niveau: AtomicU32::new(0),
            voyants: AtomicU16::new(0),
            vers_cable: Mutex::default(),
            sorties: Mutex::default(),
        });
        let spawn = |n: &str, f: Box<dyn FnOnce() + Send>| {
            let _ = std::thread::Builder::new().name(format!("manette, {n}")).spawn(f);
        };
        let a = m.clone();
        spawn("lecture", Box::new(move || a.lire(lit, calib)));
        let a = m.clone();
        spawn("envoi", Box::new(move || a.envoyer(ecrit)));
        let a = m.clone();
        spawn("vibrations", Box::new(move || a.vibrer()));
        m
    }

    fn fini(&self) -> bool {
        self.arret.load(Relaxed) || self.perdue.load(Relaxed)
    }

    /// Ferme la liaison. Rend d'abord la manette comme elle était.
    pub fn close(&self) {
        if self.arret.load(Relaxed) {
            return;
        }
        *lock(&self.moteurs) = [0, 0];
        lock(&self.ronde).buf.clear();
        let mut e = Etat::default().color(Rgb::new(0, 0, 64));
        if self.active.load(Relaxed) {
            e = e.trigger(0, &LIBRE).trigger(1, &LIBRE).players(0).mic_light(0).reduce(0);
        }
        self.push(e);
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end && !self.fini() {
            let f = lock(&self.file);
            if f.etats.is_empty() && !f.busy {
                break;
            }
            drop(f);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.arret.store(true, Relaxed);
        self.reveil.notify_all();
    }

    pub fn push(&self, e: Etat) {
        if e.empty() || self.fini() {
            return;
        }
        let mut f = lock(&self.file);
        // Une liaison bloquée ne garde pas de vieilles images.
        if f.etats.len() > 30 {
            f.etats.pop_front();
        }
        f.etats.push_back(e);
        drop(f);
        self.reveil.notify_all();
    }

    /// Couleur de la barre. Erreur si la manette ne répond plus.
    pub fn colorer(&self, c: Rgb, first: bool) -> Res<()> {
        if let Some(e) = lock(&self.refus).take() {
            return Err(DeviceError::Hid(e));
        }
        if self.perdue.load(Relaxed) {
            return Err(DeviceError::Timeout);
        }
        let c = if self.active.load(Relaxed) { self.couleur_voulue(c) } else { c };
        *lock(&self.couleur) = c;
        let e = Etat::default().color(c);
        self.push(if first { e.take_light() } else { e });
        Ok(())
    }

    fn couleur_voulue(&self, c: Rgb) -> Rgb {
        if let Some(m) = lock(&self.mods).couleur {
            return m;
        }
        let r = lock(&self.reglages).clone();
        let s = lock(&self.recu).sante;
        match (r.barre, s) {
            (Barre::Batterie, Some(s)) if c != Rgb::BLACK => {
                // Garde la luminosité choisie pour le bureau.
                let k = c.r.max(c.g).max(c.b) as f32 / 255.0;
                let h = s.batterie as f32 / 100.0;
                let f = |v: f32| (v.clamp(0.0, 1.0) * k * 255.0) as u8;
                Rgb::new(f(2.0 - 2.0 * h), f(2.0 * h), 0)
            }
            _ => c,
        }
    }

    /// Applique les réglages. Appelé souvent : n'envoie que ce qui change.
    pub fn regler(&self, r: &Arc<Reglages>, active: bool, micro_coupe: bool) {
        *lock(&self.reglages) = r.clone();
        let active = active && !r.laisser;
        let was = self.active.swap(active, Relaxed);
        if !active {
            if was {
                // Rend la main d'un coup, puis ne dit plus rien.
                self.push(Etat::default().trigger(0, &LIBRE).trigger(1, &LIBRE).players(0).mic_light(0).reduce(0));
                *lock(&self.pose) = Etat::default();
            }
            return;
        }
        let m = lock(&self.mods).clone();
        let now = Instant::now();
        let trying = *lock(&self.essai);
        let batterie = lock(&self.recu).sante.map_or(100, |s| s.batterie);
        let players = m.joueurs.unwrap_or(r.joueurs.pattern(batterie));
        self.voyants.store(players as u16, Relaxed);
        let mic = m.micro.unwrap_or(match r.voyant {
            Voyant::Eteint => 0,
            Voyant::Allume => 1,
            Voyant::Clignote => 2,
            Voyant::MicroPc => micro_coupe as u8,
        });
        let mut e = Etat::default().players(players).mic_light(mic).reduce(r.adoucir);
        for (i, f) in [&r.gauche, &r.droite].into_iter().enumerate() {
            // Un essai en cours garde son effet.
            let b = if trying[i].is_some_and(|t| t > now) { let a = Etat::trigger_at(i); lock(&self.pose).0[a..a + 11].try_into().unwrap() } else { m.gachettes[i].unwrap_or(f.encode()) };
            e = e.trigger(i, &b);
        }
        let mut p = lock(&self.pose);
        if *p != e {
            *p = e.clone();
            drop(p);
            self.push(e);
        }
    }

    /// Fait sentir un effet pendant trois secondes, sans toucher au réglage.
    pub fn essayer(&self, side: usize, f: &gachettes::Effet) {
        let b = f.encode();
        lock(&self.essai)[side] = Some(Instant::now() + Duration::from_secs(3));
        let mut p = lock(&self.pose);
        *p = p.clone().trigger(side, &b);
        drop(p);
        self.push(Etat::default().trigger(side, &b));
    }

    /// Petite vibration d'essai : lourd, léger.
    pub fn secouer(&self, heavy: u8, light: u8) {
        *lock(&self.moteurs) = [heavy, light];
        lock(&self.essai)[2] = Some(Instant::now() + ESSAI);
    }

    /// Ajoute des vibrations tirées du son.
    pub fn nourrir(&self, v: &[[f32; 2]]) {
        if !self.active.load(Relaxed) {
            return;
        }
        let mut r = lock(&self.ronde);
        r.buf.extend(v);
        // Jamais plus de 60 ms de retard sur le son.
        let max = RATE * 60 / 1000;
        if r.buf.len() > max {
            let n = r.buf.len() - max / 2;
            r.buf.drain(..n);
        }
    }

    pub fn vue(&self) -> Vue {
        let r = lock(&self.recu);
        let m = lock(&self.mods);
        Vue {
            key: self.key.clone(),
            edge: self.edge,
            cable: self.cable,
            etat: r.etat,
            sante: r.sante,
            debit: r.debit,
            visee: r.visee,
            pave: r.pave,
            vibre: f32::from_bits(self.niveau.load(Relaxed)),
            couleur: *lock(&self.couleur),
            gachettes_mod: m.gachettes.map(|g| g.map(|g| gachettes::describe(&g))),
            voyants: self.voyants.load(Relaxed) as u8,
        }
    }

    fn lire(&self, mut t: Box<dyn Transport>, calib: Option<Vec<u8>>) {
        let t0 = Instant::now();
        let mut buf = [0u8; 600];
        let mut map = Mapper::new(calib.as_deref());
        let mut out = vec![];
        while !self.fini() {
            let n = match t.read(&mut buf, 100) {
                Ok(n) => n,
                Err(_) => {
                    self.perdue.store(true, Relaxed);
                    break;
                }
            };
            let Some(mut s) = decoder(&buf[..n]) else {
                if n == 0 && lock(&self.recu).last.is_some_and(|l| l.elapsed() > Duration::from_millis(400)) {
                    map.release(&mut out);
                    self.rendre(&mut out);
                }
                continue;
            };
            let brut = s;
            let active = self.active.load(Relaxed) && !super::service::en_pause();
            if active {
                let r = lock(&self.reglages).clone();
                map.step(&mut s, t0.elapsed().as_secs_f64() * 1000.0, &r, &mut out);
            } else {
                map.release(&mut out);
            }
            let pave = active && map.pave_actif(&lock(&self.reglages).clone());
            let mut x = lock(&self.recu);
            (x.etat, x.sante, x.last) = (brut, Some(entree::sante(&brut)), Some(Instant::now()));
            (x.visee, x.pave) = (active && map.gyro.engaged, pave);
            x.count += 1;
            if x.since.elapsed() >= Duration::from_secs(1) {
                x.debit = (x.count as f32 / x.since.elapsed().as_secs_f32()).round() as u16;
                (x.count, x.since) = (0, Instant::now());
            }
            drop(x);
            self.rendre(&mut out);
        }
        map.release(&mut out);
        self.rendre(&mut out);
    }

    /// Les touches et la souris partent tout de suite ; le reste est traité par le service.
    fn rendre(&self, out: &mut Vec<Sortie>) {
        if out.is_empty() {
            return;
        }
        let (now, later): (Vec<Sortie>, Vec<Sortie>) = out.drain(..).partition(|s| !matches!(s, Sortie::Commande(_) | Sortie::Eteindre));
        if !now.is_empty() {
            crate::platform::pad_send(&now);
        }
        lock(&self.sorties).extend(later);
    }

    fn envoyer(&self, mut t: Box<dyn Transport>) {
        let t0 = Instant::now();
        let mut seq = 0;
        let mut rep = etat::Repeats::default();
        while !self.fini() {
            let mut f = lock(&self.file);
            f.busy = false;
            let now = Instant::now();
            let etat = if let Some(e) = f.etats.pop_front() {
                if !self.cable {
                    let kind = |e: &Etat| (e.0[0], e.0[1]);
                    f.redire.retain(|x| kind(&x.1) != kind(&e));
                    f.redire.push((now + Duration::from_millis(70), e.clone()));
                }
                Some(e)
            } else {
                f.redire.iter().position(|x| x.0 <= now).map(|i| f.redire.remove(i).1)
            };
            let son = if etat.is_none() { f.sons.pop_front() } else { None };
            if etat.is_none() && son.is_none() {
                let wait = f.redire.iter().map(|x| x.0.saturating_duration_since(now)).min().unwrap_or(Duration::from_millis(100));
                drop(self.reveil.wait_timeout(f, wait.clamp(Duration::from_millis(1), Duration::from_millis(100))));
                continue;
            }
            f.busy = true;
            drop(f);
            let p = match (etat, son) {
                (Some(e), _) if self.cable => e.report02(),
                (Some(e), _) => {
                    if !rep.should_send(&e, t0.elapsed().as_millis() as u64) {
                        continue;
                    }
                    e.report31()
                }
                (_, Some(s)) => s,
                _ => continue,
            };
            let mut p = p;
            if !self.cable {
                etat::seal(&mut p, &mut seq);
            }
            if let Err(e) = t.write(&p) {
                *lock(&self.refus) = Some(match e {
                    DeviceError::Hid(s) => s,
                    e => e.to_string(),
                });
            }
        }
    }

    fn vibrer(&self) {
        let mut mot = Moteurs::default();
        let mut next = Instant::now();
        let mut compteur = 0u8;
        // Deux trames muettes à la fin, sinon la dernière continue de résonner.
        let mut muet = 2;
        while !self.fini() {
            let r = lock(&self.reglages).clone();
            {
                let mut e = lock(&self.essai);
                if e[2].is_some_and(|t| t < Instant::now()) {
                    e[2] = None;
                    *lock(&self.moteurs) = [0, 0];
                }
            }
            let want = *lock(&self.moteurs);
            let sonne = lock(&self.ronde).buf.len() >= TRAME / 2;
            if !sonne && !mot.active(want) {
                self.niveau.store(0, Relaxed);
                if muet >= 2 {
                    std::thread::sleep(Duration::from_millis(10));
                    next = Instant::now();
                    continue;
                }
                muet += 1;
            } else {
                muet = 0;
            }
            let mut b = [[0f32; 2]; TRAME];
            mot.render(want, r.force as f32 / 100.0, &mut b);
            {
                let mut q = lock(&self.ronde);
                for o in &mut b {
                    let Some(v) = q.buf.pop_front() else { break };
                    (o[0], o[1]) = (o[0] + v[0], o[1] + v[1]);
                }
            }
            let peak = b.iter().flatten().fold(0f32, |a, v| a.max(v.abs())).min(1.0);
            self.niveau.store(peak.to_bits(), Relaxed);
            if self.cable {
                let mut q = lock(&self.vers_cable);
                q.extend(b);
                let n = q.len().saturating_sub(RATE * 80 / 1000);
                q.drain(..n);
            } else {
                let p = etat::haptics(&vibrations::octets(&b), &mut compteur, 48);
                let mut f = lock(&self.file);
                f.sons.push_back(p);
                while f.sons.len() > 3 {
                    f.sons.pop_front();
                }
                drop(f);
                self.reveil.notify_all();
            }
            next += Duration::from_secs_f64(TRAME as f64 / RATE as f64);
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            } else if now - next > Duration::from_millis(50) {
                next = now;
            }
        }
    }

    /// A-t-on besoin de la carte son de la manette ?
    pub fn cable_sonne(&self) -> bool {
        self.cable && !self.fini() && (!lock(&self.vers_cable).is_empty() || lock(&self.essai)[2].is_some() || lock(&self.reglages).son.source != vibrations::Source::Non && self.active.load(Relaxed))
    }
    pub fn vivante(&self) -> bool {
        !self.fini()
    }
    /// Prochain échantillon pour la carte son, à la cadence demandée.
    pub fn tirer(&self, out: &mut [[f32; 2]], rate: f32, pos: &mut f32) {
        let mut q = lock(&self.vers_cable);
        for o in out {
            *pos += RATE as f32 / rate;
            while *pos >= 1.0 && q.len() > 1 {
                *pos -= 1.0;
                q.pop_front();
            }
            *pos = pos.min(1.0);
            let a = q.front().copied().unwrap_or_default();
            let b = q.get(1).copied().unwrap_or([0.0; 2]);
            *o = [a[0] + (b[0] - a[0]) * *pos, a[1] + (b[1] - a[1]) * *pos];
            if q.len() == 1 {
                q.clear();
            }
        }
    }
}

fn feature(t: &mut dyn Transport, id: u8, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; len.max(64)];
    b[0] = id;
    let n = t.get_feature(&mut b).ok()?;
    (n > 1 && b[0] == id).then(|| b[1..n].to_vec())
}

/// Sort l'état d'un message reçu, par câble ou en Bluetooth.
pub fn decoder(b: &[u8]) -> Option<Brut> {
    let at = match b.first()? {
        1 if b.len() >= 64 => 1,
        // Le bit 1 annonce un paquet du micro.
        0x31 if b.len() >= 65 && b[1] & 2 == 0 => 2,
        _ => return None,
    };
    b[at..at + entree::LEN].try_into().ok()
}

/// Fausse manette : un joueur imaginaire bouge les sticks et appuie sur des boutons.
pub struct Fausse {
    pub journal: Option<crate::transport::Log>,
    pub cable: bool,
    depuis: Instant,
    /// État imposé par un test.
    pub force: Option<Arc<Mutex<Brut>>>,
}

impl Fausse {
    pub fn new(cable: bool) -> Self {
        Self { journal: None, cable, depuis: Instant::now(), force: None }
    }
}

impl Transport for Fausse {
    fn write(&mut self, d: &[u8]) -> Res<()> {
        if let Some(l) = &self.journal {
            lock(l).push(d.to_vec());
        }
        Ok(())
    }
    fn feature(&mut self, _: &[u8]) -> Res<()> {
        Err(DeviceError::Unsupported)
    }
    fn get_feature(&mut self, _: &mut [u8]) -> Res<usize> {
        Ok(0)
    }
    fn read(&mut self, b: &mut [u8], _: i32) -> Res<usize> {
        std::thread::sleep(Duration::from_millis(4));
        let t = self.depuis.elapsed().as_secs_f32();
        let s = match &self.force {
            Some(f) => *lock(f),
            None => {
                let mut s = entree::repos();
                let axe = |v: f32| (128.0 + v * 110.0) as u8;
                (s[0], s[1]) = (axe((t * 0.9).sin()), axe((t * 1.3).cos() * 0.8));
                (s[2], s[3]) = (axe((t * 0.5).cos() * 0.5), axe((t * 0.7).sin() * 0.5));
                let pull = ((t * 1.1).sin().max(0.0) * 255.0) as u8;
                let m = match (t / 1.5) as u32 % 6 {
                    0 => entree::Bouton::Croix.mask(),
                    2 => entree::Bouton::Haut.mask(),
                    4 => entree::Bouton::R1.mask(),
                    _ => 0,
                };
                entree::presser(&mut s, m, 0, 0);
                s[5] = pull;
                entree::poser(&mut s, 0, 1, (960.0 + (t * 0.8).sin() * 600.0) as i32, (540.0 + (t * 1.1).cos() * 300.0) as i32);
                s
            }
        };
        if self.cable {
            b[0] = 1;
            b[1..64].copy_from_slice(&s);
            Ok(64)
        } else {
            b[..2].copy_from_slice(&[0x31, 0]);
            b[2..65].copy_from_slice(&s);
            b[65..78].fill(0);
            Ok(78)
        }
    }
}

pub fn courant_texte(s: &Sante) -> &'static str {
    match s.courant {
        Courant::Batterie => "sur batterie",
        Courant::Charge => "en charge",
        Courant::Pleine => "chargée",
        Courant::Erreur => "charge impossible",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::{Guard, Rules};
    use crate::manette::{gachettes::Genre, Joueurs, SONY};

    fn wait(f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(5), "trop long");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn ouvrir(cable: bool) -> (Arc<Manette>, crate::transport::Log, Arc<Mutex<Brut>>) {
        let log = crate::transport::Log::default();
        let etat = Arc::new(Mutex::new(entree::repos()));
        let mut a = Fausse::new(cable);
        a.force = Some(etat.clone());
        let mut b = Fausse::new(cable);
        b.journal = Some(log.clone());
        let g = Guard::new(Box::new(b), Rules::Vendor(SONY));
        (Manette::open("054c:0ce6".into(), false, cable, String::new(), Box::new(a), Box::new(g)), log, etat)
    }

    #[test]
    fn essai_puis_reglages() {
        for cable in [true, false] {
            let (m, log, _) = ouvrir(cable);
            let at = if cable { 1 } else { 3 };
            // Pendant l'essai : la couleur, et rien d'autre.
            m.colorer(Rgb::new(255, 0, 0), true).unwrap();
            wait(|| !lock(&log).is_empty());
            std::thread::sleep(Duration::from_millis(120));
            for p in lock(&log).iter() {
                assert_eq!((p[at] & 0x0F, p[at + 1]), (0, 4), "{p:02X?}");
                assert_eq!(p[at + 44..at + 47], [255, 0, 0]);
                if !cable {
                    let n = p.len() - 4;
                    assert_eq!(etat::crc(0xEADA_2D49, &p[..n]).to_le_bytes(), p[n..]);
                }
            }
            lock(&log).clear();
            let mut r = Reglages { joueurs: Joueurs::Deux, ..Default::default() };
            r.droite.genre = Genre::Resistance;
            let r = Arc::new(r);
            m.regler(&r, true, false);
            wait(|| lock(&log).iter().any(|p| p[at + 10] == 0x21 && p[at + 21] == 5 && p[at + 43] == 0x0A));
            std::thread::sleep(Duration::from_millis(150));
            lock(&log).clear();
            m.regler(&r, true, false);
            std::thread::sleep(Duration::from_millis(50));
            assert!(lock(&log).is_empty(), "rien de neuf, rien à envoyer");
            // À la fermeture, les gâchettes redeviennent libres.
            m.close();
            assert!(lock(&log).iter().any(|p| p[at + 10] == 5 && p[at + 21] == 5));
            assert!(m.colorer(Rgb::BLACK, false).is_ok());
        }
    }

    #[test]
    fn laisser_le_jeu_faire() {
        let (m, log, _) = ouvrir(true);
        let mut r = Reglages::default();
        r.gauche.genre = Genre::Detente;
        m.regler(&Arc::new(r.clone()), true, false);
        wait(|| lock(&log).iter().any(|p| p[22] == 0x25));
        r.laisser = true;
        m.regler(&Arc::new(r.clone()), true, false);
        wait(|| lock(&log).last().is_some_and(|p| p[22] == 5));
        let n = lock(&log).len();
        for _ in 0..5 {
            m.regler(&Arc::new(r.clone()), true, true);
        }
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(lock(&log).len(), n);
        m.close();
    }

    #[test]
    fn vibre_puis_se_tait() {
        let (m, log, _) = ouvrir(false);
        m.regler(&Arc::default(), true, false);
        m.secouer(255, 100);
        wait(|| lock(&log).iter().filter(|p| p[0] == 0x32 && p.len() == 142 && p[10..138].iter().any(|b| *b != 0)).count() > 20);
        wait(|| m.vue().vibre == 0.0);
        std::thread::sleep(Duration::from_millis(80));
        let l = lock(&log);
        let last = l.iter().rev().find(|p| p[0] == 0x32).unwrap();
        assert!(last[10..138].iter().all(|b| *b == 0));
        drop(l);
        m.close();
    }

    #[test]
    fn lit_la_batterie_et_les_boutons() {
        let (m, _, etat) = ouvrir(false);
        entree::presser(&mut lock(&etat), entree::Bouton::Croix.mask(), 0, 0);
        wait(|| entree::lire(&m.vue().etat) == entree::Bouton::Croix.mask());
        assert_eq!(m.vue().sante.unwrap().batterie, 75);
        m.close();
        assert!(decoder(&[0x31, 2, 0]).is_none() && decoder(&[]).is_none() && decoder(&[1; 10]).is_none());
    }
}
