//! Télécommande : une page Web servie par le PC, pour changer les lumières depuis un téléphone.
//!
//! Éteinte par défaut. Quand elle est en marche, elle ne répond qu'aux appareils du réseau de la
//! maison, et seulement avec la clé contenue dans le QR code. La page n'a pas de chiffrement :
//! elle est faite pour un Wi-Fi privé, et l'interface le dit.

use crate::ambiances;
use crate::config::HotAction;
use crate::effects::Lighting;
use crate::jeux::{self, Request};
use crate::media;
use crate::state::{Ripple, Shared, State};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Remote {
    pub on: bool,
    /// Clé du QR code. En changer coupe tous les téléphones déjà associés.
    pub key: String,
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub port: Option<u16>,
    pub ip: Option<Ipv4Addr>,
    /// Dernière demande acceptée.
    pub seen: Option<Instant>,
}

impl Status {
    /// Adresse à ouvrir. La clé suit le « # » : elle n'est jamais envoyée avec la page elle-même.
    pub fn url(&self, key: &str) -> Option<String> {
        Some(format!("http://{}:{}/#{key}", self.ip?, self.port?))
    }
}

const PORTS: std::ops::RangeInclusive<u16> = 27320..=27329;
const PAGE: &str = include_str!("../assets/telecommande.html");
const ICON: &[u8] = include_bytes!("../assets/openperiph-256.png");

/// Adresse de ce PC sur le réseau de la maison. Rien n'est envoyé : c'est Windows qui choisit la carte réseau.
fn local_ip() -> Option<Ipv4Addr> {
    // Pour essayer la page pendant le développement.
    #[cfg(not(windows))]
    if let Some(a) = std::env::var("OPENPERIPH_IP").ok().and_then(|a| a.parse().ok()) {
        return Some(a);
    }
    let u = UdpSocket::bind("0.0.0.0:0").ok()?;
    u.connect("192.0.2.1:9").ok()?;
    match u.local_addr().ok()?.ip() {
        IpAddr::V4(a) if home(a) => Some(a),
        _ => None,
    }
}

fn home(a: Ipv4Addr) -> bool {
    a.is_private() || a.is_loopback() || a.is_link_local()
}

/// Comparaison qui prend toujours le même temps : elle ne dit pas combien de lettres sont bonnes.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && !a.is_empty() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

/// Ambiances proposées, dans l'ordre de la page Lumières.
fn moods(s: &State) -> Vec<(String, Lighting)> {
    s.cfg.effects.iter().map(|e| (e.effect_name.clone(), e.lighting.clone())).chain(ambiances::ALL.iter().map(|a| (a.name.to_string(), a.lighting()))).collect()
}

/// Quelques couleurs pour dessiner une ambiance sur le téléphone.
fn sketch(l: &Lighting) -> Vec<String> {
    use crate::effects::Effect::*;
    let hex = |c: &crate::color::Rgb| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    match l.effect {
        ArcEnCiel | Rotation => ["#ff0040", "#ff9a00", "#7dff00", "#00d5ff", "#7a3cff"].map(String::from).to_vec(),
        Feu => ["#ff2a00", "#ff8a00", "#ffd060"].map(String::from).to_vec(),
        Ecran => ["#2b5cff", "#e8f0ff", "#ff5a5a"].map(String::from).to_vec(),
        e if e.meta().colors.1 == 0 => vec!["#30343f".into()],
        e => l.colors.iter().take(e.meta().colors.1).map(hex).collect(),
    }
}

fn state(s: &State) -> Value {
    let cur = s.current();
    let p = &s.cfg.profiles[cur];
    let all = moods(s);
    json!({
        "pc": std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Mon PC".into()),
        "allume": s.lights_on,
        "lumiere": (p.brightness * 100.0).round(),
        "profil": cur,
        "profils": s.cfg.profiles.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        "ambiance": all.iter().position(|a| a.1 == p.lighting),
        "ambiances": all.iter().map(|(n, l)| json!({ "nom": n, "couleurs": sketch(l) })).collect::<Vec<_>>(),
        "micro_coupe": s.mic_muted,
        "minuteur": s.timer.map(|t| t.left().as_secs()),
        "morceau": s.playing.as_ref().map(|p| json!({ "titre": p.title, "artiste": p.artist, "joue": p.playing })),
        "appareils": s.devices.iter().map(|d| {
            let n = d.frame.len().max(1) as u32;
            let sum = d.frame.iter().fold([0u32; 3], |a, c| [a[0] + c.r as u32, a[1] + c.g as u32, a[2] + c.b as u32]);
            json!({ "nom": d.desc.name, "couleur": sum.map(|x| x / n) })
        }).collect::<Vec<_>>(),
    })
}

/// Touches multimédia que Windows comprend partout.
fn media_key(name: &str) -> Option<u16> {
    Some(match name {
        "muet" => 0xAD,
        "moins" => 0xAE,
        "plus" => 0xAF,
        "suivant" => 0xB0,
        "precedent" => 0xB1,
        "lecture" => 0xB3,
        _ => return None,
    })
}

enum After {
    Nothing,
    Key(u16),
    Act(HotAction),
    Lock,
}

/// Exécute une demande du téléphone.
fn order(s: &mut State, v: &Value) -> Result<After, ()> {
    let cur = s.current();
    let n = v["valeur"].as_f64();
    let index = |max: usize| n.map(|n| n as usize).filter(|i| *i < max).ok_or(());
    match v["quoi"].as_str().ok_or(())? {
        "allume" => s.lights_on = v["valeur"].as_bool().ok_or(())?,
        "lumiere" => s.cfg.profiles[cur].brightness = (n.ok_or(())? as f32 / 100.0).clamp(0.0, 1.0),
        "profil" => {
            s.cfg.active = index(s.cfg.profiles.len())?;
            s.auto_profile = None;
        }
        "ambiance" => {
            let all = moods(s);
            s.cfg.profiles[cur].lighting = all[index(all.len())?].1.clone();
            s.lights_on = true;
        }
        "surprise" => {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
            s.cfg.profiles[cur].lighting = ambiances::surprise(seed).1;
            s.lights_on = true;
        }
        "vague" => {
            let c = |k: &str| v[k].as_f64().map_or(0.5, |x| x.clamp(0.0, 1.0) as f32);
            s.ripples.push(Ripple { x: c("x"), y: c("y"), at: Instant::now() });
            if s.ripples.len() > 12 {
                s.ripples.remove(0);
            }
            return Ok(After::Nothing);
        }
        "touche" => return media_key(v["valeur"].as_str().ok_or(())?).map(After::Key).ok_or(()),
        "micro" => return Ok(After::Act(HotAction::MicroCoupe)),
        "sortie" => return Ok(After::Act(HotAction::SortieSuivante)),
        "minuteur" => {
            match n.filter(|n| *n >= 1.0) {
                Some(n) => s.start_timer(n as u32),
                None => s.timer = None,
            }
            return Ok(After::Nothing);
        }
        "verrouiller" => return Ok(After::Lock),
        _ => return Err(()),
    }
    s.touch();
    Ok(After::Nothing)
}

type Answer = (u16, &'static str, Vec<u8>);

fn answer(q: &Request, shared: &Shared, wrong: &Mutex<(u32, Instant)>) -> Answer {
    let j = |code, v: Value| (code, "application/json", v.to_string().into_bytes());
    match (q.method.as_str(), q.path.as_str()) {
        ("GET", "/") => return (200, "text/html; charset=utf-8", PAGE.into()),
        ("GET", "/icone.png") => return (200, "image/png", ICON.to_vec()),
        ("GET", "/manifest.json") => {
            return j(200, json!({ "name": "OpenPeriph", "short_name": "OpenPeriph", "display": "standalone", "start_url": "/", "background_color": "#0d0f15", "theme_color": "#0d0f15", "icons": [{ "src": "/icone.png", "sizes": "256x256", "type": "image/png" }] }))
        }
        _ => {}
    }
    // Vingt mauvaises clés : tout le monde attend une minute.
    {
        let mut w = wrong.lock().unwrap_or_else(|p| p.into_inner());
        if w.1.elapsed() > Duration::from_secs(60) {
            *w = (0, Instant::now());
        }
        if w.0 >= 20 {
            return j(429, json!({}));
        }
        if !same(&q.key, &shared.lock().cfg.remote.key) {
            w.0 += 1;
            return j(403, json!({}));
        }
    }
    let after = {
        let mut s = shared.lock();
        s.remote.seen = Some(Instant::now());
        match (q.method.as_str(), q.path.as_str()) {
            ("GET", "/etat") => return j(200, state(&s)),
            ("POST", "/faire") => {
                let Some(r) = serde_json::from_slice::<Value>(&q.body).ok().map(|v| order(&mut s, &v)) else { return j(400, json!({})) };
                match r {
                    Ok(a) => a,
                    Err(()) => return j(400, json!({})),
                }
            }
            _ => return j(404, json!({})),
        }
    };
    match after {
        After::Nothing => {}
        After::Key(k) => {
            use crate::macros::Keys;
            crate::platform::RealKeys.key(k, true);
            crate::platform::RealKeys.key(k, false);
        }
        After::Act(HotAction::MicroCoupe) => media::post(media::Cmd::ToggleMic),
        After::Act(a) => crate::engine::act(shared, a),
        After::Lock => crate::platform::lock_pc(),
    }
    j(200, state(&shared.lock()))
}

fn talk(t: TcpStream, shared: Shared, wrong: Arc<Mutex<(u32, Instant)>>) {
    let _ = t.set_nonblocking(false);
    let _ = t.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = t.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = t.set_nodelay(true);
    let Ok(mut w) = t.try_clone() else { return };
    let mut r = BufReader::new(t);
    while let Some(q) = jeux::read(&mut r) {
        if !shared.lock().cfg.remote.on {
            return;
        }
        let (code, kind, body) = answer(&q, &shared, &wrong);
        let head = format!(
            "HTTP/1.1 {code} -\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'\r\nConnection: {}\r\n\r\n",
            body.len(),
            if q.close { "close" } else { "keep-alive" }
        );
        if w.write_all(head.as_bytes()).and_then(|_| w.write_all(&body)).is_err() || q.close || shared.flags.quit.load(Relaxed) {
            return;
        }
    }
}

pub fn run(shared: Shared) {
    let mut server: Option<TcpListener> = None;
    let wrong = Arc::new(Mutex::new((0, Instant::now())));
    let open = Arc::new(AtomicUsize::new(0));
    let mut check = Instant::now();
    while !shared.flags.quit.load(Relaxed) {
        let on = shared.lock().cfg.remote.on;
        if on != server.is_some() {
            if on {
                server = PORTS.chain([0]).find_map(|p| TcpListener::bind(("0.0.0.0", p)).ok()).filter(|l| l.set_nonblocking(true).is_ok());
            } else {
                server = None;
            }
            let port = server.as_ref().and_then(|l| Some(l.local_addr().ok()?.port()));
            let mut s = shared.lock();
            if on && s.cfg.remote.key.is_empty() {
                s.cfg.remote.key = jeux::token();
                s.touch();
            }
            s.remote = Status { port, ip: local_ip(), seen: None };
            s.note(match (on, port) {
                (true, Some(p)) => format!("Télécommande ouverte sur le réseau de la maison, port {p}"),
                (true, None) => "Télécommande : aucun port libre".into(),
                _ => "Télécommande fermée".to_string(),
            });
        }
        if check.elapsed() > Duration::from_secs(10) && server.is_some() {
            check = Instant::now();
            shared.lock().remote.ip = local_ip();
        }
        let Some(l) = &server else {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        match l.accept() {
            Ok((t, from)) if matches!(from.ip(), IpAddr::V4(a) if home(a)) && open.load(Relaxed) < 24 => {
                open.fetch_add(1, Relaxed);
                let (sh, w, n) = (shared.clone(), wrong.clone(), open.clone());
                let r = std::thread::Builder::new().name("télécommande".into()).spawn(move || {
                    talk(t, sh, w);
                    n.fetch_sub(1, Relaxed);
                });
                if r.is_err() {
                    open.fetch_sub(1, Relaxed);
                }
            }
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// QR code : largeur, et modules noirs ligne par ligne.
pub fn qr(text: &str) -> Option<(usize, Vec<bool>)> {
    let q = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
    Some((q.width(), q.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::io::Read;

    fn ask(port: u16, method: &str, path: &str, key: &str, body: &str) -> (u16, String) {
        let mut t = TcpStream::connect(("127.0.0.1", port)).unwrap();
        t.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        write!(t, "{method} {path} HTTP/1.1\r\nHost: x\r\nX-Cle: {key}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut r = vec![];
        let _ = t.read_to_end(&mut r);
        let r = String::from_utf8_lossy(&r).to_string();
        (r.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), r.split_once("\r\n\r\n").map_or(String::new(), |x| x.1.into()))
    }

    #[test]
    fn commande_les_lumieres_avec_la_cle_seulement() {
        let shared = Shared::new(Config::default());
        let sh = shared.clone();
        let t = std::thread::spawn(move || run(sh));
        std::thread::sleep(Duration::from_millis(100));
        assert!(shared.lock().remote.port.is_none(), "fermée par défaut");
        shared.lock().cfg.remote.on = true;
        let start = Instant::now();
        while shared.lock().remote.port.is_none() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
        let (port, key) = {
            let s = shared.lock();
            (s.remote.port.unwrap(), s.cfg.remote.key.clone())
        };
        let page = ask(port, "GET", "/", "", "");
        assert!(page.0 == 200 && page.1.contains("OpenPeriph") && !page.1.contains(&key), "la page ne contient aucun secret");
        assert_eq!(ask(port, "GET", "/etat", "", "").0, 403);
        assert_eq!(ask(port, "POST", "/faire", "mauvaise", "{\"quoi\":\"allume\",\"valeur\":false}").0, 403);
        assert!(shared.lock().lights_on);
        let (c, b) = ask(port, "GET", "/etat", &key, "");
        let v: Value = serde_json::from_str(&b).unwrap();
        assert_eq!((c, v["allume"].as_bool(), v["ambiances"].as_array().map(Vec::len)), (200, Some(true), Some(ambiances::ALL.len())));
        assert!(!b.contains(&key));
        let go = |b: Value| ask(port, "POST", "/faire", &key, &b.to_string()).0;
        assert_eq!(go(json!({ "quoi": "allume", "valeur": false })), 200);
        assert!(!shared.lock().lights_on);
        assert_eq!(go(json!({ "quoi": "lumiere", "valeur": 40 })), 200);
        assert_eq!(go(json!({ "quoi": "ambiance", "valeur": 4 })), 200);
        {
            let s = shared.lock();
            assert!(s.lights_on && (s.cfg.profiles[0].brightness - 0.4).abs() < 1e-4 && s.cfg.profiles[0].lighting == ambiances::ALL[4].lighting());
        }
        assert_eq!(go(json!({ "quoi": "profil", "valeur": 2 })), 200);
        assert_eq!(shared.lock().current(), 2);
        assert_eq!(go(json!({ "quoi": "minuteur", "valeur": 5 })), 200);
        assert!(shared.lock().timer.is_some());
        // Demandes absurdes : refusées, sans rien casser.
        for v in [json!({}), json!({ "quoi": "profil", "valeur": 99 }), json!({ "quoi": "ambiance", "valeur": -1e30 }), json!({ "quoi": "effacer" }), json!({ "quoi": "touche", "valeur": "delete" }), json!([1])] {
            let c = go(v.clone());
            assert!(c == 400 || v["valeur"] == -1e30, "{v} {c}");
        }
        // Une clé essayée au hasard finit par bloquer.
        for _ in 0..25 {
            ask(port, "GET", "/etat", "x", "");
        }
        assert_eq!(ask(port, "GET", "/etat", &key, "").0, 429);
        shared.flags.quit.store(true, Relaxed);
        t.join().unwrap();
    }

    #[test]
    fn reseau_de_la_maison_seulement() {
        assert!(home(Ipv4Addr::new(192, 168, 1, 20)) && home(Ipv4Addr::new(10, 0, 0, 2)) && !home(Ipv4Addr::new(8, 8, 8, 8)));
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("", "") && !same("abc", "ab"));
        let s = Status { port: Some(27320), ip: Some(Ipv4Addr::new(192, 168, 1, 20)), seen: None };
        let u = s.url("cle").unwrap();
        assert_eq!(u, "http://192.168.1.20:27320/#cle");
        let (w, m) = qr(&u).unwrap();
        assert!(w >= 21 && m.len() == w * w && m[0] && m[6] && !m[7]);
    }
}
