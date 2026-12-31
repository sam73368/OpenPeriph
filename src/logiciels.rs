//! Les logiciels du PC : mises à jour (par winget, l'outil de Microsoft) et programmes au démarrage.

use crate::platform;
use crate::state::Shared;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

/// Une mise à jour disponible.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub have: String,
    pub new: String,
}

/// Un programme qui se lance avec Windows.
#[derive(Debug, Clone, PartialEq)]
pub struct Startup {
    pub name: String,
    pub command: String,
    pub place: Place,
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Pour cet utilisateur.
    User,
    /// Pour tout le PC : le changer demande un administrateur.
    Machine,
    /// Pareil, pour les programmes 32 bits.
    Machine32,
    /// Raccourcis du dossier Démarrage.
    Folder,
    FolderAll,
}

impl Place {
    pub const ALL: [Place; 5] = [Place::User, Place::Machine, Place::Machine32, Place::Folder, Place::FolderAll];
    pub fn admin(self) -> bool {
        !matches!(self, Place::User | Place::Folder)
    }
}

impl Startup {
    /// Commande pour la copie lancée en administrateur. Le nom passe en chiffres : il peut contenir n'importe quoi.
    pub fn order(&self, on: bool) -> String {
        let p = Place::ALL.iter().position(|p| *p == self.place).unwrap_or(0);
        format!("{p}:{}:{}", on as u8, self.name.bytes().map(|b| format!("{b:02x}")).collect::<String>())
    }
    pub fn parse(t: &str) -> Option<(Place, bool, String)> {
        let mut p = t.split(':');
        let place = *Place::ALL.get(p.next()?.parse::<usize>().ok()?)?;
        let on = p.next()? == "1";
        let h = p.next()?;
        let b: Option<Vec<u8>> = (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect();
        Some((place, on, String::from_utf8(b?).ok().filter(|n| !n.is_empty() && n.len() < 260)?))
    }
    /// Programme lancé : « "C:\X\app.exe" -silencieux » donne « C:\X\app.exe ».
    pub fn exe(&self) -> &str {
        let c = self.command.trim();
        if let Some(r) = c.strip_prefix('"') {
            return r.split('"').next().unwrap_or(r);
        }
        let low = c.to_ascii_lowercase();
        low.find(".exe").map_or(c, |i| &c[..i + 4])
    }
}

/// État de la page Logiciels.
#[derive(Default)]
pub struct Soft {
    pub list: Option<Vec<Upgrade>>,
    pub busy: Option<String>,
    /// Résultat de chaque mise à jour : identifiant, réussite, explication.
    pub done: Vec<(String, bool, String)>,
    pub error: Option<String>,
    pub startup: Option<Vec<Startup>>,
    pub stop: Arc<AtomicBool>,
}

// ------------------------------------------------------------ Lecture de winget

/// Colonnes occupées par un caractère : les idéogrammes en prennent deux.
fn wide(c: char) -> usize {
    1 + matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD) as usize
}

/// Coupe une ligne aux colonnes données.
fn cut(line: &str, at: &[usize]) -> Vec<String> {
    let mut v = vec![String::new(); at.len()];
    let mut x = 0;
    for c in line.chars() {
        if let Some(i) = at.iter().rposition(|a| *a <= x) {
            v[i].push(c);
        }
        x += wide(c);
    }
    v.into_iter().map(|s| s.trim().to_string()).collect()
}

/// Lit le tableau de « winget upgrade ». Les titres changent avec la langue de Windows, pas la forme du tableau.
pub fn table(out: &str) -> Vec<Upgrade> {
    // La barre de progression réécrit sa ligne : seule la fin compte.
    let lines: Vec<&str> = out.lines().map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("").trim_end()).collect();
    let Some(rule) = lines.iter().position(|l| l.len() > 20 && l.chars().all(|c| c == '-')) else { return vec![] };
    let Some(head) = lines[..rule].iter().rev().find(|l| !l.trim().is_empty()) else { return vec![] };
    let (mut at, mut x, mut gap) = (vec![], 0, true);
    for c in head.chars() {
        if !c.is_whitespace() && gap {
            at.push(x);
        }
        gap = c.is_whitespace();
        x += wide(c);
    }
    if at.len() < 4 {
        return vec![];
    }
    lines[rule + 1..]
        .iter()
        .map_while(|l| {
            let c = cut(l, &at);
            let ok = !c[0].is_empty() && !c[1].is_empty() && !c[1].contains(' ') && !c[3].is_empty() && c[3].chars().any(|x| x.is_ascii_digit());
            ok.then(|| Upgrade { name: c[0].clone(), id: c[1].clone(), have: c[2].clone(), new: c[3].clone() })
        })
        .filter(|u| !u.id.contains('"'))
        .collect()
}

/// Ce que veut dire le code de fin de winget.
fn verdict(code: u32) -> (bool, String) {
    match code {
        0 => (true, "À jour.".into()),
        0x8A15_0109 | 0x8A15_010B => (true, "Installé. Redémarre le PC pour finir.".into()),
        0x8A15_002B | 0x8A15_010D => (true, "Déjà à jour.".into()),
        0x8A15_0101 | 0x8A15_0103 => (false, "Ferme d'abord ce logiciel, puis réessaie.".into()),
        0x8A15_0102 => (false, "Une autre installation est en cours. Réessaie dans un moment.".into()),
        0x8A15_0105 => (false, "Pas assez de place sur le disque.".into()),
        0x8A15_0107 => (false, "Pas de connexion à Internet.".into()),
        0x8A15_010A => (false, "Redémarre le PC, puis réessaie.".into()),
        0x8A15_010C => (false, "Installation annulée.".into()),
        c => (false, format!("L'installateur a refusé (code {c:08X}). Mets ce logiciel à jour depuis sa propre fenêtre.")),
    }
}

const COMMON: [&str; 2] = ["--accept-source-agreements", "--disable-interactivity"];

/// Cherche les mises à jour, hors de l'interface.
pub fn search(shared: Shared) {
    {
        let mut s = shared.lock();
        s.soft.busy = Some("Recherche des nouvelles versions. La première fois prend une minute…".into());
        (s.soft.list, s.soft.error) = (None, None);
        s.soft.done.clear();
    }
    std::thread::spawn(move || {
        let demo = shared.lock().demo;
        let r = if demo {
            std::thread::sleep(std::time::Duration::from_millis(700));
            Ok((0, SAMPLE.to_string()))
        } else {
            platform::winget(&[&["upgrade"][..], &COMMON].concat())
        };
        let mut s = shared.lock();
        s.soft.busy = None;
        match r {
            Ok((code, out)) => {
                let l = table(&out);
                // Sans mise à jour, winget finit parfois par un code d'erreur : seul un vrai échec se dit.
                if l.is_empty() && !matches!(code, 0 | 0x8A15_002B | 0x8A15_0014) {
                    s.soft.error = Some(format!("Microsoft n'a pas répondu (code {code:08X}). Vérifie ta connexion, puis réessaie."));
                } else {
                    s.note(format!("Logiciels : {}", crate::sante::many(l.len(), "mise à jour", "mises à jour")));
                    s.soft.list = Some(l);
                }
            }
            Err(e) => s.soft.error = Some(e),
        }
    });
}

/// Met à jour ces logiciels, l'un après l'autre.
pub fn update(shared: Shared, list: Vec<Upgrade>) {
    {
        let mut s = shared.lock();
        s.soft.busy = Some("Préparation…".into());
        s.soft.stop.store(false, Relaxed);
    }
    std::thread::spawn(move || {
        let (demo, stop) = {
            let s = shared.lock();
            (s.demo, s.soft.stop.clone())
        };
        let n = list.len();
        for (i, u) in list.into_iter().enumerate() {
            if stop.load(Relaxed) || shared.flags.quit.load(Relaxed) {
                break;
            }
            shared.lock().soft.busy = Some(format!("{} sur {n} : {} {}…", i + 1, u.name, u.new));
            let r = if demo {
                std::thread::sleep(std::time::Duration::from_millis(900));
                Ok((if i == 1 { 0x8A15_0101 } else { 0 }, String::new()))
            } else {
                // Un identifiant coupé par « … » se cherche par son début.
                let (id, exact) = u.id.strip_suffix('…').map_or((u.id.as_str(), true), |i| (i, false));
                let mut a = vec!["upgrade", "--id", id, "--silent", "--accept-package-agreements"];
                if exact {
                    a.push("--exact");
                }
                platform::winget(&[&a[..], &COMMON].concat())
            };
            let (ok, text) = r.map_or_else(|e| (false, e), |(c, _)| verdict(c));
            let mut s = shared.lock();
            s.note(format!("Logiciels : {} {}", u.name, text));
            s.soft.done.retain(|d| d.0 != u.id);
            s.soft.done.push((u.id, ok, text));
        }
        shared.lock().soft.busy = None;
    });
}

/// Relit la liste des programmes au démarrage.
pub fn read_startup(shared: &Shared) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let demo = shared.lock().demo;
        let mut l = if demo { sample_startup() } else { platform::startup() };
        l.sort_by_key(|x| (!x.on, x.name.to_lowercase()));
        shared.lock().soft.startup = Some(l);
    });
}

fn sample_startup() -> Vec<Startup> {
    let s = |name: &str, command: &str, place, on| Startup { name: name.into(), command: command.into(), place, on };
    vec![
        s("Discord", r#""C:\Users\Toi\AppData\Local\Discord\Update.exe" --processStart Discord.exe"#, Place::User, true),
        s("Steam", r#""C:\Program Files (x86)\Steam\steam.exe" -silent"#, Place::User, true),
        s("SteelSeriesGG", r#""C:\Program Files\SteelSeries\GG\SteelSeriesGG.exe" -dataPath="C:\ProgramData""#, Place::Machine, true),
        s("OneDrive", r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#, Place::User, false),
        s("Capture.lnk", r"C:\Users\Toi\Capture.lnk", Place::Folder, true),
    ]
}

/// Réponse type de winget sur un Windows en français, pour la démonstration et les tests.
const SAMPLE: &str = "\r   - \r   \\ \r                    \rNom                             ID                        Version      Disponible   Source\n---------------------------------------------------------------------------------------------\nDiscord                         Discord.Discord           1.0.9201     1.0.9218     winget\nMozilla Firefox (x64 fr)        Mozilla.Firefox.fr        145.0        146.0.1      winget\nVLC media player                VideoLAN.VLC              3.0.21       3.0.23       winget\nVisual Studio Code              Microsoft.VisualStudioCo… 1.105.1      1.107.0      winget\n4 mises à niveau disponibles.\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_le_tableau_dans_toutes_les_langues() {
        let l = table(SAMPLE);
        assert_eq!(l.len(), 4);
        assert_eq!(l[1], Upgrade { name: "Mozilla Firefox (x64 fr)".into(), id: "Mozilla.Firefox.fr".into(), have: "145.0".into(), new: "146.0.1".into() });
        assert_eq!(l[3].id, "Microsoft.VisualStudioCo…");
        // Anglais, sans colonne Source, fins de ligne Windows, et un nom en idéogrammes, deux fois plus large.
        let l = table("Name          Id            Version Available\r\n---------------------------------------------\r\n微信          Tencent.WeChat 3.9     4.0\r\nGit           Git.Git       < 2.40  2.52.0\r\n2 upgrades available.\r\n");
        assert_eq!((l.len(), l[1].id.as_str(), l[1].new.as_str()), (2, "Git.Git", "2.52.0"));
        assert_eq!(cut("微信  A", &[0, 6]), ["微信", "A"]);
        for t in ["", "Aucune mise à niveau disponible.\n", "Failed in attempting to update the source: winget\n", "a b\n----------------------\nx\n"] {
            assert!(table(t).is_empty(), "{t}");
        }
    }

    #[test]
    fn programmes_au_demarrage() {
        let l = sample_startup();
        assert_eq!((l[0].exe(), l[4].exe()), (r"C:\Users\Toi\AppData\Local\Discord\Update.exe", r"C:\Users\Toi\Capture.lnk"));
        let s = Startup { name: "Été \"x\" & 1".into(), command: r"C:\App\a.exe -m".into(), place: Place::Machine32, on: true };
        assert_eq!(s.exe(), r"C:\App\a.exe");
        assert!(s.order(false).bytes().all(|b| b.is_ascii_hexdigit() || b == b':'));
        assert_eq!(Startup::parse(&s.order(false)), Some((Place::Machine32, false, s.name.clone())));
        assert!(["", "9:1:41", "1:1:", "1:1:4", "1:1:zz"].iter().all(|t| Startup::parse(t).is_none()));
    }

    #[test]
    fn codes_de_winget() {
        assert!(verdict(0).0 && verdict(0x8A15_0109).0 && !verdict(0x8A15_0101).0);
        assert!(verdict(0x8A15_9999).1.contains("8A159999"));
    }
}
