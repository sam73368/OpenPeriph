//! Sauvegarde complète : tous les réglages dans un seul fichier « .openperiph » (une archive ZIP ordinaire).

use crate::config::Config;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const EXT: &str = "openperiph";
/// Au-delà, ce n'est pas un fichier fait par OpenPeriph.
const MAX: usize = 400 << 20;

// ------------------------------------------------------------------- Archive

/// Archive ZIP avec ces fichiers.
fn pack(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let (mut out, mut index) = (vec![], vec![]);
    let two = |v: &mut Vec<u8>, l: &[u16]| l.iter().for_each(|x| v.extend(x.to_le_bytes()));
    let four = |v: &mut Vec<u8>, l: &[u32]| l.iter().for_each(|x| v.extend(x.to_le_bytes()));
    for (name, body) in files {
        let at = out.len() as u32;
        let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        let data = e.write_all(body).and_then(|_| e.finish()).unwrap_or_default();
        let mut crc = flate2::Crc::new();
        crc.update(body);
        for (v, central) in [(&mut out, false), (&mut index, true)] {
            v.extend(if central { b"PK\x01\x02" } else { b"PK\x03\x04" });
            if central {
                two(v, &[20]);
            }
            // Version, noms en UTF-8, « deflate », puis le 1er janvier 1980.
            two(v, &[20, 0x0800, 8, 0, 0x0021]);
            four(v, &[crc.sum(), data.len() as u32, body.len() as u32]);
            two(v, &[name.len() as u16, 0]);
            if central {
                two(v, &[0, 0, 0]);
                four(v, &[0, at]);
            }
            v.extend(name.as_bytes());
        }
        out.extend(data);
    }
    let at = out.len() as u32;
    out.extend(&index);
    out.extend(b"PK\x05\x06");
    two(&mut out, &[0, 0, files.len() as u16, files.len() as u16]);
    four(&mut out, &[index.len() as u32, at]);
    two(&mut out, &[0]);
    out
}

/// Tous les fichiers d'une archive, vérifiés un par un.
fn unpack(z: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    let two = |i: usize| z.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let four = |i: usize| z.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let end = (0..z.len().saturating_sub(21)).rev().take(70_000).find(|i| z[*i..].starts_with(b"PK\x05\x06"))?;
    let (n, mut p) = (two(end + 10)?, four(end + 16)?);
    let (mut out, mut total) = (BTreeMap::new(), 0);
    for _ in 0..n {
        if !z.get(p..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (way, crc, len, size) = (two(p + 10)?, four(p + 16)?, four(p + 20)?, four(p + 24)?);
        let (a, b, c, at) = (two(p + 28)?, two(p + 30)?, two(p + 32)?, four(p + 42)?);
        let name = std::str::from_utf8(z.get(p + 46..p + 46 + a)?).ok()?.to_string();
        let from = at + 30 + two(at + 26)? + two(at + 28)?;
        let data = z.get(from..from.checked_add(len)?)?;
        total += size;
        if total > MAX {
            return None;
        }
        let mut body = vec![];
        match way {
            0 => body.extend_from_slice(data),
            8 => {
                flate2::read::DeflateDecoder::new(data).take(size as u64 + 1).read_to_end(&mut body).ok()?;
            }
            _ => return None,
        }
        let mut sum = flate2::Crc::new();
        sum.update(&body);
        if body.len() != size || sum.sum() as usize != crc {
            return None;
        }
        out.insert(name, body);
        p += 46 + a + b + c;
    }
    Some(out)
}

// ---------------------------------------------------------------- Sauvegarde

/// Fichiers gardés en plus des réglages : dossier et extension.
const KEPT: [(&str, &str); 3] = [("photos", "png"), ("pilotes", "toml"), ("sauvegardes", "bin")];

/// Un nom de l'archive désigne-t-il un fichier prévu ? Rien ne doit sortir du dossier d'OpenPeriph.
fn allowed(name: &str) -> bool {
    if name == "ecran.bin" {
        return true;
    }
    let Some((dir, file)) = name.split_once('/') else { return false };
    let Some((stem, ext)) = file.rsplit_once('.') else { return false };
    KEPT.iter().any(|k| k.0 == dir && k.1 == ext) && !stem.is_empty() && !stem.starts_with('.') && stem.chars().all(|c| c.is_alphanumeric() || " -_.()".contains(c))
}

/// Reconnaît le même PC sans noter son nom.
fn this_pc() -> String {
    let n = std::env::var("COMPUTERNAME").unwrap_or_default() + &std::env::var("USERNAME").unwrap_or_default();
    ring::digest::digest(&ring::digest::SHA256, format!("OpenPeriph {n}").as_bytes()).as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn save_in(cfg: &Config, dir: &Path, pc: &str) -> Result<Vec<u8>, String> {
    let mut files = BTreeMap::new();
    let mut c = cfg.clone();
    // Les clés des jeux et de la télécommande ne servent que sur ce PC : un autre en fera de nouvelles.
    c.games.token.clear();
    c.remote = Default::default();
    files.insert("reglages.toml".into(), toml::to_string_pretty(&c).map_err(|e| e.to_string())?.into_bytes());
    files.insert("openperiph.json".into(), json!({ "format": 1, "version": env!("CARGO_PKG_VERSION"), "pc": pc }).to_string().into_bytes());
    if let Ok(b) = std::fs::read(dir.join("ecran.bin")) {
        files.insert("ecran.bin".into(), b);
    }
    for (d, _) in KEPT {
        for e in std::fs::read_dir(dir.join(d)).into_iter().flatten().flatten() {
            let name = format!("{d}/{}", e.file_name().to_string_lossy());
            if allowed(&name) {
                files.insert(name, std::fs::read(e.path()).map_err(|x| x.to_string())?);
            }
        }
    }
    Ok(pack(&files))
}

pub fn save(cfg: &Config) -> Result<Vec<u8>, String> {
    save_in(cfg, &Config::dir(), &this_pc())
}

/// Nom proposé pour le fichier.
pub fn name() -> String {
    let n = crate::platform::now();
    format!("OpenPeriph {:02}-{:02} {:02}h{:02}.{EXT}", n.day, n.month, n.hour, n.minute)
}

/// Une sauvegarde relue, prête à être reprise.
#[derive(Debug, Clone)]
pub struct Backup {
    pub cfg: Config,
    pub version: String,
    pub same_pc: bool,
    files: BTreeMap<String, Vec<u8>>,
}

pub fn open(z: &[u8]) -> Result<Backup, String> {
    const BAD: &str = "ce n'est pas une sauvegarde OpenPeriph, ou elle est abîmée";
    let mut files = unpack(z).ok_or(BAD)?;
    let info: Value = files.remove("openperiph.json").and_then(|b| serde_json::from_slice(&b).ok()).ok_or(BAD)?;
    if info["format"].as_u64() != Some(1) {
        return Err("cette sauvegarde vient d'une version plus récente d'OpenPeriph. Mets-le à jour d'abord".into());
    }
    let text = files.remove("reglages.toml").and_then(|b| String::from_utf8(b).ok()).ok_or(BAD)?;
    let cfg = Config::parse(&text).map_err(|_| BAD)?;
    files.retain(|n, _| allowed(n));
    Ok(Backup { cfg, version: info["version"].as_str().unwrap_or("?").into(), same_pc: info["pc"] == this_pc().as_str(), files })
}

impl Backup {
    /// Ce qu'elle contient, en clair.
    pub fn summary(&self) -> String {
        let n = |n: usize, one: &str, many: &str| match n { 0 => None, 1 => Some(format!("1 {one}")), n => Some(format!("{n} {many}")) };
        let c = &self.cfg;
        let own = self.files.keys().filter(|f| f.starts_with("pilotes/")).count();
        let l = [
            n(c.profiles.len(), "profil", "profils"),
            n(c.effects.len(), "ambiance à toi", "ambiances à toi"),
            n(c.macros.len(), "touche ou macro", "touches et macros"),
            n(c.routines.len(), "routine", "routines"),
            n(c.photos.len(), "photo", "photos"),
            n(c.connected.len(), "lampe de la maison", "lampes de la maison"),
            n(own, "fichier de pilote", "fichiers de pilotes"),
        ];
        l.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }

    /// Programmes ouverts par une macro ou une routine : à vérifier si le fichier vient de quelqu'un d'autre.
    pub fn launches(&self) -> Vec<String> {
        let m = self.cfg.macros.iter().filter_map(|m| if let crate::macros::Action::Lancer { path } = &m.action { Some(path.clone()) } else { None });
        let r = self.cfg.routines.iter().flat_map(|r| &r.then).filter_map(|t| if let crate::routines::Then::Ouvrir { chemin } = t { Some(chemin.clone()) } else { None });
        m.chain(r).filter(|p| !p.trim().is_empty()).collect()
    }

    fn apply_in(&self, now: &Config, dir: &Path) -> Result<Config, String> {
        // D'abord une copie de ce qui est en place, pour pouvoir revenir.
        let old = save_in(now, dir, &this_pc())?;
        let err = |e: std::io::Error| e.to_string();
        std::fs::create_dir_all(dir).map_err(err)?;
        std::fs::write(dir.join(format!("avant-reprise.{EXT}")), old).map_err(err)?;
        for (n, b) in &self.files {
            let f = dir.join(n);
            if let Some(p) = f.parent() {
                std::fs::create_dir_all(p).map_err(err)?;
            }
            std::fs::write(f, b).map_err(err)?;
        }
        let mut c = self.cfg.clone();
        c.settings.autostart = now.settings.autostart;
        c.settings.window = now.settings.window;
        c.games.token = now.games.token.clone();
        c.remote = now.remote.clone();
        if !self.same_pc {
            // Sur un autre PC, chaque appareil repasse par l'essai de six secondes.
            c.approved = now.approved.clone();
            c.sound_tried = false;
        }
        let rev = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
        c.photos.values_mut().for_each(|p| p.rev = rev);
        Ok(c)
    }

    /// Remet les fichiers en place. Retourne les réglages à utiliser.
    pub fn apply(&self, now: &Config) -> Result<Config, String> {
        self.apply_in(now, &Config::dir())
    }
    pub fn screen(&self) -> Option<crate::device::ScreenBits> {
        self.files.get("ecran.bin")?.as_slice().try_into().ok()
    }
}

/// Sauvegarde faite juste avant la dernière reprise.
pub fn previous() -> Option<PathBuf> {
    Some(Config::dir().join(format!("avant-reprise.{EXT}"))).filter(|f| f.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_et_retour() {
        let base = std::env::temp_dir().join(format!("openperiph-copie-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        let _ = std::fs::remove_dir_all(&base);
        for d in ["photos", "pilotes", "sauvegardes"] {
            std::fs::create_dir_all(a.join(d)).unwrap();
        }
        std::fs::write(a.join("photos/1038_12aa.png"), vec![7u8; 5000]).unwrap();
        std::fs::write(a.join("photos/.cache"), b"non").unwrap();
        std::fs::write(a.join("pilotes/Mon clavier.toml"), b"x = 1").unwrap();
        std::fs::write(a.join("plantage.txt"), b"non").unwrap();
        std::fs::write(a.join("ecran.bin"), [3u8; 640]).unwrap();
        let mut c = Config::default();
        c.profiles[1].name = "Été".into();
        c.games.token = "secret".into();
        c.approved = vec!["1038:12aa".into()];
        c.photos.insert("1038:12aa".into(), Default::default());
        let z = save_in(&c, &a, "autre pc").unwrap();
        assert!(!z.windows(6).any(|w| w == b"secret"));
        let k = open(&z).unwrap();
        assert_eq!((k.cfg.profiles[1].name.as_str(), k.same_pc, k.files.len()), ("Été", false, 3));
        assert_eq!(k.summary(), "4 profils, 1 photo, 1 fichier de pilote");
        assert_eq!(k.screen(), Some([3; 640]));
        let mut now = Config::default();
        now.games.token = "ici".into();
        let r = k.apply_in(&now, &b).unwrap();
        assert_eq!((r.profiles[1].name.as_str(), r.games.token.as_str(), r.approved.len()), ("Été", "ici", 0), "un autre PC redemande l'essai");
        assert_eq!(std::fs::read(b.join("photos/1038_12aa.png")).unwrap(), vec![7u8; 5000]);
        assert!(open(&std::fs::read(b.join("avant-reprise.openperiph")).unwrap()).unwrap().same_pc);
        // Même PC : les accords reviennent.
        let k = open(&save_in(&c, &a, &this_pc()).unwrap()).unwrap();
        assert_eq!(k.apply_in(&now, &b).unwrap().approved, c.approved);
        // Un fichier abîmé ou étranger est refusé.
        let mut bad = z.clone();
        let m = bad.len() / 3;
        bad[m] ^= 0xFF;
        assert!(open(&bad).is_err() && open(b"bonjour").is_err() && open(&z[..z.len() / 2]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rien_ne_sort_du_dossier() {
        for n in ["../reglages.toml", "photos/../../x.png", "photos/..\\x.png", "C:/x.png", "photos/a/b.png", "photos/x.exe", "autre/x.png", "photos/.png", "photos/a:b.png", "reglages.toml"] {
            assert!(!allowed(n), "{n}");
        }
        assert!(allowed("photos/1038_12aa-origine.png") && allowed("ecran.bin"));
        // Même glissé dans une archive valable, il est ignoré.
        let mut f = unpack(&save_in(&Config::default(), Path::new("/nulle/part"), "x").unwrap()).unwrap();
        f.insert("../evil.png".into(), vec![1]);
        assert!(open(&pack(&f)).unwrap().files.is_empty());
    }

    /// L'archive s'ouvre aussi ailleurs que dans OpenPeriph.
    #[test]
    fn zip_ordinaire() {
        let z = pack(&BTreeMap::from([("a.txt".to_string(), b"bonjour bonjour".to_vec()), ("vide".into(), vec![])]));
        let f = std::env::temp_dir().join(format!("openperiph-{}.zip", std::process::id()));
        std::fs::write(&f, &z).unwrap();
        if let Ok(o) = std::process::Command::new("unzip").arg("-t").arg(&f).output() {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        }
        let _ = std::fs::remove_file(f);
    }
}
