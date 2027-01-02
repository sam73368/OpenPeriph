//! Ce qui vit à côté des manettes : réglages du profil, son du jeu, mods DSX, commandes.

use super::dsx::{self, Ordre};
use super::lien::{Manette, Vue};
use super::touches::Sortie;
use super::vibrations::{Ecoute, Source};
use super::virtuel::Mode;
use super::{jeux, Barre, Reglages};
use crate::state::Shared;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// Force du son du moment, pour la barre lumineuse.
static NIVEAU: AtomicU32 = AtomicU32::new(0);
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
    let mut exe: Option<String> = None;
    let mut essais: std::collections::HashMap<String, Instant> = Default::default();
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
        let (essai, muet, allume, cachee) = {
            let mut s = shared.lock();
            if s.pad_jeu != exe {
                s.pad_jeu.clone_from(&exe);
            }
            let r = s.cfg.pad(exe.as_deref());
            if *r != *reglages {
                reglages = Arc::new(r.clone());
            }
            DSX.store(s.cfg.dsx, Relaxed);
            (s.trial.as_ref().filter(|t| t.until.is_some()).map(|t| t.key.clone()), s.mic_muted, s.lights_on && !s.idle && !s.gone(), list[0].instance.as_ref().is_some_and(|i| *i == s.cfg.pad_cachee))
        };
        let mode = match reglages.virtuelle {
            _ if essai.is_some() => Mode::Non,
            Mode::Auto => auto(&shared, exe.as_deref(), list[0].cable && !cachee),
            m => m,
        };
        super::virtuel::vouloir(mode);
        let niveau = f32::from_bits(NIVEAU.load(Relaxed));
        for m in &list {
            m.regler(&reglages, essai.as_deref() != Some(crate::drivers::base(&m.key)), muet);
            m.peindre(allume, niveau);
        }
        // Le jeu au premier plan, gardé tant qu'il est ouvert.
        ticks += 1;
        if ticks % 12 == 1 {
            let pid = if crate::platform::fullscreen() { crate::platform::foreground_pid() } else { 0 };
            let vu = (pid != 0 && pid != jeu).then(|| crate::platform::exe_path(pid)).flatten().filter(|c| jeux::possible(&nom(c)));
            if let Some(c) = vu {
                jeu = pid;
                exe = entrer(&shared, &c);
            } else if jeu != 0 && !crate::platform::pid_alive(jeu) {
                jeu = 0;
                exe = None;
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
            Source::Tout => 1,
            Source::Jeu | Source::Toujours => jeu,
            Source::Non => 0,
        };
        // La barre peut suivre le son sans que les poignées vibrent.
        let want = if want == 0 && reglages.barre == Barre::Son && allume && !reglages.laisser { jeu.max(1) } else { want };
        if want == 0 {
            NIVEAU.store(0, Relaxed);
        }
        if let Some(e) = exe.as_deref().filter(|_| reglages.virtuelle == Mode::Auto) {
            renseigner(&shared, e, &mut essais);
        }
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

fn nom(chemin: &str) -> String {
    chemin.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}

/// Un programme passe en plein écran. Rend son nom ; un jeu de boutique est retenu de lui-même.
fn entrer(shared: &Shared, chemin: &str) -> Option<String> {
    let e = nom(chemin);
    let connu = shared.lock().cfg.pad_jeux.iter().any(|j| j.exe == e);
    // Lire les fiches de Steam peut prendre un moment : sans garder le verrou.
    let neuf = (!connu && jeux::est_un_jeu(chemin)).then(|| jeux::identifier(chemin));
    let mut s = shared.lock();
    if let Some(j) = neuf {
        s.cfg.pad_jeux.push(j);
    }
    if let Some(j) = s.cfg.pad_jeux.iter_mut().find(|j| j.exe == e) {
        j.vu = crate::sante::now();
    }
    Some(e)
}

/// Ce que « Automatique » montre au jeu en cours.
fn auto(shared: &Shared, exe: Option<&str>, cable: bool) -> Mode {
    let m = exe.and_then(|e| shared.lock().cfg.pad_jeux.iter().find(|j| j.exe == e).and_then(|j| j.fiche.as_ref()).map(|f| f.conseil())).unwrap_or(Mode::DualSense);
    // Déjà branchée par câble, la vraie manette est la meilleure DualSense.
    if cable && m == Mode::DualSense { Mode::Non } else { m }
}

const MOIS: u64 = 30 * 24 * 3600;

/// Cherche une fois la fiche du jeu, à part. Un échec attend dix minutes avant un autre essai.
fn renseigner(shared: &Shared, exe: &str, essais: &mut std::collections::HashMap<String, Instant>) {
    let Some(j) = shared.lock().cfg.pad_jeux.iter().find(|j| j.exe == exe).cloned() else { return };
    let now = crate::sante::now();
    if j.fiche.as_ref().is_some_and(|f| now.saturating_sub(f.lue) < MOIS) || essais.get(exe).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
        return;
    }
    essais.insert(exe.into(), Instant::now());
    chercher(shared.clone(), j);
}

/// Demande à PCGamingWiki ce que le jeu sait faire.
pub fn chercher(shared: Shared, j: jeux::Jeu) {
    std::thread::spawn(move || {
        let mut w = crate::sources::Web::default();
        let r = jeux::chercher(&j, &mut |u| w.fetch("GET", u, ""));
        let mut s = shared.lock();
        match r {
            Ok(mut f) => {
                f.lue = crate::sante::now();
                if let Some(x) = s.cfg.pad_jeux.iter_mut().find(|x| x.exe == j.exe) {
                    x.fiche = Some(f);
                }
            }
            Err(e) => {
                s.note(format!("PCGamingWiki, {} : {e}", j.nom));
            }
        }
    });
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
            NIVEAU.store(e.level.to_bits(), Relaxed);
            if r.source != Source::Non {
                toutes().iter().for_each(|m| m.nourrir(&out));
            }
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
                Ordre::Gachette(i, e) => {
                    x.gachettes[i] = Some(e);
                    m.retient(i, e);
                }
                Ordre::Couleur(c) => x.couleur = Some(c),
                Ordre::Joueurs(p) => x.joueurs = Some(p),
                Ordre::Micro(v) => x.micro = Some(v),
                Ordre::Rendre => *x = Default::default(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_jeu_entre_et_choisit_sa_manette() {
        let sh = Shared::new(Default::default());
        // Un navigateur en plein écran n'est pas retenu, mais un jeu de Steam oui.
        assert_eq!(entrer(&sh, r"C:\Jeux\Doom.exe").as_deref(), Some("doom.exe"));
        assert!(sh.lock().cfg.pad_jeux.is_empty());
        let e = entrer(&sh, r"D:\Steam\steamapps\common\Hades\x64\Hades.exe");
        entrer(&sh, r"D:\Steam\steamapps\common\Hades\x64\Hades.exe");
        assert_eq!(sh.lock().cfg.pad_jeux.iter().map(|j| (j.nom.clone(), j.vu > 0)).collect::<Vec<_>>(), [("Hades".to_string(), true)]);
        let e = e.as_deref();
        assert_eq!((auto(&sh, e, false), auto(&sh, None, false), auto(&sh, e, true)), (Mode::DualSense, Mode::DualSense, Mode::Non));
        sh.lock().cfg.pad_jeux[0].fiche = Some(jeux::Fiche { page: "Hades".into(), manette: true, ..Default::default() });
        assert_eq!((auto(&sh, e, false), auto(&sh, e, true)), (Mode::Xbox360, Mode::Xbox360));
    }
}
