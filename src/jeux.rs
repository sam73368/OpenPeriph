//! Jeux en direct : la vie, les munitions et les évènements d'une partie sur les lumières.
//!
//! Rien n'est lu dans la mémoire d'un jeu. Trois voies prévues par leurs auteurs :
//! - Counter-Strike 2 et Dota 2 envoient l'état de la partie (« Game State Integration » de Valve) ;
//! - League of Legends répond aux questions sur ce PC (« Live Client Data » de Riot) ;
//! - les jeux compatibles avec SteelSeries GameSense trouvent OpenPeriph à la place de GG.
//!
//! Le serveur n'écoute que ce PC (127.0.0.1) et refuse les pages Web.

use crate::color::Rgb;
use crate::config::Config;
use crate::device::{DeviceDesc, DeviceKind, Layout, ScreenBits};
use crate::platform;
use crate::state::{Shared, State};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Réglages gardés dans la configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub on: bool,
    /// Baisser l'effet habituel pendant la partie, pour que les jauges se voient.
    pub dim: bool,
    /// Éclats quand on est touché ou qu'on marque.
    pub flashes: bool,
    /// Mot de passe que CS2 et Dota 2 joignent à leurs messages.
    pub token: String,
}

impl Default for Games {
    fn default() -> Self {
        Self { on: false, dim: true, flashes: true, token: String::new() }
    }
}

// ------------------------------------------------------------------ Peinture

#[derive(Debug, Clone, PartialEq)]
pub enum At {
    /// Touches, par code HID, dans l'ordre de la jauge.
    Keys(Vec<u8>),
    Kind(DeviceKind),
    /// Zone `n` d'un appareil qui en compte `of`. `of` = 0 : n'importe quel appareil à zones.
    Zone { of: usize, n: usize },
    /// Molette ou logo d'une souris.
    Mouse { logo: bool },
    /// Image de 22 × 6 couleurs étalée sur le clavier.
    Grid(Arc<Vec<Rgb>>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    Full,
    /// Jauge : `value` de 0 à 100.
    Percent,
    /// Nombre de touches allumées.
    Count,
}

#[derive(Debug, Clone)]
pub struct Paint {
    pub at: At,
    pub fill: Fill,
    pub color: Rgb,
    pub value: f32,
    /// Battements par seconde ; 0 = fixe.
    pub beat: f32,
    /// Nombre de battements avant de rester allumé ; 0 = sans fin.
    pub beats: u32,
    /// Durée d'un éclat, en secondes ; 0 = reste affiché.
    pub fade: f32,
    pub force: f32,
    pub since: Instant,
}

/// Au-delà de trois éclats par seconde, une lumière peut déclencher une crise chez les personnes photosensibles.
const BEAT_MAX: f32 = 2.0;

impl Paint {
    pub fn new(at: At, color: Rgb, now: Instant) -> Self {
        Self { at, fill: Fill::Full, color, value: 100.0, beat: 0.0, beats: 0, fade: 0.0, force: 1.0, since: now }
    }
    fn bar(keys: Vec<u8>, value: f32, color: Rgb, now: Instant) -> Self {
        Self { fill: Fill::Percent, value, ..Self::new(At::Keys(keys), color, now) }
    }
    fn flash(kind: DeviceKind, color: Rgb, secs: f32, now: Instant) -> Self {
        Self { fade: secs, force: 0.9, ..Self::new(At::Kind(kind), color, now) }
    }
    fn beating(mut self, hz: f32) -> Self {
        self.beat = hz;
        self
    }
    fn same(&self, o: &Self) -> bool {
        self.at == o.at && self.fill == o.fill && self.color == o.color && self.value == o.value && self.beat == o.beat && self.beats == o.beats
    }
    fn over(&self, now: Instant) -> bool {
        self.fade > 0.0 && now.saturating_duration_since(self.since).as_secs_f32() >= self.fade
    }

    /// Pose cette couleur sur l'image d'un appareil. `k` : luminosité générale.
    fn draw(&self, frame: &mut [Rgb], d: &DeviceDesc, iso: bool, k: f32, now: Instant) {
        let t = now.saturating_duration_since(self.since).as_secs_f32();
        let f = self.beat.min(BEAT_MAX);
        let on = f <= 0.0 || (t * f).fract() < 0.5 || (self.beats > 0 && t * f >= self.beats as f32);
        let a = self.force * if self.fade > 0.0 { (1.0 - t / self.fade).clamp(0.0, 1.0) } else { 1.0 };
        let c = if on { self.color.scale(k) } else { Rgb::BLACK };
        let mut put = |i: usize, c: Rgb| {
            if let Some(x) = frame.get_mut(i) {
                *x = x.mix(c, a);
            }
        };
        let n = d.leds.len();
        match &self.at {
            At::Keys(keys) => {
                let Layout::Keys(b) = d.layout else { return };
                // Les touches absentes de ce clavier ne laissent pas de trou dans la jauge.
                let leds: Vec<usize> = keys.iter().filter_map(|h| b.keys(iso).iter().find(|k| k.hid == *h).map(|k| k.led)).collect();
                let lit = match self.fill {
                    Fill::Full => leds.len() as f32,
                    Fill::Percent => (self.value / 100.0).clamp(0.0, 1.0) * leds.len() as f32,
                    Fill::Count => self.value.max(0.0),
                };
                for (i, l) in leds.into_iter().enumerate() {
                    put(l, c.scale((lit - i as f32).clamp(0.0, 1.0)));
                }
            }
            At::Kind(kind) if *kind == d.kind => (0..n).for_each(|i| put(i, c)),
            At::Mouse { logo } if d.kind == DeviceKind::Mouse => {
                let named = |l: &str| l.to_lowercase().contains("logo");
                let any = d.leds.iter().any(|l| named(&l.name));
                (0..n).filter(|i| !any || named(&d.leds[*i].name) == *logo).for_each(|i| put(i, c));
            }
            At::Zone { of, n: z } if matches!(d.kind, DeviceKind::Mouse | DeviceKind::Headset | DeviceKind::Mousepad) && n > 0 => match of {
                0 => put(*z, c),
                // Deux zones : la première et la seconde moitié d'un appareil qui en a davantage.
                2 if n > 2 => (0..n).filter(|i| i * 2 / n == *z).for_each(|i| put(i, c)),
                of if *of == n => put(*z, c),
                _ => {}
            },
            At::Grid(g) if matches!(d.layout, Layout::Keys(_)) => {
                for (i, l) in d.leds.iter().enumerate() {
                    let (x, y) = ((l.x * 22.0) as usize, (l.y * 6.0) as usize);
                    if let Some(c) = g.get(y.min(5) * 22 + x.min(21)) {
                        put(i, c.scale(k));
                    }
                }
            }
            _ => {}
        }
    }
}

/// La partie en cours.
#[derive(Debug, Clone)]
pub struct Live {
    pub name: String,
    pub seen: Instant,
    /// Sans nouvelle pendant ce temps, les lumières reprennent leur effet.
    pub hold: Duration,
    paints: Vec<(String, Paint)>,
    /// Texte et jauge pour l'écran du clavier, et jusqu'à quand.
    lines: Vec<String>,
    bar: Option<f32>,
    bits: Option<Box<ScreenBits>>,
    until: Option<Instant>,
}

impl Live {
    fn new(name: &str, hold: u64, now: Instant) -> Self {
        Self { name: name.into(), seen: now, hold: Duration::from_secs(hold), paints: vec![], lines: vec![], bar: None, bits: None, until: None }
    }
    fn set(&mut self, id: impl Into<String>, p: Paint) {
        let id = id.into();
        match self.paints.iter_mut().find(|x| x.0 == id) {
            // Le même battement continue au lieu de repartir de zéro.
            Some(x) if x.1.same(&p) && p.fade == 0.0 => {}
            Some(x) => x.1 = p,
            // Une image de fond passe sous le reste.
            None if matches!(p.at, At::Grid(_)) => self.paints.insert(0, (id, p)),
            None => self.paints.push((id, p)),
        }
    }
    fn clear(&mut self, start: &str) {
        self.paints.retain(|p| !p.0.starts_with(start));
    }
    pub fn over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.seen) > self.hold
    }
    /// Quelque chose est affiché sur les lumières.
    pub fn busy(&self) -> bool {
        !self.paints.is_empty()
    }
    pub fn tidy(&mut self, now: Instant) {
        self.paints.retain(|p| !p.1.over(now));
    }
    /// Pose la partie sur l'image d'un appareil. `dim` : baisser l'effet habituel dessous.
    pub fn draw(&self, frame: &mut [Rgb], d: &DeviceDesc, iso: bool, dim: bool, k: f32, now: Instant) {
        if !self.busy() {
            return;
        }
        if dim {
            frame.iter_mut().for_each(|c| *c = c.scale(0.18));
        }
        self.paints.iter().for_each(|p| p.1.draw(frame, d, iso, k, now));
    }
    /// Image pour l'écran du clavier.
    pub fn screen(&self, t: f32) -> Option<ScreenBits> {
        if self.until.is_some_and(|u| Instant::now() > u) {
            return None;
        }
        if let Some(b) = &self.bits {
            return Some(**b);
        }
        (!self.lines.is_empty() || self.bar.is_some()).then(|| crate::oled::game(&self.lines, self.bar, t))
    }
}

/// La partie en cours, créée au besoin. Un autre jeu prend la place du précédent.
fn live<'a>(s: &'a mut Option<Live>, name: &str, hold: u64, now: Instant) -> &'a mut Live {
    if s.as_ref().is_none_or(|l| l.name != name) {
        *s = Some(Live::new(name, hold, now));
    }
    let l = s.as_mut().unwrap();
    l.seen = now;
    l
}

// ------------------------------------------------- Counter-Strike 2, Dota 2, LoL

fn f_row() -> Vec<u8> {
    (0x3A..=0x45).collect()
}
fn digits() -> Vec<u8> {
    (0x1E..=0x27).collect()
}

const RED: Rgb = Rgb::new(255, 20, 10);
const GREEN: Rgb = Rgb::new(20, 255, 60);
const AMBER: Rgb = Rgb::new(255, 150, 0);
const BLUE: Rgb = Rgb::new(30, 110, 255);
const GOLD: Rgb = Rgb::new(255, 190, 40);
const AROUND: [DeviceKind; 6] = [DeviceKind::Gamepad, DeviceKind::Headset, DeviceKind::Mouse, DeviceKind::Mousepad, DeviceKind::Motherboard, DeviceKind::Gpu];

/// Ce dont on se souvient d'un message à l'autre, pour repérer ce qui vient de changer.
#[derive(Default, Debug)]
pub struct Memory {
    hp: f32,
    kills: i64,
    bomb: String,
    bomb_at: Option<Instant>,
    alive: bool,
    winner: String,
}

fn num(v: &Value) -> Option<f32> {
    v.as_f64().map(|x| x as f32).filter(|x| x.is_finite())
}

/// Jauge de vie sur F1 à F12, et sa couleur sur le reste du bureau.
fn health(l: &mut Live, hp: f32, now: Instant) {
    let hp = hp.clamp(0.0, 100.0);
    let c = RED.mix(GREEN, hp / 100.0);
    let beat = if hp > 0.0 && hp <= 20.0 { 1.5 } else { 0.0 };
    l.set("vie", Paint::bar(f_row(), hp, c, now).beating(beat));
    for k in AROUND {
        l.set(format!("autour {k:?}"), Paint { force: 0.85, ..Paint::new(At::Kind(k), c, now) }.beating(beat));
    }
}

fn burst(l: &mut Live, id: &str, c: Rgb, secs: f32, now: Instant) {
    for k in AROUND {
        l.clear(&format!("éclat {id} {k:?}"));
        l.set(format!("éclat {id} {k:?}"), Paint::flash(k, c, secs, now));
    }
}

/// Un message de Counter-Strike 2.
pub fn cs2(v: &Value, m: &mut Memory, out: &mut Option<Live>, flashes: bool, now: Instant) {
    let l = live(out, "Counter-Strike 2", 25, now);
    let (p, me) = (&v["player"], &v["provider"]["steamid"]);
    let st = &p["state"];
    let Some(hp) = num(&st["health"]).filter(|_| p["activity"] != "menu") else {
        // Menu ou fin de partie : les lumières reprennent leur effet.
        l.paints.clear();
        l.lines.clear();
        *m = Memory::default();
        return;
    };
    // Mort, on suit un autre joueur : sa vie n'est pas la nôtre.
    let own = !me.is_null() && p["steamid"] == *me;
    if !own {
        l.clear("vie");
        l.clear("autour");
        l.clear("balles");
        l.clear("éblouissement");
        l.lines = vec!["Spectateur".into(), p["name"].as_str().unwrap_or("").chars().take(21).collect()];
        (m.hp, m.kills) = (0.0, 0);
    } else {
        health(l, hp, now);
        let gun = p["weapons"].as_object().and_then(|w| w.values().find(|w| w["state"] == "active" || w["state"] == "reloading"));
        let ammo = gun.and_then(|g| Some((num(&g["ammo_clip"])?, num(&g["ammo_clip_max"]).filter(|m| *m > 0.0)?)));
        match ammo {
            Some((n, max)) => {
                let part = n / max * 100.0;
                l.set("balles", Paint::bar(digits(), part, if part <= 25.0 { RED } else { AMBER }, now).beating(if n <= 0.0 { 0.0 } else if part <= 25.0 { 1.5 } else { 0.0 }));
            }
            None => l.clear("balles"),
        }
        let kills = st["round_kills"].as_i64().unwrap_or(0);
        if flashes {
            if hp < m.hp && m.hp > 0.0 {
                burst(l, "touché", RED, 0.5, now);
            }
            if kills > m.kills {
                burst(l, "victime", GOLD, 0.9, now);
            }
            let blind = num(&st["flashed"]).unwrap_or(0.0) / 255.0;
            if blind > 0.05 {
                for k in AROUND {
                    // Jamais à pleine force : c'est le jeu qui éblouit, pas le bureau.
                    l.set(format!("éblouissement {k:?}"), Paint { force: blind.min(1.0) * 0.6, ..Paint::new(At::Kind(k), Rgb::WHITE, now) });
                    if let Some(x) = l.paints.iter_mut().find(|x| x.0 == format!("éblouissement {k:?}")) {
                        x.1.force = blind.min(1.0) * 0.6;
                    }
                }
            } else {
                l.clear("éblouissement");
            }
        }
        (m.hp, m.kills) = (hp, kills);
        let name = |g: &Value| g["name"].as_str().unwrap_or("").trim_start_matches("weapon_").replace('_', " ").to_uppercase();
        l.lines = vec![format!("{hp:.0} PV   {:.0} armure", num(&st["armor"]).unwrap_or(0.0))];
        if let Some(g) = gun {
            l.lines.push(match ammo {
                Some((n, _)) => format!("{}  {n:.0}/{:.0}", name(g), num(&g["ammo_reserve"]).unwrap_or(0.0)),
                None => name(g),
            });
        }
        l.lines.push(format!("{:.0} $", num(&st["money"]).unwrap_or(0.0)));
    }
    let bomb = v["round"]["bomb"].as_str().unwrap_or("");
    if bomb != m.bomb {
        m.bomb = bomb.into();
        l.clear("bombe");
        match bomb {
            "planted" => m.bomb_at = Some(now),
            "defused" => burst(l, "désamorcée", BLUE, 3.0, now),
            "exploded" => burst(l, "explosion", Rgb::new(255, 80, 0), 2.5, now),
            _ => {}
        }
        if bomb != "planted" {
            m.bomb_at = None;
        }
    }
    if let Some(t) = m.bomb_at {
        // Quarante secondes : le battement s'accélère à la fin.
        let hz = if now.saturating_duration_since(t).as_secs() >= 30 { 2.0 } else { 1.0 };
        l.set("bombe tapis", Paint::new(At::Kind(DeviceKind::Mousepad), RED, now).beating(hz));
        l.set("bombe flèches", Paint::new(At::Keys((0x4F..=0x52).collect()), RED, now).beating(hz));
    }
    let win = v["round"]["win_team"].as_str().unwrap_or("");
    if win != m.winner {
        m.winner = win.into();
        if flashes && !win.is_empty() {
            burst(l, "manche", if p["team"] == win { GREEN } else { RED }, 2.5, now);
        }
    }
}

/// Un message de Dota 2.
pub fn dota2(v: &Value, m: &mut Memory, out: &mut Option<Live>, flashes: bool, now: Instant) {
    let l = live(out, "Dota 2", 25, now);
    let h = &v["hero"];
    let (Some(hp), Some(mana)) = (num(&h["health_percent"]), num(&h["mana_percent"])) else {
        l.paints.clear();
        l.lines.clear();
        *m = Memory::default();
        return;
    };
    let alive = h["alive"].as_bool().unwrap_or(true);
    health(l, if alive { hp } else { 0.0 }, now);
    l.set("mana", Paint::bar(digits(), mana, BLUE, now));
    // Sorts prêts : Q, W, E, puis R pour l'ultime.
    let keys = [0x14u8, 0x1A, 0x08];
    let mut n = 0;
    for i in 0..8 {
        let a = &v["abilities"][format!("ability{i}")];
        if a.is_null() || a["passive"] == true {
            continue;
        }
        let key = if a["ultimate"] == true {
            0x15
        } else {
            n += 1;
            match keys.get(n - 1) {
                Some(k) => *k,
                None => continue,
            }
        };
        let ready = alive && a["can_cast"] == true;
        l.set(format!("sort {key}"), Paint::new(At::Keys(vec![key]), if ready { GREEN } else { Rgb::new(60, 0, 0) }, now));
    }
    let kills = v["player"]["kills"].as_i64().unwrap_or(0);
    if flashes {
        if m.alive && !alive {
            burst(l, "mort", RED, 1.5, now);
        }
        if kills > m.kills && m.hp > 0.0 {
            burst(l, "victime", GOLD, 0.9, now);
        }
    }
    (m.hp, m.kills, m.alive) = (hp.max(1.0), kills, alive);
    let t = v["map"]["clock_time"].as_i64().unwrap_or(0);
    let clock = format!("{}{}:{:02}", if t < 0 { "-" } else { "" }, t.abs() / 60, t.abs() % 60);
    l.lines = if alive {
        vec![format!("{hp:.0} % vie   {mana:.0} % mana"), format!("{clock}   {:.0} or", num(&v["player"]["gold"]).unwrap_or(0.0))]
    } else {
        vec![format!("Retour dans {:.0} s", num(&h["respawn_seconds"]).unwrap_or(0.0)), clock]
    };
}

/// Réponse de League of Legends sur le joueur de ce PC.
pub fn lol(v: &Value, m: &mut Memory, out: &mut Option<Live>, flashes: bool, now: Instant) -> bool {
    let c = &v["championStats"];
    let (Some(hp), Some(max)) = (num(&c["currentHealth"]), num(&c["maxHealth"]).filter(|m| *m > 0.0)) else { return false };
    let l = live(out, "League of Legends", 6, now);
    let part = hp / max * 100.0;
    health(l, part, now);
    if let (Some(r), Some(rm)) = (num(&c["resourceValue"]), num(&c["resourceMax"]).filter(|m| *m > 0.0)) {
        let col = match c["resourceType"].as_str() {
            Some("MANA") | None => BLUE,
            Some("ENERGY") => AMBER,
            _ => Rgb::new(220, 60, 30),
        };
        l.set("mana", Paint::bar(digits(), r / rm * 100.0, col, now));
    } else {
        l.clear("mana");
    }
    // Une petite perte de vie est normale en continu : seul un vrai coup se voit.
    if flashes && m.hp - part > 8.0 {
        burst(l, "touché", RED, 0.5, now);
    }
    m.hp = part;
    l.lines = vec![format!("{hp:.0} / {max:.0} PV"), format!("Niveau {:.0}   {:.0} or", num(&v["level"]).unwrap_or(0.0), num(&v["currentGold"]).unwrap_or(0.0))];
    true
}

// ------------------------------------------------------------------ GameSense

#[derive(Default)]
struct Game {
    title: String,
    hold: Option<u64>,
    events: BTreeMap<String, Vec<Value>>,
}

/// Les jeux qui se sont présentés, et ce qu'ils veulent afficher.
#[derive(Default)]
pub struct Sense {
    games: BTreeMap<String, Game>,
}

fn named(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-' || b == b'_'))
}

/// Un objet JSON, ou son texte.
fn object(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        v => v.clone(),
    }
}

fn plain(v: &Value) -> Option<Rgb> {
    let c = |k: &str| v[k].as_f64().map(|x| x.clamp(0.0, 255.0) as u8);
    Some(Rgb::new(c("red")?, c("green")?, c("blue")?))
}

/// Morceau d'une liste « de … à … » qui contient cette valeur.
fn range(list: &[Value], v: f32) -> Option<&Value> {
    list.iter().find(|r| num(&r["low"]).is_none_or(|l| v >= l) && num(&r["high"]).is_none_or(|h| v <= h))
}

fn color_at(spec: &Value, v: f32, depth: u8) -> Option<Rgb> {
    if depth > 4 {
        return None;
    }
    if let Some(l) = spec.as_array() {
        return color_at(&range(l, v)?["color"], v, depth + 1);
    }
    if let Some(g) = spec.get("gradient") {
        return Some(plain(&g["zero"])?.mix(plain(&g["hundred"])?, v / 100.0));
    }
    plain(spec)
}

fn number_at(spec: &Value, key: &str, v: f32, depth: u8) -> f32 {
    match spec.as_array() {
        Some(l) if depth < 4 => range(l, v).map_or(0.0, |r| number_at(&r[key], key, v, depth + 1)),
        _ => num(spec).unwrap_or(0.0),
    }
}

/// Codes HID d'une zone nommée du clavier, dans l'ordre de la documentation de SteelSeries.
#[rustfmt::skip]
fn keys_of(zone: &str) -> Vec<u8> {
    let b = zone.as_bytes();
    if b.len() == 1 && b[0].is_ascii_lowercase() {
        return vec![b[0] - b'a' + 0x04];
    }
    let digit = |s: &str| s.parse::<u8>().ok().filter(|n| *n < 10).map(|n| (n + 9) % 10);
    if let Some(n) = zone.strip_prefix("keyboard-").and_then(digit) {
        return vec![0x1E + n];
    }
    if let Some(n) = zone.strip_prefix("keypad-").and_then(digit) {
        return vec![0x59 + n];
    }
    if let Some(n) = zone.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n)) {
        return vec![0x39 + n];
    }
    let row = |s: &str| s.bytes().map(|c| c - b'a' + 0x04).collect::<Vec<u8>>();
    const NAMED: [(&str, u8); 49] = [
        ("return", 0x28), ("escape", 0x29), ("esc", 0x29), ("backspace", 0x2A), ("tab", 0x2B), ("spacebar", 0x2C), ("dash", 0x2D), ("equal", 0x2E), ("l-bracket", 0x2F),
        ("r-bracket", 0x30), ("backslash", 0x31), ("pound", 0x32), ("semicolon", 0x33), ("quote", 0x34), ("backquote", 0x35), ("comma", 0x36), ("period", 0x37), ("slash", 0x38),
        ("caps", 0x39), ("printscreen", 0x46), ("scrolllock", 0x47), ("pause", 0x48), ("insert", 0x49), ("home", 0x4A), ("pageup", 0x4B), ("delete", 0x4C), ("end", 0x4D),
        ("pagedown", 0x4E), ("rightarrow", 0x4F), ("leftarrow", 0x50), ("downarrow", 0x51), ("uparrow", 0x52), ("keypad-num-lock", 0x53), ("keypad-divide", 0x54),
        ("keypad-times", 0x55), ("keypad-minus", 0x56), ("keypad-plus", 0x57), ("keypad-enter", 0x58), ("keypad-period", 0x63), ("win-menu", 0x65), ("l-ctrl", 0xE0), ("l-shift", 0xE1),
        ("l-alt", 0xE2), ("l-win", 0xE3), ("r-ctrl", 0xE4), ("r-shift", 0xE5), ("r-alt", 0xE6), ("r-win", 0xE7), ("ss-key", 0xF0),
    ];
    if let Some(k) = NAMED.iter().find(|n| n.0 == zone) {
        return vec![k.1];
    }
    match zone {
        "function-keys" => f_row(),
        "number-keys" => digits(),
        "q-row" => row("qwertyuiop"),
        "a-row" => [row("asdfghjkl"), vec![0x33]].concat(),
        "z-row" => [row("zxcvbnm"), vec![0x36, 0x37, 0x38]].concat(),
        "main-keyboard" => [vec![0x35], digits(), vec![0x2D, 0x2E, 0x2A, 0x2B], row("qwertyuiop"), vec![0x2F, 0x30, 0x31, 0x39], row("asdfghjkl"), vec![0x33, 0x34, 0x32, 0x28, 0xE1], row("zxcvbnm"), vec![0x36, 0x37, 0x38, 0xE5, 0xE0, 0xE3, 0xE2, 0x2C, 0xE6, 0xF0, 0xE7, 0x65, 0xE4]].concat(),
        "nav-cluster" => vec![0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E],
        "arrows" => vec![0x4F, 0x50, 0x51, 0x52],
        "keypad" => (0x53..=0x63).collect(),
        "keypad-nums" => (0x59..=0x61).collect(),
        "all" => (0x04..=0x65).chain(0xE0..=0xE7).chain([0xF0]).collect(),
        _ => vec![],
    }
}

const NUMBERS: [&str; 24] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "twenty-one", "twenty-two", "twenty-three", "twenty-four"];

/// Où peindre, d'après le type d'appareil et la zone demandés par le jeu.
fn place(h: &Value) -> Option<At> {
    let kind = h["device-type"].as_str()?;
    let zone = h["zone"].as_str().unwrap_or("");
    let n = || NUMBERS.iter().position(|x| *x == zone);
    match kind {
        "keyboard" | "rgb-per-key-zones" => {
            let keys = match h["custom-zone-keys"].as_array() {
                Some(l) => l.iter().filter_map(|k| k.as_u64()?.try_into().ok()).take(256).collect(),
                None => keys_of(zone),
            };
            (!keys.is_empty()).then_some(At::Keys(keys))
        }
        "headset" => Some(At::Kind(DeviceKind::Headset)),
        "indicator" => Some(At::Kind(DeviceKind::Mousepad)),
        "mouse" => match zone {
            "wheel" => Some(At::Mouse { logo: false }),
            "logo" => Some(At::Mouse { logo: true }),
            _ => None,
        },
        "rgb-zoned-device" => Some(At::Zone { of: 0, n: n()? }),
        k => Some(At::Zone { of: k.strip_prefix("rgb-")?.strip_suffix("-zone")?.parse().ok().filter(|n| *n > 0)?, n: n()? }),
    }
}

/// Texte d'une ligne d'écran : la valeur, un champ du message, ou rien.
fn screen_text(line: &Value, v: &Value, frame: &Value) -> String {
    let show = |x: &Value| match x {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    };
    let body = match (line["arg"].as_str(), line["context-frame-key"].as_str()) {
        (Some("(value: self)"), _) | (None, None) => show(v),
        (Some(a), _) => a.strip_prefix('(').and_then(|a| a.strip_suffix(": (context-frame: self))")).map_or(String::new(), |k| show(&frame[k])),
        (None, Some(k)) => show(&frame[k]),
    };
    format!("{}{body}{}", line["prefix"].as_str().unwrap_or(""), line["suffix"].as_str().unwrap_or("")).chars().take(120).collect()
}

fn image(v: &Value) -> Option<Box<ScreenBits>> {
    let l = v.as_array().filter(|l| l.len() == 640)?;
    let b: Vec<u8> = l.iter().map(|x| x.as_i64().unwrap_or(0) as u8).collect();
    Some(Box::new(b.try_into().ok()?))
}

fn grid(v: &Value) -> Option<Vec<Rgb>> {
    let l = v.as_array().filter(|l| l.len() == 132)?;
    let c = |x: &Value| x.as_f64().unwrap_or(0.0).clamp(0.0, 255.0) as u8;
    Some(l.iter().map(|p| Rgb::new(c(&p[0]), c(&p[1]), c(&p[2]))).collect())
}

impl Sense {
    /// Traite une demande. Retourne le code HTTP et la réponse.
    pub fn handle(&mut self, path: &str, body: &Value, out: &mut Option<Live>, now: Instant) -> (u16, Value) {
        let bad = |t: &str| (400, json!({ "error": t }));
        let Some(game) = named(&body["game"]).map(str::to_string) else { return bad("Game string not specified") };
        let what = path.trim_start_matches('/').to_string();
        let ok = || (200, json!({ (what.as_str()): body }));
        if !self.games.contains_key(&game) {
            if self.games.len() >= 64 {
                return bad("Events for too many games have been registered recently, please try again later");
            }
            self.games.insert(game.clone(), Game::default());
        }
        let g = self.games.get_mut(&game).unwrap();
        let title = |g: &Game| if g.title.is_empty() { game.clone() } else { g.title.clone() };
        match what.as_str() {
            "game_metadata" => {
                g.title = body["game_display_name"].as_str().unwrap_or("").chars().take(60).collect();
                g.hold = body["deinitialize_timer_length_ms"].as_u64().map(|ms| ms.clamp(1000, 60_000).div_ceil(1000));
                ok()
            }
            "register_game_event" | "bind_game_event" => {
                let Some(e) = named(&body["event"]) else { return bad("Game or event string not specified") };
                let handlers: Vec<Value> = body["handlers"].as_array().into_iter().flatten().take(64).map(object).collect();
                if what == "bind_game_event" && handlers.is_empty() {
                    return bad("One or more handlers must be specified for binding");
                }
                if g.events.len() < 256 || g.events.contains_key(e) {
                    // Se présenter de nouveau n'efface pas ce qui était déjà prévu.
                    let slot = g.events.entry(e.into()).or_default();
                    if !handlers.is_empty() {
                        *slot = handlers;
                    }
                }
                ok()
            }
            "game_event" => {
                let Some(e) = named(&body["event"]) else { return bad("Game or event string not specified") };
                if body["data"].is_null() {
                    return bad("GameEvent data member is empty");
                }
                let l = live(out, &title(g), g.hold.unwrap_or(15), now);
                Self::event(g, e, &object(&body["data"]), l, now);
                ok()
            }
            "multiple_game_events" => {
                let l = live(out, &title(g), g.hold.unwrap_or(15), now);
                for x in body["events"].as_array().into_iter().flatten().take(256) {
                    if let Some(e) = named(&x["event"]) {
                        Self::event(g, e, &object(&x["data"]), l, now);
                    }
                }
                ok()
            }
            "game_heartbeat" => {
                let t = title(g);
                if let Some(l) = out.as_mut().filter(|l| l.name == t) {
                    l.seen = now;
                }
                ok()
            }
            "stop_game" | "remove_game" => {
                let t = title(g);
                if out.as_ref().is_some_and(|l| l.name == t) {
                    *out = None;
                }
                if what == "remove_game" {
                    self.games.remove(&game);
                }
                ok()
            }
            "remove_game_event" => {
                let Some(e) = named(&body["event"]) else { return bad("Game or event string not specified") };
                if g.events.remove(e).is_none() {
                    return bad("That event is not registered");
                }
                if let Some(l) = out {
                    l.clear(&format!("{e} "));
                }
                ok()
            }
            _ => (404, json!({ "error": "Not found" })),
        }
    }

    fn event(g: &Game, e: &str, data: &Value, l: &mut Live, now: Instant) {
        let (raw, frame) = (&data["value"], object(&data["frame"]));
        let v = num(raw).or_else(|| raw.as_str().and_then(|s| s.parse().ok())).or_else(|| raw.as_bool().map(|b| b as u8 as f32)).unwrap_or(0.0);
        for (i, h) in g.events.get(e).into_iter().flatten().enumerate() {
            let id = format!("{e} {i}");
            match h["mode"].as_str().unwrap_or("color") {
                "screen" => {
                    if !h["device-type"].as_str().is_some_and(|d| d == "screened" || d == "screened-128x40") {
                        continue;
                    }
                    if let Some(b) = image(&frame["image-data-128x40"]) {
                        (l.bits, l.until) = (Some(b), None);
                        continue;
                    }
                    let list = h["datas"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                    // Soit des images, soit des tranches de valeurs qui en contiennent.
                    let list = if list.first().is_some_and(|d| d.get("datas").is_some()) { range(list, v).and_then(|r| r["datas"].as_array()).map(Vec::as_slice).unwrap_or(&[]) } else { list };
                    let Some(d) = list.first() else { continue };
                    let ms = d["length-millis"].as_u64().unwrap_or(0).min(600_000);
                    l.until = (ms > 0).then(|| now + Duration::from_millis(ms));
                    l.bits = image(&d["image-data"]);
                    (l.lines, l.bar) = (vec![], None);
                    let lines = d["lines"].as_array().cloned().unwrap_or_else(|| vec![d.clone()]);
                    for x in lines.iter().take(3) {
                        if x["has-progress-bar"] == true {
                            let k = screen_text(&json!({ "arg": x["arg"], "context-frame-key": x["context-frame-key"] }), raw, &frame);
                            l.bar = Some(k.parse::<f32>().unwrap_or(0.0) / 100.0);
                        } else {
                            l.lines.push(screen_text(x, raw, &frame));
                        }
                    }
                }
                "bitmap" | "partial-bitmap" => {
                    if let Some(c) = grid(&frame["bitmap"]) {
                        l.set(id, Paint::new(At::Grid(Arc::new(c)), Rgb::BLACK, now));
                    }
                }
                mode => {
                    let Some(at) = place(h) else { continue };
                    let c = if mode == "context-color" { h["context-frame-key"].as_str().and_then(|k| plain(&frame[k])) } else { color_at(&h["color"], v, 0) };
                    let Some(mut c) = c else { continue };
                    // Une couleur simple veut dire « allumé si la valeur n'est pas nulle ».
                    if mode == "color" && plain(&h["color"]).is_some() && v == 0.0 {
                        c = Rgb::BLACK;
                    }
                    let fill = match mode {
                        "percent" => Fill::Percent,
                        "count" => Fill::Count,
                        _ => Fill::Full,
                    };
                    let beat = number_at(&h["rate"]["frequency"], "frequency", v, 0).max(0.0);
                    let beats = number_at(&h["rate"]["repeat_limit"], "repeat_limit", v, 0).max(0.0) as u32;
                    l.set(id, Paint { fill, value: v, beat, beats, ..Paint::new(at, c, now) });
                }
            }
        }
    }
}

// ------------------------------------------------------------------- Serveur

/// Ports essayés l'un après l'autre. Le premier est celui de la documentation de SteelSeries.
const PORTS: std::ops::RangeInclusive<u16> = 27301..=27309;

/// Ce que montre la page Jeux.
#[derive(Debug, Clone, Default)]
pub struct Status {
    pub port: Option<u16>,
    /// Les jeux GameSense trouvent OpenPeriph, ou la raison du contraire.
    pub sense: Option<Result<(), String>>,
    /// Dernier message reçu de chaque jeu.
    pub heard: BTreeMap<String, Instant>,
}

#[derive(Default)]
struct Hub {
    sense: Sense,
    cs2: Memory,
    dota2: Memory,
}

pub struct Request {
    pub method: String,
    pub path: String,
    host: String,
    /// Clé de la télécommande.
    pub key: String,
    /// Une page Web se trahit par cet en-tête.
    origin: bool,
    pub close: bool,
    pub body: Vec<u8>,
}

/// Lit une demande HTTP. `None` : connexion finie ou message abusif.
pub fn read(r: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    r.by_ref().take(4096).read_line(&mut line).ok().filter(|n| *n > 0)?;
    let mut p = line.split_whitespace();
    let mut q = Request { method: p.next()?.into(), path: p.next()?.split('?').next()?.into(), host: String::new(), key: String::new(), origin: false, close: p.next()? == "HTTP/1.0", body: vec![] };
    let mut size = 0usize;
    for _ in 0..64 {
        line.clear();
        r.by_ref().take(8192).read_line(&mut line).ok().filter(|n| *n > 0)?;
        let l = line.trim_end();
        if l.is_empty() {
            if size > 512 * 1024 {
                return None;
            }
            q.body = vec![0; size];
            r.read_exact(&mut q.body).ok()?;
            return Some(q);
        }
        let (k, v) = l.split_once(':')?;
        match k.to_ascii_lowercase().as_str() {
            "content-length" => size = v.trim().parse().ok()?,
            "host" => q.host = v.trim().to_ascii_lowercase(),
            "x-cle" => q.key = v.trim().into(),
            "origin" => q.origin = true,
            "connection" => q.close |= v.trim().eq_ignore_ascii_case("close"),
            // Aucun jeu connu n'envoie en morceaux.
            "transfer-encoding" => return None,
            _ => {}
        }
    }
    None
}

fn answer(q: &Request, shared: &Shared, hub: &Mutex<Hub>) -> (u16, Value) {
    let host = q.host.rsplit_once(':').map_or(q.host.as_str(), |h| h.0);
    if q.origin || !matches!(host, "127.0.0.1" | "localhost") {
        return (403, json!({ "error": "réservé aux jeux de ce PC" }));
    }
    if q.path == "/supports_multiple_game_events" {
        return (200, json!({}));
    }
    if q.method != "POST" {
        return (404, json!({ "error": "Not found" }));
    }
    let Ok(v) = serde_json::from_slice::<Value>(&q.body) else { return (400, json!({ "error": "Game or event string not specified" })) };
    let mut hub = hub.lock().unwrap_or_else(|p| p.into_inner());
    let mut s = shared.lock();
    let s = &mut *s;
    let now = Instant::now();
    let flashes = s.cfg.games.flashes;
    if let Some(game) = q.path.strip_prefix("/jeu/") {
        if s.cfg.games.token.is_empty() || v["auth"]["token"] != s.cfg.games.token.as_str() {
            return (403, json!({}));
        }
        match game {
            "cs2" => cs2(&v, &mut hub.cs2, &mut s.live, flashes, now),
            "dota2" => dota2(&v, &mut hub.dota2, &mut s.live, flashes, now),
            _ => return (404, json!({})),
        }
        heard(s, now);
        return (200, json!({}));
    }
    let r = hub.sense.handle(&q.path, &v, &mut s.live, now);
    if r.0 == 200 {
        heard(s, now);
    }
    r
}

fn heard(s: &mut State, now: Instant) {
    let Some(n) = s.live.as_ref().map(|l| l.name.clone()) else { return };
    if s.games.heard.insert(n.clone(), now).is_none() {
        s.note(format!("Jeux en direct : {n} parle à OpenPeriph"));
    }
}

fn talk(t: TcpStream, shared: Shared, hub: Arc<Mutex<Hub>>) {
    let _ = t.set_nonblocking(false);
    let _ = t.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = t.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = t.set_nodelay(true);
    let Ok(mut w) = t.try_clone() else { return };
    let mut r = BufReader::new(t);
    while let Some(q) = read(&mut r) {
        let (code, body) = answer(&q, &shared, &hub);
        let body = body.to_string();
        let name = match code { 200 => "OK", 403 => "Forbidden", 404 => "Not Found", _ => "Bad Request" };
        let head = format!("HTTP/1.1 {code} {name}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n", body.len(), if q.close { "close" } else { "keep-alive" });
        if w.write_all((head + &body).as_bytes()).is_err() || q.close || shared.flags.quit.load(Relaxed) || !shared.lock().cfg.games.on {
            return;
        }
    }
}

/// Fil principal : ouvre le serveur quand l'utilisateur le veut, et le referme sinon.
pub fn run(shared: Shared) {
    let mut server: Option<TcpListener> = None;
    let hub: Arc<Mutex<Hub>> = Default::default();
    let open = Arc::new(AtomicUsize::new(0));
    let mut check = Instant::now() - Duration::from_secs(60);
    let mut league = (Instant::now(), false, Memory::default());
    while !shared.flags.quit.load(Relaxed) {
        let (on, demo) = {
            let s = shared.lock();
            (s.cfg.games.on, s.demo)
        };
        if on != server.is_some() {
            if on {
                server = PORTS.chain([0]).find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok()).filter(|l| l.set_nonblocking(true).is_ok());
                check = Instant::now() - Duration::from_secs(60);
            } else {
                server = None;
                unpublish();
            }
            let port = server.as_ref().and_then(|l| Some(l.local_addr().ok()?.port()));
            let mut s = shared.lock();
            s.games = Status { port, ..Default::default() };
            if on {
                if s.cfg.games.token.is_empty() {
                    s.cfg.games.token = token();
                    s.touch();
                }
                s.note(match port {
                    Some(p) => format!("Jeux en direct : à l'écoute sur ce PC, port {p}"),
                    None => "Jeux en direct : aucun port libre".into(),
                });
            } else {
                s.live = None;
            }
        }
        let port = shared.lock().games.port;
        if let (Some(p), true) = (port, check.elapsed() > Duration::from_secs(5)) {
            check = Instant::now();
            let open: Vec<String> = platform::processes();
            let gg = open.iter().any(|p| p.starts_with("steelseriesgg") || p.starts_with("steelseriesengine"));
            let r = if demo { Err("mode démo".to_string()) } else if gg { Err("SteelSeries GG est ouvert et garde ces jeux pour lui".into()) } else { publish(p) };
            // Un port différent d'hier : les fichiers déjà posés dans les jeux suivent.
            let tok = shared.lock().cfg.games.token.clone();
            for g in Gsi::ALL {
                if let Some(d) = g.folder().filter(|d| !demo && d.join(FILE).exists() && !g.linked(d, p, &tok)) {
                    let _ = std::fs::write(d.join(FILE), g.file(p, &tok));
                }
            }
            shared.lock().games.sense = Some(r);
            league.1 = open.iter().any(|p| p == "league of legends.exe");
        }
        if server.is_some() && league.1 && league.0.elapsed() > Duration::from_millis(400) {
            league.0 = Instant::now();
            if let Ok(v) = ask_league() {
                let mut s = shared.lock();
                let s = &mut *s;
                let flashes = s.cfg.games.flashes;
                if lol(&v, &mut league.2, &mut s.live, flashes, Instant::now()) {
                    heard(s, Instant::now());
                }
            }
        }
        let Some(l) = &server else {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        match l.accept() {
            Ok((t, from)) if from.ip().is_loopback() && open.load(Relaxed) < 24 => {
                open.fetch_add(1, Relaxed);
                let (sh, h, n) = (shared.clone(), hub.clone(), open.clone());
                let r = std::thread::Builder::new().name("jeu".into()).spawn(move || {
                    talk(t, sh, h);
                    n.fetch_sub(1, Relaxed);
                });
                if r.is_err() {
                    open.fetch_sub(1, Relaxed);
                }
            }
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(15)),
        }
    }
    unpublish();
}

pub fn token() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Le jeu n'accepte que des questions venues de ce PC, avec un certificat fait par Riot.
fn ask_league() -> Result<Value, String> {
    let (mut h, _) = crate::drivers::reseau::pinned(std::net::Ipv4Addr::LOCALHOST, 2999, "").map_err(|e| e.to_string())?;
    h.call("GET", "/liveclientdata/activeplayer", None)
}

/// Fichier où les jeux GameSense lisent l'adresse à utiliser.
fn props() -> PathBuf {
    let base = if cfg!(windows) && !cfg!(test) { std::env::var_os("ProgramData").map(PathBuf::from) } else { None };
    base.unwrap_or_else(Config::dir).join("SteelSeries").join("SteelSeries Engine 3").join("coreProps.json")
}

const MARK: &str = "OpenPeriph";

fn publish(port: u16) -> Result<(), String> {
    let (f, want) = (props(), json!({ "address": format!("127.0.0.1:{port}"), "application": MARK }).to_string());
    if std::fs::read_to_string(&f).is_ok_and(|t| t == want) {
        return Ok(());
    }
    let bad = |e: std::io::Error| format!("Windows refuse d'écrire l'adresse : {e}");
    std::fs::create_dir_all(f.parent().unwrap()).map_err(bad)?;
    // L'adresse laissée par GG revient quand OpenPeriph se retire.
    if std::fs::read_to_string(&f).is_ok_and(|t| !t.contains(MARK)) {
        let _ = std::fs::copy(&f, f.with_extension("json.avant"));
    }
    std::fs::write(&f, want).map_err(bad)
}

fn unpublish() {
    let f = props();
    if std::fs::read_to_string(&f).is_ok_and(|t| t.contains(MARK)) {
        let _ = std::fs::remove_file(&f);
        let _ = std::fs::rename(f.with_extension("json.avant"), &f);
    }
}

// ---------------------------------------------------- Jeux de Valve sur Steam

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gsi {
    Cs2,
    Dota2,
}

const FILE: &str = "gamestate_integration_openperiph.cfg";

impl Gsi {
    pub const ALL: [Gsi; 2] = [Gsi::Cs2, Gsi::Dota2];
    pub fn name(self) -> &'static str {
        match self {
            Gsi::Cs2 => "Counter-Strike 2",
            Gsi::Dota2 => "Dota 2",
        }
    }
    /// Dossier où ce jeu cherche ces fichiers, s'il est installé.
    pub fn folder(self) -> Option<PathBuf> {
        let steam = platform::steam()?;
        let mut libs = vec![steam.clone()];
        libs.extend(std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")).map(|t| libraries(&t)).unwrap_or_default());
        let (game, cfg): (&str, &[&str]) = match self {
            Gsi::Cs2 => ("Counter-Strike Global Offensive", &["game", "csgo", "cfg"]),
            Gsi::Dota2 => ("dota 2 beta", &["game", "dota", "cfg"]),
        };
        let d = libs.into_iter().map(|l| cfg.iter().fold(l.join("steamapps").join("common").join(game), |p, x| p.join(x))).find(|d| d.is_dir())?;
        Some(if self == Gsi::Dota2 { d.join("gamestate_integration") } else { d })
    }
    fn file(self, port: u16, token: &str) -> String {
        let (path, data) = match self {
            Gsi::Cs2 => ("cs2", ["provider", "map", "round", "player_id", "player_state", "player_weapons"].as_slice()),
            Gsi::Dota2 => ("dota2", ["provider", "map", "player", "hero", "abilities"].as_slice()),
        };
        let data: String = data.iter().map(|d| format!("        \"{d}\" \"1\"\n")).collect();
        format!("\"OpenPeriph\"\n{{\n    \"uri\" \"http://127.0.0.1:{port}/jeu/{path}\"\n    \"timeout\" \"2.0\"\n    \"buffer\" \"0.05\"\n    \"throttle\" \"0.1\"\n    \"heartbeat\" \"10.0\"\n    \"auth\"\n    {{\n        \"token\" \"{token}\"\n    }}\n    \"data\"\n    {{\n{data}    }}\n}}\n")
    }
    pub fn linked(self, dir: &Path, port: u16, token: &str) -> bool {
        std::fs::read_to_string(dir.join(FILE)).is_ok_and(|t| t == self.file(port, token))
    }
    /// Pose ou retire le petit fichier qui dit au jeu où envoyer l'état de la partie.
    pub fn link(self, on: bool, port: u16, token: &str) -> Result<(), String> {
        let d = self.folder().ok_or("jeu introuvable dans tes bibliothèques Steam")?;
        if on {
            std::fs::create_dir_all(&d).and_then(|_| std::fs::write(d.join(FILE), self.file(port, token))).map_err(|e| e.to_string())
        } else {
            std::fs::remove_file(d.join(FILE)).map_err(|e| e.to_string())
        }
    }
}

/// Dossiers de jeux de Steam, d'après « libraryfolders.vdf ».
fn libraries(t: &str) -> Vec<PathBuf> {
    t.lines()
        .filter_map(|l| {
            let mut p = l.trim().split('"').filter(|x| !x.trim().is_empty());
            (p.next()? == "path").then(|| p.next().map(|x| PathBuf::from(x.replace("\\\\", "\\"))))?
        })
        .collect()
}

// ------------------------------------------------------------ Partie simulée

/// Une fausse partie d'une vingtaine de secondes, pour voir l'effet sans lancer de jeu.
pub fn show(shared: Shared) {
    let mut m = Memory::default();
    let step = |hp: i32, clip: i32, kills: i32, bomb: &str, flash: i32, win: &str| {
        json!({
            "provider": { "steamid": "1" },
            "round": { "bomb": bomb, "win_team": win },
            "player": { "steamid": "1", "team": "CT", "activity": "playing",
                "state": { "health": hp, "armor": hp, "money": 3200, "round_kills": kills, "flashed": flash },
                "weapons": { "weapon_0": { "name": "weapon_m4a1", "state": "active", "ammo_clip": clip, "ammo_clip_max": 30, "ammo_reserve": 90 } } }
        })
    };
    let mut list = vec![];
    (0..10).for_each(|i| list.push(step(100, 30 - i * 2, 0, "", 0, "")));
    (0..10).for_each(|i| list.push(step(74, 10 - i / 2, 1, "", 0, "")));
    (0..8).for_each(|_| list.push(step(74, 30, 1, "planted", 0, "")));
    (0..5).for_each(|i| list.push(step(74, 30, 1, "planted", 255 - i * 50, "")));
    (0..14).for_each(|i| list.push(step(18, 24 - i, 1 + (i > 6) as i32, "planted", 0, "")));
    (0..10).for_each(|_| list.push(step(18, 9, 2, "defused", 0, "CT")));
    for v in list {
        {
            let mut s = shared.lock();
            if shared.flags.quit.load(Relaxed) || !s.games_show {
                break;
            }
            let s = &mut *s;
            let flashes = s.cfg.games.flashes;
            cs2(&v, &mut m, &mut s.live, flashes, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(380));
    }
    let mut s = shared.lock();
    s.games_show = false;
    s.live = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(kind: DeviceKind) -> DeviceDesc {
        crate::drivers::demo().iter().find(|d| d.desc().kind == kind).unwrap().desc().clone()
    }
    /// Image d'un appareil, partie posée sur un fond gris.
    fn seen(l: &Live, d: &DeviceDesc, now: Instant) -> Vec<Rgb> {
        let mut f = vec![Rgb::new(50, 50, 50); d.leds.len()];
        l.draw(&mut f, d, false, false, 1.0, now);
        f
    }
    fn key(f: &[Rgb], hid: u8) -> Rgb {
        f[crate::drivers::steelseries::led_of(hid).unwrap()]
    }
    fn sense(s: &mut Sense, out: &mut Option<Live>, path: &str, v: Value, now: Instant) -> u16 {
        s.handle(path, &v, out, now).0
    }

    #[test]
    fn exemples_de_la_documentation_gamesense() {
        let (mut s, mut out, now) = (Sense::default(), None, Instant::now());
        let (kb, hs) = (desc(DeviceKind::Keyboard), desc(DeviceKind::Headset));
        let grad = json!({ "gradient": { "zero": { "red": 255, "green": 0, "blue": 0 }, "hundred": { "red": 0, "green": 255, "blue": 0 } } });
        let rate = json!({ "frequency": [{ "low": 1, "high": 10, "frequency": 10 }, { "low": 11, "high": 20, "frequency": 5 }] });
        assert_eq!(sense(&mut s, &mut out, "/game_metadata", json!({ "game": "ADVENTURE", "game_display_name": "Mon aventure", "deinitialize_timer_length_ms": 3000 }), now), 200);
        let bind = json!({ "game": "ADVENTURE", "event": "HEALTH", "min_value": 0, "max_value": 100, "icon_id": 1, "handlers": [
            { "device-type": "keyboard", "zone": "function-keys", "color": grad, "mode": "percent", "rate": rate },
            { "device-type": "headset", "zone": "earcups", "mode": "color", "color": [{ "low": 0, "high": 10, "color": { "red": 255, "green": 0, "blue": 0 } }, { "low": 11, "high": 100, "color": grad }] },
            { "device-type": "screened", "zone": "one", "mode": "screen", "datas": [{ "lines": [{ "has-text": true, "prefix": "Vie ", "suffix": " %" }, { "has-progress-bar": true }] }] },
        ] });
        assert_eq!(sense(&mut s, &mut out, "/bind_game_event", bind, now), 200);
        assert!(out.is_none(), "rien ne s'affiche avant le premier évènement");
        // « data » peut aussi être du texte.
        assert_eq!(sense(&mut s, &mut out, "/game_event", json!({ "game": "ADVENTURE", "event": "HEALTH", "data": "{\"value\": 75}" }), now), 200);
        let l = out.as_ref().unwrap();
        assert_eq!((l.name.as_str(), l.hold.as_secs()), ("Mon aventure", 3));
        let f = seen(l, &kb, now);
        let c = Rgb::new(64, 191, 0);
        assert_eq!(key(&f, 0x3A), c);
        assert_eq!((key(&f, 0x42), key(&f, 0x43)), (c, Rgb::BLACK), "neuf touches sur douze");
        assert_eq!(key(&f, 0x04), Rgb::new(50, 50, 50), "le reste garde son effet");
        assert_eq!(seen(l, &hs, now), [c; 2]);
        assert_eq!((l.lines.clone(), l.bar), (vec!["Vie 75 %".to_string()], Some(0.75)));
        assert!(l.screen(0.0).unwrap().iter().any(|b| *b != 0));
        // Presque mort : ça bat, mais jamais plus de deux fois par seconde.
        sense(&mut s, &mut out, "/game_event", json!({ "game": "ADVENTURE", "event": "HEALTH", "data": { "value": 8 } }), now);
        let l = out.as_ref().unwrap();
        let on = |ms: u64| key(&seen(l, &kb, now + Duration::from_millis(ms)), 0x3A) != Rgb::BLACK;
        assert_eq!([on(0), on(200), on(300), on(499), on(501)], [true, true, false, false, true]);
        // Fin de partie, ou plus de nouvelles.
        assert!(!l.over(now + Duration::from_secs(2)) && l.over(now + Duration::from_secs(4)));
        sense(&mut s, &mut out, "/stop_game", json!({ "game": "ADVENTURE" }), now);
        assert!(out.is_none());
    }

    #[test]
    fn autres_formes_gamesense() {
        let (mut s, mut out, now) = (Sense::default(), None, Instant::now());
        let (kb, ms) = (desc(DeviceKind::Keyboard), desc(DeviceKind::Mouse));
        let white = json!({ "red": 255, "green": 255, "blue": 255 });
        let bind = |e: &str, h: Value| json!({ "game": "G", "event": e, "handlers": [h] });
        sense(&mut s, &mut out, "/bind_game_event", bind("N", json!({ "device-type": "rgb-per-key-zones", "custom-zone-keys": [26, 4, 22, 7], "mode": "count", "color": white })), now);
        sense(&mut s, &mut out, "/bind_game_event", bind("Z", json!({ "device-type": "rgb-2-zone", "zone": "two", "mode": "context-color", "context-frame-key": "c" })), now);
        sense(&mut s, &mut out, "/bind_game_event", bind("B", json!({ "device-type": "rgb-per-key-zones", "mode": "bitmap" }).to_string().into()), now);
        let mut g = vec![json!([0, 0, 0]); 132];
        g[0] = json!([1, 2, 3]);
        let v = json!({ "game": "G", "events": [
            { "event": "N", "data": { "value": 2 } },
            { "event": "Z", "data": { "frame": { "c": { "red": 7, "green": 8, "blue": 9 } } } },
            { "event": "B", "data": { "frame": { "bitmap": g } } },
        ] });
        assert_eq!(sense(&mut s, &mut out, "/multiple_game_events", v, now), 200);
        let l = out.as_ref().unwrap();
        let f = seen(l, &kb, now);
        assert_eq!([0x1A, 0x04, 0x16, 0x07].map(|h| key(&f, h)), [Rgb::WHITE, Rgb::WHITE, Rgb::BLACK, Rgb::BLACK], "les touches comptées passent au-dessus de l'image");
        assert_eq!(key(&f, 0x29), Rgb::new(1, 2, 3), "Échap, en haut à gauche");
        assert_eq!(seen(l, &ms, now)[1], Rgb::new(7, 8, 9));
        assert_ne!(seen(l, &ms, now)[0], Rgb::new(7, 8, 9));
        // Demandes mal faites.
        for (p, v) in [("/game_event", json!({ "event": "N" })), ("/game_event", json!({ "game": "minuscule", "event": "N", "data": {} })), ("/game_event", json!({ "game": "G", "event": "N" })), ("/bind_game_event", json!({ "game": "G", "event": "N" })), ("/remove_game_event", json!({ "game": "G", "event": "INCONNU" }))] {
            assert_eq!(sense(&mut s, &mut out, p, v.clone(), now), 400, "{p} {v}");
        }
        assert_eq!(sense(&mut s, &mut out, "/autre", json!({ "game": "G" }), now), 404);
        for z in ["a", "z", "keyboard-1", "keyboard-0", "f12", "keypad-9", "main-keyboard", "all", "return"] {
            assert!(!keys_of(z).is_empty(), "{z}");
        }
        assert_eq!((keys_of("keyboard-1"), keys_of("keyboard-0"), keys_of("f12"), keys_of("keypad-0")), (vec![0x1E], vec![0x27], vec![0x45], vec![0x62]));
        assert!(keys_of("é").is_empty() && keys_of("").is_empty());
    }

    fn partie(hp: i32, clip: i32, kills: i32, bomb: &str, me: &str) -> Value {
        json!({ "provider": { "steamid": "7" }, "round": { "bomb": bomb }, "player": { "steamid": me, "name": "Ami", "activity": "playing",
            "state": { "health": hp, "armor": 50, "money": 800, "round_kills": kills, "flashed": 0 },
            "weapons": { "weapon_0": { "name": "weapon_knife", "state": "holstered" }, "weapon_1": { "name": "weapon_ak47", "state": "active", "ammo_clip": clip, "ammo_clip_max": 30, "ammo_reserve": 90 } } } })
    }

    #[test]
    fn counter_strike() {
        let (mut m, mut out, now) = (Memory::default(), None, Instant::now());
        let (kb, hs, pad) = (desc(DeviceKind::Keyboard), desc(DeviceKind::Headset), desc(DeviceKind::Mousepad));
        cs2(&partie(100, 15, 0, "", "7"), &mut m, &mut out, true, now);
        let l = out.as_ref().unwrap();
        let f = seen(l, &kb, now);
        assert_eq!((key(&f, 0x3A), key(&f, 0x45)), (GREEN, GREEN));
        assert_eq!((key(&f, 0x1E), key(&f, 0x22), key(&f, 0x23)), (AMBER, AMBER, Rgb::BLACK), "demi-chargeur : cinq chiffres");
        assert_eq!(l.lines, ["100 PV   50 armure", "AK47  15/90", "800 $"]);
        // Touché : éclat rouge sur le casque, qui s'efface.
        let t = now + Duration::from_secs(1);
        cs2(&partie(60, 15, 0, "", "7"), &mut m, &mut out, true, t);
        let l = out.as_mut().unwrap();
        let (hit, after) = (seen(l, &hs, t)[0], seen(l, &hs, t + Duration::from_millis(600))[0]);
        assert!(hit.r > 220 && hit.g < 60 && after.g > 100, "{hit:?} {after:?}");
        l.tidy(t + Duration::from_millis(600));
        assert!(!l.paints.iter().any(|p| p.0.starts_with("éclat")));
        // Bombe posée : le tapis bat, puis tout s'arrête quand elle est désamorcée.
        cs2(&partie(60, 15, 0, "planted", "7"), &mut m, &mut out, true, t);
        let l = out.as_ref().unwrap();
        assert_ne!(seen(l, &pad, t)[0], seen(l, &pad, t + Duration::from_millis(700))[0]);
        cs2(&partie(60, 15, 0, "defused", "7"), &mut m, &mut out, true, t);
        assert!(!out.as_ref().unwrap().paints.iter().any(|p| p.0.starts_with("bombe")));
        // Mort : la vie d'un coéquipier observé n'est pas affichée.
        cs2(&partie(90, 15, 2, "", "8"), &mut m, &mut out, true, t);
        assert!(!out.as_ref().unwrap().paints.iter().any(|p| p.0 == "vie"));
        // Menu : plus rien.
        cs2(&json!({ "provider": { "steamid": "7" }, "player": { "steamid": "7", "activity": "menu" } }), &mut m, &mut out, true, t);
        assert!(!out.as_ref().unwrap().busy());
        // Sans éclats.
        cs2(&partie(100, 15, 0, "", "7"), &mut m, &mut out, false, t);
        cs2(&partie(10, 15, 3, "", "7"), &mut m, &mut out, false, t);
        assert!(!out.as_ref().unwrap().paints.iter().any(|p| p.0.starts_with("éclat")));
    }

    #[test]
    fn dota_et_league() {
        let (mut m, mut out, now) = (Memory::default(), None, Instant::now());
        let kb = desc(DeviceKind::Keyboard);
        let v = json!({ "hero": { "health_percent": 100, "mana_percent": 50, "alive": true }, "map": { "clock_time": -75 }, "player": { "kills": 0, "gold": 600 },
            "abilities": { "ability0": { "can_cast": true }, "ability1": { "can_cast": false }, "ability2": { "passive": true }, "ability3": { "can_cast": true, "ultimate": true } } });
        dota2(&v, &mut m, &mut out, true, now);
        let l = out.as_ref().unwrap();
        let f = seen(l, &kb, now);
        assert_eq!((key(&f, 0x14), key(&f, 0x1A).g, key(&f, 0x15)), (GREEN, 0, GREEN));
        assert_eq!((key(&f, 0x22), key(&f, 0x23)), (BLUE, Rgb::BLACK));
        assert_eq!(l.lines[1], "-1:15   600 or");
        dota2(&json!({ "map": {} }), &mut m, &mut out, true, now);
        assert!(!out.as_ref().unwrap().busy());
        let v = json!({ "level": 6, "currentGold": 1234.5, "championStats": { "currentHealth": 500.0, "maxHealth": 1000.0, "resourceValue": 30.0, "resourceMax": 100.0, "resourceType": "ENERGY" } });
        assert!(lol(&v, &mut m, &mut out, true, now));
        let l = out.as_ref().unwrap();
        assert_eq!((l.name.as_str(), l.lines[0].as_str()), ("League of Legends", "500 / 1000 PV"));
        assert_eq!(key(&seen(l, &kb, now), 0x20), AMBER);
        assert!(!lol(&json!({ "errorCode": "RESOURCE_NOT_FOUND" }), &mut m, &mut out, true, now));
    }

    fn ask(port: u16, head: &str, path: &str, body: &str) -> (u16, String) {
        let mut t = TcpStream::connect(("127.0.0.1", port)).unwrap();
        t.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        write!(t, "POST {path} HTTP/1.1\r\n{head}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut r = String::new();
        let _ = t.read_to_string(&mut r);
        (r.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), r)
    }

    #[test]
    fn serveur_reserve_aux_jeux_de_ce_pc() {
        let shared = Shared::new(Config::default());
        let sh = shared.clone();
        let t = std::thread::spawn(move || run(sh));
        let until = |f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(5), "trop long");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        std::thread::sleep(Duration::from_millis(100));
        assert!(shared.lock().games.port.is_none(), "fermé tant qu'on ne l'a pas demandé");
        shared.lock().cfg.games.on = true;
        until(&|| shared.lock().games.sense.is_some());
        let (port, token) = {
            let s = shared.lock();
            (s.games.port.unwrap(), s.cfg.games.token.clone())
        };
        assert_eq!(token.len(), 32);
        assert!(std::fs::read_to_string(props()).unwrap().contains(&format!("127.0.0.1:{port}")));
        let me = format!("Host: 127.0.0.1:{port}\r\n");
        let mut v = partie(80, 20, 0, "", "7");
        assert_eq!(ask(port, &me, "/jeu/cs2", &v.to_string()).0, 403, "sans le mot de passe");
        v["auth"] = json!({ "token": token });
        assert_eq!(ask(port, &format!("{me}Origin: https://exemple.com\r\n"), "/jeu/cs2", &v.to_string()).0, 403, "depuis une page Web");
        assert_eq!(ask(port, "Host: piege.exemple.com\r\n", "/jeu/cs2", &v.to_string()).0, 403, "sous un autre nom");
        assert_eq!(ask(port, &me, "/game_event", "pas du json").0, 400);
        assert!(shared.lock().live.is_none());
        assert_eq!(ask(port, &me, "/jeu/cs2", &v.to_string()).0, 200);
        assert!(shared.lock().live.as_ref().is_some_and(|l| l.name == "Counter-Strike 2"));
        assert!(shared.lock().games.heard.contains_key("Counter-Strike 2"));
        // Un message démesuré ou coupé ne bloque rien.
        let mut t2 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(t2, "POST /game_event HTTP/1.1\r\n{me}Content-Length: 99999999\r\n\r\n").unwrap();
        assert_eq!(ask(port, &me, "/game_event", &json!({ "game": "G", "event": "E", "data": { "value": 1 } }).to_string()).0, 200);
        shared.lock().cfg.games.on = false;
        until(&|| shared.lock().games.port.is_none() && !props().exists());
        shared.flags.quit.store(true, Relaxed);
        t.join().unwrap();
    }

    #[test]
    fn fichiers_de_steam() {
        let l = libraries("\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Jeux\"\n\t}\n}\n");
        assert_eq!(l, [PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("D:\\Jeux")]);
        let f = Gsi::Cs2.file(27301, "abc");
        assert_eq!(f.matches('{').count(), f.matches('}').count());
        for t in ["\"uri\" \"http://127.0.0.1:27301/jeu/cs2\"", "\"token\" \"abc\"", "\"player_state\" \"1\"", "\"player_weapons\" \"1\""] {
            assert!(f.contains(t), "{t}");
        }
        assert!(Gsi::Dota2.file(1, "").contains("\"hero\" \"1\""));
    }
}
