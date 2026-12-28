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
}

/// Essai guidé d'un appareil : quelques secondes de lumière orange, puis une question.
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub key: String,
    pub name: String,
    /// Fin de la lumière ; `None` : l'essai est terminé, on attend la réponse.
    pub until: Option<std::time::Instant>,
    /// Problème rencontré pendant l'essai.
    pub error: Option<String>,
    /// L'appareil ouvert n'a aucune lumière.
    pub dark: bool,
}

/// Couleur de l'essai. Rouge et bleu inversés donneraient du bleu : on le verrait tout de suite.
pub const TRIAL_COLOR: Rgb = Rgb { r: 255, g: 80, b: 0 };

/// Travail ponctuel demandé à un appareil.
#[derive(Clone)]
pub enum Job {
    ReadOnboard,
    WriteOnboard(Box<Onboard>),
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
    /// Reconnus, mais pas encore essayés : OpenPeriph ne leur envoie rien.
    pub pending: Vec<Pending>,
    pub trial: Option<Trial>,
    pub scanning: bool,
    pub log: VecDeque<String>,
    pub conflicts: Vec<String>,
    /// Profil imposé par l'application au premier plan.
    pub auto_profile: Option<usize>,
    pub foreground: Option<String>,
    pub stats: Stats,
    pub inputs: Inputs,
    pub audio_error: Option<String>,
    pub lights_on: bool,
    pub idle: bool,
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
    pub net_found: Vec<crate::drivers::reseau::Connected>,
    pub net_msg: Option<(bool, String)>,
    /// Alertes affichées en ce moment.
    pub alerts: Vec<crate::alerts::Active>,
    pub timer: Option<crate::alerts::Timer>,
    pub update: crate::update::Status,
    /// Touches relevées pour choisir ou enregistrer : code, enfoncée, millisecondes depuis la précédente.
    pub capture: bool,
    pub captured: Vec<(u16, bool, u32)>,
    /// Un jeu ou un programme en plein écran est au premier plan.
    pub in_game: bool,
    /// Fichiers de pilotes de l'utilisateur.
    pub files: Vec<crate::drivers::fichier::FileInfo>,
    /// Dernière recherche lancée toute seule après une panne.
    pub auto_scan: Option<std::time::Instant>,
    /// L'interface est visible : les capteurs et les aperçus sont utiles.
    pub visible: bool,
}

impl State {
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
    /// Profil réellement appliqué en ce moment.
    pub fn current(&self) -> usize {
        self.auto_profile.unwrap_or(self.cfg.active).min(self.cfg.profiles.len().saturating_sub(1))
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
