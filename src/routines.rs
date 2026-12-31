//! Routines : « quand ceci arrive, fais cela ».

use crate::alerts::Timer;
use crate::effects::Lighting;
use crate::media::{self, Cmd};
use crate::platform::{self, Now};
use crate::state::{Shared, State};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "quand", rename_all = "snake_case")]
pub enum When {
    /// Un programme s'ouvre (« discord.exe »).
    Ouvre { app: String },
    Ferme { app: String },
    /// Jours : bit 0 = dimanche.
    Heure { heure: u32, minute: u32, jours: u8 },
    Branche { appareil: String, nom: String },
    Debranche { appareil: String, nom: String },
    Verrouille,
    Deverrouille,
    /// Personne n'a touché au PC depuis ce temps.
    Absent { minutes: u32 },
    Retour,
    /// OpenPeriph vient de démarrer.
    Demarre,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "faire", rename_all = "snake_case")]
pub enum Then {
    Profil { nom: String },
    Ambiance { nom: String, lumiere: Lighting },
    Lumieres { allumees: bool },
    Luminosite { niveau: u32 },
    /// Sortie audio, d'après son nom.
    Sortie { nom: String },
    Volume { niveau: u32 },
    Micro { coupe: bool },
    Ouvrir { chemin: String },
    Minuteur { minutes: u32 },
    /// Luminosité de tous les écrans, en %.
    Ecran { niveau: u32 },
    Entree { ecran: String, entree: u8 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    pub on: bool,
    pub when: When,
    #[serde(default)]
    pub then: Vec<Then>,
}

pub const ALL_DAYS: u8 = 0x7F;
const DAYS: [&str; 7] = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];

impl When {
    pub fn text(&self) -> String {
        match self {
            When::Ouvre { app } => format!("Quand {} s'ouvre", short(app)),
            When::Ferme { app } => format!("Quand {} se ferme", short(app)),
            When::Heure { heure, minute, jours } => format!(
                "À {heure} h {minute:02}{}",
                match *jours & ALL_DAYS {
                    ALL_DAYS => String::new(),
                    0x3E => ", en semaine".into(),
                    0x41 => ", la fin de semaine".into(),
                    0 => ", aucun jour".into(),
                    j => format!(", {}", (0..7).filter(|d| j >> d & 1 == 1).map(|d| DAYS[d]).collect::<Vec<_>>().join(" ")),
                }
            ),
            When::Branche { nom, .. } => format!("Quand {} est branché", or(nom, "un appareil")),
            When::Debranche { nom, .. } => format!("Quand {} est débranché", or(nom, "un appareil")),
            When::Verrouille => "Quand Windows se verrouille".into(),
            When::Deverrouille => "Quand Windows se déverrouille".into(),
            When::Absent { minutes } => format!("Après {minutes} min sans toucher au PC"),
            When::Retour => "Quand je reviens après une absence".into(),
            When::Demarre => "Quand OpenPeriph démarre".into(),
        }
    }
}

fn or<'a>(t: &'a str, d: &'a str) -> &'a str {
    if t.is_empty() { d } else { t }
}

/// « discord.exe » donne « discord ».
fn short(app: &str) -> &str {
    or(app.strip_suffix(".exe").unwrap_or(app), "un programme")
}

impl Then {
    pub fn text(&self) -> String {
        match self {
            Then::Profil { nom } => format!("profil {}", or(nom, "à choisir")),
            Then::Ambiance { nom, .. } => format!("ambiance {}", or(nom, "à choisir")),
            Then::Lumieres { allumees: true } => "allumer les lumières".into(),
            Then::Lumieres { .. } => "éteindre les lumières".into(),
            Then::Luminosite { niveau } => format!("lumières à {niveau} %"),
            Then::Sortie { nom } => format!("son sur {}", or(nom, "une sortie à choisir")),
            Then::Volume { niveau } => format!("volume à {niveau} %"),
            Then::Micro { coupe: true } => "couper le micro".into(),
            Then::Micro { .. } => "réactiver le micro".into(),
            Then::Ouvrir { chemin } => format!("ouvrir {}", or(chemin.rsplit(['\\', '/']).next().unwrap_or(""), "un programme à choisir")),
            Then::Minuteur { minutes } => format!("minuteur de {minutes} min"),
            Then::Ecran { niveau } => format!("écran à {niveau} %"),
            Then::Entree { ecran, .. } if ecran.is_empty() => "écran sur une entrée à choisir".into(),
            Then::Entree { ecran, entree } => format!("{ecran} sur {}", crate::ecran::input_name(*entree)),
        }
    }
    fn ready(&self) -> bool {
        match self {
            Then::Profil { nom } | Then::Ambiance { nom, .. } | Then::Sortie { nom } => !nom.is_empty(),
            Then::Ouvrir { chemin } => !chemin.trim().is_empty(),
            Then::Entree { ecran, .. } => !ecran.is_empty(),
            _ => true,
        }
    }
}

impl Routine {
    pub fn text(&self) -> String {
        let l: Vec<String> = self.then.iter().map(Then::text).collect();
        format!("{} : {}", self.when.text(), if l.is_empty() { "rien pour l'instant".into() } else { l.join(", puis ") })
    }
    pub fn fix(&mut self) {
        match &mut self.when {
            When::Heure { heure, minute, .. } => (*heure, *minute) = ((*heure).min(23), (*minute).min(59)),
            When::Absent { minutes } => *minutes = (*minutes).clamp(1, 600),
            When::Ouvre { app } | When::Ferme { app } => *app = app.trim().to_lowercase(),
            _ => {}
        }
        self.then.truncate(12);
        for t in &mut self.then {
            match t {
                Then::Luminosite { niveau } | Then::Volume { niveau } | Then::Ecran { niveau } => *niveau = (*niveau).min(100),
                Then::Minuteur { minutes } => *minutes = (*minutes).clamp(1, 600),
                Then::Ambiance { lumiere, .. } => lumiere.fix(),
                _ => {}
            }
        }
    }
}

/// Ce que voit le guetteur, une fois par seconde.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub now: Now,
    /// Programmes ouverts, en minuscules. `None` : pas relu cette fois-ci.
    pub apps: Option<Vec<String>>,
    pub devices: Vec<String>,
    pub locked: bool,
    pub idle: f32,
}

/// Se souvient de l'instant d'avant, pour repérer ce qui change.
#[derive(Default)]
pub struct Watcher {
    last: Option<Look>,
}

impl Watcher {
    /// Numéros des routines à lancer.
    pub fn step(&mut self, list: &[Routine], mut now: Look) -> Vec<usize> {
        let Some(old) = self.last.take() else {
            // Au démarrage, ce qui est déjà ouvert ou branché ne compte pas comme un évènement.
            let v = list.iter().enumerate().filter(|(_, r)| r.on && r.when == When::Demarre).map(|x| x.0).collect();
            self.last = Some(now);
            return v;
        };
        let before = old.apps.clone().unwrap_or_default();
        let apps = now.apps.get_or_insert_with(|| before.clone()).clone();
        // Première lecture des programmes : ceux-là étaient déjà ouverts.
        let known = old.apps.is_some();
        let has = |l: &[String], x: &str| !x.is_empty() && l.iter().any(|a| a == x);
        let minute = (now.now.hour, now.now.minute) != (old.now.hour, old.now.minute);
        let hit = |w: &When| match w {
            When::Ouvre { app } => known && has(&apps, app) && !has(&before, app),
            When::Ferme { app } => known && !has(&apps, app) && has(&before, app),
            When::Heure { heure, minute: m, jours } => minute && (now.now.hour, now.now.minute) == (*heure, *m) && jours >> now.now.weekday.min(6) & 1 == 1,
            When::Branche { appareil, .. } => has(&now.devices, appareil) && !has(&old.devices, appareil),
            When::Debranche { appareil, .. } => !has(&now.devices, appareil) && has(&old.devices, appareil),
            When::Verrouille => now.locked && !old.locked,
            When::Deverrouille => !now.locked && old.locked,
            When::Absent { minutes } => now.idle >= *minutes as f32 * 60.0 && old.idle < *minutes as f32 * 60.0,
            When::Retour => old.idle >= 60.0 && now.idle < old.idle,
            When::Demarre => false,
        };
        let v = list.iter().enumerate().filter(|(_, r)| r.on && hit(&r.when)).map(|x| x.0).collect();
        self.last = Some(now);
        v
    }
}

/// Les programmes ne sont relus que si une routine en a besoin.
pub fn wants_apps(list: &[Routine]) -> bool {
    list.iter().any(|r| r.on && matches!(r.when, When::Ouvre { .. } | When::Ferme { .. }))
}

/// Applique une action. Ce qui touche au son ou aux programmes part hors du verrou.
fn apply(s: &mut State, t: &Then) -> Option<Later> {
    let cur = s.current();
    match t {
        Then::Profil { nom } => match s.cfg.profiles.iter().position(|p| p.name == *nom) {
            Some(i) => {
                s.cfg.active = i;
                s.auto_profile = None;
            }
            None => s.note(format!("Routine : le profil « {nom} » n'existe plus")),
        },
        Then::Ambiance { lumiere, .. } => {
            s.cfg.profiles[cur].lighting = lumiere.clone();
            s.lights_on = true;
        }
        Then::Lumieres { allumees } => s.lights_on = *allumees,
        Then::Luminosite { niveau } => s.cfg.profiles[cur].brightness = *niveau as f32 / 100.0,
        Then::Minuteur { minutes } => s.timer = Some(Timer::start(*minutes)),
        Then::Sortie { nom } => return Some(Later::Sound(Cmd::Output(nom.clone()))),
        Then::Volume { niveau } => return Some(Later::Sound(Cmd::Master(*niveau as f32 / 100.0))),
        Then::Micro { coupe } => return Some(Later::Sound(Cmd::Mic(*coupe))),
        Then::Ouvrir { chemin } => return Some(Later::Open(chemin.clone())),
        Then::Ecran { niveau } => crate::ecran::post(crate::ecran::Cmd::Level(*niveau)),
        Then::Entree { ecran, entree } => crate::ecran::post(crate::ecran::Cmd::Input(ecran.clone(), *entree)),
    }
    None
}

enum Later {
    Sound(Cmd),
    Open(String),
}

/// Exécute une routine en entier, dans l'ordre.
pub fn run(shared: &Shared, r: &Routine) {
    let later: Vec<Later> = {
        let mut s = shared.lock();
        s.note(format!("Routine. {}", r.text()));
        let l = r.then.iter().filter(|t| t.ready()).filter_map(|t| apply(&mut s, t)).collect();
        s.touch();
        l
    };
    for l in later {
        match l {
            Later::Sound(c) => media::post(c),
            Later::Open(p) => {
                if let Err(e) = platform::launch(p.trim()) {
                    shared.lock().note(format!("Routine : {p} ne s'ouvre pas ({e})"));
                }
            }
        }
    }
}

/// Fil du guetteur.
pub fn watch(shared: Shared) {
    use std::sync::atomic::Ordering::Relaxed;
    let mut w = Watcher::default();
    let mut tick = 0u32;
    while !shared.flags.quit.load(Relaxed) {
        let (list, devices, locked, ready) = {
            let s = shared.lock();
            let d = s.devices.iter().map(|d| crate::drivers::base(&d.desc.key).to_string()).chain(s.pending.iter().map(|p| p.key.clone())).collect();
            (s.cfg.routines.clone(), d, s.away.locked, !s.scanning && (tick > 5 || !s.devices.is_empty()))
        };
        // Pendant une recherche, un appareil disparaît un instant sans être débranché.
        if ready {
            let apps = (wants_apps(&list) && tick % 2 == 0).then(platform::processes);
            let look = Look { now: platform::now(), apps, devices, locked, idle: platform::idle_seconds() };
            for i in w.step(&list, look) {
                run(&shared, &list[i]);
            }
        }
        tick = tick.wrapping_add(1);
        for _ in 0..5 {
            if shared.flags.quit.load(Relaxed) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn r(when: When) -> Routine {
        Routine { on: true, when, then: vec![] }
    }
    fn at(weekday: u32, hour: u32, minute: u32) -> Look {
        Look { now: Now { weekday, hour, minute, ..Default::default() }, apps: Some(vec!["steam.exe".into()]), ..Default::default() }
    }

    #[test]
    fn chaque_evenement_une_seule_fois() {
        let list = vec![
            r(When::Ouvre { app: "discord.exe".into() }),
            r(When::Ferme { app: "discord.exe".into() }),
            r(When::Heure { heure: 22, minute: 0, jours: 0x3E }),
            r(When::Branche { appareil: "1038:12aa".into(), nom: "Arctis 5".into() }),
            r(When::Debranche { appareil: "1038:12aa".into(), nom: "Arctis 5".into() }),
            r(When::Verrouille),
            r(When::Deverrouille),
            r(When::Absent { minutes: 5 }),
            r(When::Retour),
            r(When::Demarre),
            r(When::Ouvre { app: "steam.exe".into() }),
        ];
        let mut w = Watcher::default();
        let base = at(1, 21, 59);
        assert_eq!(w.step(&list, base.clone()), [9], "au démarrage, Steam déjà ouvert ne compte pas");
        assert!(w.step(&list, base.clone()).is_empty());
        let mut l = base.clone();
        l.apps = Some(vec!["steam.exe".into(), "discord.exe".into()]);
        assert_eq!(w.step(&list, l.clone()), [0]);
        // Programmes non relus : rien ne s'ouvre ni ne se ferme.
        assert!(w.step(&list, Look { apps: None, ..l.clone() }).is_empty());
        assert_eq!(w.step(&list, base.clone()), [1]);
        l = at(1, 22, 0);
        assert_eq!(w.step(&list, l.clone()), [2]);
        assert!(w.step(&list, l.clone()).is_empty(), "une fois par minute");
        w.step(&list, at(6, 21, 59));
        assert!(w.step(&list, at(6, 22, 0)).is_empty(), "pas le samedi");
        l = at(6, 22, 0);
        l.devices = vec!["1038:12aa".into()];
        assert_eq!(w.step(&list, l.clone()), [3]);
        l.locked = true;
        assert_eq!(w.step(&list, l.clone()), [5]);
        (l.locked, l.idle) = (false, 299.0);
        assert_eq!(w.step(&list, l.clone()), [6]);
        l.idle = 300.0;
        assert_eq!(w.step(&list, l.clone()), [7]);
        l.idle = 0.0;
        assert_eq!(w.step(&list, l.clone()), [8]);
        l.devices.clear();
        assert_eq!(w.step(&list, l), [4]);
        let mut off = list.clone();
        off.iter_mut().for_each(|r| r.on = false);
        assert!(Watcher::default().step(&off, base).is_empty() && !wants_apps(&off) && wants_apps(&list));
    }

    #[test]
    fn actions_et_enregistrement() {
        let shared = Shared::new(Config::default());
        let l = crate::ambiances::ALL[4].lighting();
        let x = Routine {
            on: true,
            when: When::Heure { heure: 22, minute: 5, jours: ALL_DAYS },
            then: vec![Then::Profil { nom: "Jeu".into() }, Then::Ambiance { nom: "Feu de camp".into(), lumiere: l.clone() }, Then::Luminosite { niveau: 30 }, Then::Profil { nom: "Disparu".into() }, Then::Minuteur { minutes: 10 }, Then::Ouvrir { chemin: " ".into() }],
        };
        assert_eq!(x.text(), "À 22 h 05 : profil Jeu, puis ambiance Feu de camp, puis lumières à 30 %, puis profil Disparu, puis minuteur de 10 min, puis ouvrir  ");
        run(&shared, &x);
        {
            let s = shared.lock();
            assert_eq!((s.current(), &s.cfg.profiles[2].lighting, s.cfg.profiles[2].brightness, s.timer.is_some()), (2, &l, 0.3, true));
            assert!(s.log.iter().any(|l| l.contains("n'existe plus")));
        }
        // Aller et retour dans le fichier de réglages, avec toutes les formes.
        let mut c = Config::default();
        c.routines = vec![x, r(When::Verrouille), Routine { on: false, when: When::Ouvre { app: "Discord.EXE ".into() }, then: vec![Then::Sortie { nom: "Casque".into() }, Then::Volume { niveau: 400 }, Then::Micro { coupe: true }, Then::Lumieres { allumees: false }] }];
        let t = toml::to_string_pretty(&c).unwrap();
        let d = Config::parse(&t).unwrap();
        assert_eq!(d.routines[0], c.routines[0]);
        assert_eq!(d.routines[2].when, When::Ouvre { app: "discord.exe".into() });
        assert_eq!(d.routines[2].then[1], Then::Volume { niveau: 100 });
        assert_eq!(When::Heure { heure: 7, minute: 0, jours: 0x3E }.text(), "À 7 h 00, en semaine");
    }
}
