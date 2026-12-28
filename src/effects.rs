//! Les effets lumineux. Chaque effet est une fonction pure : la couleur d'une
//! lumière selon sa position et l'heure. Rien n'est gardé en mémoire d'une
//! image à l'autre, donc tous les appareils restent parfaitement synchronisés.

use crate::color::{gradient, Rgb};
use crate::device::DeviceKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Statique,
    Degrade,
    ArcEnCiel,
    Cycle,
    Respiration,
    Vague,
    Comete,
    Ondes,
    Aurore,
    Plasma,
    Etoiles,
    Pluie,
    Feu,
    Musique,
    Ecran,
    Temperature,
    Reactif,
    Frappe,
    Spectre,
    Scanner,
    Rotation,
    Mosaique,
    Charge,
    Eteint,
}

pub struct Meta {
    pub name: &'static str,
    pub help: &'static str,
    /// Nombre de couleurs réglables (min, max).
    pub colors: (usize, usize),
    pub speed: bool,
    pub direction: bool,
}

impl Effect {
    pub const ALL: [Effect; 24] = [
        Effect::Statique,
        Effect::Degrade,
        Effect::ArcEnCiel,
        Effect::Cycle,
        Effect::Respiration,
        Effect::Vague,
        Effect::Comete,
        Effect::Ondes,
        Effect::Aurore,
        Effect::Plasma,
        Effect::Etoiles,
        Effect::Pluie,
        Effect::Feu,
        Effect::Musique,
        Effect::Ecran,
        Effect::Reactif,
        Effect::Frappe,
        Effect::Spectre,
        Effect::Scanner,
        Effect::Rotation,
        Effect::Mosaique,
        Effect::Charge,
        Effect::Temperature,
        Effect::Eteint,
    ];

    #[rustfmt::skip]
    pub fn meta(self) -> Meta {
        let m = |name, help, colors, speed, direction| Meta { name, help, colors, speed, direction };
        match self {
            Effect::Statique => m("Statique", "Une couleur fixe.", (1, 1), false, false),
            Effect::Degrade => m("Dégradé", "Plusieurs couleurs fondues ensemble, sans mouvement.", (2, 5), false, true),
            Effect::ArcEnCiel => m("Arc-en-ciel", "Toutes les teintes traversent le bureau.", (0, 0), true, true),
            Effect::Cycle => m("Cycle", "Tout le bureau passe d'une couleur à l'autre.", (2, 5), true, false),
            Effect::Respiration => m("Respiration", "La lumière s'allume et s'éteint doucement.", (1, 5), true, false),
            Effect::Vague => m("Vague", "Tes couleurs défilent en bandes.", (2, 5), true, true),
            Effect::Comete => m("Comète", "Une traînée lumineuse sur un fond.", (2, 2), true, true),
            Effect::Ondes => m("Ondes", "Des cercles partent du centre.", (2, 5), true, false),
            Effect::Aurore => m("Aurore", "Des voiles lents, comme une aurore boréale.", (2, 5), true, false),
            Effect::Plasma => m("Plasma", "Des nappes de couleurs qui se mélangent.", (2, 5), true, false),
            Effect::Etoiles => m("Étoiles", "Des points s'allument au hasard sur un fond.", (2, 2), true, false),
            Effect::Pluie => m("Pluie", "Des gouttes tombent de haut en bas.", (2, 2), true, false),
            Effect::Feu => m("Feu", "Des flammes montent du bas.", (0, 0), true, false),
            Effect::Musique => m("Musique", "Réagit au son que joue ton PC.", (2, 5), false, false),
            Effect::Ecran => m("Écran", "Reprend les couleurs affichées à l'écran.", (0, 0), false, false),
            Effect::Temperature => m("Température", "Du bleu au rouge selon la chaleur de la carte graphique.", (0, 0), false, false),
            Effect::Reactif => m("Réactif", "Chaque touche s'illumine quand tu l'enfonces.", (2, 2), true, false),
            Effect::Frappe => m("Ondes de frappe", "Une onde part de chaque touche enfoncée.", (2, 2), true, false),
            Effect::Spectre => m("Spectre", "Les fréquences de ta musique, en colonnes.", (2, 5), false, false),
            Effect::Scanner => m("Scanner", "Un trait lumineux fait des allers-retours.", (2, 2), true, true),
            Effect::Rotation => m("Rotation", "Les teintes tournent autour du centre.", (0, 0), true, false),
            Effect::Mosaique => m("Mosaïque", "Chaque lumière change de couleur à son rythme.", (2, 5), true, false),
            Effect::Charge => m("Charge du processeur", "Une barre qui s'allonge et rougit quand le PC travaille.", (0, 0), false, true),
            Effect::Eteint => m("Éteint", "Aucune lumière.", (0, 0), false, false),
        }
    }

    pub fn animated(self) -> bool {
        self.meta().speed || matches!(self, Effect::Musique | Effect::Spectre | Effect::Charge | Effect::Ecran | Effect::Temperature)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Droite,
    Gauche,
    Bas,
    Haut,
}

impl Direction {
    pub const ALL: [Direction; 4] = [Direction::Droite, Direction::Gauche, Direction::Bas, Direction::Haut];
    pub fn arrow(self) -> &'static str {
        match self {
            Direction::Droite => "→",
            Direction::Gauche => "←",
            Direction::Bas => "↓",
            Direction::Haut => "↑",
        }
    }
    /// Position le long du mouvement : 0 = départ, 1 = arrivée.
    fn along(self, x: f32, y: f32) -> f32 {
        match self {
            Direction::Droite => x,
            Direction::Gauche => 1.0 - x,
            Direction::Bas => y,
            Direction::Haut => 1.0 - y,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    pub effect: Effect,
    pub colors: Vec<Rgb>,
    /// 0 (lent) à 1 (rapide).
    pub speed: f32,
    pub direction: Direction,
    /// Effets posés par-dessus, du plus bas au plus haut.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
}

/// Façon dont un calque se mélange à ce qu'il recouvre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    Recouvrir,
    #[default]
    PlusVif,
    Additionner,
    Filtrer,
}

impl Blend {
    pub const ALL: [(Blend, &'static str, &'static str); 4] = [
        (Blend::PlusVif, "Éclairer", "Garde la couleur la plus vive. Le noir devient transparent."),
        (Blend::Recouvrir, "Recouvrir", "Cache ce qu'il y a dessous."),
        (Blend::Additionner, "Additionner", "Additionne les deux lumières."),
        (Blend::Filtrer, "Filtrer", "Le blanc laisse passer, le noir éteint."),
    ];
}

/// Partie du bureau : type d'appareil et numéros de lumières (vide = tout l'appareil).
/// Une zone sans aucun appareil couvre tout le bureau.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub struct Zone(pub BTreeMap<DeviceKind, Vec<usize>>);

impl Zone {
    pub fn has(&self, kind: DeviceKind, led: usize) -> bool {
        self.0.is_empty() || self.0.get(&kind).is_some_and(|l| l.is_empty() || l.contains(&led))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub on: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub zone: Zone,
    pub light: Lighting,
}

impl Default for Layer {
    fn default() -> Self {
        let mut light = Lighting { effect: Effect::Etoiles, colors: vec![Rgb::WHITE, Rgb::BLACK], ..Default::default() };
        light.fix();
        Self { on: true, opacity: 1.0, blend: Blend::default(), zone: Zone::default(), light }
    }
}

pub const MAX_LAYERS: usize = 6;

pub const PALETTE: [Rgb; 5] = [
    Rgb::new(0x7A, 0x3C, 0xFF),
    Rgb::new(0x00, 0xD1, 0xFF),
    Rgb::new(0xFF, 0x3D, 0x9A),
    Rgb::new(0xFF, 0x9A, 0x1F),
    Rgb::new(0x2B, 0xE3, 0x7C),
];

impl Default for Lighting {
    fn default() -> Self {
        Self { effect: Effect::ArcEnCiel, colors: PALETTE[..2].to_vec(), speed: 0.45, direction: Direction::Droite, layers: vec![] }
    }
}

impl Lighting {
    /// Change d'effet en gardant un nombre de couleurs valide.
    pub fn set_effect(&mut self, e: Effect) {
        self.effect = e;
        self.fix();
    }

    pub fn fix(&mut self) {
        let min = self.effect.meta().colors.0;
        while self.colors.len() < min.max(1) {
            let next = PALETTE.iter().find(|c| !self.colors.contains(c)).copied().unwrap_or(Rgb::WHITE);
            self.colors.push(next);
        }
        self.speed = if self.speed.is_finite() { self.speed.clamp(0.0, 1.0) } else { 0.45 };
        self.layers.truncate(MAX_LAYERS);
        for l in &mut self.layers {
            // Un calque n'en contient jamais d'autres.
            l.light.layers.clear();
            l.light.fix();
            l.opacity = if l.opacity.is_finite() { l.opacity.clamp(0.0, 1.0) } else { 1.0 };
            l.zone.0.values_mut().for_each(|v| v.retain(|i| *i < 8192));
        }
    }

    /// Cet effet est-il utilisé, dans le fond ou dans un calque visible ?
    pub fn uses(&self, f: impl Fn(Effect) -> bool) -> bool {
        f(self.effect) || self.layers.iter().any(|l| l.on && f(l.light.effect))
    }

    /// Liste des effets : un changement déclenche un fondu.
    pub fn shape(&self) -> Vec<Effect> {
        std::iter::once(self.effect).chain(self.layers.iter().filter(|l| l.on).map(|l| l.light.effect)).collect()
    }
}

pub const SCREEN_W: usize = 32;
pub const SCREEN_H: usize = 18;

/// Ce que les effets réactifs mesurent sur le PC.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// Niveau des graves, médiums et aigus (0..1).
    pub bands: [f32; 3],
    /// Écran réduit à 32 × 18, ligne par ligne. Vide = pas de capture.
    pub screen: Vec<Rgb>,
    pub gpu_temp: Option<f32>,
    /// Seize bandes de fréquences, des graves aux aigus (0..1).
    pub spectrum: [f32; 16],
    /// Charge du processeur (0..1).
    pub cpu: f32,
    /// Touches enfoncées récemment : position et âge en secondes.
    pub presses: Vec<(f32, f32, f32)>,
}

fn hash(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

fn noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (s(x - xi), s(y - yi));
    let (i, j) = (xi as i32, yi as i32);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(l(hash(i, j), hash(i + 1, j), fx), l(hash(i, j + 1), hash(i + 1, j + 1), fx), fy)
}

/// Une lumière à colorer : sa place, son appareil et son numéro.
#[derive(Clone, Copy)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub seed: i32,
    pub kind: DeviceKind,
    pub led: usize,
}

/// Fond et calques réunis. `phases` : temps du fond, puis de chaque calque.
pub fn compose(l: &Lighting, p: Spot, phases: &[f32], inp: &Inputs) -> Rgb {
    let at = |i: usize| phases.get(i).copied().unwrap_or(1.0);
    let mut c = sample(l, p.x, p.y, p.seed, at(0), inp);
    for (i, y) in l.layers.iter().enumerate() {
        if !y.on || !y.zone.has(p.kind, p.led) {
            continue;
        }
        let top = sample(&y.light, p.x, p.y, p.seed, at(i + 1), inp);
        let new = match y.blend {
            Blend::Recouvrir => top,
            Blend::PlusVif => c.max(top),
            Blend::Additionner => c.add(top),
            Blend::Filtrer => c.filter(top),
        };
        c = c.mix(new, y.opacity);
    }
    c
}

/// Couleur d'une lumière placée en (x, y), au temps `phase`.
///
/// `phase` avance déjà à la vitesse choisie : changer la vitesse ne fait donc
/// pas sauter l'animation. `seed` distingue les lumières entre elles.
pub fn sample(l: &Lighting, x: f32, y: f32, seed: i32, phase: f32, inp: &Inputs) -> Rgb {
    let c = |i: usize| l.colors.get(i).copied().unwrap_or(Rgb::BLACK);
    let max = l.effect.meta().colors.1.max(1);
    let cols = &l.colors[..l.colors.len().min(max)];
    let u = l.direction.along(x, y);
    let t = phase;
    match l.effect {
        Effect::Eteint => Rgb::BLACK,
        Effect::Statique => c(0),
        Effect::Degrade => gradient(cols, u, false),
        Effect::ArcEnCiel => Rgb::hsv(u * 0.8 - t * 0.35, 1.0, 1.0),
        Effect::Cycle => gradient(cols, t * 0.12, true),
        Effect::Respiration => {
            let p = t * 0.35;
            let k = 0.5 - 0.5 * (p * TAU).cos();
            cols.get(p.floor().rem_euclid(cols.len().max(1) as f32) as usize).copied().unwrap_or(Rgb::BLACK).scale(k * k)
        }
        Effect::Vague => gradient(cols, u - t * 0.35, true),
        Effect::Comete => {
            let head = (t * 0.45).rem_euclid(1.6) - 0.1;
            let d = head - u;
            let k = if d < 0.0 { (1.0 + d / 0.05).max(0.0) } else { (1.0 - d / 0.5).max(0.0).powi(2) };
            c(1).scale(0.25).mix(c(0), k)
        }
        Effect::Ondes => {
            let r = ((x - 0.5).powi(2) + ((y - 0.5) * 0.45).powi(2)).sqrt();
            gradient(cols, r * 1.6 - t * 0.35, true)
        }
        Effect::Aurore => {
            let n = noise(x * 2.4 + t * 0.35, t * 0.22 + y * 0.6);
            let v = noise(x * 5.0 - t * 0.5, 40.0 + t * 0.4);
            gradient(cols, n * 1.3 - 0.15, false).scale(0.25 + 0.75 * v)
        }
        Effect::Plasma => {
            let a = (x * 7.0 + t * 1.3).sin() + (y * 4.0 - t * 1.1).sin() + ((x + y) * 5.0 + t * 0.9).sin();
            gradient(cols, a / 6.0 + 0.5 + t * 0.05, true)
        }
        Effect::Etoiles => {
            let p = t * 0.7 + hash(seed, 7) * 5.0;
            let on = hash(seed, p.floor() as i32) > 0.72;
            let k = if on { (p.fract() * std::f32::consts::PI).sin().powi(2) } else { 0.0 };
            c(1).scale(0.3).mix(c(0), k)
        }
        Effect::Pluie => {
            let col = (x * 22.0) as i32;
            let p = t * (0.6 + 0.5 * hash(col, 3)) + hash(col, 11) * 7.0;
            let wet = hash(col, p.floor() as i32) > 0.35;
            let d = p.fract() * 1.7 - y;
            let k = if wet && (0.0..0.55).contains(&d) { 1.0 - d / 0.55 } else { 0.0 };
            c(1).scale(0.3).mix(c(0), k * k)
        }
        Effect::Feu => {
            let n = noise(x * 9.0, y * 3.0 + t * 2.6) * 0.7 + noise(x * 19.0, y * 5.0 + t * 4.2) * 0.3;
            let k = (n * 1.15 + (y - 0.62) * 0.95).clamp(0.0, 1.0);
            const F: [Rgb; 5] = [
                Rgb::new(12, 0, 0),
                Rgb::new(140, 8, 0),
                Rgb::new(255, 60, 0),
                Rgb::new(255, 150, 10),
                Rgb::new(255, 225, 110),
            ];
            gradient(&F, k, false)
        }
        Effect::Musique => {
            // Le bas du bureau suit les graves, le haut les aigus ; la hauteur monte avec le son.
            let b = inp.bands;
            let pos = x * 2.0;
            let i = (pos as usize).min(1);
            let lvl = b[i] + (b[i + 1] - b[i]) * (pos - i as f32);
            let k = ((lvl - (1.0 - y) * 0.75) * 3.0 + 0.35).clamp(0.0, 1.0);
            gradient(cols, x, false).scale(0.06 + 0.94 * k * lvl.sqrt())
        }
        Effect::Reactif => {
            let life = 1.6 - 1.4 * l.speed;
            let k = inp.presses.iter().filter(|p| (p.0 - x).abs() < 0.012 && (p.1 - y).abs() < 0.05).map(|p| (1.0 - p.2 / life).max(0.0)).fold(0.0, f32::max);
            c(1).scale(0.25).mix(c(0), k)
        }
        Effect::Frappe => {
            let v = 0.35 + 1.1 * l.speed;
            let k = inp
                .presses
                .iter()
                .map(|p| {
                    let d = ((p.0 - x).powi(2) + ((p.1 - y) * 0.45).powi(2)).sqrt();
                    let r = p.2 * v;
                    (1.0 - (d - r).abs() / 0.07).max(0.0) * (1.0 - r / 1.1).max(0.0)
                })
                .fold(0.0, f32::max);
            c(1).scale(0.25).mix(c(0), k)
        }
        Effect::Spectre => {
            let v = inp.spectrum[((x * 16.0) as usize).min(15)];
            let k = ((v * 1.15 - (1.0 - y)) * 6.0 + 0.5).clamp(0.0, 1.0);
            gradient(cols, 1.0 - y, false).scale(0.05 + 0.95 * k * v.min(1.0).sqrt())
        }
        Effect::Scanner => {
            let p = (t * 0.45).rem_euclid(2.0);
            let head = if p < 1.0 { p } else { 2.0 - p };
            c(1).scale(0.2).mix(c(0), (1.0 - (u - head).abs() / 0.14).max(0.0).powi(2))
        }
        Effect::Rotation => Rgb::hsv(((y - 0.5) * 0.45).atan2(x - 0.5) / TAU + t * 0.2, 1.0, 1.0),
        Effect::Mosaique => {
            let p = t * 0.5 + hash(seed, 21) * 9.0;
            let at = |i: f32| gradient(cols, hash(seed, i as i32), false);
            let f = p.fract();
            at(p.floor()).mix(at(p.floor() + 1.0), f * f * (3.0 - 2.0 * f))
        }
        Effect::Charge => {
            let k = ((inp.cpu - u) * 12.0 + 0.5).clamp(0.0, 1.0);
            Rgb::hsv(0.36 * (1.0 - inp.cpu.clamp(0.0, 1.0)), 1.0, 1.0).scale(0.06 + 0.94 * k)
        }
        Effect::Ecran => {
            if inp.screen.len() != SCREEN_W * SCREEN_H {
                return Rgb::BLACK;
            }
            let i = (x * (SCREEN_W - 1) as f32).round() as usize;
            let j = (y * (SCREEN_H - 1) as f32).round() as usize;
            boost(inp.screen[j.min(SCREEN_H - 1) * SCREEN_W + i.min(SCREEN_W - 1)])
        }
        Effect::Temperature => match inp.gpu_temp {
            Some(d) => Rgb::hsv(0.6 * (1.0 - ((d - 35.0) / 50.0).clamp(0.0, 1.0)), 1.0, 1.0),
            None => Rgb::hsv(0.6, 1.0, 0.3),
        },
    }
}

/// Les LED délavent les couleurs d'un écran : on accentue leur saturation.
fn boost(c: Rgb) -> Rgb {
    let m = c.r.max(c.g).max(c.b) as f32;
    if m < 1.0 {
        return c;
    }
    let f = |v: u8| (m * (v as f32 / m).powf(1.7)).round() as u8;
    Rgb::new(f(c.r), f(c.g), f(c.b))
}

/// Vitesse réelle (secondes d'animation par seconde) pour le curseur 0..1.
pub fn rate(speed: f32) -> f32 {
    0.15 * 16f32.powf(speed.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calques() {
        let fixe = |c: Rgb| Lighting { effect: Effect::Statique, colors: vec![c], ..Default::default() };
        let spot = |kind, led| Spot { x: 0.5, y: 0.5, seed: 1, kind, led };
        let (kb, ms) = (DeviceKind::Keyboard, DeviceKind::Mouse);
        let inp = Inputs::default();
        let mut l = fixe(Rgb::new(100, 0, 50));
        let mut y = Layer { light: fixe(Rgb::new(50, 200, 220)), ..Default::default() };
        for (blend, want) in [
            (Blend::PlusVif, Rgb::new(100, 200, 220)),
            (Blend::Recouvrir, Rgb::new(50, 200, 220)),
            (Blend::Additionner, Rgb::new(150, 200, 255)),
            (Blend::Filtrer, Rgb::new(20, 0, 43)),
        ] {
            y.blend = blend;
            l.layers = vec![y.clone()];
            assert_eq!(compose(&l, spot(kb, 3), &[], &inp), want, "{blend:?}");
        }
        // Zone : une touche du clavier, toute la souris
        y.blend = Blend::Recouvrir;
        y.zone.0.insert(kb, vec![3]);
        y.zone.0.insert(ms, vec![]);
        l.layers = vec![y.clone()];
        let is_top = |l: &Lighting, k, i| compose(l, spot(k, i), &[], &inp) == Rgb::new(50, 200, 220);
        assert!(is_top(&l, kb, 3) && !is_top(&l, kb, 4) && is_top(&l, ms, 1) && !is_top(&l, DeviceKind::Headset, 0));
        assert!(l.uses(|e| e == Effect::Statique));
        l.layers[0].on = false;
        assert!(!is_top(&l, kb, 3));
        // Aller-retour dans un fichier, et fichier abusif
        let t = toml::to_string_pretty(&l).unwrap();
        assert_eq!(toml::from_str::<Lighting>(&t).unwrap(), l);
        let deep = Layer { light: l.clone(), opacity: f32::NAN, ..Default::default() };
        l.layers = vec![deep; 40];
        l.fix();
        assert_eq!(l.layers.len(), MAX_LAYERS);
        assert!(l.layers.iter().all(|y| y.light.layers.is_empty() && y.opacity == 1.0));
    }

    #[test]
    fn tous_les_effets_sans_panique() {
        let mut inp = Inputs { bands: [1.0, 0.2, 0.0], screen: vec![Rgb::WHITE; SCREEN_W * SCREEN_H], gpu_temp: Some(200.0), spectrum: [1.0; 16], cpu: 1.5, presses: vec![(0.5, 0.5, 0.1), (0.0, 1.0, 99.0)] };
        for e in Effect::ALL {
            for cols in [vec![], vec![Rgb::WHITE], PALETTE.to_vec()] {
                for d in Direction::ALL {
                    let mut l = Lighting { effect: e, colors: cols.clone(), speed: 0.5, direction: d, layers: vec![] };
                    for fixed in [false, true] {
                        if fixed {
                            l.fix();
                        }
                        for (x, y, t) in [(0.0, 0.0, 0.0), (1.0, 1.0, 1e5), (0.5, 0.3, 3.3), (1.0, 0.0, 12.7)] {
                            sample(&l, x, y, 5, t, &inp);
                        }
                    }
                }
            }
        }
        inp.screen.clear();
        assert_eq!(sample(&Lighting { effect: Effect::Ecran, ..Default::default() }, 0.5, 0.5, 0, 0.0, &inp), Rgb::BLACK);
    }

    #[test]
    fn statique_et_eteint() {
        let i = Inputs::default();
        let mut l = Lighting { effect: Effect::Statique, colors: vec![Rgb::new(1, 2, 3)], ..Default::default() };
        assert_eq!(sample(&l, 0.3, 0.9, 1, 99.0, &i), Rgb::new(1, 2, 3));
        l.effect = Effect::Eteint;
        assert_eq!(sample(&l, 0.3, 0.9, 1, 99.0, &i), Rgb::BLACK);
    }

    #[test]
    fn touches_enfoncees() {
        let l = |e| Lighting { effect: e, colors: vec![Rgb::WHITE, Rgb::BLACK], speed: 0.5, ..Default::default() };
        let i = Inputs { presses: vec![(0.5, 0.5, 0.0)], ..Default::default() };
        assert_eq!(sample(&l(Effect::Reactif), 0.5, 0.5, 0, 0.0, &i), Rgb::WHITE);
        assert_eq!(sample(&l(Effect::Reactif), 0.7, 0.5, 0, 0.0, &i), Rgb::BLACK);
        let i = Inputs { presses: vec![(0.5, 0.5, 0.2)], ..Default::default() };
        assert!(sample(&l(Effect::Frappe), 0.5 + 0.2 * 0.9, 0.5, 0, 0.0, &i).r > 150);
        assert_eq!(sample(&l(Effect::Frappe), 0.5, 0.5, 0, 0.0, &i), Rgb::BLACK);
    }

    #[test]
    fn effets_animes_bougent() {
        let i = Inputs::default();
        for e in Effect::ALL.into_iter().filter(|e| e.meta().speed && !matches!(e, Effect::Reactif | Effect::Frappe)) {
            let mut l = Lighting { effect: e, ..Default::default() };
            l.fix();
            let img = |t: f32| (0..100).map(|k| sample(&l, (k % 10) as f32 / 9.0, (k / 10) as f32 / 9.0, k, t, &i)).collect::<Vec<_>>();
            assert_ne!(img(0.5), img(1.9), "{e:?} est immobile");
        }
    }
}
