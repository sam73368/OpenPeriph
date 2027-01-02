//! Pilotes cherchés à la source : NVIDIA, Intel, AMD, puis le catalogue complet de Microsoft, qui
//! contient bien plus que ce que Windows Update propose de lui-même.
//!
//! Tout se lit sans rien envoyer d'autre que le modèle de la puce. Un pilote n'est proposé que s'il
//! nomme lui-même l'appareil, et au moins aussi précisément que celui déjà en place : c'est la règle
//! de Windows, et ce qui évite d'installer le pilote d'une autre marque de PC.

use crate::http::{public_roots, Http};
use crate::pilotes::{nice_version, Date, Device, Found, Get, Offer, Source};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

type Res<T> = Result<T, String>;
/// Méthode, adresse, corps : la réponse entière. Les essais la remplacent.
pub type Fetch<'a> = &'a mut dyn FnMut(&str, &str, &str) -> Res<Vec<u8>>;

const CATALOG: &str = "https://www.catalog.update.microsoft.com";
/// Fiches ouvertes par appareil dans le catalogue : assez pour trouver, sans l'assaillir.
const LOOK: usize = 8;

/// Ce qu'il faut savoir du PC.
#[derive(Debug, Clone, Default)]
pub struct Pc {
    /// Numéro de version de Windows (« 26200 »).
    pub build: u32,
    pub laptop: bool,
    /// Fabricant et modèle de la carte mère.
    pub board: (String, String),
    /// Version du logiciel de chipset AMD, s'il est installé.
    pub chipset: Option<String>,
    /// Version d'AMD Adrenalin.
    pub radeon: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub offers: Vec<Offer>,
    /// Appareil, et ce que la source en dit.
    pub checked: Vec<(String, String)>,
    pub failed: Vec<String>,
}

// ------------------------------------------------------------------ Lecture du Web

/// Hôtes à qui OpenPeriph parle, et rien d'autre.
fn allowed(host: &str) -> bool {
    matches!(host, "www.catalog.update.microsoft.com" | "www.nvidia.com" | "gfwsl.geforce.com" | "dsadata.intel.com" | "downloadmirror.intel.com" | "www.amd.com" | "www.pcgamingwiki.com" | "download.windowsupdate.com")
        || [".download.nvidia.com", ".windowsupdate.com", ".delivery.mp.microsoft.com"].iter().any(|s| host.strip_suffix(s).is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')))
}

/// (hôte, chemin, chiffré). Une adresse douteuse est refusée.
fn split(url: &str) -> Res<(String, String, bool)> {
    let (rest, tls) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(r), _) => (r, true),
        (_, Some(r)) => (r, false),
        _ => return Err("adresse inattendue".into()),
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    if !allowed(&host) || !path.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(format!("adresse inattendue ({host})"));
    }
    Ok((host, format!("/{path}"), tls))
}

/// Connexions gardées ouvertes, une par hôte.
#[derive(Default)]
pub struct Web(HashMap<String, Http>);

impl Web {
    /// Suit les redirections, sans jamais sortir des hôtes connus.
    fn run(&mut self, method: &str, url: &str, body: &str, max: usize, sink: &mut dyn FnMut(&[u8], usize, usize) -> Res<()>) -> Res<()> {
        let mut url = url.to_string();
        let kind = if body.is_empty() { "" } else { "Content-Type: application/x-www-form-urlencoded\r\n" };
        let headers = format!("Accept: */*\r\nAccept-Language: en-US,en;q=0.9\r\n{kind}");
        for _ in 0..5 {
            let (host, path, tls) = split(&url)?;
            let mut tried = false;
            let (status, to) = loop {
                let known = self.0.remove(&host).filter(|_| tls);
                let old = known.is_some();
                let mut h = match known {
                    Some(h) => h,
                    None if tls => Http::web(&host, 443, public_roots())?,
                    None => plain(&host)?,
                };
                let mut got = false;
                // Une page d'erreur ou de redirection ne doit pas finir dans le fichier : on la trie après.
                let mut hold = vec![];
                let r = h.exchange(method, &path, &headers, body.as_bytes(), max, &mut |p, d, t| {
                    got = true;
                    if d <= 65536 && hold.len() < 65536 {
                        hold.extend_from_slice(p);
                        return Ok(());
                    }
                    if !hold.is_empty() {
                        let first = std::mem::take(&mut hold);
                        sink(&first, first.len(), t)?;
                    }
                    sink(p, d, t)
                });
                match r {
                    Ok((200, l)) => {
                        if !hold.is_empty() {
                            sink(&hold, hold.len(), hold.len())?;
                        }
                        self.0.insert(host.clone(), h);
                        break (200, l);
                    }
                    Ok(x) => {
                        self.0.insert(host.clone(), h);
                        break x;
                    }
                    // Le serveur a fermé une connexion restée ouverte : on recommence une fois.
                    Err(_) if old && !got && !tried => tried = true,
                    Err(e) => return Err(e),
                }
            };
            match (status, to) {
                (200, _) => return Ok(()),
                (301 | 302 | 303 | 307 | 308, Some(l)) => url = if l.starts_with('/') { format!("https://{host}{l}") } else { l },
                (c, _) => return Err(format!("réponse {c}")),
            }
        }
        Err("trop de redirections".into())
    }

    pub fn fetch(&mut self, method: &str, url: &str, body: &str) -> Res<Vec<u8>> {
        let mut v = vec![];
        self.run(method, url, body, 24 << 20, &mut |p, _, _| {
            v.extend_from_slice(p);
            Ok(())
        })?;
        Ok(v)
    }
}

fn plain(host: &str) -> Res<Http> {
    use std::net::ToSocketAddrs;
    let a = (host, 80).to_socket_addrs().map_err(|_| "pas de connexion Internet")?.min_by_key(|a| a.is_ipv6()).ok_or("pas de connexion Internet")?;
    Http::plain(host, a)
}

/// Encode une valeur pour une adresse ou un formulaire.
pub fn encode(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Texte visible d'un bout de page, sur une ligne.
fn text(html: &str) -> String {
    if let Some((a, b)) = html.split_once("<script") {
        // Le code de la page n'est pas du texte.
        return format!("{} {}", text(a), text(b.split_once("</script>").map_or("", |x| x.1))).trim().to_string();
    }
    let mut o = String::with_capacity(html.len() / 2);
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                tag = true;
                o.push(' ');
            }
            '>' if tag => tag = false,
            _ if !tag => o.push(c),
            _ => {}
        }
    }
    let o = o.replace("&nbsp;", " ").replace("&#160;", " ").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Compare « 8.11.26.148 » et « 8.05.04.516 » nombre par nombre.
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let n = |v: &str| -> Vec<u64> { v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap_or(0)).collect() };
    let (mut a, mut b) = (n(a), n(b));
    let k = a.len().max(b.len());
    a.resize(k, 0);
    b.resize(k, 0);
    a.cmp(&b)
}

fn newer(a: &str, b: &str) -> bool {
    compare(a, b).is_gt()
}

/// Date américaine : « 7/28/2026 ».
fn us_date(t: &str) -> Option<Date> {
    let mut p = t.trim().split('/');
    let (m, d, y) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    (p.next().is_none() && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

fn iso_date(t: &str) -> Option<Date> {
    let mut p = t.get(..10)?.split('-');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

/// Date de NVIDIA : « Tue Dec 01, 2026 ».
fn word_date(t: &str) -> Option<Date> {
    let p: Vec<&str> = t.split([' ', ',']).filter(|x| !x.is_empty()).collect();
    let [.., m, d, y] = p[..] else { return None };
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| m.starts_with(x))? as u8 + 1;
    Some((y.parse().ok()?, m, d.parse().ok()?))
}

// ------------------------------------------------------------------------- NVIDIA

/// Lignes d'une liste de NVIDIA : (parent, nom, valeur).
fn lookup(xml: &str) -> Vec<(String, String, String)> {
    let inside = |t: &str, a: &str, b: &str| t.split_once(a).and_then(|x| x.1.split_once(b)).map(|x| text(x.0)).unwrap_or_default();
    xml.split("<LookupValue ").skip(1).map(|p| (inside(p, "ParentID=\"", "\""), inside(p, "<Name>", "</Name>"), inside(p, "<Value>", "</Value>"))).filter(|x| !x.1.is_empty() && x.2.bytes().all(|b| b.is_ascii_digit())).collect()
}

fn plain_name(n: &str) -> String {
    n.to_lowercase().replace("nvidia", "").replace("(tm)", "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Numéro de la carte chez NVIDIA. Un même nom existe parfois en version de bureau et portable.
fn card(name: &str, laptop: bool, cards: &[(String, String, String)], series: &[(String, String, String)]) -> Option<String> {
    let portable: BTreeSet<&str> = series.iter().filter(|s| s.1.to_lowercase().contains("notebook")).map(|s| s.2.as_str()).collect();
    let full = plain_name(name);
    // « GeForce GTX 1060 6GB » figure parfois sans sa mémoire, et un portable « Max-Q » sans ce mot.
    let short = full.split(' ').filter(|w| !(w.ends_with("gb") && w[..w.len() - 2].bytes().all(|b| b.is_ascii_digit()))).collect::<Vec<_>>().join(" ");
    let base = short.replace(" with max-q design", "");
    for n in [&full, &short, &base] {
        let hits: Vec<_> = cards.iter().filter(|c| c.1.split(" / ").any(|x| plain_name(x) == *n)).collect();
        if let Some(c) = hits.iter().find(|c| portable.contains(c.0.as_str()) == laptop).or(hits.first()) {
            return Some(c.2.clone());
        }
    }
    None
}

fn nvidia(pc: &Pc, d: &Device, get: Fetch) -> Res<(Option<Offer>, String)> {
    let list = |get: Fetch, t: u8| Ok::<_, String>(lookup(&String::from_utf8_lossy(&get("GET", &format!("https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID={t}"), "")?)));
    let (series, cards) = (list(get, 2)?, list(get, 3)?);
    if cards.is_empty() {
        return Err("sa liste de cartes a changé de forme".into());
    }
    let Some(id) = card(&d.name, pc.laptop, &cards, &series) else { return Err(format!("carte inconnue de sa liste ({})", d.name)) };
    let os = if pc.build >= 22000 { 135 } else { 57 };
    let r = get("GET", &format!("https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&pfid={id}&osID={os}&languageCode=1033&dch=1&upCRD=0&numberOfResults=1"), "")?;
    let v: Value = serde_json::from_slice(&r).map_err(|_| "réponse illisible")?;
    let i = &v["IDS"][0]["downloadInfo"];
    let t = |k: &str| i[k].as_str().unwrap_or_default().to_string();
    let (version, url) = (t("Version"), t("DownloadURL"));
    if version.is_empty() || t("IsBeta") == "1" {
        return Err("aucun pilote publié pour cette carte".into());
    }
    let have = nice_version(&d.version, d.vendor);
    // Le pilote de base de Windows n'a pas de numéro NVIDIA à comparer.
    if d.provider.starts_with("NVIDIA") && !newer(&version, &have) {
        return Ok((None, format!("À jour selon NVIDIA ({version})")));
    }
    let ok = split(&url).is_ok_and(|u| u.0.ends_with(".download.nvidia.com") && u.1.ends_with(".exe") && u.2);
    let page = t("DetailsURL");
    let page = if page.starts_with("https://www.nvidia.com/") { page } else { "https://www.nvidia.com/drivers/".into() };
    Ok((
        Some(Offer {
            id: format!("nvidia-{version}"),
            title: format!("NVIDIA GeForce Game Ready {version}"),
            maker: "NVIDIA".into(),
            model: d.name.clone(),
            class: "Video".into(),
            hardware: d.ids.first().cloned().unwrap_or_default(),
            date: word_date(&t("ReleaseDateTime")),
            size: size(&t("DownloadURLFileSize")),
            source: Source::Nvidia,
            get: if ok { Get::Setup { url, sha1: None, signer: "NVIDIA Corporation" } } else { Get::Page(page.clone()) },
            have: have.clone(),
            version: version.clone(),
            newer: true,
            notes: Some(page),
            ..Default::default()
        }),
        format!("{version} disponible chez NVIDIA"),
    ))
}

/// « 1.04 GB » en octets.
fn size(t: &str) -> u64 {
    let mut p = t.split_whitespace();
    let n: f64 = p.next().and_then(|n| n.replace(',', ".").parse().ok()).unwrap_or(0.0);
    let k = match p.next() {
        Some("GB") => 1u64 << 30,
        Some("MB") => 1 << 20,
        Some("KB") => 1 << 10,
        _ => 0,
    };
    (n * k as f64) as u64
}

// ---------------------------------------------------------------------------- AMD

/// « X570 », « B650E », « TRX40 » dans le nom de la carte mère, et le socket qui va avec.
fn amd_chipset(board: &str) -> Option<(String, &'static str)> {
    let b = board.to_uppercase();
    b.split(|c: char| !c.is_ascii_alphanumeric()).find_map(|w| {
        for (n, s) in [("TRX40", "strx4"), ("TRX50", "str5"), ("WRX80", "swrx8"), ("WRX90", "str5")] {
            if w.starts_with(n) {
                return Some((n.to_string(), s));
            }
        }
        let n = w.get(..4)?;
        let s = match n {
            "A320" | "B350" | "X370" | "B450" | "X470" | "A520" | "B550" | "X570" => "am4",
            "A620" | "B650" | "X670" | "B840" | "B850" | "X870" => "am5",
            _ => return None,
        };
        // « X570S » est un X570 ; « B650E » a sa propre page.
        Some((if s == "am5" && w[4..].starts_with('E') { format!("{n}E") } else { n.to_string() }, s))
    })
}

/// Page des pilotes d'une carte Radeon RX, d'après son nom.
fn radeon_page(name: &str) -> Option<String> {
    let n = name.to_lowercase().replace("(tm)", "");
    let mut w = n.split_whitespace().skip_while(|w| *w != "rx").skip(1);
    let num = w.next().filter(|x| x.len() == 4 && x.bytes().all(|b| b.is_ascii_digit()) && matches!(x.as_bytes()[0], b'5'..=b'7' | b'9'))?;
    let tail: String = w.take_while(|x| matches!(*x, "xt" | "xtx" | "gre")).map(|x| format!("-{x}")).collect();
    Some(format!("https://www.amd.com/en/support/downloads/drivers.html/graphics/radeon-rx/radeon-rx-{}000-series/amd-radeon-rx-{num}{tail}.html", &num[..1]))
}

/// Premier pilote de la page dont le nom contient `what` : (version, date).
fn amd_page(html: &str, what: &str) -> Option<(String, Option<Date>)> {
    let t = text(html);
    let mut rest = &t[t.find(what)?..];
    while let Some(i) = rest.find("Revision Number") {
        rest = &rest[i + 15..];
        let near: String = rest.chars().take(90).collect();
        let v = near.split_whitespace().find(|w| w.contains('.') && w.bytes().all(|b| b.is_ascii_digit() || b == b'.') && w.bytes().next().is_some_and(|b| b.is_ascii_digit()))?;
        let after: String = rest.chars().take(400).collect();
        let date = after.split("Release Date").nth(1).and_then(|x| iso_date(x.trim_start()));
        return Some((v.to_string(), date));
    }
    None
}

struct Amd<'a> {
    page: String,
    what: &'a str,
    model: String,
    title: &'a str,
    have: Option<&'a String>,
    hardware: String,
}

fn amd(a: Amd, get: Fetch) -> Res<(Option<Offer>, String)> {
    let html = String::from_utf8_lossy(&get("GET", &a.page, "")?).into_owned();
    let (version, date) = amd_page(&html, a.what).ok_or("sa page a changé de forme")?;
    if a.have.is_some_and(|h| !newer(&version, h)) {
        return Ok((None, format!("À jour selon AMD ({version})")));
    }
    Ok((
        Some(Offer {
            id: format!("amd-{version}"),
            title: format!("{} {version}", a.title),
            maker: "AMD".into(),
            model: a.model,
            hardware: a.hardware,
            date,
            source: Source::Amd,
            // AMD ne laisse télécharger que depuis son site.
            get: Get::Page(a.page),
            have: a.have.cloned().unwrap_or_default(),
            version: version.clone(),
            newer: true,
            ..Default::default()
        }),
        format!("{version} disponible chez AMD"),
    ))
}

// -------------------------------------------------------------------------- Intel

/// Extrait un fichier d'une archive ZIP tenue en mémoire.
fn unzip(z: &[u8], name: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let u16_at = |i: usize| z.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |i: usize| z.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let end = (0..z.len().saturating_sub(21)).rev().take(70_000).find(|i| z[*i..].starts_with(b"PK\x05\x06"))?;
    let (n, mut p) = (u16_at(end + 10)?, u32_at(end + 16)?);
    for _ in 0..n {
        if !z.get(p..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (way, len, a, b, c, at) = (u16_at(p + 10)?, u32_at(p + 20)?, u16_at(p + 28)?, u16_at(p + 30)?, u16_at(p + 32)?, u32_at(p + 42)?);
        if z.get(p + 46..p + 46 + a)? == name.as_bytes() {
            let from = at + 30 + u16_at(at + 26)? + u16_at(at + 28)?;
            let data = z.get(from..from + len)?;
            let mut out = vec![];
            match way {
                0 => out.extend_from_slice(data),
                8 => {
                    flate2::read::DeflateDecoder::new(data).take(64 << 20).read_to_end(&mut out).ok()?;
                }
                _ => return None,
            }
            return Some(out);
        }
        p += 46 + a + b + c;
    }
    None
}

/// « VEN_8086&DEV_2725&SUBSYS_*8086 » désigne-t-il cet identifiant ? Morceau par morceau, « * » = n'importe quoi.
fn fits(pattern: &str, id: &str) -> bool {
    let tail = id.rsplit('\\').next().unwrap_or(id);
    let mut have = tail.split('&');
    let mut any = false;
    for p in pattern.split('&') {
        let Some(h) = have.next() else { return false };
        any = true;
        let ok = match p.split_once('*') {
            None => p.eq_ignore_ascii_case(h),
            Some((a, b)) => h.len() >= a.len() + b.len() && h.get(..a.len()).is_some_and(|x| x.eq_ignore_ascii_case(a)) && h.get(h.len() - b.len()..).is_some_and(|x| x.eq_ignore_ascii_case(b)),
        };
        if !ok {
            return false;
        }
    }
    any && pattern.contains('&')
}

/// Noms qu'Intel donne à cette version de Windows.
fn intel_windows(os: &Value, build: u32) -> BTreeSet<String> {
    let mut v = BTreeSet::from([if build >= 22000 { "windows-11-64" } else { "windows-10-64" }.to_string()]);
    for o in os["OperatingSystems"].as_array().into_iter().flatten() {
        let (Some(id), Some(min)) = (o["DsaId"].as_str(), o["BuildMin"].as_u64()) else { continue };
        if o["Is64Bit"].as_bool() == Some(true) && o["IsServer"].as_bool() != Some(true) && build as u64 >= min && o["BuildMax"].as_u64().is_none_or(|m| build as u64 <= m) {
            v.insert(id.to_string());
        }
    }
    v
}

/// Compare les appareils au catalogue d'Intel. Retourne aussi ceux qu'il connaît.
fn intel_read(config: &Value, os: &BTreeSet<String>, devs: &[Device]) -> (Vec<Offer>, Vec<(String, String)>) {
    let list = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
    let mut best: BTreeMap<usize, (String, &Value)> = BTreeMap::new();
    for e in config.as_array().into_iter().flatten().filter(|e| e["IsBeta"].as_bool() != Some(true) && e["IntelSystemOnly"].as_bool() != Some(true)) {
        for c in e["Components"].as_array().into_iter().flatten() {
            let Some(version) = c["Version"].as_str().filter(|v| !v.is_empty()) else { continue };
            // Avec un masque, ce n'est pas la version du pilote qui est comparée.
            if c["DetectionType"].as_str() != Some("Default") || c["VersionComparisonMask"].as_str().is_some_and(|m| !m.is_empty()) {
                continue;
            }
            let only = list(&c["OperatingSystemOverrides"]);
            let good = if only.is_empty() { e["Files"].as_array().into_iter().flatten().any(|f| list(&f["OperatingSystems"]).iter().any(|o| os.contains(o))) } else { only.iter().any(|o| os.contains(o)) };
            if !good {
                continue;
            }
            let want = list(&c["DetectionValues"]);
            for (i, d) in devs.iter().enumerate() {
                if d.ids.iter().any(|id| want.iter().any(|w| fits(w, id))) && best.get(&i).is_none_or(|b| newer(version, &b.0)) {
                    best.insert(i, (version.to_string(), e));
                }
            }
        }
    }
    let (mut offers, mut checked) = (Vec::<Offer>::new(), vec![]);
    for (i, (version, e)) in best {
        let d = &devs[i];
        if d.provider.to_lowercase().contains("intel") && !newer(&version, &d.version) {
            checked.push((d.name.clone(), format!("À jour selon Intel ({version})")));
            continue;
        }
        checked.push((d.name.clone(), format!("{version} disponible chez Intel")));
        let id = format!("intel-{}", e["Id"].as_u64().unwrap_or(0));
        // Un même paquet sert parfois à plusieurs appareils.
        if offers.iter().any(|o| o.id == id) {
            continue;
        }
        let page = e["Url"].as_str().filter(|u| u.starts_with("https://www.intel.com/")).unwrap_or("https://www.intel.com/content/www/us/en/download-center/home.html").to_string();
        let file = e["Files"].as_array().into_iter().flatten().find(|f| {
            let u = f["Url"].as_str().unwrap_or("");
            u.ends_with(".exe") && split(u).is_ok_and(|x| x.0 == "downloadmirror.intel.com" && x.2) && f["Hash"].as_str().is_some_and(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())) && list(&f["OperatingSystems"]).iter().any(|o| os.contains(o))
        });
        offers.push(Offer {
            id,
            title: format!("{} {}", e["Name"].as_str().unwrap_or("Pilote Intel").replace(['®', '™', '*'], ""), version),
            maker: "Intel".into(),
            model: d.name.clone(),
            hardware: d.ids.first().cloned().unwrap_or_default(),
            date: e["DisplayReleaseDate"].as_str().and_then(iso_date),
            size: file.and_then(|f| f["Size"].as_u64()).unwrap_or(0),
            source: Source::Intel,
            get: match file {
                Some(f) => Get::Setup { url: f["Url"].as_str().unwrap_or("").into(), sha1: f["Hash"].as_str().map(str::to_lowercase), signer: "Intel" },
                None => Get::Page(page.clone()),
            },
            have: if d.provider == "Microsoft" { String::new() } else { d.version.clone() },
            version,
            newer: true,
            notes: Some(page),
            ..Default::default()
        });
    }
    (offers, checked)
}

// --------------------------------------------------------------- Catalogue Microsoft

#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    title: String,
    products: String,
    class: String,
    /// Mise en ligne, forcément après la date du pilote.
    date: Option<Date>,
    version: String,
    size: u64,
}

fn guid(t: &str) -> bool {
    t.len() == 36 && t.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// Lignes de résultats. `None` si la page n'a plus la forme attendue.
fn rows(html: &str) -> Option<Vec<Row>> {
    let Some((_, table)) = html.split_once("id=\"ctl00_catalogBody_updateMatches\"") else {
        // Aucun résultat : la page le dit, sans tableau.
        return html.contains("ctl00_catalogBody_noResultText").then(Vec::new);
    };
    let mut v = vec![];
    for tr in table.split("<tr id=\"").skip(1) {
        let Some(id) = tr.get(..36).filter(|i| guid(i)) else { continue };
        let tr = tr.split("</tr>").next().unwrap_or(tr);
        let cell = |n: usize| tr.split_once(&format!("_C{n}_R")).and_then(|x| x.1.split_once('>')).map(|x| x.1.split("</td>").next().unwrap_or("")).unwrap_or("");
        let bytes = tr.split_once("_originalSize\">").map(|x| x.1.chars().take_while(char::is_ascii_digit).collect::<String>()).unwrap_or_default();
        v.push(Row { id: id.to_lowercase(), title: text(cell(1)), products: text(cell(2)), class: text(cell(3)), date: us_date(&text(cell(4))), version: text(cell(5)), size: bytes.parse().unwrap_or(0) });
    }
    Some(v)
}

/// Numéro de version de Windows derrière un nom de produit du catalogue.
fn oldest(product: &str) -> Option<u32> {
    let p = product.to_lowercase();
    let eleven = p.contains("windows 11");
    if !eleven && !p.contains("windows 10") {
        return None;
    }
    // Du plus précis au plus vague.
    let names = [
        ("26h1", 28000), ("26h2", 26300), ("25h2", 26200), ("24h2", 26100), ("23h2", 22631), ("22h2", if eleven { 22621 } else { 19045 }), ("21h2", if eleven { 22000 } else { 19044 }), ("21h1", 19043), ("20h2", 19042), ("2004", 19041), ("vibranium", 19041),
        ("1909", 18363), ("1903", 18362), ("1809", 17763), ("1803", 17134), ("1709", 16299), ("fall creators", 16299), ("1703", 15063), ("creators", 15063), ("1607", 14393), ("anniversary", 14393),
    ];
    Some(names.iter().find(|n| p.contains(n.0)).map_or(if eleven { 22000 } else { 10240 }, |n| n.1))
}

/// Ce pilote est-il publié pour cette version de Windows ? Les noms de produits contiennent des virgules.
fn suits(products: &str, build: u32) -> bool {
    let mut parts = vec![];
    let mut rest = products;
    while let Some(i) = rest.get(1..).and_then(|r| r.find("Windows ")) {
        parts.push(&rest[..i + 1]);
        rest = &rest[i + 1..];
    }
    parts.push(rest);
    parts.iter().filter(|p| !p.contains("Server") && !p.contains("Client S") && !p.contains("Windows 10 S")).filter_map(|p| oldest(p)).any(|b| b <= build)
}

#[derive(Debug, Default, PartialEq)]
struct Sheet {
    ids: Vec<String>,
    date: Option<Date>,
    arch: String,
    provider: String,
    version: String,
}

/// Fiche d'un pilote : surtout la liste des appareils qu'il accepte.
fn sheet(html: &str) -> Sheet {
    let t = text(html);
    // Chaque valeur suit une balise au nom fixe, quelle que soit la langue de la page.
    let after = |mark: &str, end: &str| html.split_once(mark).and_then(|x| x.1.split_once('>')).map(|x| text(x.1.split(end).next().unwrap_or(""))).unwrap_or_default();
    let field = |id: &str| after(&format!("id=\"ScopedViewHandler_{id}\""), "</span>");
    let mut ids: Vec<String> = t
        .split([' ', ',', ';', '"'])
        .filter(|w| ["PCI\\", "USB\\", "HDAUDIO\\", "ACPI\\", "HID\\", "INTELAUDIO\\", "BTH\\"].iter().any(|b| w.get(..b.len()).is_some_and(|x| x.eq_ignore_ascii_case(b))))
        .map(str::to_uppercase)
        .collect();
    ids.dedup();
    Sheet {
        ids,
        date: us_date(&field("versionDate")),
        arch: after("id=\"archDiv\"", "</div>"),
        provider: field("driverProvider"),
        version: field("version"),
    }
}

/// Recherches à faire pour un appareil, de la carte précise à la puce seule.
fn queries(part: &Found) -> Vec<String> {
    let Some(id) = part.ids.first() else { return vec![] };
    let Some((bus, tail)) = id.split_once('\\') else { return vec![] };
    let keep = |tags: &[&str]| -> Option<String> {
        let v: Vec<&str> = tail.split('&').filter(|s| tags.iter().any(|t| s.starts_with(t))).collect();
        (v.len() >= 2).then(|| format!("{bus}\\{}", v.join("&")))
    };
    let mut v: Vec<String> = match bus {
        "PCI" | "HDAUDIO" => [keep(&["FUNC_", "VEN_", "DEV_", "SUBSYS_"]), keep(&["FUNC_", "VEN_", "DEV_"])].into_iter().flatten().collect(),
        "USB" => [keep(&["VID_", "PID_", "MI_"])].into_iter().flatten().collect(),
        _ => vec![],
    };
    v.dedup();
    v
}

/// Place d'un identifiant dans l'ordre de préférence de Windows : 0 = le plus précis.
fn rank(part: &Found, id: &str) -> Option<usize> {
    part.ids.iter().chain(&part.compat).position(|x| x == id)
}

fn same_family(class: &str, part: &Found) -> bool {
    let c = class.to_lowercase();
    if ["firmware", "extension", "software", "component"].iter().any(|x| c.contains(x)) || !c.contains("driver") {
        return false;
    }
    let mine = part.class.to_lowercase();
    let is = |a: &str, b: &str| c.contains(a) == (mine == b);
    // Une carte graphique porte aussi une sortie son : même marque, autre pilote.
    mine.is_empty() || is("video", "display") && is("sound", "media") && (is("network", "net") || mine == "bluetooth")
}

fn first_word(t: &str) -> String {
    t.split_whitespace().next().unwrap_or("").to_lowercase()
}

/// Cherche mieux que le pilote actuel. `Ok(None)` : rien de plus récent pour cet appareil précis.
fn catalog_one(part: &Found, name: &str, build: u32, get: Fetch) -> Res<Option<Offer>> {
    let now = if part.matching.is_empty() { None } else { rank(part, &part.matching) };
    let base = part.provider.is_empty() || part.provider == "Microsoft" || part.problem != 0;
    for q in queries(part) {
        let page = get("GET", &format!("{CATALOG}/Search.aspx?q={}", encode(&q)), "")?;
        let mut list = rows(&String::from_utf8_lossy(&page)).ok_or("sa page a changé de forme")?;
        list.retain(|r| same_family(&r.class, part) && suits(&r.products, build));
        // Mis en ligne avant la date du pilote actuel : ne peut pas être plus récent.
        list.retain(|r| base || r.date.zip(part.date).is_none_or(|(r, p)| r > p));
        list.sort_by(|a, b| b.date.cmp(&a.date).then(compare(&b.version, &a.version)));
        // Le même pilote revient pour chaque édition de Windows : on regarde d'abord un exemplaire de chacun.
        let mut seen = BTreeSet::new();
        let (first, again): (Vec<&Row>, Vec<&Row>) = list.iter().partition(|r| seen.insert((r.date, r.version.clone(), r.size)));
        for r in first.into_iter().chain(again).take(LOOK) {
            let s = sheet(&String::from_utf8_lossy(&get("GET", &format!("{CATALOG}/ScopedViewInline.aspx?updateid={}", r.id), "")?));
            let arch = s.arch.to_uppercase();
            if !(arch.contains("AMD64") || arch.contains("X64")) || s.provider == "Microsoft" {
                continue;
            }
            let Some((at, id)) = s.ids.iter().filter_map(|i| rank(part, i).map(|k| (k, i))).min() else { continue };
            // Windows refuserait un pilote qui vise l'appareil de moins près que l'actuel.
            if !base && now.is_some_and(|n| at > n) {
                continue;
            }
            // La liste écrit parfois « n/a » : la fiche, elle, donne la version.
            let version = if s.version.starts_with(|c: char| c.is_ascii_digit()) { s.version } else { r.version.clone() };
            if !version.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let date = s.date.or(r.date);
            let fresher = date.zip(part.date).is_some_and(|(a, b)| a > b);
            let line = first_word(&s.provider) == first_word(&part.provider);
            if !base && !(fresher && (!line || newer(&version, &part.version))) {
                continue;
            }
            return Ok(Some(Offer {
                id: r.id.clone(),
                title: format!("{} {}", if s.provider.is_empty() { "Pilote" } else { &s.provider }, version),
                maker: s.provider,
                model: name.to_string(),
                class: r.class.clone(),
                hardware: id.clone(),
                date,
                size: r.size,
                source: Source::Catalog,
                have: if base { String::new() } else { part.version.clone() },
                version,
                newer: true,
                generic: !id.contains("SUBSYS_") && !id.starts_with("USB"),
                ..Default::default()
            }));
        }
    }
    Ok(None)
}

/// Vaut-il la peine d'interroger le catalogue pour ce morceau ?
fn worth(part: &Found) -> bool {
    let class = part.class.to_lowercase();
    let third = !part.provider.is_empty() && part.provider != "Microsoft";
    !queries(part).is_empty() && (part.problem != 0 && part.problem != 22 || third && class != "firmware" && class != "softwarecomponent" && class != "extension" || !third && matches!(class.as_str(), "net" | "media" | "display" | "bluetooth") && part.ids[0].starts_with(['P', 'H']))
}

// ---------------------------------------------------------------------- Recherche

/// Interroge chaque source. `step` reçoit ce qui est en cours ; `stop` interrompt entre deux requêtes.
pub fn search(pc: &Pc, devs: &[Device], get: Fetch, step: &dyn Fn(String), stop: &AtomicBool) -> Report {
    let mut r = Report::default();
    let has = |d: &Device, v: &str| d.ids.iter().any(|i| i.contains(v));
    let display = |d: &Device| d.parts.iter().any(|p| p.class.eq_ignore_ascii_case("display"));
    // Puces dont le fabricant a déjà répondu : le catalogue n'a rien à ajouter.
    let mut covered: Vec<&str> = vec![];
    let mut known: BTreeSet<String> = BTreeSet::new();
    let take = |r: &mut Report, who: &str, name: &str, x: Res<(Option<Offer>, String)>| match x {
        Ok((o, t)) => {
            r.offers.extend(o);
            r.checked.push((name.into(), t));
            true
        }
        Err(e) => {
            r.failed.push(format!("{who} : {e}"));
            false
        }
    };

    if let Some(d) = devs.iter().find(|d| has(d, "VEN_10DE") && display(d)) {
        step("NVIDIA…".into());
        if take(&mut r, "NVIDIA", &d.name, nvidia(pc, d, get)) {
            covered.push("VEN_10DE");
        }
    }
    if let Some((d, page)) = devs.iter().filter(|d| has(d, "VEN_1002") && display(d)).find_map(|d| Some((d, radeon_page(&d.name)?))) {
        step("AMD…".into());
        let a = Amd { page, what: "AMD Software", model: d.name.clone(), title: "AMD Adrenalin", have: pc.radeon.as_ref(), hardware: d.ids.first().cloned().unwrap_or_default() };
        if take(&mut r, "AMD", &d.name, amd(a, get)) {
            covered.push("VEN_1002");
        }
    }
    if let Some((c, socket)) = amd_chipset(&pc.board.1).filter(|_| devs.iter().any(|d| has(d, "VEN_1022"))) {
        step(format!("AMD, chipset {c}…"));
        let name = format!("Chipset AMD {c}");
        let a = Amd { page: format!("https://www.amd.com/en/support/downloads/drivers.html/chipsets/{socket}/{}.html", c.to_lowercase()), what: "AMD Chipset Drivers", model: name.clone(), title: "Pilotes du chipset AMD", have: pc.chipset.as_ref(), hardware: String::new() };
        if take(&mut r, "AMD", &name, amd(a, get)) {
            covered.push("VEN_1022");
        }
    }
    if devs.iter().any(|d| has(d, "VEN_8086") || has(d, "VID_8087")) && !stop.load(Relaxed) {
        step("Intel…".into());
        let mut read = || -> Res<(Value, Value)> {
            let z = get("GET", "https://dsadata.intel.com/data/en", "")?;
            let j = |n: &str| unzip(&z, n).and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok());
            Ok((j("software-configurations.json").ok_or("son catalogue a changé de forme")?, j("os.json").ok_or("son catalogue a changé de forme")?))
        };
        match read() {
            Ok((config, os)) => {
                let (o, c) = intel_read(&config, &intel_windows(&os, pc.build), devs);
                known.extend(c.iter().map(|x| x.0.clone()));
                r.offers.extend(o);
                r.checked.extend(c);
            }
            Err(e) => r.failed.push(format!("Intel : {e}")),
        }
    }

    let mut seen = BTreeSet::new();
    let todo: Vec<(&Device, &Found)> = devs
        .iter()
        .filter(|d| !known.contains(&d.name) && !covered.iter().any(|v| has(d, v)))
        .flat_map(|d| d.parts.iter().map(move |p| (d, p)))
        .filter(|(_, p)| worth(p) && seen.insert(queries(p)))
        .collect();
    let n = todo.len();
    let mut missed = 0;
    for (i, (d, p)) in todo.into_iter().enumerate() {
        if stop.load(Relaxed) {
            break;
        }
        step(format!("Catalogue Microsoft, {} sur {n} : {}", i + 1, d.name));
        match catalog_one(p, &d.name, pc.build, get) {
            Ok(Some(o)) => {
                missed = 0;
                r.checked.push((d.name.clone(), format!("{} disponible", o.version)));
                r.offers.push(o);
            }
            Ok(None) => {
                missed = 0;
                r.checked.push((d.name.clone(), "Rien de plus récent pour cet appareil dans le catalogue Microsoft".into()));
            }
            Err(e) => {
                missed += 1;
                if missed == 1 {
                    r.failed.push(format!("Catalogue Microsoft : {e}"));
                }
                // Inutile d'insister : le site est en panne ou a changé.
                if missed == 3 {
                    break;
                }
            }
        }
    }
    r
}

/// Une seule proposition par appareil : celle du fabricant, sinon la plus récente.
pub fn merge(update: Vec<Offer>, mut found: Vec<Offer>, devs: &[Device]) -> Vec<Offer> {
    use crate::pilotes::{advice, target, Advice};
    for o in update {
        let mine = target(&o, devs).map(|d| &d.name);
        match advice(&o, target(&o, devs)) {
            Advice::Older => continue,
            Advice::Firmware => {}
            _ => {
                if let Some(i) = found.iter().position(|f| mine.is_some() && target(f, devs).map(|d| &d.name) == mine) {
                    let f = &found[i];
                    // À date égale, Windows Update : même fichier, installation plus simple.
                    if f.source == Source::Catalog && o.date.zip(f.date).is_some_and(|(a, b)| a >= b) {
                        found[i] = o;
                    }
                    continue;
                }
            }
        }
        found.push(o);
    }
    found
}

// ------------------------------------------------------------------ Téléchargement

#[cfg_attr(not(windows), allow(dead_code))]
fn base64(t: &str) -> Option<Vec<u8>> {
    let (mut out, mut acc, mut n) = (vec![], 0u32, 0);
    for b in t.bytes().filter(|b| *b != b'=') {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    Some(out)
}

/// Fichiers d'un pilote du catalogue : adresse et empreinte.
#[cfg_attr(not(windows), allow(dead_code))]
fn links(page: &str) -> Vec<(String, Vec<u8>)> {
    let field = |i: usize, f: &str| {
        let (_, r) = page.split_once(&format!("downloadInformation[0].files[{i}].{f}"))?;
        let (_, r) = r.split_once('\'')?;
        Some(r.split_once('\'')?.0.to_string())
    };
    (0..16).map_while(|i| Some((field(i, "url")?, field(i, "digest").and_then(|d| base64(&d)).unwrap_or_default()))).collect()
}

/// Reçoit un fichier et vérifie son empreinte. En cas d'échec, il n'en reste rien.
fn receive(url: &str, sum: Option<&[u8]>, to: &Path, progress: &dyn Fn(usize, usize), stop: &AtomicBool) -> Res<()> {
    use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY, SHA256};
    use std::io::Write;
    if sum.is_none() && !split(url)?.2 {
        return Err("fichier sans empreinte".into());
    }
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut hash = Context::new(if sum.is_some_and(|s| s.len() == 32) { &SHA256 } else { &SHA1_FOR_LEGACY_USE_ONLY });
    let r = Web::default().run("GET", url, "", 3 << 30, &mut |p, done, total| {
        if stop.load(Relaxed) {
            return Err("arrêté".into());
        }
        hash.update(p);
        progress(done, total);
        file.write_all(p).map_err(|e| e.to_string())
    });
    let r = r.and_then(|_| file.sync_all().map_err(|e| e.to_string())).and_then(|_| match sum {
        Some(s) if hash.finish().as_ref() != s => Err("le fichier reçu est abîmé ou modifié".into()),
        _ => Ok(()),
    });
    drop(file);
    if r.is_err() {
        let _ = std::fs::remove_file(to);
    }
    r
}

/// Télécharge l'installateur d'un fabricant. Reste à vérifier sa signature avant de l'ouvrir.
pub fn setup(url: &str, sha1: Option<&str>, dir: &Path, progress: &dyn Fn(usize, usize), stop: &AtomicBool) -> Res<PathBuf> {
    let name: String = url.rsplit('/').next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).collect();
    if !split(url)?.2 || !name.to_lowercase().ends_with(".exe") || name.starts_with('.') {
        return Err("adresse inattendue".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let sum: Option<Vec<u8>> = sha1.map(|h| (0..h.len() / 2).filter_map(|i| u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok()).collect());
    if sum.as_ref().is_some_and(|s| s.len() != 20) {
        return Err("empreinte illisible".into());
    }
    let to = dir.join(name);
    receive(url, sum.as_deref(), &to, progress, stop)?;
    let mut head = [0u8; 2];
    let ok = std::fs::File::open(&to).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && &head == b"MZ";
    if !ok {
        let _ = std::fs::remove_file(&to);
        return Err("le fichier reçu n'est pas un programme Windows".into());
    }
    Ok(to)
}

/// Télécharge les archives d'un pilote du catalogue dans `dir`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn cabs(id: &str, dir: &Path) -> Res<Vec<PathBuf>> {
    if !guid(id) {
        return Err("identifiant inattendu".into());
    }
    let ask = format!("[{{\"size\":0,\"languages\":\"\",\"uidInfo\":\"{id}\",\"updateID\":\"{id}\"}}]");
    let page = Web::default().fetch("POST", &format!("{CATALOG}/DownloadDialog.aspx"), &format!("updateIDs={}", encode(&ask)))?;
    let list = links(&String::from_utf8_lossy(&page));
    if list.is_empty() {
        return Err("aucun fichier proposé".into());
    }
    let never = AtomicBool::new(false);
    let mut out = vec![];
    for (i, (url, sum)) in list.iter().enumerate().filter(|(_, l)| l.0.to_lowercase().ends_with(".cab")) {
        let to = dir.join(format!("{id}-{i}.cab"));
        let sum = Some(sum.as_slice()).filter(|s| s.len() == 20 || s.len() == 32);
        // La même adresse en version chiffrée quand elle existe ; sinon l'empreinte fait foi.
        let safe = url.replacen("http://", "https://", 1);
        receive(&safe, sum, &to, &|_, _| {}, &never).or_else(|e| if *url != safe { receive(url, sum, &to, &|_, _| {}, &never) } else { Err(e) })?;
        out.push(to);
    }
    if out.is_empty() { Err("aucune archive de pilote".into()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pilotes::{tidy, Advice};

    /// Ligne de résultat, telle que le catalogue l'écrit.
    fn line(id: &str, title: &str, products: &str, class: &str, date: &str, version: &str) -> String {
        format!(
            "</tr><tr id=\"{id}_R0\" style=\"border-width:0px;\">\n<td class=\"resultsIconWidth \" id=\"{id}_C0_R0\">\n</td><td class=\"resultspadding\" id=\"{id}_C1_R0\">\n<a id='{id}_link' href= \"javascript:void(0);\" onclick='goToDetails(\"{id}\");'>\n {title}\n</a>\n</td><td id=\"{id}_C2_R0\">\n {products}\n</td><td id=\"{id}_C3_R0\">\n {class}\n</td><td id=\"{id}_C4_R0\">\n {date}\n</td><td id=\"{id}_C5_R0\">\n {version}\n</td><td id=\"{id}_C6_R0\">\n<span id=\"{id}_size\">12.3 MB</span>\n<span class=\"noDisplay\" id=\"{id}_originalSize\">12897484</span>\n</td><td id=\"{id}_C7_R0\"><input id=\"{id}\" type=\"button\" value='Download' /></td>\n "
        )
    }
    fn page(lines: &[String]) -> String {
        format!("<table class=\"resultsBorder\" id=\"ctl00_catalogBody_updateMatches\" style=\"x\">\n<tr id=\"headerRow\"><td id=\"header_C0\">&nbsp;</td>{}</tr></table>", lines.concat())
    }
    /// Fiche, avec les balises du vrai site.
    fn sheet_page(company: &str, provider: &str, date: &str, ids: &[&str]) -> String {
        let ids: String = ids.iter().map(|i| format!("<div style=\"padding-bottom: 0.3em;\">\n{}\n</div>", i.to_lowercase().replace('&', "&amp;"))).collect();
        let f = |div: &str, id: &str, v: &str| format!("<div id=\"{div}\"><span id=\"ScopedViewHandler_label_{id}\" class=\"labelTitle\">x:</span> <span id=\"ScopedViewHandler_{id}\">{v}</span></div>");
        format!(
            "<script>var a = 'pci\\\\ven_0000&dev_0000';</script><div id=\"archDiv\"> <span id=\"ScopedViewHandler_labelArchitecture_Separator\" class=\"labelTitle\">Architecture:</span> AMD64 </div>{}{}{}{}<div id=\"driverhwIDs\">{ids}</div>",
            f("companyDiv", "company", company), f("driverProviderDiv", "driverProvider", provider), f("versionDiv", "version", if provider == "Realtek" { "11.29.50.202" } else { "6.0.10023.1" }), f("versionDateDiv", "versionDate", date)
        )
    }
    const A: &str = "f174afa7-0539-4b51-b066-f47ff4e9e8de";
    const B: &str = "6a96ddf1-b3e2-4c18-8e69-4b047d535688";
    const W11: &str = "Windows 11 Client, version 22H2 and later, Servicing Drivers, Windows 11 Client, version 22H2 and later, Upgrade &amp; Servicing Drivers";

    fn audio() -> Found {
        Found {
            name: "Realtek High Definition Audio".into(),
            class: "MEDIA".into(),
            provider: "Realtek Semiconductor Corp.".into(),
            version: "6.0.9235.1".into(),
            date: Some((2021, 11, 2)),
            ids: vec!["HDAUDIO\\FUNC_01&VEN_10EC&DEV_1220&SUBSYS_1458A184&REV_1001".into(), "HDAUDIO\\FUNC_01&VEN_10EC&DEV_1220&SUBSYS_1458A184".into()],
            matching: "HDAUDIO\\FUNC_01&VEN_10EC&DEV_1220&SUBSYS_1458A184".into(),
            ..Default::default()
        }
    }

    #[test]
    fn lit_le_catalogue() {
        let r = rows(&page(&[line(A, "Realtek Semiconductor Corp. MEDIA Driver Update (6.0.10023.1)", W11, "Drivers (Sound)", "7/28/2026", "6.0.10023.1")])).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].id.as_str(), r[0].version.as_str(), r[0].date, r[0].size, r[0].class.as_str()), (A, "6.0.10023.1", Some((2026, 7, 28)), 12_897_484, "Drivers (Sound)"));
        assert!(suits(&r[0].products, 26200) && !suits(&r[0].products, 19045));
        assert_eq!(rows("<html>page d'erreur</html>"), None);
        assert_eq!(rows("<span id=\"ctl00_catalogBody_noResultText\">We did not find any results</span>"), Some(vec![]));
        assert!(suits("Windows 10, Vibranium and later, Servicing Drivers", 26100) && suits("Windows 10 and later drivers", 19045));
        assert!(!suits("Windows 11 Client, version 26H1 and later, Servicing Drivers", 26200));
        assert!(!suits("Windows - Server, version 21H2 and later, Servicing Drivers", 26100) && !suits("Windows 7, Windows 8.1 Drivers", 26100) && !suits("Windows 11 Client, version 25H2 and later, Servicing Drivers", 26100));
    }

    /// Le cas réel qui trompe les outils habituels : ce pilote Realtek est fait pour des portables Clevo.
    #[test]
    fn refuse_le_pilote_d_une_autre_marque() {
        let p = audio();
        let ask = |ids: Vec<&'static str>, provider: &'static str| {
            let mut asked = vec![];
            let r = catalog_one(&p, "Realtek", 26200, &mut |m, u, _| {
                assert_eq!(m, "GET");
                asked.push(u.to_string());
                Ok(if u.contains("Search.aspx") { page(&[line(A, "Realtek", W11, "Drivers (Sound)", "7/28/2026", "n/a")]) } else { sheet_page("CLEVO CO.", provider, "7/28/2026", &ids) }.into_bytes())
            });
            (r.unwrap(), asked)
        };
        let (o, asked) = ask(vec!["hdaudio\\func_01&ven_10ec&dev_1220&subsys_155866a7", "hdaudio\\func_01&ven_10ec&dev_1220&subsys_1458453c"], "Realtek Semiconductor Corp.");
        assert_eq!(o, None);
        assert_eq!(asked[0], format!("{CATALOG}/Search.aspx?q=HDAUDIO%5CFUNC_01%26VEN_10EC%26DEV_1220%26SUBSYS_1458A184"));
        assert!(asked[2].ends_with("DEV_1220"), "puis la puce seule");
        // La bonne carte : proposé, avec tout ce qu'il faut pour l'installer.
        let (o, asked) = ask(vec!["hdaudio\\func_01&ven_10ec&dev_1220&subsys_155866a7", "hdaudio\\func_01&ven_10ec&dev_1220&subsys_1458a184"], "Realtek Semiconductor Corp.");
        let o = o.unwrap();
        assert_eq!((asked.len(), o.have.as_str(), o.version.as_str(), o.generic, o.date), (2, "6.0.9235.1", "6.0.10023.1", false, Some((2026, 7, 28))));
        assert_eq!(crate::pilotes::parse(&crate::pilotes::command(&o)), [(A.to_string(), crate::pilotes::CATALOG, false)]);
        assert_eq!(ask(vec!["hdaudio\\func_01&ven_10ec&dev_1220&subsys_1458a184"], "Microsoft").0, None);
    }

    #[test]
    fn lit_une_fiche() {
        let s = sheet(&sheet_page("CLEVO CO.", "Realtek Semiconductor Corp.", "7/28/2026", &["hdaudio\\func_01&ven_10ec&dev_0269&subsys_155860a1", "pci\\ven_10ec&dev_8125"]));
        assert_eq!((s.arch.as_str(), s.provider.as_str(), s.version.as_str(), s.date), ("Architecture: AMD64", "Realtek Semiconductor Corp.", "6.0.10023.1", Some((2026, 7, 28))));
        assert_eq!(s.ids, ["HDAUDIO\\FUNC_01&VEN_10EC&DEV_0269&SUBSYS_155860A1", "PCI\\VEN_10EC&DEV_8125"]);
        assert_eq!(sheet("<html></html>"), Sheet::default());
    }

    #[test]
    fn respecte_l_ordre_de_windows() {
        let net = |matching: &str, date: Date, version: &str| Found {
            class: "Net".into(),
            provider: "Realtek".into(),
            version: version.into(),
            date: Some(date),
            ids: ["&SUBSYS_E0001458&REV_05", "&SUBSYS_E0001458", "&CC_020000"].map(|s| format!("PCI\\VEN_10EC&DEV_8125{s}")).to_vec(),
            compat: vec!["PCI\\VEN_10EC&DEV_8125&REV_05".into(), "PCI\\VEN_10EC&DEV_8125".into()],
            matching: matching.into(),
            ..Default::default()
        };
        let ask = |p: Found| {
            catalog_one(&p, "Réseau", 26200, &mut |_, u, _| {
                Ok(if u.contains("Search.aspx") { page(&[line(B, "Realtek Net", W11, "Drivers (Networking)", "3/1/2026", "11.29.50.202")]) } else { sheet_page("Realtek", "Realtek", "2/2/2026", &["pci\\ven_10ec&dev_8125&rev_05"]) }.into_bytes())
            })
            .unwrap()
        };
        let o = ask(net("PCI\\VEN_10EC&DEV_8125&REV_05", (2023, 8, 15), "10.68.815.2023")).unwrap();
        assert!(o.generic && o.newer);
        assert_eq!(ask(net("PCI\\VEN_10EC&DEV_8125&SUBSYS_E0001458", (2023, 8, 15), "10.68.815.2023")), None, "l'actuel vise mieux la carte");
        assert_eq!(ask(net("PCI\\VEN_10EC&DEV_8125&REV_05", (2026, 2, 2), "11.29.50.202")), None, "déjà à jour");
        assert_eq!(ask(net("PCI\\VEN_10EC&DEV_8125&REV_05", (2023, 8, 15), "12.0.0.0")), None, "numéro plus bas");
    }

    #[test]
    fn familles_et_choix() {
        let p = |class: &str| Found { class: class.into(), ..Default::default() };
        assert!(same_family("Drivers (Sound)", &p("MEDIA")) && same_family("Drivers (Networking)", &p("Net")) && same_family("Drivers (Video)", &p("Display")) && same_family("Drivers (Other Hardware)", &p("System")));
        assert!(!same_family("Drivers (Video)", &p("MEDIA")) && !same_family("Drivers (Firmware)", &p("System")) && !same_family("Update Rollups", &p("Net")));
        assert!(worth(&audio()));
        assert!(!worth(&Found { provider: "Microsoft".into(), class: "System".into(), ids: vec!["PCI\\VEN_1022&DEV_1480&SUBSYS_14801022".into()], ..Default::default() }));
        assert!(!worth(&Found { provider: "Microsoft".into(), class: "Mouse".into(), ids: vec!["USB\\VID_046D&PID_C08B&MI_00".into()], ..Default::default() }));
    }

    const CARDS: &str = "<LookupValueSearch><LookupValues><LookupValue ParentID=\"107\"><Name>GeForce RTX 2070 SUPER</Name><Value>903</Value></LookupValue><LookupValue ParentID=\"111\"><Name>GeForce RTX 2070 SUPER</Name><Value>920</Value></LookupValue><LookupValue ParentID=\"131\"><Name>NVIDIA GeForce RTX 5070</Name><Value>1070</Value></LookupValue><LookupValue ParentID=\"101\"><Name>GeForce GTX 1060</Name><Value>817</Value></LookupValue></LookupValues></LookupValueSearch>";
    const SERIES: &str = "<LookupValueSearch><LookupValues><LookupValue ParentID=\"1\"><Name>GeForce RTX 20 Series</Name><Value>107</Value></LookupValue><LookupValue ParentID=\"1\"><Name>GeForce RTX 20 Series (Notebooks)</Name><Value>111</Value></LookupValue></LookupValues></LookupValueSearch>";

    fn gpu(version: &str) -> Vec<Device> {
        tidy(vec![Found { name: "NVIDIA GeForce RTX 2070 SUPER".into(), class: "Display".into(), provider: "NVIDIA".into(), version: version.into(), date: Some((2025, 1, 1)), ids: vec!["PCI\\VEN_10DE&DEV_1E84&SUBSYS_00000000&REV_A1".into()], ..Default::default() }])
    }

    #[test]
    fn trouve_le_pilote_nvidia() {
        let (c, s) = (lookup(CARDS), lookup(SERIES));
        assert_eq!(card("NVIDIA GeForce RTX 2070 SUPER", false, &c, &s).as_deref(), Some("903"));
        assert_eq!(card("NVIDIA GeForce RTX 2070 SUPER", true, &c, &s).as_deref(), Some("920"));
        assert_eq!((card("NVIDIA GeForce RTX 5070", false, &c, &s).as_deref(), card("NVIDIA GeForce GTX 1060 6GB", false, &c, &s).as_deref(), card("NVIDIA GeForce RTX 5070 Ti", false, &c, &s)), (Some("1070"), Some("817"), None));
        let run = |have: &str| {
            search(&Pc { build: 26200, ..Default::default() }, &gpu(have), &mut |_, u, _| {
                Ok(match u {
                    _ if u.ends_with("TypeID=2") => SERIES.into(),
                    _ if u.ends_with("TypeID=3") => CARDS.into(),
                    _ if u.contains("pfid=903&osID=135&") => br#"{"Success":"1","IDS":[{"downloadInfo":{"Success":"1","ID":"288950","Version":"621.47","IsBeta":"0","ReleaseDateTime":"Tue Dec 01, 2026","DetailsURL":"https://www.nvidia.com/en-us/drivers/details/288950/","DownloadURL":"https://us.download.nvidia.com/Windows/621.47/621.47-desktop-win10-win11-64bit-international-dch-whql.exe","DownloadURLFileSize":"1.04 GB"}}]}"#.to_vec(),
                    _ => return Err(format!("inattendu : {u}")),
                })
            }, &|_| {}, &AtomicBool::new(false))
        };
        let r = run("32.0.15.6636");
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let o = &r.offers[0];
        assert_eq!((o.version.as_str(), o.have.as_str(), o.date, o.size >> 20), ("621.47", "566.36", Some((2026, 12, 1)), 1064));
        assert!(matches!(&o.get, Get::Setup { signer: "NVIDIA Corporation", .. }));
        let r = run("32.0.16.2147");
        assert_eq!((r.offers.len(), r.checked[0].1.as_str()), (0, "À jour selon NVIDIA (621.47)"));
    }

    #[test]
    fn trouve_le_chipset_amd() {
        for (b, want) in [("X570 AORUS ELITE", Some(("X570", "am4"))), ("X570S AORUS MASTER", Some(("X570", "am4"))), ("ROG STRIX B650E-F GAMING WIFI", Some(("B650E", "am5"))), ("PRO B550M-VC WIFI", Some(("B550", "am4"))), ("TRX40 AORUS PRO", Some(("TRX40", "strx4"))), ("Z790 AORUS ELITE", None), ("", None)] {
            assert_eq!(amd_chipset(b).as_ref().map(|x| (x.0.as_str(), x.1)), want, "{b}");
        }
        let html = "<h3>AMD Chipset Drivers</h3><div>Revision Number</div><div> 8.11.26.148 </div><div>File Size</div><div>79 MB</div><div>Release Date</div><div>2026-12-03</div><h3>AMD RAID Installer</h3><div>Revision Number</div><div>9.3.0.1</div>";
        assert_eq!(amd_page(html, "AMD Chipset Drivers"), Some(("8.11.26.148".into(), Some((2026, 12, 3)))));
        assert_eq!(amd_page("<p>Adrenalin</p><b>AMD Software: Adrenalin Edition</b> Revision Number Adrenalin 26.12.1 (WHQL Recommended) File Size 956 MB Release Date 2026-12-16", "AMD Software"), Some(("26.12.1".into(), Some((2026, 12, 16)))));
        assert_eq!(radeon_page("AMD Radeon RX 6700 XT").unwrap(), "https://www.amd.com/en/support/downloads/drivers.html/graphics/radeon-rx/radeon-rx-6000-series/amd-radeon-rx-6700-xt.html");
        assert!(radeon_page("AMD Radeon(TM) Graphics").is_none() && radeon_page("Radeon RX 580 Series").is_none());
        let devs = tidy(vec![Found { name: "AMD PSP".into(), class: "System".into(), provider: "Advanced Micro Devices".into(), ids: vec!["PCI\\VEN_1022&DEV_1486&SUBSYS_14861022".into()], ..Default::default() }]);
        let run = |have: Option<&str>| {
            let pc = Pc { build: 26200, board: ("Gigabyte".into(), "X570 AORUS ELITE".into()), chipset: have.map(String::from), ..Default::default() };
            search(&pc, &devs, &mut |_, u, _| if u.ends_with("/chipsets/am4/x570.html") { Ok(html.into()) } else { Err(format!("inattendu : {u}")) }, &|_| {}, &AtomicBool::new(false))
        };
        assert_eq!((run(Some("8.05.04.516")).offers.len(), run(None).offers.len(), run(Some("8.11.26.148")).offers.len()), (1, 1, 0));
    }

    fn zip(name: &str, body: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        e.write_all(body).unwrap();
        let d = e.finish().unwrap();
        let le = |n: usize| (n as u32).to_le_bytes();
        let mid = [&[20u8, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0][..], &le(d.len()), &le(body.len()), &(name.len() as u16).to_le_bytes(), &[0, 0]].concat();
        let mut z = [b"PK\x03\x04", &mid[..], name.as_bytes(), &d].concat();
        let at = z.len();
        z.extend([b"PK\x01\x02\x14\x00", &mid[..], &[0; 10], &le(0), name.as_bytes()].concat());
        let len = z.len() - at;
        z.extend([b"PK\x05\x06\0\0\0\0\x01\0\x01\0", &le(len)[..], &le(at), &[0, 0]].concat());
        z
    }

    #[test]
    fn compare_au_catalogue_intel() {
        assert_eq!(unzip(&zip("os.json", b"bonjour bonjour bonjour"), "os.json").as_deref(), Some(&b"bonjour bonjour bonjour"[..]));
        assert!(unzip(b"PK pas une archive", "os.json").is_none());
        let id = "PCI\\VEN_8086&DEV_2725&SUBSYS_00248086&REV_1A";
        assert!(fits("VEN_8086&DEV_2725&SUBSYS_*8086", id) && fits("VEN_8086&DEV_2725", id) && !fits("VEN_8086&DEV_2725&SUBSYS_*1A56", id) && !fits("VEN_8086&DEV_272", id) && !fits("*", id));
        let os = intel_windows(&serde_json::from_str(r#"{"OperatingSystems":[{"DsaId":"windows-11-25h2-64","BuildMin":26200,"BuildMax":26299,"Is64Bit":true,"IsServer":false},{"DsaId":"windows-11-26h2-64","BuildMin":26300,"Is64Bit":true,"IsServer":false},{"DsaId":"windows-11","ExpandsTo":["windows-11-64"]}]}"#).unwrap(), 26200);
        assert_eq!(os.iter().map(String::as_str).collect::<Vec<_>>(), ["windows-11-25h2-64", "windows-11-64"]);
        let sum = "8a8774930ee56965d365df6f9734b00b46578ea7";
        let config: Value = serde_json::from_str(&format!(r#"[
          {{"Id":1,"Name":"Bêta","IsBeta":true,"Components":[{{"Version":"99.0","DetectionType":"Default","DetectionValues":["VEN_8086&DEV_2725"]}}],"Files":[{{"OperatingSystems":["windows-11-64"]}}]}},
          {{"Id":2,"Name":"Intel® Wireless Wi-Fi Drivers*","Url":"https://www.intel.com/wifi.html","DisplayReleaseDate":"2026-12-08T00:00:00Z","Components":[{{"Version":"24.90.0.3","DetectionType":"Default","DetectionValues":["VEN_8086&DEV_2725&SUBSYS_*8086"],"OperatingSystemOverrides":["windows-11-25h2-64"]}}],
            "Files":[{{"OperatingSystems":["windows-11-64"],"Size":42,"Url":"https://downloadmirror.intel.com/2/WiFi-24.90.0-Driver64.exe","Hash":"{sum}"}}]}},
          {{"Id":3,"Name":"Masque","Components":[{{"Version":"98.0","VersionComparisonMask":"O.O.X.X","DetectionType":"Default","DetectionValues":["VEN_8086&DEV_2725"]}}],"Files":[{{"OperatingSystems":["windows-11-64"]}}]}},
          {{"Id":4,"Name":"Cassé","Components":"rien"}}]"#)).unwrap();
        let wifi = |v: &str| tidy(vec![Found { name: "Intel(R) Wi-Fi 6E AX210".into(), class: "Net".into(), provider: "Intel".into(), version: v.into(), ids: vec![id.into()], ..Default::default() }]);
        let (o, c) = intel_read(&config, &os, &wifi("23.60.1.2"));
        assert_eq!((o.len(), o[0].version.as_str(), o[0].date), (1, "24.90.0.3", Some((2026, 12, 8))));
        assert!(matches!(&o[0].get, Get::Setup { sha1: Some(h), signer: "Intel", .. } if h == sum) && c[0].1.contains("disponible"));
        assert!(intel_read(&config, &os, &wifi("24.90.0.3")).0.is_empty());
    }

    #[test]
    fn adresses_et_fichiers() {
        for ok in ["https://us.download.nvidia.com/Windows/a.exe", "http://download.windowsupdate.com/c/a.cab", "https://catalog.s.download.windowsupdate.com/c/a.cab", "https://www.catalog.update.microsoft.com/Search.aspx?q=a"] {
            assert!(split(ok).is_ok(), "{ok}");
        }
        for bad in ["https://download.nvidia.com.exemple.net/a.exe", "https://.windowsupdate.com/a", "https://exemple.net@www.amd.com/a", "ftp://www.amd.com/a", "https://www.amd.com/a b", "https://localhost/a"] {
            assert!(split(bad).is_err(), "{bad}");
        }
        // Réponse réelle du catalogue, raccourcie.
        let js = "downloadInformation[0].updateID ='7f659ce1-a58f-41a8-bcf0-18fe434f0916';\ndownloadInformation[0].files[0] = new Object();\ndownloadInformation[0].files[0].url = 'http://download.windowsupdate.com/c/msdownload/update/software/crup/2019/01/oart-x-none_e3fa9c9103bc509dcdf7e971ca3cbea0c18a7b0d.cab';\ndownloadInformation[0].files[0].digest = '4/qckQO8UJ3N9+lxyjy+oMGKew0=';\n";
        let l = links(js);
        assert_eq!(l.len(), 1);
        let hex: String = l[0].1.iter().map(|b| format!("{b:02x}")).collect();
        assert!(l[0].0.contains(&hex), "l'empreinte est aussi dans le nom du fichier");
        assert!(newer("8.11.26.148", "8.05.04.516") && newer("621.47", "566.36") && !newer("6.0.1", "6.0.1.0"));
        assert_eq!((size("956 MB"), word_date("Tue Dec 01, 2026"), us_date("28/07/2026")), (956 << 20, Some((2026, 12, 1)), None));
    }

    #[test]
    fn une_seule_proposition_par_appareil() {
        let devs = tidy(vec![audio(), gpu("32.0.15.6636")[0].parts[0].clone()]);
        let hw = devs.iter().find(|d| d.name.contains("Realtek")).unwrap().ids[0].clone();
        let o = |source, hardware: &str, date, newer| Offer { source, hardware: hardware.into(), date: Some(date), newer, ..Default::default() };
        let wu = vec![o(Source::WindowsUpdate, &hw, (2026, 7, 28), false), o(Source::WindowsUpdate, "PCI\\VEN_10DE&DEV_1E84", (2025, 6, 1), false), o(Source::WindowsUpdate, &hw, (2019, 1, 1), false)];
        let own = vec![o(Source::Catalog, &hw, (2026, 7, 28), true), o(Source::Nvidia, "PCI\\VEN_10DE&DEV_1E84&SUBSYS_00000000&REV_A1", (2026, 12, 1), true)];
        let m = merge(wu, own, &devs);
        assert_eq!(m.iter().map(|o| o.source).collect::<Vec<_>>(), [Source::WindowsUpdate, Source::Nvidia]);
        assert_eq!(crate::pilotes::advice(&m[1], None), Advice::Newer);
    }
}
