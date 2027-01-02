//! L'interface commune à tous les périphériques.
//!
//! Ajouter un appareil = écrire un pilote qui implémente `Device`, puis
//! l'inscrire dans `drivers::catalog()`. L'interface et les effets suivent.

use crate::color::Rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Mousepad,
    Motherboard,
    /// Carte graphique.
    Gpu,
    /// Manette de jeu.
    Gamepad,
    /// Enceintes ou barre de son.
    Speaker,
    Microphone,
    /// Lumière connectée au réseau (ampoule, ruban…).
    Lamp,
    Other,
}

/// Une lumière et sa position dans l'appareil (0..1 sur chaque axe).
#[derive(Debug, Clone, PartialEq)]
pub struct Led {
    pub x: f32,
    pub y: f32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Layout {
    /// Clavier : disposition réelle des touches de ce modèle.
    Keys(&'static crate::clavier::Board),
    Grid { rows: usize, cols: usize },
    Zones,
    /// Position réelle de chaque lumière, donnée par l'appareil. `ratio` = largeur / hauteur.
    Points { ratio: f32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DpiInfo {
    pub min: u16,
    pub max: u16,
    pub step: u16,
    pub current: u16,
}

/// Ce qu'une souris dit de ses boutons et de ses témoins de DPI.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mouse {
    /// Paliers de DPI enregistrés dans la souris, sans les vides.
    pub levels: Vec<u16>,
    /// Ces paliers peuvent être remplacés (écriture confirmée).
    pub store: bool,
    /// Nombre de boutons qu'OpenPeriph entend. 0 : la souris ne les annonce pas.
    pub buttons: u8,
    /// Boutons qui changent les DPI, d'après la souris.
    pub dpi_buttons: Vec<u8>,
    /// Dernier bouton enfoncé, et nombre d'appuis entendus.
    pub last: Option<u8>,
    pub heard: u32,
    /// L'éclairage oblige la souris à mettre ses fonctions internes en pause.
    pub paused: bool,
    pub side: Option<SideLights>,
}

/// Témoins de DPI, commandés à part de la couleur.
#[derive(Debug, Clone, PartialEq)]
pub struct SideLights {
    /// Réglage gardé par la souris : 1 toujours éteints, 2 toujours allumés, 4 au changement de DPI.
    pub keep: Option<u8>,
    /// La souris accepte de garder « toujours allumés ».
    pub can_keep: bool,
    /// La souris confirme qu'ils sont allumés (`None` : pas encore demandé).
    pub lit: Option<bool>,
}

/// Ce que montrent les témoins de DPI pendant qu'OpenPeriph est ouvert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Toutes,
    Palier,
    Souris,
}

/// Paliers de DPI gérés par OpenPeriph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Steps {
    /// Vide : la souris garde les siens.
    pub list: Vec<u16>,
    /// Bouton choisi par l'utilisateur, en plus de ceux de la souris.
    pub button: Option<u8>,
    pub side: Side,
}

/// Ce que l'appareil annonce de lui-même.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Heard {
    Button(u8),
    /// Nouvelle sensibilité. `ours` : choisie par OpenPeriph parmi ses paliers.
    Dpi { now: u16, ours: bool },
    /// Il vient de recharger son profil : ses réglages et ses couleurs sont à renvoyer.
    Reload,
}

/// Palier voisin, en boucle : le bouton fait toujours quelque chose.
pub fn next_step(list: &[u16], now: u16, up: bool) -> Option<u16> {
    let mut v = list.to_vec();
    v.sort_unstable();
    v.dedup();
    let found = if up { v.iter().find(|x| **x > now).or(v.first()) } else { v.iter().rev().find(|x| **x < now).or(v.last()) };
    found.copied()
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceDesc {
    /// Clé stable utilisée dans les réglages (« vid:pid »).
    pub key: String,
    pub name: String,
    pub vendor: String,
    pub kind: DeviceKind,
    pub layout: Layout,
    pub leds: Vec<Led>,
    pub dpi: Option<DpiInfo>,
    /// Fréquences d'interrogation possibles, en Hz (vide = non réglable).
    pub rates: Vec<u16>,
    pub rate: u16,
    /// L'appareil a une mémoire interne qu'OpenPeriph peut mettre en pause.
    pub host_mode: Option<bool>,
    /// Boutons, paliers et petites lumières d'une souris.
    pub mouse: Mouse,
    /// L'appareil a un petit écran de 128 × 40 pixels.
    pub screen: bool,
    /// Le casque a un égaliseur intégré.
    pub sound: bool,
    /// Images par seconde raisonnables pour cet appareil.
    pub fps: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DeviceError {
    Unsupported,
    Timeout,
    Hid(String),
    Protocol(String),
    /// Arrêté par le garde-fou : rien n'a été envoyé.
    Blocked(String),
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceError::Unsupported => write!(f, "fonction non prise en charge"),
            DeviceError::Timeout => write!(f, "l'appareil n'a pas répondu"),
            DeviceError::Hid(e) => write!(f, "erreur USB : {e}"),
            DeviceError::Protocol(e) => write!(f, "{e}"),
            DeviceError::Blocked(e) => write!(f, "bloqué par sécurité, rien n'a été envoyé : {e}"),
        }
    }
}

pub const SCREEN_W: usize = 128;
pub const SCREEN_H: usize = 40;
pub type ScreenBits = [u8; SCREEN_W * SCREEN_H / 8];

/// Ce que fait un bouton de souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// 1 = gauche, 2 = droit, 3 = milieu, 4 = précédent, 5 = suivant…
    Mouse(u8),
    /// Touche du clavier (code HID) avec Ctrl = 1, Maj = 2, Alt = 4, Win = 8.
    Key { mods: u8, key: u8 },
    Media(u16),
    /// Fonction interne de la souris (DPI, profil, molette inclinée).
    Special(u8),
    Disabled,
    /// Macro ou fonction inconnue : conservée telle quelle.
    Raw([u8; 4]),
}

/// Le profil enregistré dans la mémoire de la souris.
#[derive(Debug, Clone, PartialEq)]
pub struct Onboard {
    /// Contenu exact du secteur, pour la copie de sécurité.
    pub raw: Vec<u8>,
    pub sector: u16,
    pub buttons: Vec<Action>,
    pub dpi: [u16; 5],
    pub default_dpi: u8,
    pub shift_dpi: u8,
}

/// Son du casque : cinq bandes en décibels et retour de sa propre voix (0..1).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sound {
    pub on: bool,
    pub bands: [f32; 5],
    /// `None` : OpenPeriph n'y touche pas.
    pub sidetone: Option<f32>,
}

impl Default for Sound {
    fn default() -> Self {
        Self { on: false, bands: [0.0; 5], sidetone: None }
    }
}

/// Façon de parler au casque, trouvée avec le réglage guidé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Tune {
    /// Appliquer les couleurs une oreille à la fois.
    pub split: bool,
    /// Pause entre deux messages d'une image, en millisecondes.
    pub gap: u8,
    pub off: Off,
}

/// Comment éteindre le casque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Off {
    /// Une lueur, puis le noir.
    #[default]
    Normal,
    /// Pareil, deux fois et bien plus lentement.
    Lent,
    /// S'arrêter à la plus faible lumière possible.
    Lueur,
}

pub type Res<T> = Result<T, DeviceError>;

pub trait Device: Send {
    fn desc(&self) -> &DeviceDesc;
    /// Une couleur par lumière, dans l'ordre de `desc().leds`.
    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()>;
    /// Oublie ce qui a déjà été envoyé : la prochaine image repart en entier, même identique.
    /// Sert quand un autre logiciel a pu repeindre l'appareil.
    fn refresh(&mut self) {}
    /// L'appareil reprend ses propres couleurs s'il n'entend rien pendant ce temps.
    fn keep(&self) -> Option<std::time::Duration> {
        None
    }
    /// Casque : façon d'envoyer les couleurs.
    fn set_tune(&mut self, _t: Tune) {}
    /// Détails techniques, seulement pour le rapport de diagnostic.
    fn trace(&self) -> Option<String> {
        None
    }
    /// Une ligne sur la santé de la liaison, pour le diagnostic.
    fn health(&self) -> Option<String> {
        None
    }
    /// Retourne la valeur relue dans l'appareil.
    fn set_dpi(&mut self, _dpi: u16) -> Res<u16> {
        Err(DeviceError::Unsupported)
    }
    fn set_rate(&mut self, _hz: u16) -> Res<u16> {
        Err(DeviceError::Unsupported)
    }
    fn set_host_mode(&mut self, _on: bool) -> Res<()> {
        Err(DeviceError::Unsupported)
    }
    /// L'appareil annonce-t-il ses boutons ? Le moteur appelle alors `poll` souvent.
    fn listens(&self) -> bool {
        false
    }
    /// Ce qui s'est passé depuis la dernière fois, sans attendre.
    fn poll(&mut self) -> Vec<Heard> {
        vec![]
    }
    fn set_steps(&mut self, _s: &Steps) {}
    /// Relit la sensibilité : un bouton de la souris a pu la changer.
    fn look(&mut self) -> Res<()> {
        Ok(())
    }
    /// Enregistre ces paliers de DPI dans la souris.
    fn write_levels(&mut self, _v: &[u16]) -> Res<()> {
        Err(DeviceError::Unsupported)
    }
    /// Enregistre le comportement des témoins de DPI (valeurs de `SideLights::keep`).
    fn keep_side(&mut self, _v: u8) -> Res<()> {
        Err(DeviceError::Unsupported)
    }
    /// Affiche une image sur le petit écran (1 bit par pixel, ligne par ligne).
    fn draw_screen(&mut self, _bits: &ScreenBits) -> Res<()> {
        Err(DeviceError::Unsupported)
    }
    /// Règle la puce audio du casque. Rien n'est gardé après débranchement.
    fn set_sound(&mut self, _s: &Sound) -> Res<()> {
        Err(DeviceError::Unsupported)
    }
    /// Branche le canal de la puce audio, quand le système en montre un.
    fn attach_audio(&mut self, _t: Box<dyn crate::transport::Transport>) {}
    /// Lit le profil enregistré dans la souris.
    fn read_onboard(&mut self) -> Res<Onboard> {
        Err(DeviceError::Unsupported)
    }
    /// Enregistre un profil dans la souris, puis le relit pour vérifier.
    fn write_onboard(&mut self, _p: &Onboard) -> Res<Onboard> {
        Err(DeviceError::Unsupported)
    }
    /// Rend l'éclairage à l'appareil (à la fermeture d'OpenPeriph).
    fn release(&mut self) {}
}
