//! Lumières connectées au réseau de la maison : WLED, Philips Hue et Govee.
//!
//! Rien n'est cherché ni envoyé avant une demande de l'utilisateur, et OpenPeriph ne parle
//! qu'à des adresses du réseau local : aucun compte, aucun serveur extérieur.
//! À la fermeture, chaque lampe retrouve l'état qu'elle avait.

use crate::color::Rgb;
use crate::device::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use crate::http::{crypto, Http};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetKind {
    Wled,
    Hue,
    Govee,
}

impl NetKind {
    pub fn label(self) -> &'static str {
        match self {
            NetKind::Wled => "WLED",
            NetKind::Hue => "Philips Hue",
            NetKind::Govee => "Govee",
        }
    }
}

/// Une lumière ajoutée par l'utilisateur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connected {
    pub kind: NetKind,
    pub ip: String,
    pub name: String,
    pub on: bool,
    /// WLED : nombre de lumières.
    pub leds: usize,
    /// Hue : ampoules de couleur (numéro, nom).
    pub bulbs: Vec<(String, String)>,
    /// Hue : clé donnée par le pont quand on appuie sur son bouton.
    pub key: String,
    /// Hue : empreinte du certificat vu ce jour-là. Un autre pont sera refusé.
    pub cert: String,
}

impl Default for Connected {
    fn default() -> Self {
        Self { kind: NetKind::Wled, ip: String::new(), name: String::new(), on: true, leds: 0, bulbs: vec![], key: String::new(), cert: String::new() }
    }
}

impl Connected {
    pub fn device_key(&self) -> String {
        format!("{}:{}", self.kind.label().to_lowercase().replace(' ', ""), self.ip)
    }
}

fn err(e: impl std::fmt::Display) -> DeviceError {
    DeviceError::Protocol(e.to_string())
}

/// Accepte seulement une adresse du réseau local.
pub fn local(ip: &str) -> Res<Ipv4Addr> {
    let a: Ipv4Addr = ip.trim().parse().map_err(|_| err("ce n'est pas une adresse comme 192.168.1.20"))?;
    if a.is_private() || a.is_link_local() || a.is_loopback() {
        Ok(a)
    } else {
        Err(err("OpenPeriph parle seulement aux appareils de ton réseau local"))
    }
}

/// Le pont Hue n'a pas de nom public : on retient son certificat à l'association,
/// faite en touchant l'appareil, puis on refuse tout autre certificat.
#[derive(Debug)]
struct Pin {
    pin: String,
    seen: Arc<Mutex<String>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl rustls::client::danger::ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        cert: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let print: String = ring::digest::digest(&ring::digest::SHA256, cert).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        if !self.pin.is_empty() && self.pin != print {
            return Err(rustls::Error::General("ce n'est pas le pont Hue associé à OpenPeriph. Supprime-le puis associe-le de nouveau".into()));
        }
        *self.seen.lock().unwrap() = print;
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

// ------------------------------------------------------------- Recherche

/// Ports utilisés. Les essais les remplacent pour parler à de faux appareils.
#[derive(Clone, Copy)]
pub struct Ports {
    pub http: u16,
    pub https: u16,
    pub wled: u16,
    pub govee: u16,
}

pub const PORTS: Ports = Ports { http: 80, https: 443, wled: 21324, govee: 4003 };

/// Cherche pendant environ trois secondes. `found` est appelé pour chaque découverte.
pub fn search(found: &dyn Fn(Connected)) {
    let mut seen: Vec<String> = vec![];
    let mut add = |c: Connected| {
        if !seen.contains(&c.device_key()) {
            seen.push(c.device_key());
            found(c);
        }
    };
    let mut hosts: Vec<Ipv4Addr> = vec![];
    // mDNS : « y a-t-il un WLED ou un pont Hue ? »
    if let Ok(s) = UdpSocket::bind("0.0.0.0:0") {
        let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
        let q = mdns_query();
        let end = Instant::now() + Duration::from_millis(1600);
        let mut sent = 0;
        while Instant::now() < end {
            if sent < 2 && end - Instant::now() < Duration::from_millis(1600 - sent * 700) {
                let _ = s.send_to(&q, "224.0.0.251:5353");
                sent += 1;
            }
            let mut b = [0u8; 4096];
            if let Ok((n, SocketAddr::V4(from))) = s.recv_from(&mut b) {
                let has = |w: &[u8]| b[..n].windows(w.len()).any(|x| x == w);
                if (has(b"_wled") || has(b"_hue")) && !hosts.contains(from.ip()) {
                    hosts.push(*from.ip());
                }
            }
        }
    }
    for ip in hosts {
        if let Ok(c) = probe(&ip.to_string(), PORTS) {
            add(c);
        }
    }
    // Govee : l'appareil répond toujours au port 4002.
    if let Ok(s) = UdpSocket::bind("0.0.0.0:4002") {
        let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
        let ask = json!({"msg": {"cmd": "scan", "data": {"account_topic": "reserve"}}}).to_string();
        let _ = s.send_to(ask.as_bytes(), "239.255.255.250:4001");
        let end = Instant::now() + Duration::from_millis(1400);
        while Instant::now() < end {
            let mut b = [0u8; 2048];
            if let Ok((n, from)) = s.recv_from(&mut b) {
                if let Some(c) = govee_found(&b[..n], from.ip()) {
                    add(c);
                }
            }
        }
    }
}

fn mdns_query() -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
    for service in ["_wled", "_hue"] {
        for part in [service, "_tcp", "local"] {
            q.push(part.len() as u8);
            q.extend(part.as_bytes());
        }
        // Type PTR, classe IN, réponse directe demandée
        q.extend([0, 0, 12, 0x80, 1]);
    }
    q
}

fn govee_found(b: &[u8], from: IpAddr) -> Option<Connected> {
    let v: Value = serde_json::from_slice(b).ok()?;
    let d = (v["msg"]["cmd"] == "scan").then(|| &v["msg"]["data"])?;
    // L'adresse d'origine du message fait foi, pas celle qu'il annonce.
    let sku = d["sku"].as_str().unwrap_or("").chars().filter(char::is_ascii_alphanumeric).take(12).collect::<String>();
    local(&from.to_string()).ok()?;
    Some(Connected { kind: NetKind::Govee, ip: from.to_string(), name: format!("Govee {sku}").trim().into(), leds: 1, ..Default::default() })
}

/// Demande à une adresse ce qu'elle est.
pub fn probe(ip: &str, p: Ports) -> Res<Connected> {
    let a = local(ip)?;
    let text = |v: &Value| v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(40).collect::<String>();
    if let Ok(v) = Http::plain(&a.to_string(), (a, p.http).into()).and_then(|mut h| h.call("GET", "/json/info", None)) {
        if let Some(n) = v["leds"]["count"].as_u64().filter(|n| (1..=8192).contains(n)) {
            let name = text(&v["name"]);
            return Ok(Connected { kind: NetKind::Wled, ip: a.to_string(), name: if name.is_empty() { "WLED".into() } else { name }, leds: n as usize, ..Default::default() });
        }
    }
    let v = hue_connect(a, p, "").and_then(|(mut h, _)| h.call("GET", "/api/config", None).map_err(err))?;
    if v["bridgeid"].is_string() {
        return Ok(Connected { kind: NetKind::Hue, ip: a.to_string(), name: text(&v["name"]), ..Default::default() });
    }
    Err(err("cette adresse n'est ni un WLED ni un pont Hue"))
}

// ------------------------------------------------------------------- Hue

/// `pin` vide : retient l'empreinte ; sinon, exige la même.
pub fn pinned(ip: Ipv4Addr, port: u16, pin: &str) -> Res<(Http, String)> {
    let seen = Arc::new(Mutex::new(String::new()));
    let check = Pin { pin: pin.into(), seen: seen.clone(), provider: crypto() };
    let cfg = rustls::ClientConfig::builder_with_provider(crypto())
        .with_safe_default_protocol_versions()
        .map_err(err)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(check))
        .with_no_client_auth();
    let h = Http::tls(&ip.to_string(), (ip, port).into(), cfg).map_err(err)?;
    let print = seen.lock().unwrap().clone();
    Ok((h, print))
}

/// HTTPS d'abord ; les vieux ponts sans HTTPS restent joignables en HTTP.
fn hue_connect(ip: Ipv4Addr, p: Ports, pin: &str) -> Res<(Http, String)> {
    match pinned(ip, p.https, pin) {
        Ok(x) => Ok(x),
        // Jamais de repli en clair pour un pont déjà associé en HTTPS.
        Err(e) if !pin.is_empty() => Err(e),
        Err(_) => Ok((Http::plain(&ip.to_string(), (ip, p.http).into()).map_err(err)?, String::new())),
    }
}

fn hue_error(v: &Value) -> Option<(i64, String)> {
    let e = v.as_array()?.iter().find_map(|x| x.get("error"))?;
    Some((e["type"].as_i64().unwrap_or(0), e["description"].as_str().unwrap_or("").to_string()))
}

/// Associe OpenPeriph au pont. `Ok(None)` : il faut encore appuyer sur le bouton du pont.
pub fn hue_pair(c: &Connected, p: Ports) -> Res<Option<Connected>> {
    let (mut h, cert) = hue_connect(local(&c.ip)?, p, "")?;
    let v = h.call("POST", "/api", Some(&json!({"devicetype": "openperiph#pc"}))).map_err(err)?;
    match hue_error(&v) {
        Some((101, _)) => return Ok(None),
        Some((_, e)) => return Err(err(format!("le pont a refusé : {e}"))),
        None => {}
    }
    let key = v[0]["success"]["username"].as_str().filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).ok_or_else(|| err("réponse illisible"))?.to_string();
    let all = h.call("GET", &format!("/api/{key}/lights"), None).map_err(err)?;
    let mut bulbs: Vec<(String, String)> = all
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(id, l)| id.chars().all(|c| c.is_ascii_digit()) && l["state"].get("xy").is_some())
        .map(|(id, l)| (id.clone(), l["name"].as_str().unwrap_or("Ampoule").chars().take(40).collect()))
        .collect();
    bulbs.sort_by_key(|b| b.0.parse::<u32>().unwrap_or(0));
    bulbs.truncate(30);
    if bulbs.is_empty() {
        return Err(err("aucune ampoule de couleur sur ce pont"));
    }
    Ok(Some(Connected { key, cert, bulbs, ..c.clone() }))
}

/// Couleur vers l'espace CIE de Philips (gamme étendue D65).
fn xy(c: Rgb) -> (f64, f64, u8) {
    let l = |v: u8| {
        let v = v as f64 / 255.0;
        if v > 0.04045 { ((v + 0.055) / 1.055).powf(2.4) } else { v / 12.92 }
    };
    let (r, g, b) = (l(c.r), l(c.g), l(c.b));
    let x = r * 0.664511 + g * 0.154324 + b * 0.162028;
    let y = r * 0.283881 + g * 0.668433 + b * 0.047685;
    let z = r * 0.000088 + g * 0.072310 + b * 0.986039;
    let s = (x + y + z).max(1e-9);
    let round = |v: f64| (v * 10_000.0).round() / 10_000.0;
    let bri = c.r.max(c.g).max(c.b).clamp(1, 254);
    (round(x / s), round(y / s), bri)
}

fn hue_state(c: Rgb) -> Value {
    if c == Rgb::BLACK {
        return json!({"on": false, "transitiontime": 2});
    }
    let (x, y, bri) = xy(c);
    json!({"on": true, "xy": [x, y], "bri": bri, "transitiontime": 2})
}

/// État à rendre : seulement ce qui décrit la couleur d'avant.
fn hue_before(s: &Value) -> Value {
    if s["on"] == false {
        return json!({"on": false});
    }
    let mut v = json!({"on": true, "bri": s["bri"]});
    match s["colormode"].as_str() {
        Some("ct") => v["ct"] = s["ct"].clone(),
        _ => v["xy"] = s["xy"].clone(),
    }
    v
}

// --------------------------------------------------------------- Appareil

enum Link {
    Wled(Option<UdpSocket>),
    Hue { http: Option<Http>, before: Vec<Value>, last: Vec<Option<Rgb>> },
    Govee { sock: Option<UdpSocket>, before: Option<Value>, last: Option<Rgb> },
}

pub struct Lamp {
    c: Connected,
    ip: Ipv4Addr,
    ports: Ports,
    desc: DeviceDesc,
    link: Link,
}

impl Lamp {
    /// Prépare l'appareil sans rien envoyer : la connexion se fait à la première image.
    pub fn open(c: &Connected, ports: Ports) -> Res<Self> {
        let ip = local(&c.ip)?;
        let names: Vec<String> = match c.kind {
            NetKind::Hue => c.bulbs.iter().map(|b| b.1.clone()).collect(),
            _ => (0..c.leds).map(|i| format!("Lumière {}", i + 1)).collect(),
        };
        let n = names.len();
        if n == 0 {
            return Err(err("aucune lumière"));
        }
        let (fps, link) = match c.kind {
            NetKind::Wled => (30, Link::Wled(None)),
            // Le pont accepte environ dix ordres par seconde pour toute la maison.
            NetKind::Hue => ((8 / n as u32).max(1), Link::Hue { http: None, before: vec![], last: vec![None; n] }),
            NetKind::Govee => (8, Link::Govee { sock: None, before: None, last: None }),
        };
        let desc = DeviceDesc {
            key: c.device_key(),
            name: c.name.clone(),
            vendor: c.kind.label().into(),
            kind: DeviceKind::Lamp,
            layout: Layout::Grid { rows: 1, cols: n },
            leds: names.into_iter().enumerate().map(|(i, name)| Led { x: if n < 2 { 0.5 } else { i as f32 / (n - 1) as f32 }, y: 0.0, name }).collect(),
            dpi: None,
            rates: vec![],
            rate: 0,
            host_mode: None,
            mouse: Default::default(),
            screen: false,
            sound: false,
            fps,
        };
        Ok(Self { c: c.clone(), ip, ports, desc, link })
    }

    fn wled(sock: &mut Option<UdpSocket>, to: SocketAddr, colors: &[Rgb], seconds: u8) -> Res<()> {
        if sock.is_none() {
            *sock = Some(udp()?);
        }
        let s = sock.as_ref().unwrap();
        for (k, part) in colors.chunks(489).enumerate() {
            let [a, b] = ((k * 489) as u16).to_be_bytes();
            let mut m = if colors.len() <= 489 { vec![2, seconds] } else { vec![4, seconds, a, b] };
            m.extend(part.iter().flat_map(|c| [c.r, c.g, c.b]));
            s.send_to(&m, to).map_err(err)?;
        }
        Ok(())
    }

    fn put(http: &mut Option<Http>, c: &Connected, ip: Ipv4Addr, p: Ports, id: &str, body: &Value) -> Res<()> {
        // Le pont ferme les connexions inactives : une nouvelle tentative suffit.
        for last in [false, true] {
            if http.is_none() {
                *http = Some(hue_connect(ip, p, &c.cert)?.0);
            }
            match http.as_mut().unwrap().call("PUT", &format!("/api/{}/lights/{id}/state", c.key), Some(body)) {
                Ok(v) => {
                    return match hue_error(&v) {
                        Some((1, _)) => Err(err("le pont ne reconnaît plus OpenPeriph : supprime-le puis associe-le de nouveau")),
                        // 201 : ampoule éteinte entre-temps, sans importance
                        _ => Ok(()),
                    };
                }
                Err(e) => {
                    *http = None;
                    if last {
                        return Err(err(e));
                    }
                }
            }
        }
        Ok(())
    }

    fn govee(s: &UdpSocket, to: SocketAddr, cmd: &str, data: Value) -> Res<()> {
        s.send_to(json!({"msg": {"cmd": cmd, "data": data}}).to_string().as_bytes(), to).map(|_| ()).map_err(err)
    }
}

fn udp() -> Res<UdpSocket> {
    UdpSocket::bind("0.0.0.0:0").map_err(err)
}

impl Device for Lamp {
    fn desc(&self) -> &DeviceDesc {
        &self.desc
    }

    fn write_leds(&mut self, colors: &[Rgb]) -> Res<()> {
        let (ip, p) = (self.ip, self.ports);
        match &mut self.link {
            // Si OpenPeriph disparaît, WLED reprend son effet tout seul après 5 secondes.
            Link::Wled(s) => Self::wled(s, (ip, p.wled).into(), colors, 5),
            Link::Hue { http, before, last } => {
                if before.is_empty() {
                    let mut h = hue_connect(ip, p, &self.c.cert)?.0;
                    let all = h.call("GET", &format!("/api/{}/lights", self.c.key), None).map_err(err)?;
                    if hue_error(&all).is_some() {
                        return Err(err("le pont ne reconnaît plus OpenPeriph : supprime-le puis associe-le de nouveau"));
                    }
                    *before = self.c.bulbs.iter().map(|b| hue_before(&all[&b.0]["state"])).collect();
                    *http = Some(h);
                }
                for (i, (id, _)) in self.c.bulbs.iter().enumerate() {
                    let Some(c) = colors.get(i).copied() else { break };
                    if last[i] == Some(c) {
                        continue;
                    }
                    let t = Instant::now();
                    Self::put(http, &self.c, ip, p, id, &hue_state(c))?;
                    last[i] = Some(c);
                    std::thread::sleep(Duration::from_millis(100).saturating_sub(t.elapsed()));
                }
                Ok(())
            }
            Link::Govee { sock, before, last } => {
                let to = SocketAddr::from((ip, p.govee));
                if sock.is_none() {
                    // Retient l'état d'avant, si le port des réponses est libre.
                    if let Ok(s) = UdpSocket::bind("0.0.0.0:4002") {
                        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                        Self::govee(&s, to, "devStatus", json!({}))?;
                        let mut b = [0u8; 2048];
                        if let Ok((n, from)) = s.recv_from(&mut b) {
                            if from.ip() == IpAddr::V4(ip) {
                                *before = serde_json::from_slice::<Value>(&b[..n]).ok().filter(|v| v["msg"]["cmd"] == "devStatus").map(|v| v["msg"]["data"].clone());
                            }
                        }
                    }
                    *sock = Some(udp()?);
                }
                let s = sock.as_ref().unwrap();
                let c = colors.first().copied().unwrap_or(Rgb::BLACK);
                if *last == Some(c) {
                    return Ok(());
                }
                if c == Rgb::BLACK {
                    Self::govee(s, to, "turn", json!({"value": 0}))?;
                } else {
                    if last.is_none_or(|l| l == Rgb::BLACK) {
                        Self::govee(s, to, "turn", json!({"value": 1}))?;
                    }
                    Self::govee(s, to, "colorwc", json!({"color": {"r": c.r, "g": c.g, "b": c.b}, "colorTemInKelvin": 0}))?;
                }
                *last = Some(c);
                Ok(())
            }
        }
    }

    fn release(&mut self) {
        let (ip, p) = (self.ip, self.ports);
        match &mut self.link {
            Link::Wled(s) if s.is_some() => {
                let n = self.c.leds;
                let _ = Self::wled(s, (ip, p.wled).into(), &vec![Rgb::BLACK; n], 1);
            }
            Link::Hue { http, before, .. } => {
                for (b, v) in self.c.bulbs.iter().zip(before.iter()) {
                    if Self::put(http, &self.c, ip, p, &b.0, v).is_err() {
                        break;
                    }
                }
            }
            Link::Govee { sock: Some(s), before: Some(v), .. } => {
                let to = SocketAddr::from((ip, p.govee));
                let k = v["colorTemInKelvin"].as_u64().unwrap_or(0);
                let _ = Self::govee(s, to, "colorwc", json!({"color": v["color"], "colorTemInKelvin": k}));
                let _ = Self::govee(s, to, "turn", json!({"value": v["onOff"].as_u64().unwrap_or(1)}));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    type Requests = Arc<Mutex<Vec<(String, String)>>>;

    /// Lit une requête et répond. Retourne faux quand le client est parti.
    fn answer(s: &mut (impl Read + Write), log: &Requests, reply: &dyn Fn(&str, &str) -> String, chunked: bool) -> bool {
        let mut head = vec![];
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if s.read(&mut b).unwrap_or(0) == 0 {
                return false;
            }
            head.push(b[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let n: usize = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
        let mut body = vec![0u8; n];
        s.read_exact(&mut body).unwrap();
        let (line, body) = (head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_string(), String::from_utf8(body).unwrap());
        let r = reply(&line, &body);
        log.lock().unwrap().push((line, body));
        let out = if chunked {
            let (a, b) = r.split_at(r.len() / 2);
            format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n", a.len(), b.len())
        } else {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{r}", r.len())
        };
        s.write_all(out.as_bytes()).is_ok()
    }

    #[test]
    fn wled_de_bout_en_bout() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        u.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let ports = Ports { http: l.local_addr().unwrap().port(), https: 1, wled: u.local_addr().unwrap().port(), govee: 1 };
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            answer(&mut s, &Default::default(), &|_, _| r#"{"name":"Bureau","leds":{"count":600}}"#.into(), true);
        });
        let c = probe("127.0.0.1", ports).unwrap();
        assert_eq!((c.kind, c.name.as_str(), c.leds), (NetKind::Wled, "Bureau", 600));
        let mut d = Lamp::open(&c, ports).unwrap();
        d.write_leds(&vec![Rgb::new(1, 2, 3); 600]).unwrap();
        let mut b = [0u8; 2000];
        // 600 lumières : deux messages DNRGB
        assert_eq!((u.recv(&mut b).unwrap(), &b[..7]), (4 + 489 * 3, &[4, 5, 0, 0, 1, 2, 3][..]));
        assert_eq!((u.recv(&mut b).unwrap(), &b[..7]), (4 + 111 * 3, &[4, 5, 1, 0xE9, 1, 2, 3][..]));
        d.release();
        u.recv(&mut b).unwrap();
        assert_eq!(b[1], 1, "rend la main après une seconde");
        // Petit ruban : un seul message DRGB
        let mut d = Lamp::open(&Connected { leds: 2, ..c }, ports).unwrap();
        u.recv(&mut b).unwrap();
        d.write_leds(&[Rgb::new(9, 8, 7), Rgb::new(6, 5, 4)]).unwrap();
        assert_eq!((u.recv(&mut b).unwrap(), &b[..8]), (8, &[2, 5, 9, 8, 7, 6, 5, 4][..]));
    }

    /// Faux pont Hue en HTTPS. Le bouton est « appuyé » à partir du deuxième essai.
    fn bridge(which: u8) -> (u16, Requests) {
        let (cert, key): (&[u8], &[u8]) = match which {
            1 => (include_bytes!("../../tests/reference/faux-pont-1.cert"), include_bytes!("../../tests/reference/faux-pont-1.cle")),
            _ => (include_bytes!("../../tests/reference/faux-pont-2.cert"), include_bytes!("../../tests/reference/faux-pont-2.cle")),
        };
        let cfg = rustls::ServerConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.to_vec().into()], rustls::pki_types::PrivateKeyDer::Pkcs8(key.to_vec().into()))
            .unwrap();
        let (cfg, l, log) = (Arc::new(cfg), TcpListener::bind("127.0.0.1:0").unwrap(), Requests::default());
        let (port, out, tries) = (l.local_addr().unwrap().port(), log.clone(), Arc::new(AtomicUsize::new(0)));
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (cfg, log, tries) = (cfg.clone(), log.clone(), tries.clone());
                std::thread::spawn(move || {
                    let mut t = rustls::StreamOwned::new(rustls::ServerConnection::new(cfg).unwrap(), s);
                    let reply = |line: &str, _: &str| -> String {
                        match line {
                            "GET /api/config" => r#"{"name":"Pont du salon","bridgeid":"001788FFFE000000"}"#.into(),
                            "POST /api" if tries.fetch_add(1, Relaxed) == 0 => r#"[{"error":{"type":101,"description":"link button not pressed"}}]"#.into(),
                            "POST /api" => r#"[{"success":{"username":"abc123"}}]"#.into(),
                            "GET /api/abc123/lights" => r#"{"1":{"name":"Lampe","state":{"on":true,"bri":100,"xy":[0.4,0.3],"ct":300,"colormode":"xy"}},
                                "2":{"name":"Blanche","state":{"on":true,"bri":10}},
                                "10":{"name":"Ruban","state":{"on":true,"bri":50,"xy":[0.1,0.2],"ct":366,"colormode":"ct"}}}"#
                                .into(),
                            _ => r#"[{"success":{}}]"#.into(),
                        }
                    };
                    while answer(&mut t, &log, &reply, false) {}
                });
            }
        });
        (port, out)
    }

    #[test]
    fn hue_associer_colorer_et_rendre() {
        let (https, log) = bridge(1);
        let ports = Ports { http: 1, https, wled: 1, govee: 1 };
        let c = probe("127.0.0.1", ports).unwrap();
        assert_eq!((c.kind, c.name.as_str()), (NetKind::Hue, "Pont du salon"));
        assert_eq!(hue_pair(&c, ports).unwrap(), None, "bouton pas encore appuyé");
        let c = hue_pair(&c, ports).unwrap().unwrap();
        assert_eq!(c.bulbs, vec![("1".to_string(), "Lampe".to_string()), ("10".to_string(), "Ruban".to_string())]);
        assert_eq!(c.cert.len(), 64);
        let mut d = Lamp::open(&c, ports).unwrap();
        log.lock().unwrap().clear();
        d.write_leds(&[Rgb::new(255, 0, 0), Rgb::BLACK]).unwrap();
        d.write_leds(&[Rgb::new(255, 0, 0), Rgb::BLACK]).unwrap(); // rien de neuf : rien n'est envoyé
        d.release();
        let l = log.lock().unwrap().clone();
        let body = |i: usize| serde_json::from_str::<Value>(&l[i].1).unwrap();
        assert_eq!(l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), [
            "GET /api/abc123/lights", "PUT /api/abc123/lights/1/state", "PUT /api/abc123/lights/10/state", "PUT /api/abc123/lights/1/state", "PUT /api/abc123/lights/10/state",
        ]);
        assert_eq!(body(1)["xy"], json!([0.7006, 0.2993]), "rouge de la gamme Philips");
        assert_eq!((&body(1)["bri"], &body(2)["on"]), (&json!(254), &json!(false)));
        assert_eq!(body(3), json!({"on": true, "bri": 100, "xy": [0.4, 0.3]}));
        assert_eq!(body(4), json!({"on": true, "bri": 50, "ct": 366}));
        // Un autre appareil à la même adresse n'obtient jamais la clé.
        let (https, log) = bridge(2);
        let mut d = Lamp::open(&c, Ports { https, ..ports }).unwrap();
        assert!(d.write_leds(&[Rgb::WHITE, Rgb::WHITE]).is_err());
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn govee_messages() {
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        u.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let ports = Ports { http: 1, https: 1, wled: 1, govee: u.local_addr().unwrap().port() };
        let scan = br#"{"msg":{"cmd":"scan","data":{"ip":"8.8.8.8","device":"x","sku":"H6159"}}}"#;
        let c = govee_found(scan, "192.168.1.9".parse().unwrap()).unwrap();
        assert_eq!((c.name.as_str(), c.ip.as_str()), ("Govee H6159", "192.168.1.9"));
        assert!(govee_found(scan, "8.8.8.8".parse().unwrap()).is_none());
        let t = std::thread::spawn(move || {
            let mut out = vec![];
            let mut b = [0u8; 1000];
            for _ in 0..5 {
                let (n, from) = u.recv_from(&mut b).unwrap();
                let v: Value = serde_json::from_slice(&b[..n]).unwrap();
                if v["msg"]["cmd"] == "devStatus" {
                    u.send_to(br#"{"msg":{"cmd":"devStatus","data":{"onOff":0,"brightness":80,"color":{"r":1,"g":2,"b":3},"colorTemInKelvin":0}}}"#, from).unwrap();
                }
                out.push(v["msg"].clone());
            }
            out
        });
        let mut d = Lamp::open(&Connected { ip: "127.0.0.1".into(), ..c }, ports).unwrap();
        d.write_leds(&[Rgb::new(10, 20, 30)]).unwrap();
        d.release();
        let m = t.join().unwrap();
        assert_eq!(m[1], json!({"cmd": "turn", "data": {"value": 1}}));
        assert_eq!(m[2], json!({"cmd": "colorwc", "data": {"color": {"r": 10, "g": 20, "b": 30}, "colorTemInKelvin": 0}}));
        assert_eq!(m[3]["data"]["color"], json!({"r": 1, "g": 2, "b": 3}));
        assert_eq!(m[4], json!({"cmd": "turn", "data": {"value": 0}}));
    }

    #[test]
    fn seulement_le_reseau_local() {
        for ip in ["8.8.8.8", "142.250.1.1", "exemple.com", "::1", "", "192.168.1.300"] {
            assert!(local(ip).is_err(), "{ip}");
        }
        assert!(local(" 192.168.1.20 ").is_ok());
        assert!(probe("1.2.3.4", PORTS).is_err());
        assert_eq!(mdns_query().len(), 12 + 22 + 21);
    }
}
