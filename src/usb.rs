//! Diagnostic USB : ce qui est branché, à quelle vitesse, et ce qui se déconnecte tout seul.

use crate::platform;
use crate::sante::{self, Level};
use crate::state::Shared;
use std::collections::BTreeMap;

/// Vitesse d'un branchement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Speed {
    Lente,
    #[default]
    Pleine,
    Haute,
    Super,
    SuperPlus,
}

impl Speed {
    pub fn text(self) -> &'static str {
        match self {
            Speed::Lente => "1,5 Mbit/s",
            Speed::Pleine => "12 Mbit/s",
            Speed::Haute => "480 Mbit/s",
            Speed::Super => "5 Gbit/s",
            Speed::SuperPlus => "10 Gbit/s ou plus",
        }
    }
}

/// Un appareil branché sur un port.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Device {
    pub port: u32,
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    /// Ce que l'appareil est, d'après Windows (« Clavier », « Audio »…).
    pub class: String,
    pub speed: Speed,
    /// Vitesse que l'appareil sait atteindre.
    pub can: Speed,
    /// Courant demandé, en milliampères.
    pub ma: u32,
    pub problem: u32,
    /// Clé de son pilote : relie un concentrateur à ce qui est branché dessus.
    pub key: String,
    pub hub: bool,
}

impl Device {
    pub fn id(&self) -> String {
        format!("{:04x}:{:04x}", self.vid, self.pid)
    }
    /// Branché dans une prise trop lente pour lui. Un concentrateur USB 3 a toujours une moitié USB 2 : elle ne compte pas.
    pub fn slow(&self) -> bool {
        !self.hub && self.can >= Speed::Super && self.speed < Speed::Super
    }
    pub fn title(&self) -> String {
        if self.name.is_empty() { format!("Appareil {}", self.id()) } else { self.name.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hub {
    pub key: String,
    pub name: String,
    pub ports: u32,
    /// Alimenté seulement par le câble du PC.
    pub bus_powered: bool,
    pub devices: Vec<Device>,
}

/// Un branchement ou un débranchement.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub at: u64,
    pub id: String,
    pub name: String,
    pub plugged: bool,
}

#[derive(Default)]
pub struct Usb {
    pub read: bool,
    pub busy: bool,
    pub hubs: Vec<Hub>,
    pub history: Vec<Change>,
    /// Windows a le droit d'endormir les ports.
    pub eco: Option<bool>,
}

/// Un constat, du plus grave au plus léger.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub text: String,
}

/// Un appareil revenu aussi vite n'a pas été débranché à la main.
const BLINK: u64 = 12;
const KEEP: usize = 400;

/// Coupures subies par chaque appareil depuis `since` : identifiant, nom, nombre, dernière.
pub fn drops(history: &[Change], since: u64) -> Vec<(String, String, u32, u64)> {
    let mut m: BTreeMap<&str, (String, u32, u64)> = BTreeMap::new();
    for (i, c) in history.iter().enumerate().filter(|(_, c)| !c.plugged && c.at >= since) {
        if history[i + 1..].iter().take_while(|n| n.at <= c.at + BLINK).any(|n| n.plugged && n.id == c.id) {
            let e = m.entry(&c.id).or_insert_with(|| (c.name.clone(), 0, 0));
            (e.1, e.2) = (e.1 + 1, c.at);
        }
    }
    let mut v: Vec<_> = m.into_iter().map(|(k, (n, c, l))| (k.to_string(), n, c, l)).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.2));
    v
}

pub fn findings(u: &Usb, now: u64) -> Vec<Finding> {
    let mut v = vec![];
    for (id, name, n, last) in drops(&u.history, now.saturating_sub(7 * 86_400)) {
        // Une seule coupure arrive : un pilote qui se met à jour, un appareil qui redémarre.
        if n < 2 {
            continue;
        }
        let on_hub = u.hubs.iter().filter(|h| h.bus_powered).any(|h| h.devices.iter().any(|d| d.id() == id));
        let mut t = format!("La dernière fois : {}. ", sante::when_text(last));
        t += if on_hub { "Branche-le directement sur le PC plutôt que sur un concentrateur." } else { "Essaie une autre prise USB, à l'arrière du PC, puis un autre câble." };
        if u.eco == Some(true) {
            t += " Désactive aussi l'économie d'énergie USB ci-dessous.";
        }
        v.push(Finding { level: if n >= 5 { Level::Danger } else { Level::Attention }, title: format!("{name} s'est coupé {n} fois en 7 jours"), text: t });
    }
    for h in &u.hubs {
        for d in &h.devices {
            if d.problem != 0 {
                v.push(Finding { level: Level::Danger, title: format!("{} ne marche pas", d.title()), text: format!("Windows signale : {}.", crate::pilotes::problem_text(d.problem)) });
            }
            if d.slow() {
                v.push(Finding {
                    level: Level::Attention,
                    title: format!("{} tourne au ralenti", d.title()),
                    text: format!("Il sait faire {}, mais il est branché à {}. Mets-le dans une prise USB 3 (souvent bleue), avec son câble d'origine.", d.can.text(), d.speed.text()),
                });
            }
        }
        let ma: u32 = h.devices.iter().map(|d| d.ma).sum();
        // Le concentrateur garde 100 mA pour lui.
        if h.bus_powered && ma > 400 {
            v.push(Finding { level: Level::Attention, title: "Un concentrateur USB est trop chargé".into(), text: format!("Ce qui est branché dessus demande jusqu'à {ma} mA, et le câble en donne environ 400. Mets l'appareil le plus gourmand directement sur le PC.") });
        }
    }
    v.sort_by_key(|f| std::cmp::Reverse(f.level));
    v
}

// ---------------------------------------------------------------- Historique

fn file() -> std::path::PathBuf {
    crate::config::Config::dir().join("usb.txt")
}

fn to_line(c: &Change) -> String {
    format!("{} {} {} {}\n", c.at, if c.plugged { '+' } else { '-' }, c.id, c.name.replace(['\n', '\r'], " "))
}

fn from_line(l: &str) -> Option<Change> {
    let mut p = l.splitn(4, ' ');
    let at = p.next()?.parse().ok()?;
    let plugged = match p.next()? {
        "+" => true,
        "-" => false,
        _ => return None,
    };
    let id = p.next().filter(|i| i.len() == 9)?.to_string();
    Some(Change { at, plugged, id, name: p.next().unwrap_or("").chars().take(80).collect() })
}

/// « \\?\USB#VID_1038&PID_12AA#5&1#{…} » donne « 1038:12aa ».
pub fn id_of(path: &str) -> Option<String> {
    let low = path.to_ascii_lowercase();
    let hex = |tag: &str| low.find(tag).and_then(|i| low.get(i + 4..i + 8)).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    Some(format!("{}:{}", hex("vid_")?, hex("pid_")?))
}

/// Relit l'arbre USB, hors de l'interface.
pub fn read(shared: &Shared) {
    let demo = {
        let mut s = shared.lock();
        if s.usb.busy {
            return;
        }
        s.usb.busy = true;
        s.demo
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let (hubs, eco) = if demo { (sample(), Some(true)) } else { (platform::usb_tree(), platform::usb_eco()) };
        let mut s = shared.lock();
        s.usb.hubs = hubs;
        s.usb.eco = eco;
        (s.usb.busy, s.usb.read) = (false, true);
        if demo && s.usb.history.is_empty() {
            let t = sante::now();
            for i in 0..3u64 {
                let c = |at, plugged| Change { at, id: "1038:12aa".into(), name: "SteelSeries Arctis 5".into(), plugged };
                s.usb.history.push(c(t - 90_000 + i * 20_000, false));
                s.usb.history.push(c(t - 89_997 + i * 20_000, true));
            }
        }
    });
}

/// Note chaque branchement tant qu'OpenPeriph est ouvert.
pub fn watch(shared: Shared) {
    let old: Vec<Change> = std::fs::read_to_string(file()).unwrap_or_default().lines().filter_map(from_line).collect();
    if old.len() > KEEP {
        let _ = std::fs::write(file(), old[old.len() - KEEP..].iter().map(to_line).collect::<String>());
    }
    if shared.lock().demo {
        return;
    }
    shared.lock().usb.history = old;
    let names = std::sync::Mutex::new(platform::usb_names());
    let woke = std::sync::Mutex::new(None::<std::time::Instant>);
    let sh = shared.clone();
    let hit = move |path: String, plugged: bool| {
        let Some(id) = id_of(&path) else { return };
        {
            // Au réveil, tout se rebranche : ce n'est pas une panne.
            let mut w = woke.lock().unwrap();
            if sh.lock().away.asleep {
                *w = Some(std::time::Instant::now());
            }
            if w.is_some_and(|t| t.elapsed().as_secs() < 30) {
                return;
            }
        }
        let name = {
            let mut n = names.lock().unwrap();
            if plugged && !n.contains_key(&id) {
                *n = platform::usb_names();
            }
            n.get(&id).cloned().unwrap_or_else(|| format!("Appareil {id}"))
        };
        let c = Change { at: sante::now(), id, name, plugged };
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(file()).and_then(|mut f| std::io::Write::write_all(&mut f, to_line(&c).as_bytes()));
        let seen = {
            let mut s = sh.lock();
            s.usb.history.push(c);
            if s.usb.history.len() > KEEP {
                s.usb.history.remove(0);
            }
            s.usb.read && s.visible
        };
        if seen {
            read(&sh);
        }
    };
    platform::usb_changes(&|| !shared.flags.quit.load(std::sync::atomic::Ordering::Relaxed), Box::new(hit));
}

fn sample() -> Vec<Hub> {
    let d = |port, vid, pid, name: &str, class: &str, speed, can, ma, key: &str| Device { port, vid, pid, name: name.into(), class: class.into(), speed, can, ma, key: key.into(), hub: key == "h2", problem: 0 };
    use Speed::*;
    vec![
        Hub {
            key: "h1".into(), name: "Prises du PC".into(), ports: 10, bus_powered: false,
            devices: vec![
                d(1, 0x1038, 0x161c, "SteelSeries Apex 5", "Clavier", Pleine, Pleine, 500, ""),
                d(2, 0x1532, 0x0c04, "Razer Firefly V2", "Tapis", Pleine, Pleine, 500, ""),
                d(4, 0x05e3, 0x0610, "Concentrateur USB", "Concentrateur", Haute, Haute, 100, "h2"),
                d(5, 0x046d, 0x082d, "Logitech C920", "Caméra", Haute, Haute, 500, ""),
                d(6, 0x04e8, 0x4001, "Samsung T7", "Disque", SuperPlus, SuperPlus, 896, ""),
                d(7, 0x0781, 0x5581, "SanDisk Ultra USB 3.0", "Disque", Haute, Super, 224, ""),
            ],
        },
        Hub { key: "h2".into(), name: "Concentrateur USB".into(), ports: 4, bus_powered: true, devices: vec![d(1, 0x046d, 0xc08b, "Logitech G502 HERO", "Souris", Pleine, Pleine, 300, ""), d(2, 0x1038, 0x12aa, "SteelSeries Arctis 5", "Audio", Pleine, Pleine, 200, "")] },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(at: u64, id: &str, plugged: bool) -> Change {
        Change { at, id: id.into(), name: "Casque".into(), plugged }
    }

    #[test]
    fn compte_les_vraies_coupures() {
        let h = [c(100, "1038:12aa", false), c(102, "1038:12aa", true), c(500, "1038:12aa", false), c(505, "046d:c332", true), c(900, "1038:12aa", true), c(1000, "1038:12aa", false), c(1011, "1038:12aa", true)];
        assert_eq!(drops(&h, 0), [("1038:12aa".into(), "Casque".into(), 2, 1000)]);
        assert_eq!(drops(&h, 101)[0].2, 1);
    }

    #[test]
    fn constats() {
        let mut u = Usb { hubs: sample(), eco: Some(true), ..Default::default() };
        let f = findings(&u, 2000);
        assert_eq!(f.len(), 2, "{f:?}");
        assert!(f[0].title.contains("SanDisk") && f[1].title.contains("trop chargé"));
        u.history = (0..6).flat_map(|i| [c(1000 + i * 100, "1038:12aa", false), c(1003 + i * 100, "1038:12aa", true)]).collect();
        let f = findings(&u, 2000);
        assert_eq!((f[0].level, f[0].title.as_str()), (Level::Danger, "Casque s'est coupé 6 fois en 7 jours"));
        assert!(f[0].text.contains("concentrateur") && f[0].text.contains("économie d'énergie"));
        u.hubs[0].devices[0].problem = 43;
        assert!(findings(&u, 2000).iter().any(|f| f.title == "SteelSeries Apex 5 ne marche pas"));
    }

    #[test]
    fn historique_relu() {
        let x = c(1_800_000_000, "1038:12aa", false);
        assert_eq!(from_line(to_line(&x).trim_end()), Some(x));
        assert!(from_line("abc").is_none() && from_line("12 ? 1038:12aa x").is_none() && from_line("12 + 10 x").is_none());
        assert_eq!(id_of(r"\\?\USB#VID_1038&PID_12AA#5&1f#{a5dcbf10}").as_deref(), Some("1038:12aa"));
        assert_eq!(id_of(r"\\?\USB#ROOT_HUB30#4&1#{f18a0e88}"), None);
        assert_eq!(id_of("vid_é"), None);
    }
}
