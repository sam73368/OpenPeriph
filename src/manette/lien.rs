//! La liaison avec une manette : un fil lit, un fil envoie, un fil joue les vibrations.

use super::entree::{self, Brut, Courant, Sante};
use super::etat::{self, Etat};
use super::gachettes::{self, LIBRE};
use super::touches::{Mapper, Sortie};
use super::vibrations::{self, Moteurs, RATE};
use super::virtuel::{self, son, Vraie};
use super::{Barre, Recul, Reglages, Sortie as SortieSon, Style, Voyant};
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
    /// Ce que le jeu commande par la manette virtuelle : lumière, gâchettes, vibrations.
    pub au_jeu: [bool; 3],
    /// Dernier effet qu'un jeu ou un mod a envoyé à chaque gâchette.
    pub captures: [Option<gachettes::Brut>; 2],
}

impl Vue {
    /// Une manette au repos, pour le dessin quand aucune n'est branchée.
    pub fn absente() -> Self {
        Self { key: String::new(), edge: false, cable: false, etat: entree::repos(), sante: None, debit: 0, visee: false, pave: false, vibre: 0.0, couleur: Rgb::BLACK, gachettes_mod: [None; 2], voyants: 0, au_jeu: [false; 3], captures: [None; 2] }
    }
}

/// Une lecture demandée au fil d'envoi, le seul à parler à la manette.
type Question = (u8, std::sync::mpsc::Sender<Option<Vec<u8>>>);

/// Ce que le jeu demande par la manette virtuelle.
#[derive(Default)]
struct Jeu {
    couleur: Option<Rgb>,
    gachettes: [Option<gachettes::Brut>; 2],
    joueurs: Option<u8>,
    micro: Option<u8>,
    moteurs: [u8; 2],
    /// Tremblement des gâchettes, de 0 à 8, et s'il vient du moteur léger.
    recul: (u8, bool),
    /// Le jeu joue ses propres vibrations : celles tirées du son se taisent.
    haptique: bool,
}

/// Son entre la manette virtuelle et la vraie, en Bluetooth.
struct Son {
    ouvert: bool,
    parle: bool,
    opus: Option<son::Encodeur>,
    hp: son::Cadence,
    poignees: son::Cadence,
    trame: Vec<[f32; 2]>,
    trames: VecDeque<[u8; son::TRAME]>,
    dec: Option<son::Decodeur>,
    micro: VecDeque<i16>,
}

impl Default for Son {
    fn default() -> Self {
        Self { ouvert: false, parle: false, opus: None, hp: son::Cadence::new(16, 15), poignees: son::Cadence::new(16, 1), trame: vec![], trames: VecDeque::new(), dec: None, micro: VecDeque::new() }
    }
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
    questions: Vec<Question>,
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
    /// Son nom dans Windows, tel que HidHide le retient.
    pub instance: Option<String>,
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
    /// Couleur que le bureau donne à la barre.
    bureau: Mutex<Rgb>,
    /// Lumières allumées, et force du son pour la barre.
    allume: AtomicBool,
    battement: AtomicU32,
    depuis: Instant,
    captures: Mutex<[Option<gachettes::Brut>; 2]>,
    /// Vibrations tirées du son, et vibrations jouées par le jeu.
    ronde: Mutex<[Ronde; 2]>,
    moteurs: Mutex<[u8; 2]>,
    /// Fin d'un essai de vibration ou de gâchette.
    essai: Mutex<[Option<Instant>; 3]>,
    niveau: AtomicU32,
    voyants: AtomicU16,
    /// Vers la carte son de la manette, par câble.
    vers_cable: Mutex<VecDeque<[f32; 2]>>,
    pub sorties: Mutex<Vec<Sortie>>,
    jeu: Mutex<Jeu>,
    son: Mutex<Son>,
    memoire: Mutex<std::collections::HashMap<u8, Vec<u8>>>,
    micro_pc: AtomicBool,
    pub virtuelle: Mutex<Option<Arc<virtuel::Pont>>>,
}

/// Durée d'un essai de vibration.
const ESSAI: Duration = Duration::from_millis(700);
const TRAME: usize = 64;

impl Manette {
    /// `lit` et `ecrit` sont deux accès au même appareil.
    pub fn open(key: String, edge: bool, cable: bool, chemin: String, lit: Box<dyn Transport>, mut ecrit: Box<dyn Transport>) -> Arc<Self> {
        // Cette lecture fait aussi passer le Bluetooth en mode complet.
        let calib = feature(&mut *ecrit, 0x05, 41);
        let paire = feature(&mut *ecrit, 0x09, 20);
        let memoire = [(5, calib.clone()), (9, paire.clone())].into_iter().filter_map(|(i, v)| Some((i, v?))).collect();
        let adresse = paire.filter(|b| b.len() >= 6).map(|b| b[..6].iter().rev().fold(0u64, |a, x| a << 8 | *x as u64));
        let m = Arc::new(Self {
            key,
            edge,
            cable,
            instance: crate::platform::instance(&chemin),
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
            bureau: Mutex::new(Rgb::BLACK),
            allume: AtomicBool::new(true),
            battement: AtomicU32::new(0),
            depuis: Instant::now(),
            captures: Mutex::default(),
            ronde: Mutex::default(),
            moteurs: Mutex::default(),
            essai: Mutex::default(),
            niveau: AtomicU32::new(0),
            voyants: AtomicU16::new(0),
            vers_cable: Mutex::default(),
            sorties: Mutex::default(),
            jeu: Mutex::default(),
            son: Mutex::default(),
            memoire: Mutex::new(memoire),
            micro_pc: AtomicBool::new(false),
            virtuelle: Mutex::default(),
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
        lock(&self.ronde).iter_mut().for_each(|r| r.buf.clear());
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
        *lock(&self.bureau) = c;
        let c = if self.active.load(Relaxed) { self.couleur_voulue(c) } else { c };
        *lock(&self.couleur) = c;
        let e = Etat::default().color(c);
        self.push(if first { e.take_light() } else { e });
        Ok(())
    }

    fn couleur_voulue(&self, c: Rgb) -> Rgb {
        let r = lock(&self.reglages).clone();
        if let Some(m) = lock(&self.mods).couleur.or(lock(&self.jeu).couleur.filter(|_| r.au_jeu || r.laisser)) {
            return m;
        }
        if r.barre == Barre::Bureau {
            return c;
        }
        if !self.allume.load(Relaxed) {
            return Rgb::BLACK;
        }
        let s = lock(&self.recu).sante;
        let (b, charge) = s.map_or((100, false), |s| (s.batterie, s.courant == Courant::Charge));
        r.barre.teinte(r.couleur, r.allure, self.depuis.elapsed().as_secs_f64(), b, charge, f32::from_bits(self.battement.load(Relaxed)))
    }

    /// Anime la barre quand elle a ses propres couleurs. Appelé 25 fois par seconde.
    pub fn peindre(&self, allume: bool, niveau: f32) {
        self.allume.store(allume, Relaxed);
        // La force monte d'un coup et redescend en douceur.
        let old = f32::from_bits(self.battement.load(Relaxed));
        self.battement.store((if niveau > old { niveau } else { old * 0.85 }).to_bits(), Relaxed);
        if !self.active.load(Relaxed) {
            return;
        }
        let c = self.couleur_voulue(*lock(&self.bureau));
        if std::mem::replace(&mut *lock(&self.couleur), c) != c {
            self.push(Etat::default().color(c));
        }
    }

    /// Garde le dernier effet d'un jeu, pour le reprendre ailleurs.
    pub fn retient(&self, side: usize, b: gachettes::Brut) {
        if gachettes::Effet::capture(b).is_some() {
            lock(&self.captures)[side] = Some(b);
        }
    }

    /// Applique les réglages. Appelé souvent : n'envoie que ce qui change.
    pub fn regler(&self, r: &Arc<Reglages>, active: bool, micro_coupe: bool) {
        let old = std::mem::replace(&mut *lock(&self.reglages), r.clone());
        if old.audio != r.audio && lock(&self.son).ouvert {
            self.push(audio(r));
        }
        self.micro_pc.store(micro_coupe, Relaxed);
        // « Laisser faire le jeu » passe par ici quand le jeu parle à la manette virtuelle.
        let active = active && (!r.laisser || lock(&self.virtuelle).is_some());
        let was = self.active.swap(active, Relaxed);
        if !active {
            if was {
                // Rend la main d'un coup, puis ne dit plus rien.
                self.push(Etat::default().trigger(0, &LIBRE).trigger(1, &LIBRE).players(0).mic_light(0).reduce(0));
                *lock(&self.pose) = Etat::default();
            }
            return;
        }
        self.poser();
    }

    /// Envoie ce qui a changé. Priorité : essai, mod, jeu, réglage.
    fn poser(&self) {
        let r = lock(&self.reglages).clone();
        let r = if r.laisser { Arc::new(Reglages { laisser: true, ..Default::default() }) } else { r };
        let batterie = lock(&self.recu).sante.map_or(100, |s| s.batterie);
        let trying = *lock(&self.essai);
        let mut p = lock(&self.pose);
        let m = lock(&self.mods).clone();
        let j = lock(&self.jeu);
        let now = Instant::now();
        let players = m.joueurs.or(j.joueurs).unwrap_or(r.joueurs.pattern(batterie));
        self.voyants.store(players as u16, Relaxed);
        let mic = m.micro.or(j.micro).unwrap_or(match r.voyant {
            Voyant::Eteint => 0,
            Voyant::Allume => 1,
            Voyant::Clignote => 2,
            Voyant::MicroPc => self.micro_pc.load(Relaxed) as u8,
        });
        let mut e = Etat::default().players(players).mic_light(mic).reduce(r.adoucir);
        for (i, f) in [&r.gauche, &r.droite].into_iter().enumerate() {
            // Un essai en cours garde son effet.
            let b = if trying[i].is_some_and(|t| t > now) {
                let a = Etat::trigger_at(i);
                p.0[a..a + 11].try_into().unwrap()
            } else {
                let (n, leger) = j.recul;
                let secousse = (n > 0 && (r.recul == Recul::Deux || r.recul == Recul::Droite && i == 1))
                    .then(|| gachettes::Effet { genre: gachettes::Genre::Vibration, debut: 0, force: n + 1, frequence: if leger { 60 } else { 30 }, ..Default::default() }.encode());
                m.gachettes[i].or(secousse).or(j.gachettes[i].filter(|_| r.au_jeu)).unwrap_or(f.encode())
            };
            e = e.trigger(i, &b);
        }
        drop(j);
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
        if !self.active.load(Relaxed) || lock(&self.jeu).haptique && lock(&self.reglages).son.source == vibrations::Source::Jeu || lock(&self.reglages).laisser {
            return;
        }
        self.ronde(0, v);
    }

    fn ronde(&self, qui: usize, v: &[[f32; 2]]) {
        let r = &mut lock(&self.ronde)[qui];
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
        let j = lock(&self.jeu);
        Vue {
            au_jeu: [j.couleur.is_some(), j.gachettes.iter().any(Option::is_some), j.haptique || j.moteurs != [0, 0]],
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
            captures: *lock(&self.captures),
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
            if n >= 3 + son::MICRO && buf[0] == 0x31 && buf[1] & 2 != 0 {
                self.entend(&buf[3..3 + son::MICRO]);
                continue;
            }
            let Some(mut s) = decoder(&buf[..n]) else {
                if n == 0 && lock(&self.recu).last.is_some_and(|l| l.elapsed() > Duration::from_millis(400)) {
                    map.release(&mut out);
                    self.rendre(&mut out);
                    // Muette : aucun bouton ne reste enfoncé dans le jeu.
                    self.montrer(&entree::repos());
                }
                continue;
            };
            let brut = s;
            let active = self.active.load(Relaxed) && !super::service::en_pause();
            let r = lock(&self.reglages).clone();
            if active && !r.laisser {
                map.step(&mut s, t0.elapsed().as_secs_f64() * 1000.0, &r, &mut out);
            } else {
                map.release(&mut out);
            }
            self.montrer(&s);
            let pave = active && !r.laisser && map.pave_actif(&r);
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
        self.montrer(&entree::repos());
    }

    fn montrer(&self, s: &Brut) {
        let v = lock(&self.virtuelle).clone();
        if let Some(v) = v {
            v.etat(s);
        }
    }

    /// Un paquet du micro de la manette.
    pub(super) fn entend(&self, b: &[u8]) {
        let mut s = lock(&self.son);
        if !s.parle {
            return;
        }
        if s.dec.is_none() {
            s.dec = son::Decodeur::new();
        }
        let v = s.dec.as_mut().map(|d| d.decode(b)).unwrap_or_default();
        s.micro.extend(v);
        // Jamais plus de 80 ms de retard.
        let n = s.micro.len().saturating_sub(son::N * 8);
        s.micro.drain(..n);
    }

    /// Le jeu est fermé ou la manette virtuelle débranchée : tout revient aux réglages.
    pub fn rendre_jeu(&self) {
        let had = std::mem::take(&mut *lock(&self.jeu)).couleur.is_some();
        if self.active.load(Relaxed) {
            self.poser();
            if had {
                self.push(Etat::default().color(*lock(&self.couleur)));
            }
        }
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
            if let Some((id, rep)) = f.questions.pop() {
                drop(f);
                let _ = rep.send(feature(&mut *t, id, 64));
                continue;
            }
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
        let mut joue = false;
        // Dernière force envoyée aux moteurs classiques.
        let mut classique = [0u8; 2];
        while !self.fini() {
            let r = lock(&self.reglages).clone();
            {
                let mut e = lock(&self.essai);
                if e[2].is_some_and(|t| t < Instant::now()) {
                    e[2] = None;
                    *lock(&self.moteurs) = [0, 0];
                }
            }
            let want = {
                let (a, b) = (*lock(&self.moteurs), lock(&self.jeu).moteurs);
                [a[0].max(b[0]), a[1].max(b[1])]
            };
            let want = if r.style == Style::Classique || classique != [0, 0] {
                let k = |v: u8| if r.style == Style::Classique { (v as u32 * r.force as u32 / 100).min(255) as u8 } else { 0 };
                let w = want.map(k);
                if w != classique {
                    classique = w;
                    self.push(Etat::default().flag(0, 0).flag(0, 1).put(2, w[1]).put(3, w[0]));
                }
                if w != [0, 0] {
                    self.niveau.store((w[0].max(w[1]) as f32 / 255.0).to_bits(), Relaxed);
                    std::thread::sleep(Duration::from_millis(10));
                    next = Instant::now();
                    continue;
                }
                [0, 0]
            } else {
                want
            };
            // Haut-parleur ouvert par Windows : le son part dans le même message que les vibrations.
            let (reste, parle, casque) = {
                let s = lock(&self.son);
                let reste = (s.ouvert && !self.cable).then_some(s.trames.len());
                let casque = match r.audio.sortie {
                    SortieSon::Auto => lock(&self.recu).etat[53] & 1 != 0,
                    s => s == SortieSon::Casque,
                };
                (reste, s.parle, casque)
            };
            let chante = reste.is_some_and(|n| n >= if joue { 2 } else { 4 });
            joue = chante;
            let sonne = lock(&self.ronde).iter().any(|r| r.buf.len() >= TRAME / 2);
            if !chante && !sonne && !mot.active(want) {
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
                for q in q.iter_mut() {
                    for o in &mut b {
                        let Some(v) = q.buf.pop_front() else { break };
                        (o[0], o[1]) = (o[0] + v[0], o[1] + v[1]);
                    }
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
                let o = vibrations::octets(&b);
                let p = if chante {
                    let mut s = lock(&self.son);
                    let f = [0; 2].map(|_| s.trames.pop_front().unwrap_or([0; son::TRAME]));
                    drop(s);
                    etat::sound(o[..].try_into().unwrap(), &f, &mut compteur, r.audio.tampon, casque, parle)
                } else {
                    etat::haptics(&o, &mut compteur, r.audio.tampon, parle)
                };
                let mut f = lock(&self.file);
                f.sons.push_back(p);
                while f.sons.len() > 3 {
                    f.sons.pop_front();
                }
                drop(f);
                self.reveil.notify_all();
            }
            // L'horloge de Windows et celle-ci ne battent pas exactement ensemble.
            let k = match reste {
                Some(n) if chante && n > 6 => 0.97,
                Some(n) if chante && n < 4 => 1.03,
                _ => 1.0,
            };
            next += Duration::from_secs_f64(TRAME as f64 / RATE as f64 * k);
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            } else if now - next > Duration::from_millis(50) {
                next = now;
            }
        }
    }

    /// Trois notes dans le haut-parleur, pour vérifier. En Bluetooth seulement : par câble, c'est
    /// une carte son comme une autre.
    pub fn sonner(self: &Arc<Self>) {
        if self.cable || lock(&self.son).ouvert {
            return;
        }
        let m = self.clone();
        let _ = std::thread::Builder::new().name("manette, essai du son".into()).spawn(move || {
            m.haut_parleur(true);
            m.push(Etat::default().flag(0, 4).flag(0, 5).put(4, 70).put(5, 90));
            let mut next = Instant::now();
            let mut i = 0u32;
            while i < 48_000 && !m.fini() {
                let b: Vec<[f32; 4]> = (i..i + 480)
                    .map(|i| {
                        let (t, n) = (i as f32 / 48_000.0, i / 14_400);
                        let hz = [523.25, 659.26, 783.99, 783.99][n as usize];
                        let v = (std::f32::consts::TAU * hz * t).sin() * 0.3 * (-((i % 14_400) as f32) / 6_000.0).exp();
                        [v, v, 0.0, 0.0]
                    })
                    .collect();
                m.joue(&b);
                i += 480;
                next += Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            std::thread::sleep(Duration::from_millis(150));
            m.haut_parleur(false);
        });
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

/// Ce que la manette virtuelle fait faire à la vraie.
impl Vraie for Manette {
    fn donnees(&self, id: u8) -> Option<Vec<u8>> {
        // Une Edge est montrée comme une DualSense ordinaire.
        if id == 0x20 && self.edge {
            return Some(virtuel::descripteurs::DS_MICROLOGICIEL.to_vec());
        }
        if let Some(v) = lock(&self.memoire).get(&id) {
            return Some(v.clone());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        lock(&self.file).questions.push((id, tx));
        self.reveil.notify_all();
        let v = rx.recv_timeout(Duration::from_secs(2)).ok()??;
        lock(&self.memoire).insert(id, v.clone());
        Some(v)
    }

    fn regle(&self, e: Etat) {
        let mut e = e;
        if e.has(1, 0) {
            lock(&self.jeu).micro = Some(e.0[8]);
            e.drop(1, 0);
            self.poser();
        }
        if lock(&self.reglages).audio.fixe {
            figer(&mut e);
        }
        if !self.cable && !e.silent() {
            self.push(e);
        }
    }

    fn jeu(&self, mut e: Etat) {
        if !self.active.load(Relaxed) {
            return;
        }
        let r = lock(&self.reglages).clone();
        {
            let mut j = lock(&self.jeu);
            for side in 0..2 {
                let (bit, at) = (if side == 0 { 3 } else { 2 }, Etat::trigger_at(side));
                if e.has(0, bit) {
                    let b: gachettes::Brut = e.0[at..at + 11].try_into().unwrap();
                    // Le jeu prend la gâchette à son premier vrai effet.
                    if j.gachettes[side].is_some() || !matches!(b[0], 0 | 5) {
                        j.gachettes[side] = Some(b);
                        self.retient(side, b);
                    }
                    e.0[at..at + 11].fill(0);
                    e.drop(0, bit);
                }
            }
            if e.has(1, 4) {
                j.joueurs = Some(e.0[43] & 0x1F);
                e.drop(1, 4);
            }
            if e.has(1, 0) {
                j.micro = Some(e.0[8].min(2));
                e.drop(1, 0);
            }
            if e.has(1, 2) {
                let c = Rgb::new(e.0[44], e.0[45], e.0[46]);
                j.couleur = Some(c);
                if r.au_jeu || r.laisser {
                    *lock(&self.couleur) = c;
                } else {
                    e.drop(1, 2);
                }
            }
        }
        if !r.laisser && r.adoucir > 0 {
            e.drop(1, 6);
        }
        if r.audio.fixe {
            figer(&mut e);
        }
        if e.has(0, 0) || e.has(0, 1) {
            let k = |v: u8| (v as u32 * r.force as u32 / 100).min(255) as u8;
            (e.0[2], e.0[3]) = (k(e.0[2]), k(e.0[3]));
        }
        self.poser();
        if !e.silent() {
            self.push(e);
        }
    }

    fn moteurs(&self, lourd: u8, leger: u8) {
        let mut j = lock(&self.jeu);
        j.moteurs = [lourd, leger];
        let new = ((lourd.max(leger) as u32 * 8 / 256) as u8, leger > lourd);
        if j.recul.0 != new.0 {
            j.recul = new;
            drop(j);
            if self.active.load(Relaxed) && lock(&self.reglages).recul != Recul::Non {
                self.poser();
            }
        }
    }

    fn lumiere(&self, c: Rgb) {
        let was = lock(&self.jeu).couleur.replace(c);
        let r = lock(&self.reglages).clone();
        if was != Some(c) && self.active.load(Relaxed) && (r.au_jeu || r.laisser) {
            *lock(&self.couleur) = c;
            self.push(Etat::default().color(c));
        }
    }

    fn joueur(&self, n: u8) {
        lock(&self.jeu).joueurs = [None, Some(0x04), Some(0x0A), Some(0x15), Some(0x1B)].get(n as usize).copied().flatten();
        if self.active.load(Relaxed) {
            self.poser();
        }
    }

    fn joue(&self, s: &[[f32; 4]]) {
        let mut x = lock(&self.son);
        let x = &mut *x;
        let mut h = vec![];
        for v in s {
            x.poignees.push([v[2], v[3]], &mut h);
            if !self.cable {
                x.hp.push([v[0], v[1]], &mut x.trame);
            }
        }
        while x.trame.len() >= son::N {
            let t: [[f32; 2]; son::N] = x.trame[..son::N].try_into().unwrap();
            x.trame.drain(..son::N);
            if x.opus.is_none() {
                x.opus = son::Encodeur::new();
            }
            if let Some(o) = &mut x.opus {
                x.trames.push_back(o.encode(&t));
                while x.trames.len() > 8 {
                    x.trames.pop_front();
                }
            }
        }
        if h.iter().flatten().any(|v| v.abs() > 0.02) {
            lock(&self.jeu).haptique = true;
        }
        if lock(&self.jeu).haptique && self.active.load(Relaxed) {
            let k = lock(&self.reglages).force as f32 / 100.0;
            h.iter_mut().flatten().for_each(|v| *v *= k);
            self.ronde(1, &h);
        }
    }

    fn haut_parleur(&self, ouvert: bool) {
        let mut s = lock(&self.son);
        s.ouvert = ouvert;
        s.trame.clear();
        s.trames.clear();
        drop(s);
        if ouvert && !self.cable {
            let r = lock(&self.reglages).clone();
            self.push(audio(&r));
        }
    }

    fn micro(&self, ouvert: bool) {
        let mut s = lock(&self.son);
        s.micro.clear();
        if std::mem::replace(&mut s.parle, ouvert) != ouvert && !self.cable {
            lock(&self.file).sons.push_back(etat::micro(ouvert));
            self.reveil.notify_all();
        }
    }

    fn parle(&self, out: &mut [i16]) {
        let mut s = lock(&self.son);
        for o in out {
            *o = s.micro.pop_front().unwrap_or(0);
        }
    }
}

/// Choix du micro, réduction de bruit et amplification du haut-parleur.
fn audio(r: &Reglages) -> Etat {
    Etat::default().flag(0, 7).put(7, 8 | r.audio.micro).flag(1, 7).put(37, r.audio.gain)
}

/// Le volume ne bouge plus : retire du message tout ce qui le change.
fn figer(e: &mut Etat) {
    [(0, 4), (0, 5), (0, 6), (1, 1)].into_iter().for_each(|(o, b)| e.drop(o, b));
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
    /// Réponses aux lectures, pour les essais.
    pub memoire: std::collections::HashMap<u8, Vec<u8>>,
}

impl Fausse {
    pub fn new(cable: bool) -> Self {
        Self { journal: None, cable, depuis: Instant::now(), force: None, memoire: Default::default() }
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
    fn get_feature(&mut self, b: &mut [u8]) -> Res<usize> {
        let Some(v) = self.memoire.get(&b[0]) else { return Ok(0) };
        let n = v.len().min(b.len() - 1);
        b[1..1 + n].copy_from_slice(&v[..n]);
        Ok(1 + n)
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
    fn le_jeu_prend_puis_rend() {
        let (m, log, _) = ouvrir(false);
        let vu = |f: &dyn Fn(&[u8]) -> bool| lock(&log).iter().any(|p| f(p));
        let gauche = |p: &[u8]| p[0] == 0x31 && p[3] & 8 != 0;
        let mut r = Reglages::default();
        r.gauche.genre = Genre::Resistance;
        m.regler(&Arc::new(r.clone()), true, false);
        wait(|| vu(&|p| gauche(p) && p[24] == 0x21));
        // Un « relâche » du jeu avant tout vrai effet ne prend pas la gâchette.
        m.jeu(Etat::default().trigger(0, &LIBRE));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(m.vue().au_jeu, [false; 3]);
        lock(&log).clear();
        let arc = gachettes::Effet { genre: Genre::Vibration, ..Default::default() }.encode();
        m.jeu(Etat::default().trigger(0, &arc).color(Rgb::new(1, 2, 3)).players(4).mic_light(1));
        wait(|| vu(&|p| gauche(p) && p[24] == 0x26 && p[3 + 43] == 4) && vu(&|p| p[4] & 4 != 0 && p[47..50] == [1, 2, 3]));
        assert_eq!(m.vue().au_jeu, [true, true, false]);
        // Le bureau continue d'envoyer sa couleur : celle du jeu reste.
        m.colorer(Rgb::new(99, 0, 0), false).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(!vu(&|p| p[47] == 99));
        // Réglage « le jeu choisit » coupé : tout de suite la main à l'utilisateur.
        r.au_jeu = false;
        lock(&log).clear();
        m.regler(&Arc::new(r.clone()), true, false);
        wait(|| vu(&|p| gauche(p) && p[24] == 0x21));
        r.au_jeu = true;
        m.regler(&Arc::new(r.clone()), true, false);
        wait(|| vu(&|p| gauche(p) && p[24] == 0x26));
        lock(&log).clear();
        m.rendre_jeu();
        wait(|| vu(&|p| gauche(p) && p[24] == 0x21 && p[46] == 0));
        // Moteurs d'une manette Xbox : vibrations fines, et gâchettes si demandé.
        r.recul = Recul::Droite;
        m.regler(&Arc::new(r.clone()), true, false);
        m.moteurs(255, 0);
        wait(|| vu(&|p| p[0] == 0x32 && p[10..138].iter().any(|b| *b != 0)) && vu(&|p| p[0] == 0x31 && p[3] & 4 != 0 && p[13] == 0x26 && p[24] == 0x21));
        lock(&log).clear();
        m.moteurs(0, 0);
        wait(|| vu(&|p| p[0] == 0x31 && p[13] == 5));
        m.close();
    }

    #[test]
    fn haut_parleur_et_micro() {
        let (m, log, _) = ouvrir(false);
        m.regler(&Arc::default(), true, false);
        m.haut_parleur(true);
        m.micro(true);
        let mut t = 0f32;
        // Une seconde de son, au rythme de Windows.
        for _ in 0..100 {
            let s: Vec<[f32; 4]> = (0..480)
                .map(|_| {
                    t += 1.0 / 48_000.0;
                    let (a, b) = ((t * 2764.0).sin() * 0.5, (t * 377.0).sin());
                    [a, a, b, b]
                })
                .collect();
            m.joue(&s);
            std::thread::sleep(Duration::from_millis(10));
        }
        let l = lock(&log).clone();
        let son: Vec<_> = l.iter().filter(|p| p[0] == 0x39).collect();
        assert!((38..=50).contains(&son.len()), "{}", son.len());
        assert!(son.iter().all(|p| p.len() == 547 && p[4] == 0x7F && p[140] == 0xD3));
        assert!(son.iter().filter(|p| p[12..140].iter().any(|b| (*b as i8).abs() > 100)).count() > 35);
        assert!(l.iter().any(|p| p[0] == 0x32 && p[3] == 1 && p[4] == 3));
        // Le micro : une trame qui ne se décode pas ne casse rien.
        m.entend(&[0xFF; son::MICRO]);
        m.micro(false);
        m.micro(true);
        let mut v = vec![];
        for p in son::note(50) {
            m.entend(&p);
            let mut b = [0i16; 480];
            m.parle(&mut b);
            v.extend(b);
        }
        let rms = (v[4800..].iter().map(|x| (*x as f64 / 32768.0).powi(2)).sum::<f64>() / (v.len() - 4800) as f64).sqrt();
        assert!((rms - 0.354).abs() < 0.03, "{rms}");
        m.haut_parleur(false);
        m.micro(false);
        wait(|| lock(&log).iter().any(|p| p[0] == 0x32 && p[3] == 1 && p[4] == 2));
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

    /// Dernière couleur envoyée en Bluetooth.
    fn lueur(log: &crate::transport::Log) -> Option<[u8; 3]> {
        lock(log).iter().rev().find(|p| p[0] == 0x31 && p[4] & 4 != 0).map(|p| p[47..50].try_into().unwrap())
    }

    #[test]
    fn barre_a_ses_couleurs() {
        let (m, log, _) = ouvrir(false);
        let mut r = Reglages { barre: Barre::Fixe, couleur: Rgb::new(9, 8, 7), ..Default::default() };
        m.regler(&Arc::new(r.clone()), true, false);
        m.colorer(Rgb::new(200, 0, 0), false).unwrap();
        m.peindre(true, 0.0);
        wait(|| lueur(&log) == Some([9, 8, 7]));
        // Lumières éteintes : la barre aussi.
        m.peindre(false, 0.0);
        wait(|| lueur(&log) == Some([0, 0, 0]));
        // De retour avec le bureau : sa couleur, sans attendre la prochaine image.
        r.barre = Barre::Bureau;
        m.regler(&Arc::new(r.clone()), true, false);
        m.peindre(true, 0.0);
        wait(|| lueur(&log) == Some([200, 0, 0]));
        // Un effet animé bouge tout seul.
        r.barre = Barre::ArcEnCiel;
        m.regler(&Arc::new(r), true, false);
        lock(&log).clear();
        for _ in 0..10 {
            m.peindre(true, 0.0);
            std::thread::sleep(Duration::from_millis(40));
        }
        let mut l: Vec<[u8; 3]> = lock(&log).iter().filter(|p| p[0] == 0x31 && p[4] & 4 != 0).map(|p| p[47..50].try_into().unwrap()).collect();
        l.dedup();
        assert!(l.len() >= 6, "{}", l.len());
        m.close();
    }

    #[test]
    fn vibreurs_classiques() {
        for cable in [true, false] {
            let (m, log, _) = ouvrir(cable);
            let at = if cable { 1 } else { 3 };
            m.regler(&Arc::new(Reglages { style: Style::Classique, force: 50, ..Default::default() }), true, false);
            m.secouer(200, 100);
            wait(|| lock(&log).iter().any(|p| p[at] & 3 == 3 && p[at + 2..at + 4] == [50, 100]));
            wait(|| lock(&log).iter().rev().any(|p| p[at] & 3 == 3 && p[at + 2..at + 4] == [0, 0]));
            assert!(!lock(&log).iter().any(|p| p[0] == 0x32), "pas de vibration fine en même temps");
            m.close();
        }
    }

    #[test]
    fn effet_du_jeu_garde() {
        let (m, _, _) = ouvrir(false);
        m.regler(&Arc::default(), true, false);
        let arc = gachettes::PRETS[4].1.encode();
        m.jeu(Etat::default().trigger(1, &arc));
        m.jeu(Etat::default().trigger(1, &LIBRE));
        m.rendre_jeu();
        assert_eq!(m.vue().captures, [None, Some(arc)]);
        m.close();
    }

    #[test]
    fn son_par_dessus_le_jeu() {
        use vibrations::{Son as Reglage, Source};
        let (m, log, _) = ouvrir(false);
        let joue = |source: Source| {
            m.regler(&Arc::new(Reglages { son: Reglage { source, ..Default::default() }, ..Default::default() }), true, false);
            // Le jeu joue ses propres vibrations, muettes ici après la première.
            m.joue(&[[0.0, 0.0, 0.5, 0.5]; 480]);
            m.joue(&[[0.0; 4]; 48_000 / 20]);
            std::thread::sleep(Duration::from_millis(150));
            lock(&log).clear();
            m.nourrir(&[[0.9, 0.9]; 128]);
            std::thread::sleep(Duration::from_millis(150));
            let n = lock(&log).iter().any(|p| p[0] == 0x32 && p[10..138].iter().any(|b| (*b as i8).abs() > 90));
            n
        };
        assert!(!joue(Source::Jeu) && joue(Source::Toujours));
        m.close();
    }

    #[test]
    fn trois_notes_et_volume_garde() {
        let (m, log, _) = ouvrir(false);
        let mut r = Reglages::default();
        (r.audio.sortie, r.audio.gain, r.audio.micro, r.audio.tampon) = (SortieSon::Casque, 3, 1, 64);
        m.regler(&Arc::new(r.clone()), true, false);
        m.sonner();
        wait(|| lock(&log).iter().filter(|p| p[0] == 0x39).count() > 30);
        let l = lock(&log).clone();
        assert!(l.iter().any(|p| p[0] == 0x31 && p[3] & 0x80 != 0 && p[4] & 0x80 != 0 && p[10] == 9 && p[40] == 3), "micro et amplification");
        assert!(l.iter().filter(|p| p[0] == 0x39).all(|p| p[140] == 0xD6 && p[5] == 64), "vers le casque, avec la réserve choisie");
        wait(|| !lock(&m.son).ouvert);
        // Volume gardé : Windows et le jeu n'y touchent plus.
        r.audio.fixe = true;
        m.regler(&Arc::new(r), true, false);
        lock(&log).clear();
        m.regle(Etat::default().flag(0, 4).flag(0, 5).put(4, 10).put(5, 10));
        m.jeu(Etat::default().flag(0, 5).put(5, 10).color(Rgb::WHITE));
        wait(|| lueur(&log) == Some([255; 3]));
        assert!(lock(&log).iter().all(|p| p[0] != 0x31 || p[3] & 0x70 == 0));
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
