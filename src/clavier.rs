//! Disposition d'un clavier : quelles touches, à quelle place, et quelle lumière sous chacune.
//!
//! Chaque modèle reçoit la sienne, construite à partir des touches qu'il possède vraiment.
//! Unité de mesure : la largeur d'une touche ordinaire.

use crate::device::Led;
use crate::drivers::steelseries as ss;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Une touche dessinée. `hid` vaut 0 pour une touche propre à la marque (macro, volume…).
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub hid: u8,
    pub led: usize,
    pub label: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Full,
    P96,
    Tkl,
    P75,
    P65,
    P60,
    Laptop,
    /// Pavé numérique seul.
    Pad,
}

#[derive(Debug, PartialEq)]
pub struct Board {
    pub form: Form,
    pub w: f32,
    pub h: f32,
    ansi: Vec<Key>,
    iso: Vec<Key>,
    /// Lumières de contour : numéro et place, en unités.
    pub glow: Vec<(usize, f32, f32)>,
    /// Chaque touche a sa propre lumière.
    pub each: bool,
    pub leds: Vec<Led>,
}

/// Lumières communes à tous les claviers (ordre SteelSeries). Les autres suivent.
pub const COMMON: usize = 112;

impl Board {
    /// Groupes de touches offerts en un clic, avec les lumières à prendre.
    pub fn groups(&self, iso: bool) -> Vec<(&'static str, Vec<usize>)> {
        type Test = fn(u8) -> bool;
        let tests: [(&str, Test); 6] = [
            ("WASD", |h| [0x1A, 0x04, 0x16, 0x07].contains(&h)),
            ("Flèches", |h| (0x4F..=0x52).contains(&h)),
            ("F1 à F12", |h| (0x3A..=0x45).contains(&h)),
            ("Chiffres", |h| (0x1E..=0x27).contains(&h)),
            ("Lettres", |h| (0x04..=0x1D).contains(&h)),
            ("Pavé numérique", |h| (0x53..=0x63).contains(&h)),
        ];
        let of = |f: Test| self.keys(iso).iter().filter(|k| f(k.hid)).map(|k| k.led).collect::<Vec<_>>();
        let mut v: Vec<_> = tests.into_iter().map(|(n, f)| (n, of(f))).filter(|x| !x.1.is_empty()).collect();
        let own: Vec<usize> = self.keys(iso).iter().filter(|k| k.hid == 0).map(|k| k.led).collect();
        if !own.is_empty() {
            v.push(("Macros et médias", own));
        }
        v
    }
    pub fn keys(&self, iso: bool) -> &[Key] {
        if iso { &self.iso } else { &self.ansi }
    }
    pub fn numpad(&self) -> bool {
        self.ansi.iter().any(|k| k.hid == 0x59)
    }
}

fn key(hid: u8, x: f32, y: f32, w: f32) -> Key {
    Key { hid, led: ss::led_of(hid).unwrap_or(0), label: label(hid), x, y, w, h: 1.0 }
}

/// Clavier complet de référence, d'où viennent les autres formats.
fn reference(iso: bool) -> Vec<Key> {
    ss::keys(false, iso).into_iter().map(|k| Key { hid: ss::code_of(k.led), led: k.led, label: k.label, x: k.x, y: k.y, w: k.w, h: k.h }).collect()
}

fn label(hid: u8) -> &'static str {
    static L: OnceLock<HashMap<u8, &'static str>> = OnceLock::new();
    L.get_or_init(|| {
        let mut m: HashMap<_, _> = reference(true).into_iter().chain(reference(false)).map(|k| (k.hid, k.label)).collect();
        m.insert(0xF0, "Fn");
        m
    })
    .get(&hid)
    .copied()
    .unwrap_or("")
}

/// Format, d'après les touches présentes. Le nom tranche quand la liste d'OpenRGB est plus large que le vrai clavier.
fn form_of(model: &str, has: &dyn Fn(u8) -> bool, known: usize) -> Form {
    let n = model.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|t| n.contains(t));
    if any(&["blade", "book"]) && !has(0x59) {
        return Form::Laptop;
    }
    if any(&["17 pro", "17+4"]) {
        return Form::Pad;
    }
    // Peu de touches connues : seul le nom renseigne.
    let named = if any(&["tkl", "tournament", "k63", "ministreak", "k65 rgb", "k65 lux", "rapidfire tkl", "pro s"]) {
        Some(Form::Tkl)
    } else if any(&["streak65", " 65", "75%"]) {
        Some(if n.contains("75%") { Form::P75 } else { Form::P65 })
    } else if any(&[" mini", " 60"]) && !any(&["k60"]) {
        Some(Form::P60)
    } else {
        None
    };
    if known < 40 {
        return named.unwrap_or(Form::Full);
    }
    let nav = [0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x46, 0x47, 0x48].iter().filter(|c| has(**c)).count();
    match (has(0x59), has(0x3A), has(0x52)) {
        (true, ..) if named.is_some() => named.unwrap_or(Form::Full),
        (true, ..) if nav >= 8 => Form::Full,
        (true, ..) => Form::P96,
        (_, true, _) if nav >= 8 => Form::Tkl,
        (_, true, _) => Form::P75,
        (_, _, true) => Form::P65,
        _ => Form::P60,
    }
}

/// Touches du format. `has` dit quelles touches ce modèle possède.
fn shape(form: Form, iso: bool, has: &dyn Fn(u8) -> bool) -> (Vec<Key>, f32, f32) {
    let all = reference(iso);
    let main: Vec<Key> = all.iter().filter(|k| k.x < 15.0 && k.y > 1.0).cloned().collect();
    let pick = |l: &[u8], n: usize| l.iter().copied().filter(|c| has(*c)).take(n).collect::<Vec<u8>>();
    // Bloc principal serré, avec les flèches glissées dans le coin.
    let tight = |y0: f32| {
        let mut v: Vec<Key> = main.iter().filter(|k| k.y < 5.0).cloned().collect();
        for k in &mut v {
            k.y += y0 - 1.25;
            if k.hid == 0xE5 {
                k.w = 1.75;
            }
        }
        let y = y0 + 4.0;
        v.push(key(0x52, 14.0, y - 1.0, 1.0));
        v.extend([key(0xE0, 0.0, y, 1.25), key(0xE3, 1.25, y, 1.25), key(0xE2, 2.5, y, 1.25), key(0x2C, 3.75, y, 6.25)]);
        let right = pick(&[0xE6, 0xE7, 0xF0, 0xE4], 4);
        let w = 3.0 / right.len().max(1) as f32;
        v.extend(right.iter().enumerate().map(|(i, c)| key(*c, 10.0 + i as f32 * w, y, w)));
        v.extend([0x50, 0x51, 0x4F].iter().enumerate().map(|(i, c)| key(*c, 13.0 + i as f32, y, 1.0)));
        v
    };
    let corner = |v: &mut Vec<Key>| {
        // Sans rangée F, Échap prend la place du « ` ».
        for k in v.iter_mut().filter(|k| k.hid == 0x35) {
            *k = key(0x29, k.x, k.y, 1.0);
        }
    };
    match form {
        Form::Full => (all, ss::KB_W, ss::KB_H),
        Form::Tkl => (ss::keys(true, iso).into_iter().map(|k| Key { hid: ss::code_of(k.led), led: k.led, label: k.label, x: k.x, y: k.y, w: k.w, h: k.h }).collect(), ss::KB_W_TKL, ss::KB_H),
        Form::P60 => {
            let mut v = main;
            v.iter_mut().for_each(|k| k.y -= 1.25);
            corner(&mut v);
            // Quatre touches à droite de l'espace, comme sur tous les 60 %.
            if has(0x52) && !has(0xE7) {
                v.retain(|k| k.hid != 0xE7);
                let mut x = 10.0;
                for k in v.iter_mut().filter(|k| [0xE6, 0xF0, 0xE4].contains(&k.hid)) {
                    (k.x, k.w) = (x, 5.0 / 3.0);
                    x += 5.0 / 3.0;
                }
            }
            (v, 15.0, 5.0)
        }
        Form::P65 => {
            let mut v = tight(0.0);
            corner(&mut v);
            let side = pick(&[0x35, 0x4C, 0x49, 0x4A, 0x4B, 0x4E, 0x4D], 4);
            v.extend(side.iter().enumerate().map(|(i, c)| key(*c, 15.0, i as f32, 1.0)));
            (v, 16.0, 5.0)
        }
        Form::P75 => {
            let mut v = tight(1.25);
            let row = [0x29].into_iter().chain(0x3A..=0x45).chain(pick(&[0x46, 0x47, 0x48, 0x49, 0x4C], 3));
            v.extend(row.enumerate().map(|(i, c)| key(c, i as f32, 0.0, 1.0)).collect::<Vec<_>>());
            let used: Vec<u8> = v.iter().map(|k| k.hid).collect();
            let side: Vec<u8> = [0x4C, 0x4A, 0x4B, 0x4E, 0x4D, 0x49].into_iter().filter(|c| has(*c) && !used.contains(c)).take(4).collect();
            v.extend(side.iter().enumerate().map(|(i, c)| key(*c, 15.0, 1.25 + i as f32, 1.0)));
            (v, 16.0, 6.25)
        }
        Form::P96 => {
            let mut v = tight(1.25);
            let row = [0x29].into_iter().chain(0x3A..=0x45).chain(pick(&[0x46, 0x47, 0x48, 0x4C, 0x49, 0x4A, 0x4D, 0x4B, 0x4E], 6));
            v.extend(row.enumerate().map(|(i, c)| key(c, i as f32, 0.0, 1.0)).collect::<Vec<_>>());
            for k in all.iter().filter(|k| k.x >= 18.5) {
                v.push(match k.hid {
                    // Le 0 laisse sa moitié gauche à la flèche.
                    0x62 => Key { x: 16.0, w: 1.0, ..k.clone() },
                    _ => Key { x: k.x - 3.5, ..k.clone() },
                });
            }
            (v, 19.0, 6.25)
        }
        Form::Laptop => {
            let mut v = main;
            let row: Vec<u8> = [0x29].into_iter().chain(0x3A..=0x45).chain(pick(&[0x4C, 0x49, 0x46], 2)).collect();
            let w = 15.0 / row.len() as f32;
            v.extend(row.iter().enumerate().map(|(i, c)| key(*c, i as f32 * w, 0.25, w)));
            v.retain(|k| k.y < 5.0);
            let y = 5.25;
            v.extend([key(0xE0, 0.0, y, 1.25), key(0xE3, 1.25, y, 1.25), key(0xE2, 2.5, y, 1.25), key(0x2C, 3.75, y, 5.25)]);
            v.extend([0xE6, 0xF0, 0xE4].iter().enumerate().map(|(i, c)| key(*c, 9.0 + i as f32, y, 1.0)));
            v.extend([key(0x50, 12.0, y, 1.0), Key { h: 0.5, ..key(0x52, 13.0, y, 1.0) }, Key { h: 0.5, ..key(0x51, 13.0, y + 0.5, 1.0) }, key(0x4F, 14.0, y, 1.0)]);
            (v, 15.0, 6.25)
        }
        Form::Pad => (all.into_iter().filter(|k| k.x >= 18.5).map(|k| Key { x: k.x - 18.5, y: k.y - 1.25, ..k }).collect(), 4.0, 5.0),
    }
}

/// À quoi sert une lumière, d'après son nom chez OpenRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lamp {
    Key(u8),
    Macro(u8),
    /// Touche de fonction en haut du clavier, et son étiquette.
    Top(&'static str),
    /// Contour : place le long d'un côté (0 gauche, 1 haut, 2 droite, 3 bas) ou tout autour.
    Side(u8),
    Around,
    Unknown,
}

fn lamp(name: &str) -> Lamp {
    if let Some(c) = code(name) {
        return Lamp::Key(c);
    }
    let k = name.trim_start_matches("Key: ").trim_start_matches("Macro ").trim();
    let number = |p: &str| k.strip_prefix(p).and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=18).contains(n));
    if let Some(n) = number("G").or(number("M")) {
        return Lamp::Macro(n);
    }
    let l = k.to_lowercase();
    for (word, t) in [
        ("media play", "Lect."), ("media previous", "Préc."), ("media next", "Suiv."), ("media stop", "Stop"), ("volume +", "Vol +"), ("volume -", "Vol −"), ("volume", "Vol"), ("mute", "Muet"),
        ("brightness", "Lum."), ("windows lock", "Verr."), ("fn lock", "Verr."), ("lock", "Verr."), ("gaming mode", "Jeu"), ("game bar", "Jeu"), ("profile", "Profil"), ("preset", "Profil"), ("dial", "Vol"),
        ("p1", "P1"), ("p2", "P2"), ("p3", "P3"), ("p4", "P4"),
    ] {
        if l.contains(word) && !l.contains("indicator") {
            return Lamp::Top(t);
        }
    }
    match () {
        _ if l == "light" => Lamp::Top("Lum."),
        _ if l.contains("left") => Lamp::Side(0),
        _ if l.contains("right") => Lamp::Side(2),
        _ if l.contains("bottom") || l.contains("wrist") => Lamp::Side(3),
        _ if ["top", "bar", "strip", "logo", "wheel", "icue", "plate"].iter().any(|w| l.contains(w)) => Lamp::Side(1),
        _ if l.contains("underglow") => Lamp::Around,
        _ => Lamp::Unknown,
    }
}

/// Construit le clavier et retrouve la lumière affichée de chaque lampe. `None` : ce n'est pas un clavier à touches connues.
pub fn plan(model: &str, lamps: &[String]) -> Option<(&'static Board, Vec<usize>)> {
    let named = |n: &str| lamps.iter().any(|l| l.trim_start_matches("Key: ") == n);
    // « Fn » et « Menu » côte à côte : Fn prend la place de la touche Windows de droite.
    let (fun, menu) = (named("Right Fn"), named("Menu"));
    let kinds: Vec<Lamp> = lamps.iter().map(|l| if fun && menu && l.ends_with("Right Fn") { Lamp::Key(0xE7) } else { lamp(l) }).collect();
    let set: Vec<u8> = kinds.iter().filter_map(|k| if let Lamp::Key(c) = k { Some(*c) } else { None }).collect();
    if set.len() < 40 {
        return None;
    }
    let mut macros: Vec<u8> = kinds.iter().filter_map(|k| if let Lamp::Macro(n) = k { Some(*n) } else { None }).collect();
    macros.sort();
    macros.dedup();
    let tops: Vec<usize> = (0..lamps.len()).filter(|i| matches!(kinds[*i], Lamp::Top(_))).collect();
    let glow: Vec<usize> = (0..lamps.len()).filter(|i| matches!(kinds[*i], Lamp::Side(_) | Lamp::Around)).collect();
    // Une lumière sans nom suit sa voisine, pour ne jamais rester noire.
    let mut last = ss::led_of(0x29).unwrap_or(0);
    let map = (0..lamps.len())
        .map(|i| {
            last = match kinds[i] {
                Lamp::Key(c) => ss::led_of(c).unwrap_or(last),
                Lamp::Macro(n) => COMMON + macros.iter().position(|m| *m == n).unwrap_or(0),
                Lamp::Top(_) => COMMON + macros.len() + tops.iter().position(|t| *t == i).unwrap_or(0),
                Lamp::Side(_) | Lamp::Around => return COMMON + macros.len() + tops.len() + glow.iter().position(|t| *t == i).unwrap_or(0),
                Lamp::Unknown => last,
            };
            last
        })
        .collect();

    let has = |c: u8| set.contains(&c);
    let form = form_of(model, &has, set.len());
    let trust = !(matches!(form, Form::Tkl | Form::P65 | Form::P60) && has(0x59)) && form != Form::Pad;
    let left = macros.len().div_ceil(6) as f32 * 1.0 + if macros.is_empty() { 0.0 } else { 0.25 };
    // Sur un clavier complet, le coin au-dessus du pavé est libre ; ailleurs, une fine rangée en plus.
    let corner = form == Form::Full && tops.len() <= 5;
    let up = if tops.is_empty() || corner { 0.0 } else { 0.85 };
    let make = |iso: bool| {
        let (mut v, w, h) = shape(form, iso, &has);
        // Touches absentes de ce modèle ; les variantes régionales restent.
        v.retain(|k| !trust || has(k.hid) || matches!(k.hid, 0x31 | 0x32 | 0x64 | 0xF0));
        for k in &mut v {
            k.x += left;
            k.y += up;
            match k.hid {
                0xE7 if fun && menu => (k.hid, k.label) = (0, "Fn"),
                0xF0 if menu => (k.hid, k.label) = (0x65, "Menu"),
                0xF0 => (k.hid, k.label) = (0, "Fn"),
                _ => {}
            }
        }
        let rows = if h < 6.0 { 5 } else { 6 };
        for (i, n) in macros.iter().enumerate() {
            let col = i / rows;
            // Cinq macros ou moins s'alignent sous la rangée F.
            let r = i % rows + usize::from(macros.len() < 6 && rows == 6);
            let y = if rows == 6 && r > 0 { r as f32 + 0.25 } else { r as f32 };
            v.push(Key { hid: 0, led: COMMON + i, label: MACROS[(*n as usize).min(18)], x: col as f32, y: y + up, w: 1.0, h: 1.0 });
        }
        for (i, t) in tops.iter().enumerate() {
            let Lamp::Top(label) = kinds[*t] else { continue };
            let led = COMMON + macros.len() + i;
            let n = tops.len() as f32;
            v.push(if corner {
                let w = 4.0 / n.max(4.0);
                Key { hid: 0, led, label, x: left + 18.5 + i as f32 * w, y: 0.0, w, h: 1.0 }
            } else {
                Key { hid: 0, led, label, x: left + w - n + i as f32, y: 0.0, w: 1.0, h: 0.65 }
            });
        }
        (v, w + left, h + up)
    };
    let (ansi, w, h) = make(false);
    let (iso, ..) = make(true);

    // Contour : chaque côté se partage ses lumières, dans l'ordre.
    let mut count = [0usize; 5];
    let side = |k: Lamp| if let Lamp::Side(s) = k { s as usize } else { 4 };
    glow.iter().for_each(|i| count[side(kinds[*i])] += 1);
    let mut seen = [0usize; 5];
    let glow = glow
        .iter()
        .enumerate()
        .map(|(n, i)| {
            let s = side(kinds[*i]);
            let t = (seen[s] as f32 + 0.5) / count[s] as f32;
            seen[s] += 1;
            let (x, y) = match s {
                0 => (0.0, t * h),
                1 => (t * w, 0.0),
                2 => (w, t * h),
                3 => (t * w, h),
                // Tour complet : bord gauche vers le haut, puis dans le sens des aiguilles.
                _ => {
                    let p = t * 2.0 * (w + h);
                    if p < h { (0.0, h - p) } else if p < h + w { (p - h, 0.0) } else if p < 2.0 * h + w { (w, p - h - w) } else { (w - (p - 2.0 * h - w), h) }
                }
            };
            (COMMON + macros.len() + tops.len() + n, x, y)
        })
        .collect::<Vec<_>>();
    let mut leds: Vec<Led> = (0..COMMON + macros.len() + tops.len() + glow.len()).map(|_| Led { x: 0.95, y: 0.0, name: String::new() }).collect();
    for k in iso.iter().chain(&ansi) {
        leds[k.led] = Led { x: (k.x + k.w / 2.0) / w, y: (k.y + k.h / 2.0) / h, name: k.label.into() };
    }
    for (i, x, y) in &glow {
        leds[*i] = Led { x: x / w, y: y / h, name: "Contour".into() };
    }
    Some((keep(Board { form, w, h, ansi, iso, glow, each: true, leds }), map))
}

#[rustfmt::skip]
const MACROS: [&str; 19] = ["", "M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8", "M9", "M10", "M11", "M12", "M13", "M14", "M15", "M16", "M17", "M18"];

/// Clavier éclairé par zones, ou dont la grille n'est pas documentée : la forme du modèle, et sous
/// chaque touche la couleur de la lumière la plus proche.
pub fn zones(model: &str, leds: Vec<Led>) -> &'static Board {
    let form = form_of(model, &|_| false, 0);
    let make = |iso: bool| {
        let (mut v, w, h) = shape(form, iso, &|c| !matches!(c, 0x47 | 0x48 | 0x35) || form == Form::Full || form == Form::Tkl);
        for k in &mut v {
            let (x, y) = ((k.x + k.w / 2.0) / w, (k.y + k.h / 2.0) / h);
            let far = |l: &Led| (l.x - x).powi(2) * 9.0 + (l.y - y).powi(2);
            k.led = (0..leds.len()).min_by(|a, b| far(&leds[*a]).total_cmp(&far(&leds[*b]))).unwrap_or(0);
        }
        (v, w, h)
    };
    let (ansi, w, h) = make(false);
    let (iso, ..) = make(true);
    keep(Board { form, w, h, ansi, iso, glow: vec![], each: false, leds })
}

/// Clavier SteelSeries Apex : toujours une lumière par touche, dans l'ordre commun.
pub fn apex(tkl: bool) -> &'static Board {
    let make = |iso| shape(if tkl { Form::Tkl } else { Form::Full }, iso, &|_| true);
    let (mut ansi, w, h) = make(false);
    let (mut iso, ..) = make(true);
    ansi.iter_mut().chain(&mut iso).filter(|k| k.hid == 0xF0).for_each(|k| k.label = "SS");
    keep(Board { form: if tkl { Form::Tkl } else { Form::Full }, w, h, ansi, iso, glow: vec![], each: true, leds: ss::key_leds(tkl) })
}

/// Un clavier vit aussi longtemps que l'appli. Le même plan n'est gardé qu'une fois.
fn keep(b: Board) -> &'static Board {
    static ALL: Mutex<Vec<&'static Board>> = Mutex::new(vec![]);
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = all.iter().find(|x| ***x == b) {
        return x;
    }
    let b: &'static Board = Box::leak(Box::new(b));
    all.push(b);
    b
}

/// Code USB d'une touche, d'après son nom chez OpenRGB (« Key: Left Shift »).
pub fn code(name: &str) -> Option<u8> {
    let k = name.trim_start_matches("Key: ").trim();
    let mut c = k.chars();
    if let (Some(ch), None) = (c.next(), c.next()) {
        return Some(match ch.to_ascii_uppercase() {
            u @ 'A'..='Z' => u as u8 - b'A' + 4,
            d @ '1'..='9' => d as u8 - b'1' + 0x1E,
            '0' => 0x27,
            '-' => 0x2D,
            '=' | '+' => 0x2E,
            '[' => 0x2F,
            ']' => 0x30,
            '\\' => 0x31,
            '#' => 0x32,
            ';' => 0x33,
            '\'' => 0x34,
            '`' => 0x35,
            ',' => 0x36,
            '.' => 0x37,
            '/' => 0x38,
            _ => return None,
        });
    }
    if let Some(f) = k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n)) {
        return Some(0x39 + f);
    }
    if let Some(p) = k.strip_prefix("Number Pad ") {
        return Some(match p {
            "/" => 0x54,
            "*" => 0x55,
            "-" => 0x56,
            "+" => 0x57,
            "Enter" => 0x58,
            "." => 0x63,
            "0" => 0x62,
            d => 0x58 + d.parse::<u8>().ok().filter(|d| (1..=9).contains(d))?,
        });
    }
    Some(match k {
        "Escape" => 0x29,
        "Backspace" => 0x2A,
        "Tab" => 0x2B,
        "Space" => 0x2C,
        "Enter" | "Enter (ISO)" => 0x28,
        "\\ (ANSI)" => 0x31,
        "\\ (ISO)" => 0x64,
        "Caps Lock" => 0x39,
        "Print Screen" => 0x46,
        "Scroll Lock" => 0x47,
        "Pause/Break" => 0x48,
        "Insert" => 0x49,
        "Home" => 0x4A,
        "Page Up" => 0x4B,
        "Delete" => 0x4C,
        "End" => 0x4D,
        "Page Down" => 0x4E,
        "Right Arrow" => 0x4F,
        "Left Arrow" => 0x50,
        "Down Arrow" => 0x51,
        "Up Arrow" => 0x52,
        "Num Lock" => 0x53,
        "Left Control" => 0xE0,
        "Left Shift" => 0xE1,
        "Left Alt" => 0xE2,
        "Left Windows" => 0xE3,
        "Right Control" => 0xE4,
        "Right Shift" => 0xE5,
        "Right Alt" => 0xE6,
        "Right Windows" => 0xE7,
        "Menu" | "Right Fn" => 0xF0,
        _ => return None,
    })
}
