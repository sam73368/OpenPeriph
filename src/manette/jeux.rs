//! Les jeux que la manette connaît : des réglages par jeu, et ce que chaque jeu sait faire
//! d'une manette PS5, d'après PCGamingWiki. Rien n'est lu dans la mémoire d'un jeu.

use super::virtuel::Mode;
use super::Reglages;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Jeu {
    /// Nom du programme, en minuscules.
    pub exe: String,
    pub nom: String,
    /// Numéro sur Steam, s'il vient de là.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam: Option<u32>,
    /// Dernière partie, en secondes depuis 1970.
    pub vu: u64,
    /// Ses propres réglages. Rien : ceux de tous les jeux.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reglages: Option<Box<Reglages>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fiche: Option<Fiche>,
}

/// Ce que PCGamingWiki dit du jeu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Fiche {
    /// Titre de la page. Vide : le jeu n'y est pas.
    pub page: String,
    pub lue: u64,
    /// Gère les gâchettes ou les vibrations de la DualSense.
    pub dualsense: bool,
    /// Gère une manette PlayStation.
    pub playstation: bool,
    /// Gère une manette Xbox, ou une manette tout court.
    pub manette: bool,
    pub gachettes: bool,
    pub vibrations: bool,
}

impl Fiche {
    /// La manette à montrer à ce jeu.
    pub fn conseil(&self) -> Mode {
        match self {
            f if f.page.is_empty() || f.dualsense => Mode::DualSense,
            f if f.playstation => Mode::DualShock4,
            _ => Mode::Xbox360,
        }
    }
    pub fn resume(&self) -> String {
        if self.page.is_empty() {
            return "Ce jeu n'est pas dans PCGamingWiki.".into();
        }
        let t = match (self.gachettes, self.vibrations) {
            (true, true) => "Gère les gâchettes et les vibrations de la DualSense",
            (true, false) => "Gère les gâchettes de la DualSense",
            (false, true) => "Gère les vibrations de la DualSense",
            _ if self.dualsense => "Connaît la DualSense",
            _ if self.playstation => "Connaît les manettes PlayStation",
            _ if self.manette => "Connaît seulement les manettes Xbox",
            _ => "Aucune manette notée",
        };
        format!("{t}, d'après PCGamingWiki.")
    }
}

/// Programmes souvent en plein écran qui ne sont pas des jeux.
const AUTRES: [&str; 22] = [
    "chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "explorer.exe", "vlc.exe", "mpc-hc64.exe", "mpv.exe", "powerpnt.exe", "ms-teams.exe", "teams.exe", "zoom.exe",
    "obs64.exe", "discord.exe", "spotify.exe", "code.exe", "photos.exe", "applicationframehost.exe", "lockapp.exe", "steamwebhelper.exe",
];
/// Dossiers où les boutiques installent leurs jeux.
const BOUTIQUES: [&str; 8] = ["\\steamapps\\common\\", "\\epic games\\", "\\gog galaxy\\games\\", "\\gog games\\", "\\xboxgames\\", "\\riot games\\", "\\ea games\\", "\\ubisoft game launcher\\games\\"];

/// Un jeu à retenir de lui-même : rangé chez une boutique connue.
pub fn est_un_jeu(chemin: &str) -> bool {
    let c = chemin.to_lowercase();
    BOUTIQUES.iter().any(|b| c.contains(b)) && possible(c.rsplit('\\').next().unwrap_or(""))
}
/// L'utilisateur peut l'ajouter lui-même.
pub fn possible(exe: &str) -> bool {
    exe.ends_with(".exe") && !AUTRES.contains(&exe) && !exe.starts_with("openperiph")
}

/// Nom et numéro Steam d'un jeu, d'après l'endroit où il est installé.
pub fn identifier(chemin: &str) -> Jeu {
    let bas = chemin.to_lowercase();
    let exe = bas.rsplit('\\').next().unwrap_or("").to_string();
    let bout = BOUTIQUES.iter().find_map(|b| bas.find(b).map(|i| (i, i + b.len())));
    let dossier = bout.and_then(|(_, z)| chemin.get(z..)?.split('\\').next()).filter(|d| !d.to_lowercase().ends_with(".exe")).unwrap_or("").to_string();
    let mut j = Jeu { nom: if dossier.is_empty() { exe.trim_end_matches(".exe").to_string() } else { dossier.clone() }, exe, ..Default::default() };
    if let Some(i) = bas.find(BOUTIQUES[0]) {
        let apps = PathBuf::from(chemin.get(..i).unwrap_or("")).join("steamapps");
        if let Some((n, nom)) = steam(&apps, &dossier) {
            (j.steam, j.nom) = (Some(n), nom);
        }
    }
    j
}

/// Cherche dans les fiches de Steam celle du jeu rangé dans ce dossier.
fn steam(apps: &Path, dossier: &str) -> Option<(u32, String)> {
    std::fs::read_dir(apps).ok()?.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "acf")).find_map(|p| fiche_steam(&std::fs::read_to_string(p).ok()?, dossier))
}

fn fiche_steam(t: &str, dossier: &str) -> Option<(u32, String)> {
    let get = |k: &str| {
        t.lines().find_map(|l| {
            let mut x = l.trim().split('"');
            (x.nth(1)? == k).then(|| x.nth(1).map(str::to_string))?
        })
    };
    (get("installdir")?.eq_ignore_ascii_case(dossier)).then(|| Some((get("appid")?.parse().ok()?, get("name")?)))?
}

const API: &str = "https://www.pcgamingwiki.com/w/api.php";

/// Demande à PCGamingWiki ce que le jeu sait faire d'une manette. Seul son nom ou son numéro part.
pub fn chercher(j: &Jeu, get: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>) -> Result<Fiche, String> {
    let mut json = |u: String| -> Result<serde_json::Value, String> { serde_json::from_slice(&get(&u)?).map_err(|_| "réponse illisible".into()) };
    let mut page = None;
    if let Some(n) = j.steam {
        let v = json(format!("{API}?action=cargoquery&format=json&limit=1&tables=Infobox_game&fields=Infobox_game._pageName%3DPage&where=Infobox_game.Steam_AppID%20HOLDS%20%22{n}%22"))?;
        page = v["cargoquery"][0]["title"]["Page"].as_str().map(str::to_string);
    }
    if page.is_none() && !j.nom.is_empty() {
        let v = json(format!("{API}?action=opensearch&format=json&limit=5&namespace=0&search={}", crate::sources::encode(&j.nom)))?;
        let nu = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        page = v[1].as_array().and_then(|l| l.iter().filter_map(|x| x.as_str()).find(|x| nu(x) == nu(&j.nom)).map(str::to_string));
    }
    let Some(page) = page else { return Ok(Fiche::default()) };
    let v = json(format!("{API}?action=parse&format=json&redirects=1&prop=wikitext&page={}", crate::sources::encode(&page)))?;
    let t = v["parse"]["wikitext"]["*"].as_str().ok_or("page illisible")?;
    Ok(Fiche { page, ..lire(t) })
}

/// Lit le tableau « Input » d'une page.
pub fn lire(t: &str) -> Fiche {
    let mut champs = std::collections::HashMap::new();
    if let Some(i) = t.find("{{Input") {
        for l in t[i..].lines().skip(1) {
            let l = l.trim();
            if l.starts_with("}}") {
                break;
            }
            if let Some((k, v)) = l.strip_prefix('|').and_then(|l| l.split_once('=')) {
                let v = v.split("<ref").next().unwrap_or("").split("<!--").next().unwrap_or("");
                champs.insert(k.trim().to_lowercase(), v.trim().to_lowercase());
            }
        }
    }
    let oui = |k: &str| champs.get(k).is_some_and(|v| v == "true" || v == "limited");
    let modeles = champs.get("playstation controller models").cloned().unwrap_or_default();
    let ds = modeles.split([',', '/', ';']).map(str::trim).any(|m| m == "ds" || m == "dse" || m.contains("dualsense"));
    let (g, h) = (oui("dualsense adaptive trigger support"), oui("dualsense haptics support"));
    Fiche { dualsense: ds || g || h, playstation: oui("playstation controllers"), manette: oui("controller support") || oui("xinput controllers"), gachettes: g, vibrations: h, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "{{Infobox game\n|steam appid = 1\n}}\n{{Input\n|key remap = true\n|controller support         = true\n|xinput controllers = true\n|playstation controllers    = true<ref>{{Refurl}}</ref>\n|playstation controller models = DS4, DS\n|dualsense adaptive trigger support = true\n|dualsense haptics support = false\n}}\n|playstation controllers = false";

    #[test]
    fn lit_la_fiche() {
        let f = lire(PAGE);
        assert!(f.dualsense && f.playstation && f.manette && f.gachettes && !f.vibrations);
        let c = |t: &str| Fiche { page: "x".into(), ..lire(t) }.conseil();
        assert_eq!(c(PAGE), Mode::DualSense);
        assert_eq!(c("{{Input\n|playstation controllers = true\n|playstation controller models = DS4\n}}"), Mode::DualShock4);
        assert_eq!(c("{{Input\n|controller support = true\n|playstation controllers = false\n}}"), Mode::Xbox360);
        assert_eq!(Fiche::default().conseil(), Mode::DualSense, "jeu inconnu : la vraie manette");
    }

    #[test]
    fn reconnait_un_jeu_steam() {
        let d = std::env::temp_dir().join(format!("op-acf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("appmanifest_1091500.acf"), "\"AppState\"\n{\n\t\"appid\"\t\t\"1091500\"\n\t\"name\"\t\t\"Cyberpunk 2077\"\n\t\"installdir\"\t\t\"Cyberpunk 2077\"\n}").unwrap();
        assert_eq!(steam(&d, "cyberpunk 2077"), Some((1091500, "Cyberpunk 2077".into())));
        assert_eq!(steam(&d, "Autre"), None);
        let _ = std::fs::remove_dir_all(d);
        let j = identifier(r"D:\SteamLibrary\steamapps\common\Elden Ring\Game\eldenring.exe");
        assert_eq!((j.exe.as_str(), j.nom.as_str()), ("eldenring.exe", "Elden Ring"));
        assert!(est_un_jeu(r"D:\SteamLibrary\steamapps\common\Elden Ring\Game\eldenring.exe") && !est_un_jeu(r"C:\Program Files\Google\chrome.exe"));
        assert_eq!(identifier(r"C:\Jeux\doom.exe").nom, "doom");
    }

    #[test]
    fn cherche_par_numero_puis_par_nom() {
        let mut vues = vec![];
        let mut get = |u: &str| {
            vues.push(u.to_string());
            Ok(if u.contains("cargoquery&") { r#"{"cargoquery":[]}"#.to_string() } else if u.contains("opensearch") { r#"["a",["Elden Ring","Elden"],[],[]]"#.into() } else { serde_json::json!({ "parse": { "wikitext": { "*": PAGE } } }).to_string() }.into_bytes())
        };
        let f = chercher(&Jeu { steam: Some(7), nom: "ELDEN RING".into(), ..Default::default() }, &mut get).unwrap();
        assert_eq!((f.page.as_str(), f.gachettes), ("Elden Ring", true));
        assert_eq!(vues.len(), 3);
        assert!(vues[1].ends_with("search=ELDEN%20RING"));
    }

    /// Vraie réponse du site. Lancé à part : il faut Internet.
    #[test]
    #[ignore]
    fn reel_pcgamingwiki() {
        let mut w = crate::sources::Web::default();
        let j = Jeu { steam: Some(1091500), nom: "Cyberpunk 2077".into(), ..Default::default() };
        let f = chercher(&j, &mut |u| w.fetch("GET", u, "")).unwrap();
        println!("{f:?}");
        assert!(f.dualsense && f.page.contains("Cyberpunk"));
    }
}
