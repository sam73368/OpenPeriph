//! L'état partagé entre l'interface et les fils de travail.

use crate::color::Rgb;
use crate::config::Config;
use crate::device::{DeviceDesc, Onboard, ScreenBits};
use crate::oled::NowPlaying;
use crate::drivers::{HidLine, Pending};
use crate::effects::Inputs;
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
pub struct DevView {
    pub desc: DeviceDesc,
    pub frame: Vec<Rgb>,
    pub error: Option<String>,
    /// Profil lu dans la souris, ou la raison de l'échec.
    pub onboard: Option<Result<Onboard, String>>,
    pub busy: bool,
    /// Temps que met l'appareil à recevoir une image, en millisecondes.
    pub write_ms: f32,
    /// Santé de la liaison, telle que la voit le pilote.
    pub health: Option<String>,
    pub trace: Option<String>,
    /// Le noir est bien parti vers l'appareil.
    pub dark: bool,
}

/// Durée de la lumière pendant un essai : deux secondes par couleur.
pub const TRIAL: std::time::Duration = std::time::Duration::from_secs(6);

/// Ce que fait le PC, quand il ne sert pas.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Away {
    pub asleep: bool,
    pub locked: bool,
    pub ending: bool,
}

/// Réglage guidé du casque : chaque façon est montrée jusqu'à ce que l'utilisateur réponde.
#[derive(Debug, Clone, PartialEq)]
pub struct Tuning {
    pub key: String,
    /// Première partie : l'extinction. Seconde : les deux oreilles ensemble.
    pub sync: bool,
    pub way: usize,
    pub since: std::time::Instant,
    /// Façon d'éteindre déjà choisie.
    pub off: crate::device::Off,
}

impl Tuning {
    pub const OFF: [crate::device::Off; 3] = [crate::device::Off::Normal, crate::device::Off::Lent, crate::device::Off::Lueur];
    /// Une oreille à la fois ou non, et pause entre les messages.
    pub const SYNC: [(bool, u8); 4] = [(false, 0), (false, 4), (true, 0), (true, 8)];

    pub fn new(key: &str) -> Self {
        Self { key: key.into(), sync: false, way: 0, since: std::time::Instant::now(), off: Default::default() }
    }
    pub fn ways(&self) -> usize {
        if self.sync { Self::SYNC.len() } else { Self::OFF.len() }
    }
    pub fn tune(&self) -> crate::device::Tune {
        if self.sync {
            let (split, gap) = Self::SYNC[self.way.min(3)];
            crate::device::Tune { split, gap, off: self.off }
        } else {
            crate::device::Tune { off: Self::OFF[self.way.min(2)], ..Default::default() }
        }
    }
    /// Couleur du moment. Extinction : deux secondes allumé, quatre éteint. Synchro : rouge, puis bleu.
    pub fn color(&self) -> Rgb {
        let t = self.since.elapsed().as_secs_f32();
        match self.sync {
            false if t % 6.0 < 2.0 => Rgb::new(255, 120, 40),
            false => Rgb::BLACK,
            true if t % 2.4 < 1.2 => Rgb::new(255, 0, 0),
            true => Rgb::new(0, 0, 255),
        }
    }
}

/// Les couleurs pures de l'essai. Une bande dont les couleurs sont inversées se voit tout de suite.
pub const TRIAL_COLORS: [(Rgb, &str); 3] = [(Rgb { r: 255, g: 0, b: 0 }, "rouge"), (Rgb { r: 0, g: 255, b: 0 }, "vert"), (Rgb { r: 0, g: 0, b: 255 }, "bleu")];

/// Essai guidé d'un appareil : rouge, vert, bleu, puis une question.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trial {
    pub key: String,
    pub name: String,
    /// Fin de la lumière ; `None` : l'essai est terminé, on attend la réponse.
    pub until: Option<std::time::Instant>,
    /// Problème rencontré pendant l'essai.
    pub error: Option<String>,
    /// L'appareil ouvert n'a aucune lumière.
    pub dark: bool,
    /// Images envoyées et acceptées, et images refusées.
    pub sent: u32,
    pub refused: u32,
}

impl Trial {
    /// Numéro de la couleur demandée en ce moment.
    pub fn step(&self) -> usize {
        let left = self.until.map_or(0.0, |u| u.saturating_duration_since(std::time::Instant::now()).as_secs_f32());
        (((TRIAL.as_secs_f32() - left) / 2.0).max(0.0) as usize).min(2)
    }
}

/// Vague de lumière partie d'un point du bureau (0..1), visible sur les vrais appareils.
#[derive(Debug, Clone, Copy)]
pub struct Ripple {
    pub x: f32,
    pub y: f32,
    pub at: std::time::Instant,
}

impl Ripple {
    pub const LIFE: f32 = 1.5;

    /// Force de la vague (0..1) à un endroit, `age` secondes après le clic.
    pub fn force(age: f32, dx: f32, dy: f32) -> f32 {
        if !(0.0..Self::LIFE).contains(&age) {
            return 0.0;
        }
        // Le bureau est deux fois plus large que haut.
        let d = (dx * dx * 4.0 + dy * dy).sqrt();
        let ring = (d - age * 1.7) / 0.16;
        (-ring * ring).exp() * (1.0 - age / Self::LIFE)
    }
}

/// Dernier essai d'un appareil qui n'a pas été accepté.
#[derive(Debug, Clone, PartialEq)]
pub struct Tried {
    pub answer: String,
    pub sent: u32,
    pub refused: u32,
    pub error: Option<String>,
}

/// Travail ponctuel demandé à un appareil.
#[derive(Clone)]
pub enum Job {
    ReadOnboard,
    WriteOnboard(Box<Onboard>),
    /// Relire la sensibilité, qu'un bouton de la souris a pu changer.
    Look,
    /// Enregistrer les paliers de DPI dans la souris.
    Levels(Vec<u16>),
    /// Enregistrer le comportement des témoins de DPI.
    KeepSide(u8),
}

#[derive(Debug, Clone, Default)]
pub struct Gpu {
    pub name: String,
    pub temp: f32,
    pub usage: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub fan: Option<u32>,
    pub watts: Option<f32>,
    pub clock: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_name: String,
    pub ram_used: u64,
    pub ram_total: u64,
    pub gpu: Option<Gpu>,
    pub self_ram: u64,
    pub net: (f32, f32),
    pub net_hist: VecDeque<f32>,
    pub disks: Vec<crate::platform::Disk>,
    pub uptime: u64,
    pub cpu_hist: VecDeque<f32>,
    pub ram_hist: VecDeque<f32>,
    pub gpu_hist: VecDeque<f32>,
    pub temp_hist: VecDeque<f32>,
}

#[derive(Default)]
pub struct State {
    pub cfg: Config,
    /// Augmente à chaque modification des réglages : déclenche l'enregistrement.
    pub cfg_rev: u64,
    pub devices: Vec<DevView>,
    pub hid: Vec<HidLine>,
    /// Cartes graphiques NVIDIA vues par le pilote, avec ou sans lumières connues.
    pub cards: Vec<crate::drivers::gpu::Card>,
    /// Fabricant et modèle de la carte mère.
    pub board: (String, String),
    /// Reconnus, mais pas encore essayés : OpenPeriph ne leur envoie rien.
    pub pending: Vec<Pending>,
    pub trial: Option<Trial>,
    pub tried: std::collections::BTreeMap<String, Tried>,
    pub scanning: bool,
    pub log: VecDeque<String>,
    /// Logiciels ouverts qui commandent les mêmes appareils (indices dans `conflits::APPS`).
    pub conflicts: Vec<usize>,
    pub closing: Option<crate::conflits::Closing>,
    /// Profil imposé par l'application au premier plan.
    pub auto_profile: Option<usize>,
    pub foreground: Option<String>,
    pub stats: Stats,
    pub inputs: Inputs,
    pub audio_error: Option<String>,
    pub lights_on: bool,
    pub idle: bool,
    pub away: Away,
    pub tuning: Option<Tuning>,
    /// Réponses données pendant le dernier réglage du casque, pour le diagnostic.
    pub tuned: Vec<String>,
    pub demo: bool,
    pub night: bool,
    pub caps: bool,
    pub mic_muted: bool,
    pub playing: Option<NowPlaying>,
    pub oled_image: Option<ScreenBits>,
    /// Ce que montre l'écran du clavier en ce moment.
    pub oled_frame: Option<ScreenBits>,
    pub jobs: Vec<(String, Job)>,
    /// Raccourcis refusés par Windows (déjà pris par un autre programme).
    pub bad_hotkeys: Vec<usize>,
    pub want_rescan: bool,
    /// Recherche de lumières connectées : en cours, trouvées, message à afficher.
    pub net_busy: bool,
    /// Appareils du PC et leurs pilotes.
    pub hub: crate::pilotes::Hub,
    pub net_found: Vec<crate::drivers::reseau::Connected>,
    pub net_msg: Option<(bool, String)>,
    /// Vagues lancées en cliquant sur le bureau.
    pub ripples: Vec<Ripple>,
    /// Alertes affichées en ce moment.
    pub alerts: Vec<crate::alerts::Active>,
    pub timer: Option<crate::alerts::Timer>,
    /// Partie en cours, telle que le jeu la raconte.
    pub live: Option<crate::jeux::Live>,
    pub games: crate::jeux::Status,
    pub remote: crate::telecommande::Status,
    pub health: crate::sante::Health,
    pub screens: crate::ecran::Screens,
    pub usb: crate::usb::Usb,
    pub clean: crate::menage::Clean,
    pub review: crate::bilan::Review,
    /// Dernier texte copié de l'écran, ou pourquoi il manque.
    pub read_text: Option<Result<String, String>>,
    pub soft: crate::logiciels::Soft,
    /// Couleurs tirées de la pochette ou du fond d'écran, et leur numéro.
    pub palette: Option<(u32, Vec<Rgb>)>,
    /// Partie simulée en cours.
    pub games_show: bool,
    pub update: crate::update::Status,
    /// Touches relevées pour choisir ou enregistrer : code, enfoncée, millisecondes depuis la précédente.
    pub capture: bool,
    pub captured: Vec<(u16, bool, u32)>,
    pub captured_at: Option<std::time::Instant>,
    /// La page des touches est affichée : elle montre les touches enfoncées.
    pub keys_watch: bool,
    /// Testeur en marche : les touches s'affichent et ne déclenchent rien.
    pub keys_test: bool,
    /// Touches enfoncées dans OpenPeriph : code, et place sur le clavier.
    pub keys_down: Vec<(u16, u8)>,
    pub last_key: Option<u16>,
    pub probe: crate::sonde::Probe,
    /// Commandes que Windows refuse d'enregistrer : l'écoute du clavier prend le relais.
    pub refused: Vec<(u32, u32)>,
    /// Un jeu ou un programme en plein écran est au premier plan.
    pub in_game: bool,
    /// Fichiers de pilotes de l'utilisateur.
    pub files: Vec<crate::drivers::fichier::FileInfo>,
    /// Dernière recherche lancée toute seule après une panne.
    pub auto_scan: Option<std::time::Instant>,
    /// L'interface est visible : les capteurs et les aperçus sont utiles.
    pub visible: bool,
    /// Une manette PS5 est là, mais un autre logiciel la garde pour lui.
    pub pad_souci: Option<crate::manette::Souci>,
    /// HidHide vient d'accepter OpenPeriph, mais seulement à son prochain démarrage.
    pub pad_relance: bool,
    /// Jeu en cours, pour les réglages de la manette : nom du programme.
    pub pad_jeu: Option<String>,
    /// Jeu dont la page Manette montre les réglages. Rien : tous les jeux.
    pub pad_portee: Option<String>,
}

impl State {
    /// Une touche bouge dans la fenêtre d'OpenPeriph. La même nouvelle peut arriver par deux chemins.
    pub fn key_seen(&mut self, code: u16, place: u8, down: bool) {
        self.keys_down.retain(|k| k.0 != code);
        if down {
            self.keys_down.push((code, place));
            self.last_key = Some(code);
        }
        if !self.capture {
            return;
        }
        // Ni répétition automatique, ni deuxième annonce du même geste.
        let last = self.captured.iter().rev().find(|c| c.0 == code).map(|c| c.1);
        if last == Some(down) || self.captured.len() >= crate::macros::MAX_STEPS {
            return;
        }
        let ms = self.captured_at.filter(|_| !self.captured.is_empty()).map_or(0, |t| t.elapsed().as_millis() as u32);
        self.captured_at = Some(std::time::Instant::now());
        self.captured.push((code, down, ms));
    }

    pub fn new(cfg: Config) -> Self {
        Self { cfg, lights_on: true, want_rescan: true, visible: true, ..Default::default() }
    }
    pub fn note(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.log.back().is_some_and(|l| l.ends_with(&msg)) {
            return;
        }
        self.log.push_back(format!("{}  {msg}", crate::platform::clock()));
        if self.log.len() > 200 {
            self.log.pop_front();
        }
    }
    /// Le PC s'arrête, dort ou est verrouillé, et l'utilisateur veut le noir dans ce cas.
    pub fn gone(&self) -> bool {
        let (a, c) = (self.away, &self.cfg.settings);
        a.ending && c.dark_end || a.asleep && c.dark_sleep || a.locked && c.dark_lock
    }
    /// Tous les appareils ont reçu le noir.
    pub fn all_dark(&self) -> bool {
        self.devices.iter().all(|d| d.desc.leds.is_empty() || d.dark || d.error.is_some())
    }
    /// Profil réellement appliqué en ce moment.
    pub fn current(&self) -> usize {
        self.auto_profile.unwrap_or(self.cfg.active).min(self.cfg.profiles.len().saturating_sub(1))
    }
    /// Démarre un minuteur, et garde de quoi annoncer sa fin.
    pub fn start_timer(&mut self, minutes: u32) {
        use crate::alerts::{Alert, Timer, When};
        self.timer = Some(Timer::start(minutes));
        if !self.cfg.alerts.iter().any(|a| a.on && a.when == When::Minuteur) {
            self.cfg.alerts.push(Alert::new(When::Minuteur));
            self.touch();
        }
    }
    pub fn touch(&mut self) {
        self.cfg_rev += 1;
    }
}

#[derive(Default)]
pub struct Flags {
    pub audio: AtomicBool,
    pub screen: AtomicBool,
    pub music: AtomicBool,
    pub quit: AtomicBool,
}

#[derive(Clone)]
pub struct Shared {
    state: Arc<Mutex<State>>,
    pub flags: Arc<Flags>,
}

impl Shared {
    pub fn new(cfg: Config) -> Self {
        Self { state: Arc::new(Mutex::new(State::new(cfg))), flags: Default::default() }
    }
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}
