//! Réglages et profils, enregistrés dans un fichier TOML lisible.

use crate::color::Rgb;
use crate::effects::Lighting;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Painted {
    pub led: usize,
    pub color: Rgb,
}

/// Les lumières d'un appareil : avec le reste du bureau, à lui, ou éteintes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    #[default]
    Desk,
    Own,
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceCfg {
    pub follow: Follow,
    /// Luminosité propre à l'appareil, en plus de celle du profil.
    pub level: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<u16>,
    /// Paliers du bouton de DPI. Vide : ceux de la souris.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<u16>,
    /// Bouton choisi pour passer au palier suivant, en plus de ceux de la souris.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_button: Option<u8>,
    pub side: crate::device::Side,
    pub lighting: Lighting,
    /// Touches peintes par-dessus l'effet.
    pub painted: Vec<Painted>,
    /// Casque : la même couleur des deux côtés.
    pub pair: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// Jeux et applications qui activent ce profil (ex. « cs2.exe »).
    pub apps: Vec<String>,
    /// Tous les appareils partagent `lighting`, comme un seul grand tableau.
    pub sync: bool,
    pub brightness: f32,
    pub lighting: Lighting,
    pub devices: BTreeMap<String, DeviceCfg>,
    /// Égaliseur intégré du casque.
    pub sound: crate::device::Sound,
    /// Avant la 1.23 : passe aux jeux du profil à la lecture.
    #[serde(skip_serializing)]
    pub pad: Option<Box<crate::manette::Reglages>>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "Principal".into(),
            apps: vec![],
            sync: true,
            brightness: 1.0,
            lighting: Lighting::default(),
            devices: BTreeMap::new(),
            sound: Default::default(),
            pad: None,
        }
    }
}

impl Default for DeviceCfg {
    fn default() -> Self {
        Self { follow: Follow::Desk, level: 1.0, dpi: None, rate: None, steps: vec![], step_button: None, side: Default::default(), lighting: Lighting::default(), painted: vec![], pair: true }
    }
}

impl Profile {
    /// L'appareil a-t-il son propre éclairage ?
    pub fn own(&self, key: &str) -> bool {
        !self.sync || self.devices.get(key).is_some_and(|d| d.follow == Follow::Own)
    }

    /// Luminosité de cet appareil, en comptant celle du profil.
    pub fn level_of(&self, key: &str) -> f32 {
        self.brightness * self.devices.get(key).map_or(1.0, |d| if d.follow == Follow::Off { 0.0 } else { d.level })
    }

    pub fn device(&mut self, key: &str) -> &mut DeviceCfg {
        self.devices.entry(key.to_string()).or_default()
    }

    pub fn lighting_for(&self, key: &str) -> Lighting {
        if !self.own(key) {
            self.lighting.clone()
        } else {
            self.devices.get(key).map(|d| d.lighting.clone()).unwrap_or_default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub autostart: bool,
    pub start_hidden: bool,
    pub close_to_tray: bool,
    /// Éteindre après ce nombre de minutes sans activité (0 = jamais).
    pub idle_minutes: u32,
    pub fps: u32,
    pub auto_profiles: bool,
    pub iso_keyboard: bool,
    pub restore_cameras: bool,
    pub warn_conflicts: bool,
    /// La fenêtre prend la couleur des lumières.
    pub live_accent: bool,
    /// Montrer les modèles en photo quand le paquet de photos est là.
    pub photos: bool,
    /// Menu réduit aux icônes.
    pub rail: bool,
    /// Taille de la fenêtre (largeur, hauteur), et si elle remplissait l'écran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<(f32, f32, bool)>,
    /// Fermer ces logiciels tout seul au démarrage d'OpenPeriph.
    pub close_conflicts: bool,
    pub host_mode: bool,
    /// Façon de parler au casque, trouvée avec le réglage guidé.
    pub headset: crate::device::Tune,
    /// Réglage de la 1.12, repris dans `headset`.
    #[serde(skip_serializing)]
    pub headset_split: bool,
    /// Éteindre les lumières quand le PC s'arrête, s'endort ou se verrouille.
    pub dark_end: bool,
    pub dark_sleep: bool,
    pub dark_lock: bool,
    pub motherboard: bool,
    pub gpu: bool,
    pub night: bool,
    pub night_from: u32,
    pub night_to: u32,
    pub night_level: f32,
    /// Voyants dessinés par-dessus l'éclairage du clavier.
    pub show_caps: bool,
    pub caps_color: Rgb,
    pub show_mic: bool,
    pub mic_color: Rgb,
    /// Garder les macros et touches reprogrammées dans les jeux.
    pub macros_in_game: bool,
    /// Demander une fois par jour à GitHub s'il existe une nouvelle version.
    pub check_updates: bool,
    /// Dépôt GitHub (« nom/openperiph ») quand la version n'en connaît pas.
    pub repo: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autostart: false,
            start_hidden: true,
            close_to_tray: true,
            idle_minutes: 15,
            fps: 30,
            auto_profiles: true,
            iso_keyboard: false,
            restore_cameras: true,
            warn_conflicts: true,
            live_accent: true,
            photos: true,
            rail: false,
            window: None,
            close_conflicts: false,
            host_mode: false,
            headset: Default::default(),
            headset_split: false,
            dark_end: true,
            dark_sleep: true,
            dark_lock: true,
            motherboard: true,
            gpu: true,
            night: false,
            night_from: 22,
            night_to: 7,
            night_level: 0.3,
            show_caps: false,
            caps_color: Rgb::WHITE,
            show_mic: false,
            mic_color: Rgb::new(255, 20, 40),
            macros_in_game: false,
            check_updates: true,
            repo: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OledPage {
    Horloge,
    Systeme,
    Morceau,
    Spectre,
    Profil,
    Texte,
    Image,
}

impl OledPage {
    pub const ALL: [(OledPage, &'static str); 7] = [
        (OledPage::Horloge, "Horloge"),
        (OledPage::Systeme, "État du PC"),
        (OledPage::Morceau, "Musique en cours"),
        (OledPage::Spectre, "Spectre"),
        (OledPage::Profil, "Profil"),
        (OledPage::Texte, "Texte"),
        (OledPage::Image, "Image"),
    ];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Oled {
    pub on: bool,
    pub pages: Vec<OledPage>,
    pub seconds: u32,
    pub text: String,
}

impl Default for Oled {
    fn default() -> Self {
        Self { on: true, pages: vec![OledPage::Horloge, OledPage::Systeme], seconds: 8, text: "Bonjour !".into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotAction {
    Lumieres,
    ProfilSuivant,
    PlusLumineux,
    MoinsLumineux,
    DpiSuivant,
    MicroCoupe,
    SortieSuivante,
    Ouvrir,
    Minuteur,
    EcranPlus,
    EcranMoins,
    EntreeEcran,
    LireEcran,
}

impl HotAction {
    pub const ALL: [(HotAction, &'static str); 13] = [
        (HotAction::Lumieres, "Allumer ou éteindre les lumières"),
        (HotAction::ProfilSuivant, "Profil suivant"),
        (HotAction::PlusLumineux, "Plus lumineux"),
        (HotAction::MoinsLumineux, "Moins lumineux"),
        (HotAction::DpiSuivant, "Palier de DPI suivant"),
        (HotAction::MicroCoupe, "Couper ou réactiver le micro"),
        (HotAction::SortieSuivante, "Sortie audio suivante"),
        (HotAction::Minuteur, "Démarrer ou arrêter le minuteur"),
        (HotAction::LireEcran, "Copier du texte à l'écran"),
        (HotAction::EcranPlus, "Écran plus lumineux"),
        (HotAction::EcranMoins, "Écran moins lumineux"),
        (HotAction::EntreeEcran, "Écran : entrée vidéo suivante"),
        (HotAction::Ouvrir, "Ouvrir OpenPeriph"),
    ];
}

/// Raccourci actif partout dans Windows. `mods` : Alt = 1, Ctrl = 2, Maj = 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub action: HotAction,
    pub mods: u32,
    pub vk: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CamValue {
    pub value: i32,
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub active: usize,
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    /// Webcam → réglage → valeur.
    pub cameras: BTreeMap<String, BTreeMap<String, CamValue>>,
    pub oled: Oled,
    pub hotkeys: Vec<Hotkey>,
    /// Appareils (« vid:pid ») que l'utilisateur a essayés puis acceptés. Les autres ne reçoivent rien.
    pub approved: Vec<String>,
    /// Appareils dont les couleurs sont mélangées : quelle couleur envoyer à chaque place.
    pub color_order: BTreeMap<String, [u8; 3]>,
    /// L'égaliseur du casque a déjà été essayé à bas volume.
    pub sound_tried: bool,
    /// Lumières du réseau ajoutées par l'utilisateur.
    pub connected: Vec<crate::drivers::reseau::Connected>,
    pub alerts: Vec<crate::alerts::Alert>,
    pub games: crate::jeux::Games,
    pub remote: crate::telecommande::Remote,
    pub health: crate::sante::Kept,
    /// Application → nom de sa sortie audio.
    pub app_outputs: BTreeMap<String, String>,
    pub routines: Vec<crate::routines::Routine>,
    /// D'où viennent les couleurs du bureau.
    pub colors_from: crate::palette::From,
    /// Dernière durée choisie pour le minuteur, en minutes.
    pub timer: u32,
    pub macros: Vec<crate::macros::Macro>,
    /// Effets composés, gardés pour resservir dans n'importe quel profil.
    pub effects: Vec<SavedEffect>,
    /// Réglages de manette de tous les jeux qui n'ont pas les leurs.
    pub pad: Box<crate::manette::Reglages>,
    pub pad_jeux: Vec<crate::manette::jeux::Jeu>,
    /// Effets de gâchette gardés.
    pub pad_effets: Vec<crate::manette::Garde>,
    /// Écouter les mods faits pour DSX.
    pub dsx: bool,
    /// Nom Windows de la vraie manette, si HidHide la cache aux jeux.
    pub pad_cachee: String,
    /// Photos que l'utilisateur a prises de ses appareils.
    pub photos: BTreeMap<String, crate::photos::Photo>,
}

/// Un effet et ses calques, à garder ou à partager.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedEffect {
    pub effect_name: String,
    pub lighting: Lighting,
}

fn file_name(name: &str, default: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    if n.trim().is_empty() { default.into() } else { n.trim().into() }
}

impl SavedEffect {
    pub fn export(&self) -> Result<PathBuf, String> {
        let dir = Config::dir().join("effets");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(format!("{}.toml", file_name(&self.effect_name, "Effet")));
        std::fs::write(&file, toml::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok(file)
    }
    pub fn import(text: &str) -> Result<Self, String> {
        let mut e: Self = toml::from_str(text).map_err(|_| "ce n'est pas un effet OpenPeriph".to_string())?;
        e.effect_name = e.effect_name.chars().take(28).collect();
        e.lighting.fix();
        Ok(e)
    }
}

impl Config {
    /// Réglages de manette en vigueur dans ce jeu, ou ceux de tous les jeux.
    pub fn pad(&self, jeu: Option<&str>) -> &crate::manette::Reglages {
        jeu.and_then(|e| self.pad_jeux.iter().find(|j| j.exe == e)).and_then(|j| j.reglages.as_deref()).unwrap_or(&self.pad)
    }

    /// Nom de profil libre : les macros et les routines s'y réfèrent, deux profils ne le partagent donc pas.
    pub fn free_name(&self, want: &str, skip: Option<usize>) -> String {
        let taken = |n: &str| self.profiles.iter().enumerate().any(|(i, p)| Some(i) != skip && p.name == n);
        let cut = |n: usize| want.trim().chars().take(n).collect::<String>().trim_end().to_string();
        let base = if want.trim().is_empty() { "Profil".into() } else { cut(28) };
        if !taken(&base) {
            return base;
        }
        (2..).map(|i| format!("{} {i}", if base == "Profil" { base.clone() } else { cut(24) })).find(|n| !taken(n)).unwrap_or(base)
    }

    /// Renomme un profil, et tout ce qui le désigne.
    pub fn rename_profile(&mut self, i: usize, old: &str) {
        let Some(p) = self.profiles.get(i) else { return };
        let want = if p.name.trim().is_empty() { old.to_string() } else { p.name.clone() };
        let new = self.free_name(&want, Some(i));
        self.profiles[i].name.clone_from(&new);
        self.macros.iter_mut().filter(|m| !old.is_empty() && m.profile == old).for_each(|m| m.profile.clone_from(&new));
        for t in self.routines.iter_mut().flat_map(|r| r.then.iter_mut()) {
            if let crate::routines::Then::Profil { nom } = t {
                if nom == old {
                    nom.clone_from(&new);
                }
            }
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self { active: 0, settings: Settings::default(), profiles: starter_profiles(), cameras: BTreeMap::new(), color_order: BTreeMap::new(), oled: Oled::default(), hotkeys: default_hotkeys(), approved: vec![], sound_tried: false, connected: vec![], alerts: vec![crate::alerts::Alert::new(crate::alerts::When::Minuteur)], games: Default::default(), remote: Default::default(), health: Default::default(), app_outputs: BTreeMap::new(), routines: vec![], colors_from: Default::default(), timer: 25, macros: vec![], effects: vec![], pad: Default::default(), pad_jeux: vec![], pad_effets: vec![], dsx: true, pad_cachee: String::new(), photos: BTreeMap::new() }
    }
}

fn default_hotkeys() -> Vec<Hotkey> {
    // Ctrl + Alt seuls valent AltGr sur un clavier français : on ajoute Maj.
    [(HotAction::Lumieres, 0x4C), (HotAction::ProfilSuivant, 0x50), (HotAction::PlusLumineux, 0x26), (HotAction::MoinsLumineux, 0x28), (HotAction::MicroCoupe, 0x4D), (HotAction::LireEcran, 0x54)]
        .map(|(action, vk)| Hotkey { action, mods: 7, vk })
        .to_vec()
}

fn starter_profiles() -> Vec<Profile> {
    use crate::effects::Effect::*;
    let p = |name: &str, effect, colors: &[&str], speed, brightness| Profile {
        name: name.into(),
        brightness,
        lighting: Lighting {
            effect,
            colors: colors.iter().filter_map(|c| Rgb::parse(c)).collect(),
            speed,
            ..Default::default()
        },
        ..Default::default()
    };
    vec![
        p("Principal", ArcEnCiel, &["7A3CFF", "00D1FF"], 0.45, 1.0),
        p("Concentration", Statique, &["FFB46B"], 0.4, 0.45),
        p("Jeu", Vague, &["FF1E3C", "FF7A00", "5A00FF"], 0.6, 1.0),
        p("Aurore", Aurore, &["00FFA3", "00B3FF", "8A2BFF"], 0.35, 0.8),
    ]
}

impl Profile {
    /// Écrit le profil dans un fichier à partager.
    pub fn export(&self) -> Result<PathBuf, String> {
        let dir = Config::dir().join("profils");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(format!("{}.toml", file_name(&self.name, "Profil")));
        std::fs::write(&file, toml::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok(file)
    }

    pub fn import(text: &str) -> Result<Self, String> {
        let t: toml::Table = toml::from_str(text).map_err(|_| "ce n'est pas un profil OpenPeriph".to_string())?;
        if !t.contains_key("lighting") || !t.contains_key("name") {
            return Err("ce n'est pas un profil OpenPeriph".into());
        }
        let mut p: Profile = toml::from_str(text).map_err(|_| "ce profil est abîmé".to_string())?;
        p.name = p.name.chars().take(28).collect();
        // Un profil reçu ne doit pas s'activer tout seul ni changer les DPI de la souris.
        p.apps.clear();
        p.sound.on = false;
        // Ni faire taper des touches à la manette.
        p.pad = None;
        p.devices.values_mut().for_each(|d| {
            (d.dpi, d.rate, d.step_button) = (None, None, None);
            d.steps.clear();
        });
        let mut c = Config { profiles: vec![p], ..Default::default() };
        c.sanitize();
        Ok(c.profiles.remove(0))
    }
}

impl Settings {
    /// La nuit peut passer minuit (22 h à 7 h).
    pub fn is_night(&self, hour: u32) -> bool {
        self.night
            && if self.night_from <= self.night_to {
                (self.night_from..self.night_to).contains(&hour)
            } else {
                hour >= self.night_from || hour < self.night_to
            }
    }
}

impl Config {
    /// Remet les valeurs dans leurs limites (fichier modifié à la main, version antérieure).
    pub fn sanitize(&mut self) {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::default());
        }
        self.active = self.active.min(self.profiles.len() - 1);
        self.color_order.retain(|_, o| (0..3).all(|i| o.contains(&i)));
        for p in &mut self.profiles {
            let l = crate::drivers::arctis_eq::LIMIT;
            p.sound.bands.iter_mut().for_each(|b| *b = if b.is_finite() { b.clamp(-l, l) } else { 0.0 });
            p.sound.sidetone = p.sound.sidetone.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
        }
        self.alerts.iter_mut().for_each(crate::alerts::Alert::fix);
        self.macros.iter_mut().for_each(crate::macros::Macro::fix);
        self.health.fix();
        self.effects.iter_mut().for_each(|e| e.lighting.fix());
        self.routines.iter_mut().for_each(crate::routines::Routine::fix);
        self.photos.values_mut().for_each(crate::photos::Photo::fix);
        self.pad.fix();
        // Avant la 1.23, un profil pouvait avoir ses réglages de manette : ils passent à ses jeux.
        for p in &mut self.profiles {
            let Some(r) = p.pad.take() else { continue };
            for a in &p.apps {
                let exe = a.to_lowercase();
                if !self.pad_jeux.iter().any(|j| j.exe == exe) {
                    self.pad_jeux.push(crate::manette::jeux::Jeu { nom: exe.trim_end_matches(".exe").into(), exe, reglages: Some(r.clone()), ..Default::default() });
                }
            }
        }
        self.pad_jeux.retain(|j| !j.exe.is_empty());
        self.pad_jeux.truncate(300);
        self.pad_jeux.iter_mut().filter_map(|j| j.reglages.as_mut()).for_each(|r| r.fix());
        self.pad_effets.truncate(100);
        self.pad_effets.iter_mut().for_each(|e| e.effet.fix());
        self.timer = self.timer.clamp(1, 600);
        self.oled.seconds = self.oled.seconds.clamp(3, 120);
        let n = &mut self.settings;
        n.window = n.window.filter(|w| (300.0..20_000.0).contains(&w.0) && (200.0..20_000.0).contains(&w.1));
        (n.night_from, n.night_to) = (n.night_from.min(23), n.night_to.min(23));
        n.night_level = if n.night_level.is_finite() { n.night_level.clamp(0.0, 1.0) } else { 0.3 };
        self.settings.fps = self.settings.fps.clamp(10, 60);
        self.settings.headset.split |= std::mem::take(&mut self.settings.headset_split);
        self.settings.headset.gap = self.settings.headset.gap.min(20);
        for p in &mut self.profiles {
            p.brightness = if p.brightness.is_finite() { p.brightness.clamp(0.0, 1.0) } else { 1.0 };
            p.lighting.fix();
            // « Chaque appareil à part » (avant la 1.10) : le choix se fait maintenant appareil par appareil.
            let apart = !std::mem::replace(&mut p.sync, true);
            for d in p.devices.values_mut() {
                if apart {
                    d.follow = Follow::Own;
                }
                d.steps.retain(|v| (50..=50_000).contains(v));
                d.steps.sort_unstable();
                d.steps.dedup();
                d.steps.truncate(5);
                d.step_button = d.step_button.filter(|b| (2..16).contains(b));
                d.level = if d.level.is_finite() { d.level.clamp(0.0, 1.0) } else { 1.0 };
                d.lighting.fix();
            }
        }
    }

    pub fn dir() -> PathBuf {
        // Les tests ne touchent jamais aux vrais réglages ni aux copies de sécurité.
        if cfg!(test) {
            return std::env::temp_dir().join("OpenPeriph-tests");
        }
        Self::base().join("OpenPeriph")
    }

    fn base() -> PathBuf {
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        };
        base.unwrap_or_else(|| PathBuf::from("."))
    }

    /// L'application s'appelait Prisme jusqu'à la version 1.4 : reprend ses réglages,
    /// ses accords par appareil et ses copies de sécurité. L'ancien dossier reste intact.
    pub fn adopt_old() -> Option<String> {
        match adopt(&Self::base().join("Prisme"), &Self::dir()) {
            Ok(true) => Some("Réglages repris de Prisme".into()),
            Ok(false) => None,
            Err(e) => Some(format!("Les réglages de Prisme n'ont pas pu être repris : {e}")),
        }
    }

    fn path() -> PathBuf {
        Self::dir().join("reglages.toml")
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        c.sanitize();
        Ok(c)
    }

    /// Le deuxième élément est un message si le fichier était illisible.
    pub fn load() -> (Self, Option<String>) {
        let path = Self::path();
        let Ok(text) = std::fs::read_to_string(&path) else { return (Self::default(), None) };
        match Self::parse(&text) {
            Ok(c) => (c, None),
            Err(e) => {
                let backup = path.with_extension("illisible.toml");
                let _ = std::fs::rename(&path, &backup);
                (
                    Self::default(),
                    Some(format!("Réglages illisibles, copie gardée dans {} ({})", backup.display(), e.lines().next().unwrap_or(""))),
                )
            }
        }
    }

    /// Écrit d'abord un fichier temporaire : une coupure de courant ne peut pas
    /// laisser un fichier à moitié écrit.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(Self::dir()).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }
}

/// Copie `old` vers `new` si `new` n'existe pas encore. Passe par un dossier provisoire :
/// une copie interrompue ne laisse jamais des réglages à moitié repris.
fn adopt(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<bool> {
    fn copy(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(b)?;
        for e in std::fs::read_dir(a)? {
            let e = e?;
            let to = b.join(e.file_name());
            let kind = e.file_type()?;
            if kind.is_dir() {
                copy(&e.path(), &to)?;
            } else if kind.is_file() {
                std::fs::copy(e.path(), &to)?;
            }
        }
        Ok(())
    }
    if new.exists() || !old.join("reglages.toml").is_file() {
        return Ok(false);
    }
    let tmp = new.with_extension("copie");
    let _ = std::fs::remove_dir_all(&tmp);
    copy(old, &tmp)?;
    std::fs::rename(&tmp, new)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// « Chaque appareil à part » des versions 1.0 à 1.9 devient un choix par appareil.
    #[test]
    fn un_profil_renomme_reste_unique_et_suivi() {
        use crate::routines::{Routine, Then, When};
        let mut c = Config::default();
        let (old, other) = (c.profiles[0].name.clone(), c.profiles[1].name.clone());
        c.macros.push(crate::macros::Macro { profile: old.clone(), ..Default::default() });
        c.routines.push(Routine { on: true, when: When::Verrouille, then: vec![Then::Profil { nom: old.clone() }] });
        c.profiles[0].name.clone_from(&other);
        c.rename_profile(0, &old);
        let new = c.profiles[0].name.clone();
        assert_eq!(new, format!("{other} 2"));
        assert_eq!((&c.macros[0].profile, &c.routines[0].then[0]), (&new, &Then::Profil { nom: new.clone() }));
        // Un nom vide reprend l'ancien.
        c.profiles[0].name = "  ".into();
        c.rename_profile(0, &new);
        assert_eq!(c.profiles[0].name, new);
        let n = c.free_name("Un nom qui a exactement 28 c", None);
        c.profiles[1].name.clone_from(&n);
        assert!(c.free_name(&n, None).chars().count() <= 28 && c.free_name(&n, None) != n);
    }

    #[test]
    fn reprend_les_eclairages_separes() {
        let c = Config::parse("[[profiles]]\nname = \"A\"\nsync = false\n[profiles.devices.\"046d:c08b\"]\ndpi = 800\n[[profiles]]\nname = \"B\"\nsync = true\n[profiles.devices.\"046d:c08b\"]\ndpi = 900\n").unwrap();
        let (a, b) = (&c.profiles[0], &c.profiles[1]);
        assert!(a.sync && a.own("046d:c08b") && !a.own("autre") && !b.own("046d:c08b"));
        assert_eq!((a.level_of("046d:c08b"), a.devices["046d:c08b"].dpi), (1.0, Some(800)));
        let mut d = b.clone();
        d.device("x").follow = Follow::Off;
        assert_eq!((d.level_of("x"), d.level_of("y")), (0.0, 1.0));
    }

    #[test]
    fn reprend_les_reglages_de_prisme() {
        let d = std::env::temp_dir().join(format!("openperiph-reprise-{}", std::process::id()));
        let (old, new) = (d.join("Prisme"), d.join("OpenPeriph"));
        assert!(!adopt(&old, &new).unwrap(), "rien à reprendre");
        std::fs::create_dir_all(old.join("sauvegardes")).unwrap();
        std::fs::write(old.join("sauvegardes/souris.bin"), [1, 2, 3]).unwrap();
        std::fs::write(old.join("reglages.toml"), "approved = [\"1038:161c\"]\n[[macros]]\nvk = 65\naction = { prisme = { action = \"lumieres\" } }\n").unwrap();
        assert!(adopt(&old, &new).unwrap());
        let c = Config::parse(&std::fs::read_to_string(new.join("reglages.toml")).unwrap()).unwrap();
        assert_eq!(c.approved, ["1038:161c"]);
        assert_eq!(c.macros[0].action, crate::macros::Action::Commande { action: HotAction::Lumieres });
        assert_eq!(std::fs::read(new.join("sauvegardes/souris.bin")).unwrap(), [1, 2, 3]);
        assert!(old.join("reglages.toml").is_file(), "l'ancien dossier reste");
        // Une deuxième fois, les réglages actuels ne sont pas écrasés.
        std::fs::write(new.join("reglages.toml"), "timer = 5\n").unwrap();
        assert!(!adopt(&old, &new).unwrap());
        assert_eq!(std::fs::read_to_string(new.join("reglages.toml")).unwrap(), "timer = 5\n");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn aller_retour() {
        let mut c = Config::default();
        let d = c.profiles[0].device("1038:161c");
        d.dpi = Some(1600);
        d.painted.push(Painted { led: 3, color: Rgb::new(1, 2, 3) });
        c.profiles[1].apps.push("cs2.exe".into());
        c.cameras.entry("Webcam".into()).or_default().insert("Zoom".into(), CamValue { value: 120, auto: false });
        let t = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&t).unwrap(), c);
    }

    #[test]
    fn partage_de_profil() {
        let mut p = Profile { name: "Été/hiver".into(), apps: vec!["cs2.exe".into()], ..Default::default() };
        p.device("046d:c08b").dpi = Some(12000);
        let f = p.export().unwrap();
        assert_eq!(f.file_name().unwrap(), "Été-hiver.toml");
        let q = Profile::import(&std::fs::read_to_string(f).unwrap()).unwrap();
        assert_eq!((q.name.as_str(), q.apps.len(), q.devices["046d:c08b"].dpi), ("Été/hiver", 0, None));
        assert_eq!(q.lighting, p.lighting);
        assert!(Profile::import("a = 1").is_err());
        assert!(Profile::import("pas du toml").is_err());
    }

    #[test]
    fn manette_du_profil_passe_au_jeu() {
        let c = Config::parse("[[profiles]]\nname = \"X\"\napps = [\"CS2.exe\"]\n[profiles.pad]\nadoucir = 4\n[pad]\nadoucir = 1\n").unwrap();
        assert!(c.profiles[0].pad.is_none());
        assert_eq!((c.pad(Some("cs2.exe")).adoucir, c.pad(Some("autre.exe")).adoucir, c.pad(None).adoucir), (4, 1, 1));
        let again = Config::parse(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(again, c);
    }

    #[test]
    fn nuit_passe_minuit() {
        let s = Settings { night: true, ..Default::default() };
        assert_eq!([21, 22, 0, 6, 7, 12].map(|h| s.is_night(h)), [false, true, true, true, false, false]);
        let s = Settings { night: true, night_from: 1, night_to: 5, ..Default::default() };
        assert_eq!([0, 1, 4, 5].map(|h| s.is_night(h)), [false, true, true, false]);
        assert!(!Settings::default().is_night(23));
    }

    #[test]
    fn fichier_abime_ou_ancien() {
        assert!(Config::parse("pas du toml ===").is_err());
        let c = Config::parse("active = 99\n[settings]\nfps = 9000\n[[profiles]]\nname = \"X\"\nbrightness = 7.0\n").unwrap();
        assert_eq!((c.active, c.settings.fps, c.profiles[0].brightness), (0, 60, 1.0));
        assert_eq!(Config::parse("profiles = []").unwrap().profiles.len(), 1);
    }
}
