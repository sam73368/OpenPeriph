//! Ce qui vit à côté des manettes : réglages du profil, son du jeu, mods DSX, commandes.

use super::dsx::{self, Ordre};
use super::lien::{Manette, Vue};
use super::touches::Sortie;
use super::vibrations::{Ecoute, Source};
use super::Reglages;
use crate::state::Shared;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

static MANETTES: Mutex<Vec<Weak<Manette>>> = Mutex::new(vec![]);
/// Programme écouté : 0 rien, 1 tout le PC, sinon son numéro.
static ECOUTE: AtomicU32 = AtomicU32::new(0);
static DSX: AtomicBool = AtomicBool::new(false);
static DSX_ETAT: Mutex<Dsx> = Mutex::new(Dsx { vu: None, erreur: None, ouvert: false });
static SON_ERREUR: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, Clone, Default)]
pub struct Dsx {
    /// Dernier message d'un mod.
    pub vu: Option<Instant>,
    pub erreur: Option<String>,
    pub ouvert: bool,
}

pub fn add(m: &Arc<Manette>) {
    let mut l = MANETTES.lock().unwrap();
    l.retain(|w| w.strong_count() > 0);
    l.push(Arc::downgrade(m));
}

pub fn toutes() -> Vec<Arc<Manette>> {
    MANETTES.lock().unwrap().iter().filter_map(Weak::upgrade).filter(|m| m.vivante()).collect()
}

pub fn trouver(key: &str) -> Option<Arc<Manette>> {
    toutes().into_iter().find(|m| m.key == key)
}

pub fn vue(key: &str) -> Option<Vue> {
    trouver(key).map(|m| m.vue())
}

pub fn dsx() -> Dsx {
    DSX_ETAT.lock().unwrap().clone()
}

pub fn son_erreur() -> Option<String> {
    SON_ERREUR.lock().unwrap().clone()
}

static PAUSE: Mutex<Option<Instant>> = Mutex::new(None);

/// Les boutons n'agissent plus pendant un instant : l'utilisateur est en train d'en choisir un.
pub fn pause() {
    *PAUSE.lock().unwrap() = Some(Instant::now() + Duration::from_millis(400));
}

pub fn en_pause() -> bool {
    PAUSE.lock().unwrap().is_some_and(|t| t > Instant::now())
}

/// Oublie ce qu'un mod imposait.
pub fn rendre_mods() {
    toutes().iter().for_each(|m| *m.mods.lock().unwrap() = Default::default());
    DSX_ETAT.lock().unwrap().vu = None;
}

/// Lancé une fois par le moteur.
pub fn run(shared: Shared) {
    let quit = {
        let f = shared.flags.clone();
        Arc::new(move || f.quit.load(Relaxed))
    };
    for (n, f) in [("son de la manette", ecouter as fn(&dyn Fn() -> bool)), ("mods DSX", serveur), ("carte son de la manette", cable), ("manette virtuelle", super::virtuel::run)] {
        let q = quit.clone();
        let _ = std::thread::Builder::new().name(n.into()).spawn(move || f(&*q));
    }
    let mut reglages: Arc<Reglages> = Arc::default();
    let mut jeu = 0u32;
    let mut jeu_mod = 0u32;
    let mut ticks = 0u32;
    while !quit() {
        std::thread::sleep(Duration::from_millis(40));
        let list = toutes();
        if list.is_empty() {
            ECOUTE.store(0, Relaxed);
            DSX.store(false, Relaxed);
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let (essai, muet) = {
            let s = shared.lock();
            let r = s.cfg.pad(s.current());
            if *r != *reglages {
                reglages = Arc::new(r.clone());
            }
            DSX.store(s.cfg.dsx, Relaxed);
            (s.trial.as_ref().filter(|t| t.until.is_some()).map(|t| t.key.clone()), s.mic_muted)
        };
        super::virtuel::vouloir(if essai.is_some() { super::virtuel::Mode::Non } else { reglages.virtuelle });
        for m in &list {
            m.regler(&reglages, essai.as_deref() != Some(crate::drivers::base(&m.key)), muet);
        }
        // Le jeu au premier plan, gardé tant qu'il est ouvert.
        ticks += 1;
        if ticks % 12 == 1 {
            if crate::platform::fullscreen() {
                jeu = crate::platform::foreground_pid();
            } else if jeu != 0 && !crate::platform::pid_alive(jeu) {
                jeu = 0;
                // Le jeu est fermé : la lumière et les gâchettes reviennent aux réglages.
                list.iter().for_each(|m| m.rendre_jeu());
            }
            // Un mod qui s'arrête avec son jeu rend les gâchettes.
            let vu = DSX_ETAT.lock().unwrap().vu;
            match vu {
                Some(t) if jeu_mod == 0 && jeu != 0 && t.elapsed() < Duration::from_secs(30) => jeu_mod = jeu,
                Some(t) if jeu_mod != 0 && jeu != jeu_mod || t.elapsed() > Duration::from_secs(600) => {
                    jeu_mod = 0;
                    rendre_mods();
                }
                _ => {}
            }
        }
        let want = match reglages.son.source {
            _ if reglages.laisser || essai.is_some() => 0,
            Source::Non => 0,
            Source::Tout => 1,
            Source::Jeu => jeu,
        };
        SON.lock().unwrap().clone_from(&Some(reglages.son));
        ECOUTE.store(want, Relaxed);
        for m in &list {
            for o in std::mem::take(&mut *m.sorties.lock().unwrap()) {
                match o {
                    Sortie::Commande(a) => crate::engine::act(&shared, a),
                    Sortie::Eteindre => {
                        if let Err(e) = eteindre(m) {
                            shared.lock().note(e);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

static SON: Mutex<Option<super::vibrations::Son>> = Mutex::new(None);

pub fn eteindre(m: &Manette) -> Result<(), String> {
    if m.cable {
        return Err("La manette est branchée par câble : débranche-la pour l'éteindre".into());
    }
    let a = m.adresse.ok_or("La manette n'a pas donné son adresse Bluetooth")?;
    crate::platform::bluetooth_off(a)
}

fn ecouter(quit: &dyn Fn() -> bool) {
    while !quit() {
        let cible = ECOUTE.load(Relaxed);
        if cible == 0 {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        }
        let mut e = Ecoute::default();
        let mut out = vec![];
        let run = || !quit() && ECOUTE.load(Relaxed) == cible;
        let r = crate::platform::listen_stereo((cible > 1).then_some(cible), &run, &mut |s| {
            let Some(r) = *SON.lock().unwrap() else { return };
            out.clear();
            e.feed(s, &r, &mut out);
            toutes().iter().for_each(|m| m.nourrir(&out));
        });
        *SON_ERREUR.lock().unwrap() = r.err();
        if SON_ERREUR.lock().unwrap().is_some() {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Par câble, les vibrations passent par la carte son de la manette.
fn cable(quit: &dyn Fn() -> bool) {
    while !quit() {
        let Some(m) = toutes().into_iter().find(|m| m.cable_sonne()) else {
            std::thread::sleep(Duration::from_millis(60));
            continue;
        };
        let mut pos = 0.0;
        let mut idle = Instant::now();
        let run = || !quit() && m.vivante();
        let r = crate::platform::pad_speaker(&m.chemin, &run, &mut |b, rate| {
            m.tirer(b, rate, &mut pos);
            if m.cable_sonne() {
                idle = Instant::now();
            }
            idle.elapsed() < Duration::from_secs(5)
        });
        if let Err(e) = r {
            *SON_ERREUR.lock().unwrap() = Some(e);
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

/// Écoute les mods. Seulement sur cet ordinateur : le réseau n'y a pas accès.
fn serveur(quit: &dyn Fn() -> bool) {
    let mut buf = vec![0u8; 65_536];
    while !quit() {
        if !DSX.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        let s = match std::net::UdpSocket::bind(("127.0.0.1", dsx::PORT)) {
            Ok(s) => s,
            Err(_) => {
                DSX_ETAT.lock().unwrap().erreur = Some("Le port des mods est déjà pris. Ferme DSX ou ZerkSense5.".into());
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
        };
        let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
        crate::platform::dsx_port_file(dsx::PORT);
        *DSX_ETAT.lock().unwrap() = Dsx { ouvert: true, ..Default::default() };
        while !quit() && DSX.load(Relaxed) {
            let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
            appliquer(&dsx::lire(&buf[..n]));
            DSX_ETAT.lock().unwrap().vu = Some(Instant::now());
            let b = toutes().first().and_then(|m| m.vue().sante).map(|s| s.batterie);
            let _ = s.send_to(&dsx::reponse(b), from);
        }
        DSX_ETAT.lock().unwrap().ouvert = false;
        rendre_mods();
    }
}

fn appliquer(l: &[Ordre]) {
    for m in toutes() {
        let mut x = m.mods.lock().unwrap();
        for o in l {
            match *o {
                Ordre::Gachette(i, e) => x.gachettes[i] = Some(e),
                Ordre::Couleur(c) => x.couleur = Some(c),
                Ordre::Joueurs(p) => x.joueurs = Some(p),
                Ordre::Micro(v) => x.micro = Some(v),
                Ordre::Rendre => *x = Default::default(),
            }
        }
    }
}
