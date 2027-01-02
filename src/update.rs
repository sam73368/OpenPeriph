//! Mises à jour : OpenPeriph demande à GitHub la dernière version publiée, et ne
//! l'installe que si l'utilisateur accepte.
//!
//! Le fichier vient seulement de GitHub, en HTTPS, et son empreinte SHA-256 doit
//! correspondre à celle que GitHub annonce. L'ancien programme est gardé jusqu'au
//! démarrage réussi du nouveau.

use crate::http::{public_roots, Http};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Dépôt inscrit par GitHub Actions quand il compile OpenPeriph.
const BUILT_FROM: Option<&str> = option_env!("OPENPERIPH_DEPOT");
/// Nom du fichier attendu dans une version publiée.
const ASSET: &str = "OpenPeriph.exe";
const MAX: usize = 80 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    url: String,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    /// Part téléchargée (0..1).
    Downloading(f32),
    /// Installée : il reste à redémarrer.
    Ready(String),
    Failed(String),
}

/// « nom/projet », ou rien si aucun dépôt n'est connu.
pub fn repo(setting: &str) -> Option<String> {
    let r = if setting.trim().is_empty() { BUILT_FROM? } else { setting.trim() };
    let r = r.trim_start_matches("https://").trim_start_matches("github.com/").trim_end_matches('/').trim_end_matches(".git");
    let ok = |s: &str| !s.is_empty() && s.len() <= 100 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let (a, b) = r.split_once('/')?;
    (ok(a) && ok(b)).then(|| format!("{a}/{b}"))
}

/// « v1.4.0 » → [1, 4, 0]. Les versions d'essai (« 1.5.0-beta ») sont ignorées.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = v.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}

/// Lit la réponse de GitHub. `None` : rien de plus récent.
fn read(v: &Value, now: &str) -> Result<Option<Release>, String> {
    let tag = v["tag_name"].as_str().ok_or("réponse de GitHub illisible")?;
    if v["draft"] == true || v["prerelease"] == true || numbers(tag).is_none_or(|n| Some(n) <= numbers(now)) {
        return Ok(None);
    }
    let a = v["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == ASSET)).ok_or(format!("la version {tag} ne contient pas {ASSET}"))?;
    let notes = v["body"].as_str().unwrap_or("").chars().filter(|c| *c == '\n' || !c.is_control()).take(1500).collect();
    asset(a, tag.trim_start_matches('v').into(), notes).map(Some)
}

fn asset(a: &Value, version: String, notes: String) -> Result<Release, String> {
    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|d| d.len() == 64 && d.chars().all(|c| c.is_ascii_hexdigit())).ok_or("GitHub n'a pas donné l'empreinte du fichier")?;
    let url = a["browser_download_url"].as_str().filter(|u| trusted(u).is_some()).ok_or("adresse de téléchargement inattendue")?;
    Ok(Release { version, notes, url: url.into(), sha256: sha256.to_lowercase() })
}

/// Découpe une adresse en (hôte, chemin), si elle appartient à GitHub.
fn trusted(url: &str) -> Option<(&str, String)> {
    let r = url.strip_prefix("https://")?;
    let (host, path) = r.split_once('/')?;
    let ok = host == "github.com" || host == "api.github.com" || host.strip_suffix(".githubusercontent.com").is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    (ok && path.chars().all(|c| c.is_ascii_graphic())).then(|| (host, format!("/{path}")))
}

/// Ouvre une connexion vers un hôte. Les essais la remplacent.
type Connect<'a> = &'a dyn Fn(&str) -> Result<Http, String>;

fn github(host: &str) -> Result<Http, String> {
    Http::web(host, 443, public_roots())
}

fn check_with(repo: &str, now: &str, connect: Connect) -> Result<Option<Release>, String> {
    let r = connect("api.github.com")?.request("GET", &format!("/repos/{repo}/releases/latest"), "application/vnd.github+json", None, 4 << 20, &|_, _| {})?;
    match r.status {
        200 => read(&serde_json::from_slice(&r.body).map_err(|_| "réponse de GitHub illisible")?, now),
        404 => Err(format!("aucune version publiée sur {repo}")),
        403 | 429 => Err("GitHub demande d'attendre un peu. Réessaie dans une heure".into()),
        c => Err(format!("GitHub a répondu {c}")),
    }
}

fn download_with(r: &Release, progress: &dyn Fn(f32), connect: Connect) -> Result<Vec<u8>, String> {
    let mut url = r.url.clone();
    // GitHub renvoie vers son serveur de fichiers.
    for _ in 0..4 {
        let (host, path) = trusted(&url).ok_or("adresse de téléchargement inattendue")?;
        let p = connect(host)?.request("GET", &path, "application/octet-stream", None, MAX, &|a, b| progress(a as f32 / b.max(1) as f32))?;
        match (p.status, p.location) {
            (200, _) => {
                let print: String = ring::digest::digest(&ring::digest::SHA256, &p.body).as_ref().iter().map(|b| format!("{b:02x}")).collect();
                // Vide : un outil ancien, dont la signature fait foi.
                if !r.sha256.is_empty() && print != r.sha256 {
                    return Err("le fichier reçu est abîmé ou modifié : rien n'a été installé".into());
                }
                if !p.body.starts_with(b"MZ") {
                    return Err("le fichier reçu n'est pas un programme Windows".into());
                }
                return Ok(p.body);
            }
            (301 | 302 | 303 | 307 | 308, Some(l)) => url = l,
            (c, _) => return Err(format!("téléchargement refusé ({c})")),
        }
    }
    Err("trop de redirections".into())
}

/// Le fichier d'une dernière version choisi par son nom, et s'il a été comparé à l'empreinte donnée
/// par GitHub. Les fichiers publiés avant juin 2025 n'en ont pas : leur signature doit alors porter le bon nom.
pub fn tool(repo: &str, ok: &dyn Fn(&str) -> bool, progress: &dyn Fn(f32)) -> Result<(String, Vec<u8>, bool), String> {
    tool_with(repo, ok, progress, &github)
}

fn tool_with(repo: &str, ok: &dyn Fn(&str) -> bool, progress: &dyn Fn(f32), connect: Connect) -> Result<(String, Vec<u8>, bool), String> {
    // Certains projets publient tout en préversion : la plus récente qui contient le fichier convient.
    let r = connect("api.github.com")?.request("GET", &format!("/repos/{repo}/releases?per_page=10"), "application/vnd.github+json", None, 8 << 20, &|_, _| {})?;
    if r.status != 200 {
        return Err(if matches!(r.status, 403 | 429) { "GitHub demande d'attendre un peu. Réessaie dans une heure".into() } else { format!("GitHub a répondu {}", r.status) });
    }
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| "réponse de GitHub illisible")?;
    let l: Vec<&Value> = v.as_array().map(|a| a.iter().filter(|r| r["draft"] != true).collect()).unwrap_or_default();
    let find = |pre: bool| l.iter().filter(|r| pre || r["prerelease"] != true).flat_map(|r| r["assets"].as_array().into_iter().flatten()).find(|a| a["name"].as_str().is_some_and(ok));
    let a = find(false).or(find(true)).ok_or("installateur introuvable sur la page officielle")?;
    let mut a = a.clone();
    let sure = !a["digest"].is_null();
    if !sure {
        a["digest"] = format!("sha256:{}", "0".repeat(64)).into();
    }
    let mut r = asset(&a, String::new(), String::new())?;
    if !sure {
        r.sha256.clear();
    }
    Ok((a["name"].as_str().unwrap_or("outil.exe").into(), download_with(&r, progress, connect)?, sure))
}

pub fn check(repo: &str) -> Result<Option<Release>, String> {
    check_with(repo, VERSION, &github)
}

fn old(exe: &Path) -> PathBuf {
    exe.with_extension("ancien.exe")
}

/// Remplace le programme. Windows interdit d'effacer un programme ouvert, mais pas de le renommer.
fn swap(exe: &Path, new: &[u8]) -> Result<(), String> {
    let (tmp, old) = (exe.with_extension("nouveau.exe"), old(exe));
    let e = |x: std::io::Error| format!("impossible d'écrire dans le dossier d'OpenPeriph ({x})");
    std::fs::write(&tmp, new).map_err(e)?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|x| {
        let _ = std::fs::remove_file(&tmp);
        e(x)
    })?;
    if let Err(x) = std::fs::rename(&tmp, exe) {
        // On remet l'ancien : OpenPeriph ne disparaît jamais.
        let _ = std::fs::rename(&old, exe);
        return Err(e(x));
    }
    Ok(())
}

pub fn install(r: &Release, progress: &dyn Fn(f32)) -> Result<(), String> {
    let new = download_with(r, progress, &github)?;
    swap(&std::env::current_exe().map_err(|e| e.to_string())?, &new)
}

/// Au démarrage : le nouveau programme marche, l'ancien peut partir.
pub fn clean() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old(&exe));
    }
}

/// Lance le programme installé ; il attend que celui-ci soit fermé.
pub fn restart(page: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Sous Linux, « current_exe » suit le fichier renommé ; sous Windows, le nom reste le bon.
    std::process::Command::new(exe).arg("--apres-maj").env("OPENPERIPH_PAGE", page).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn json(tag: &str, sha: &str) -> Value {
        serde_json::json!({"tag_name": tag, "body": "Nouveautés", "assets": [{"name": "autre.zip"}, {"name": "OpenPeriph.exe", "digest": format!("sha256:{sha}"),
            "browser_download_url": "https://github.com/moi/openperiph/releases/download/v9.0.0/OpenPeriph.exe"}]})
    }

    #[test]
    fn depots_et_versions() {
        assert_eq!(repo("https://github.com/samy/openperiph.git").as_deref(), Some("samy/openperiph"));
        for bad in ["samy", "a/b/c", "../x", "a/b?x", "a b/c", "/"] {
            assert_eq!(repo(bad), None, "{bad}");
        }
        let s = "a".repeat(64);
        assert!(read(&json("v1.4.0", &s), "1.4.0").unwrap().is_none());
        assert!(read(&json("v1.3.9", &s), "1.4.0").unwrap().is_none());
        assert!(read(&json("v2.0.0-beta", &s), "1.4.0").unwrap().is_none());
        assert_eq!(read(&json("v1.10.0", &s), "1.4.0").unwrap().unwrap().version, "1.10.0");
        assert!(read(&json("v2.0.0", "abc"), "1.4.0").is_err(), "sans empreinte valable");
    }

    #[test]
    fn seulement_github() {
        assert!(trusted("https://release-assets.githubusercontent.com/x?a=b").is_some());
        for bad in ["http://github.com/x", "https://github.com.mal.com/x", "https://mal.com/github.com", "https://a@mal.githubusercontent.com/x", "https://.githubusercontent.com/x", "https://github.com/a b"] {
            assert!(trusted(bad).is_none(), "{bad}");
        }
    }

    /// Faux GitHub : une liste de réponses, une par connexion.
    fn server(replies: Vec<Vec<u8>>) -> std::net::SocketAddr {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for r in replies {
                let (mut s, _) = l.accept().unwrap();
                let mut b = [0u8; 4096];
                let _ = s.read(&mut b);
                let _ = s.write_all(&r);
            }
        });
        a
    }

    fn ok(body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(), body].concat()
    }

    #[test]
    fn telecharge_verifie_et_remplace() {
        let exe = [b"MZ".to_vec(), vec![7u8; 200_000]].concat();
        let sha: String = ring::digest::digest(&ring::digest::SHA256, &exe).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let go = b"HTTP/1.1 302 Found\r\nLocation: https://release-assets.githubusercontent.com/f\r\nContent-Length: 0\r\n\r\n".to_vec();
        let mut bad = exe.clone();
        bad[100] ^= 1;
        let a = server(vec![ok(json("v9.0.0", &sha).to_string().as_bytes()), go.clone(), ok(&exe), go, ok(&bad), b"HTTP/1.1 302 Found\r\nLocation: https://mal.com/f\r\nContent-Length: 0\r\n\r\n".to_vec()]);
        let connect = |h: &str| Http::plain(h, a);
        let r = check_with("moi/openperiph", "1.4.0", &connect).unwrap().unwrap();
        let last = std::cell::Cell::new(0.0);
        let got = download_with(&r, &|p| last.set(p), &connect).unwrap();
        assert_eq!((got == exe, last.get()), (true, 1.0));
        assert!(download_with(&r, &|_| {}, &connect).unwrap_err().contains("abîmé"));
        assert!(download_with(&r, &|_| {}, &connect).unwrap_err().contains("inattendue"));

        let dir = std::env::temp_dir().join(format!("openperiph-maj-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("openperiph.exe");
        std::fs::write(&p, b"ancien").unwrap();
        swap(&p, &got).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), exe);
        assert_eq!(std::fs::read(old(&p)).unwrap(), b"ancien");
        swap(&p, b"MZ2").unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "aucun fichier oublié");
        // Dossier interdit ou absent : l'erreur est claire et rien ne bouge.
        assert!(swap(&dir.join("absent/openperiph.exe"), b"MZ").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
