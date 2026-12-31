//! Grand ménage : fichiers inutiles, logiciels de marque remplacés par OpenPeriph, et où part la place.
//! Rien n'est effacé sans que la liste ait été montrée, et aucun lien n'est suivi hors du dossier annoncé.

use crate::platform;
use crate::state::Shared;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Temp,
    Navigateurs,
    Plantages,
    Jeux,
    Corbeille,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Temp, Kind::Navigateurs, Kind::Plantages, Kind::Jeux, Kind::Corbeille];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Temp => "Fichiers temporaires",
            Kind::Navigateurs => "Cache des navigateurs",
            Kind::Plantages => "Rapports de logiciels plantés",
            Kind::Jeux => "Cache graphique des jeux",
            Kind::Corbeille => "Corbeille",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Kind::Temp => "Restes d'installations et de programmes, vieux de plus d'une journée.",
            Kind::Navigateurs => "Copies d'images et de pages. Tes mots de passe, favoris, onglets et sessions ne bougent pas.",
            Kind::Plantages => "Utiles seulement aux développeurs de ces logiciels.",
            Kind::Jeux => "Se refait tout seul, mais le premier lancement de chaque jeu sera plus lent.",
            Kind::Corbeille => "Regarde d'abord dedans : ce sera définitif.",
        }
    }
    /// Coché d'office : seulement ce qui ne manquera à personne.
    pub fn usual(self) -> bool {
        matches!(self, Kind::Temp | Kind::Navigateurs | Kind::Plantages)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Junk {
    pub kind: Kind,
    pub size: u64,
    pub files: u64,
    /// Les plus gros dossiers ou fichiers trouvés.
    pub top: Vec<(String, u64)>,
    /// Ce qui a été laissé de côté, et pourquoi.
    pub note: Option<String>,
}

/// Un dossier de cache, et le programme qui doit être fermé.
struct Root {
    dir: PathBuf,
    /// Seulement les fichiers plus vieux que ça.
    age: Duration,
    owner: Option<(&'static str, &'static str)>,
}

fn sub(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()
}

/// « …\Temp », ou « …\Temp\2 » dans une session à distance.
fn is_temp(d: &Path) -> bool {
    let named = |p: &Path| p.file_name().is_some_and(|n| matches!(n.to_string_lossy().to_lowercase().as_str(), "temp" | "tmp"));
    let number = d.file_name().is_some_and(|n| n.to_string_lossy().bytes().all(|b| b.is_ascii_digit()));
    named(d) || (number && d.parent().is_some_and(named))
}

fn roots(k: Kind, local: &Path, temp: &Path) -> Vec<Root> {
    const DAY: Duration = Duration::from_secs(86_400);
    let plain = |d: PathBuf| Root { dir: d, age: Duration::ZERO, owner: None };
    let v = match k {
        // Un dossier « Temp » mal réglé pourrait pointer n'importe où : son nom doit le confirmer.
        Kind::Temp if is_temp(temp) => vec![Root { dir: temp.into(), age: DAY, owner: None }],
        Kind::Temp | Kind::Corbeille => vec![],
        Kind::Navigateurs => {
            let mut v = vec![];
            for (name, exe, dir) in [("Chrome", "chrome.exe", r"Google/Chrome/User Data"), ("Edge", "msedge.exe", r"Microsoft/Edge/User Data"), ("Brave", "brave.exe", r"BraveSoftware/Brave-Browser/User Data"), ("Opera", "opera.exe", r"Opera Software/Opera Stable")] {
                let base = local.join(dir);
                for p in std::iter::once(base.clone()).chain(sub(&base)) {
                    for c in ["Cache", "Code Cache", "GPUCache"] {
                        v.push(Root { dir: p.join(c), age: Duration::ZERO, owner: Some((name, exe)) });
                    }
                }
            }
            for p in sub(&local.join("Mozilla/Firefox/Profiles")) {
                v.push(Root { dir: p.join("cache2"), age: Duration::ZERO, owner: Some(("Firefox", "firefox.exe")) });
            }
            v
        }
        Kind::Plantages => vec![plain(local.join("CrashDumps"))],
        Kind::Jeux => ["D3DSCache", "NVIDIA/DXCache", "NVIDIA/GLCache", "AMD/DxCache", "AMD/DxcCache"].iter().map(|d| plain(local.join(d))).collect(),
    };
    v.into_iter().filter(|r| r.dir.is_dir()).collect()
}

/// Parcourt un dossier sans jamais suivre un lien. `f` reçoit chaque fichier et sa taille.
fn walk(dir: &Path, age: Duration, stop: &AtomicBool, f: &mut dyn FnMut(&Path, u64)) {
    let old = |m: &std::fs::Metadata| {
        let t = m.modified().unwrap_or(SystemTime::now()).max(m.created().unwrap_or(SystemTime::UNIX_EPOCH));
        age.is_zero() || t.elapsed().is_ok_and(|e| e >= age)
    };
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if stop.load(Relaxed) {
                return;
            }
            // `file_type` ne suit pas les liens ; une jonction de Windows compte comme un lien.
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() {
                continue;
            }
            if t.is_dir() {
                todo.push(e.path());
            } else if let Ok(m) = e.metadata() {
                if old(&m) {
                    f(&e.path(), m.len());
                }
            }
        }
    }
}

/// Retire les dossiers devenus vides, du plus profond au moins profond. Le dossier de départ reste.
fn sweep(dir: &Path, top: bool) {
    for d in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        sweep(&d.path(), false);
    }
    if !top {
        let _ = std::fs::remove_dir(dir);
    }
}

fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/nulle-part"))
}

/// Mesure une catégorie, ou la vide.
fn handle(k: Kind, clean: bool, local: &Path, temp: &Path, open: &[String], stop: &AtomicBool) -> Junk {
    let mut j = Junk { kind: k, size: 0, files: 0, top: vec![], note: None };
    if k == Kind::Corbeille {
        (j.size, j.files) = platform::bin_size();
        if clean && j.files > 0 {
            if let Err(e) = platform::bin_empty() {
                (j.size, j.files, j.note) = (0, 0, Some(e));
            }
        }
        return j;
    }
    let mut busy: Vec<&str> = vec![];
    for r in roots(k, local, temp) {
        if let Some((name, exe)) = r.owner {
            if open.iter().any(|o| o == exe) {
                if !busy.contains(&name) {
                    busy.push(name);
                }
                continue;
            }
        }
        let mut parts: std::collections::BTreeMap<String, u64> = Default::default();
        walk(&r.dir, r.age, stop, &mut |f, n| {
            // Un fichier encore utilisé refuse de partir : on le laisse.
            if clean && std::fs::remove_file(f).is_err() {
                return;
            }
            j.size += n;
            j.files += 1;
            let part = f.strip_prefix(&r.dir).ok().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            *parts.entry(part).or_default() += n;
        });
        if clean {
            sweep(&r.dir, true);
        }
        let label = r.owner.map(|o| o.0.to_string());
        match label {
            Some(l) => match j.top.iter_mut().find(|t| t.0 == l) {
                Some(t) => t.1 += parts.values().sum::<u64>(),
                None => j.top.push((l, parts.values().sum())),
            },
            None => j.top.extend(parts),
        }
    }
    j.top.retain(|t| t.1 > 0);
    j.top.sort_by_key(|t| std::cmp::Reverse(t.1));
    j.top.truncate(6);
    if !busy.is_empty() {
        j.note = Some(format!("Ferme {} pour inclure son cache.", busy.join(" et ")));
    }
    j
}

// ----------------------------------------------------- Logiciels de marque

/// Un programme installé, d'après Windows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Installed {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub uninstall: String,
}

pub struct Brand {
    pub name: &'static str,
    /// Début du nom des programmes remplacés.
    programs: &'static [&'static str],
    /// Mot à chercher chez l'éditeur : tant qu'un autre de ses programmes est là, ses dossiers restent.
    maker: &'static str,
    /// Dossiers laissés derrière : variable de Windows et chemin.
    left: &'static [(&'static str, &'static str)],
}

pub const BRANDS: [Brand; 8] = [
    Brand { name: "SteelSeries GG", programs: &["SteelSeries GG", "SteelSeries Engine"], maker: "steelseries", left: &[("ProgramFiles", "SteelSeries"), ("ProgramData", "SteelSeries"), ("APPDATA", "steelseries-gg-client"), ("APPDATA", "steelseries-engine-3-client")] },
    Brand { name: "Logitech G HUB", programs: &["Logitech G HUB"], maker: "", left: &[("ProgramFiles", "LGHUB"), ("ProgramData", "LGHUB"), ("LOCALAPPDATA", "LGHUB"), ("APPDATA", "LGHUB"), ("APPDATA", "G HUB")] },
    Brand { name: "Logitech Gaming Software", programs: &["Logitech Gaming Software"], maker: "", left: &[("ProgramFiles", "Logitech Gaming Software"), ("LOCALAPPDATA", "Logitech/Logitech Gaming Software")] },
    Brand { name: "Razer Synapse", programs: &["Razer Synapse", "Razer Central", "Razer Chroma"], maker: "razer", left: &[("ProgramFiles", "Razer"), ("ProgramFiles(x86)", "Razer"), ("ProgramData", "Razer"), ("LOCALAPPDATA", "Razer")] },
    Brand { name: "Corsair iCUE", programs: &["Corsair iCUE", "CORSAIR iCUE", "iCUE"], maker: "corsair", left: &[("ProgramFiles", "Corsair"), ("ProgramData", "Corsair"), ("APPDATA", "Corsair"), ("LOCALAPPDATA", "Corsair")] },
    Brand { name: "RGB Fusion", programs: &["RGB Fusion", "RGBFusion"], maker: "", left: &[] },
    Brand { name: "SignalRGB", programs: &["SignalRGB"], maker: "", left: &[("LOCALAPPDATA", "VortxEngine"), ("LOCALAPPDATA", "WhirlwindFX")] },
    Brand { name: "OpenRGB", programs: &["OpenRGB"], maker: "", left: &[("APPDATA", "OpenRGB")] },
];

/// Sépare le programme de ses options : « "C:\\X\\u.exe" /S » ou « MsiExec.exe /I{…} ».
#[cfg_attr(not(windows), allow(dead_code))]
pub fn split_line(line: &str) -> Option<(String, String)> {
    let l = line.trim();
    let (exe, args) = match l.strip_prefix('"') {
        Some(r) => r.split_once('"')?,
        None => {
            let i = l.to_ascii_lowercase().find(".exe")? + 4;
            (l.get(..i)?, l.get(i..)?)
        }
    };
    let msi = exe.to_ascii_lowercase().ends_with("msiexec.exe");
    // « /I » ouvrirait la réparation ; « /X » désinstalle.
    let args = if msi { args.replacen("/I", "/X", 1) } else { args.to_string() };
    Some((exe.to_string(), args.trim().to_string())).filter(|x| !x.0.is_empty())
}

/// Ce qui reste d'une marque sur le PC.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub brand: usize,
    pub programs: Vec<Installed>,
    /// Dossiers orphelins et leur taille. Vide tant qu'un programme de la marque est installé.
    pub left: Vec<(PathBuf, u64)>,
}

fn starts(name: &str, p: &str) -> bool {
    name.get(..p.len()).is_some_and(|n| n.eq_ignore_ascii_case(p))
}

pub fn traces(all: &[Installed], env: &dyn Fn(&str) -> Option<PathBuf>, open_paths: &[String]) -> Vec<Trace> {
    let mut v = vec![];
    for (i, b) in BRANDS.iter().enumerate() {
        let programs: Vec<Installed> = all.iter().filter(|p| b.programs.iter().any(|x| starts(&p.name, x))).cloned().collect();
        let maker = !b.maker.is_empty() && all.iter().any(|p| p.publisher.to_lowercase().contains(b.maker) || p.name.to_lowercase().contains(b.maker));
        let mut left = vec![];
        if programs.is_empty() && !maker {
            for (var, sub) in b.left {
                let Some(d) = env(var).filter(|d| d.is_absolute()).map(|d| d.join(sub).components().collect::<PathBuf>()) else { continue };
                // Un vrai dossier, pas un lien, et rien qui tourne dedans.
                let real = std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir());
                let low = d.to_string_lossy().to_lowercase();
                if real && !open_paths.iter().any(|p| p.strip_prefix(&low).is_some_and(|r| r.starts_with(std::path::MAIN_SEPARATOR))) {
                    let mut n = 0;
                    walk(&d, Duration::ZERO, &AtomicBool::new(false), &mut |_, s| n += s);
                    left.push((d, n));
                }
            }
        }
        if !programs.is_empty() || !left.is_empty() {
            v.push(Trace { brand: i, programs, left });
        }
    }
    v
}

// ------------------------------------------------------- Où part la place

/// Un dossier et ses plus gros morceaux.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub name: String,
    pub size: u64,
    pub kids: Vec<Node>,
}

/// En dessous, un dossier ne mérite pas sa ligne.
const SMALL: u64 = 40 << 20;

fn measure(dir: &Path, name: String, depth: u32, stop: &AtomicBool, seen: &AtomicU64) -> Node {
    let mut n = Node { name, ..Default::default() };
    let mut loose = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if stop.load(Relaxed) {
            break;
        }
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            if depth > 60 {
                continue;
            }
            let k = measure(&e.path(), name, depth + 1, stop, seen);
            n.size += k.size;
            if k.size >= SMALL {
                n.kids.push(k);
            }
        } else if let Ok(m) = e.metadata() {
            let s = m.len();
            seen.fetch_add(s, Relaxed);
            n.size += s;
            loose += s;
            if s >= SMALL {
                n.kids.push(Node { name, size: s, kids: vec![] });
                loose -= s;
            }
        }
    }
    n.kids.sort_by_key(|k| std::cmp::Reverse(k.size));
    n.kids.truncate(40);
    if loose >= SMALL && !n.kids.is_empty() {
        n.kids.push(Node { name: "(petits fichiers)".into(), size: loose, kids: vec![] });
    }
    n
}

// --------------------------------------------------------------- État et fils

#[derive(Default)]
pub struct Clean {
    pub busy: Option<String>,
    pub junk: Option<Vec<Junk>>,
    /// Octets libérés par le dernier ménage.
    pub freed: Option<u64>,
    pub traces: Option<Vec<Trace>>,
    pub message: Option<(bool, String)>,
    pub place: Option<Node>,
    pub place_root: String,
    pub scanning: bool,
    pub seen: Arc<AtomicU64>,
    pub stop: Arc<AtomicBool>,
}

fn look(shared: &Shared, clean: Option<Vec<Kind>>) {
    let demo = shared.lock().demo;
    let (junk, freed) = if demo {
        std::thread::sleep(Duration::from_millis(600));
        let l = sample();
        match clean {
            Some(k) => (l.iter().filter(|j| !k.contains(&j.kind)).cloned().collect(), Some(l.iter().filter(|j| k.contains(&j.kind)).map(|j| j.size).sum())),
            None => (l, None),
        }
    } else {
        let (local, temp, stop) = (local(), std::env::temp_dir(), AtomicBool::new(false));
        let open = platform::processes();
        let freed = clean.map(|l| l.into_iter().map(|k| handle(k, true, &local, &temp, &open, &stop).size).sum());
        (Kind::ALL.iter().map(|k| handle(*k, false, &local, &temp, &open, &stop)).collect(), freed)
    };
    let mut s = shared.lock();
    if let Some(n) = freed {
        s.note(format!("Ménage : {} Mo libérés", n >> 20));
        s.clean.freed = Some(n);
    }
    s.clean.junk = Some(junk);
    s.clean.busy = None;
}

/// Mesure ce qui peut partir, ou vide les catégories choisies puis remesure.
pub fn start(shared: Shared, clean: Option<Vec<Kind>>) {
    {
        let mut s = shared.lock();
        if s.clean.busy.is_some() {
            return;
        }
        s.clean.busy = Some(if clean.is_some() { "Ménage en cours…".into() } else { "Recherche…".into() });
        s.clean.freed = None;
    }
    std::thread::spawn(move || look(&shared, clean));
}

pub fn read_traces(shared: Shared) {
    std::thread::spawn(move || {
        let t = if shared.lock().demo {
            let p = |name: &str, v: &str| Installed { name: name.into(), version: v.into(), publisher: String::new(), uninstall: "x".into() };
            vec![Trace { brand: 0, programs: vec![p("SteelSeries GG 88.0.0", "88.0.0")], left: vec![] }, Trace { brand: 1, programs: vec![], left: vec![(PathBuf::from(r"C:\ProgramData\LGHUB"), 412 << 20), (PathBuf::from(r"C:\Users\Toi\AppData\Local\LGHUB"), 96 << 20)] }]
        } else {
            let open: Vec<String> = platform::process_list().into_iter().map(|p| p.path).collect();
            traces(&platform::installed(), &|v| std::env::var_os(v).map(PathBuf::from), &open)
        };
        shared.lock().clean.traces = Some(t);
    });
}

/// Met à la corbeille les dossiers orphelins d'une marque. La liste est refaite juste avant.
pub fn drop_left(shared: Shared, brand: usize) {
    std::thread::spawn(move || {
        let demo = shared.lock().demo;
        let r = if demo {
            Ok(())
        } else {
            let open: Vec<String> = platform::process_list().into_iter().map(|p| p.path).collect();
            let now = traces(&platform::installed(), &|v| std::env::var_os(v).map(PathBuf::from), &open);
            match now.into_iter().find(|t| t.brand == brand && t.programs.is_empty()) {
                Some(t) => platform::recycle(&t.left.into_iter().map(|l| l.0).collect::<Vec<_>>()),
                None => Err("ces dossiers servent encore, ou ils sont déjà partis".into()),
            }
        };
        {
            let mut s = shared.lock();
            let name = BRANDS[brand].name;
            s.clean.message = Some(match r {
                Ok(()) => (true, format!("Les restes de {name} sont dans la corbeille.")),
                Err(e) => (false, format!("{name} : {e}.")),
            });
            if demo {
                s.clean.traces.iter_mut().flatten().filter(|t| t.brand == brand).for_each(|t| t.left.clear());
                return;
            }
        }
        read_traces(shared);
    });
}

/// Mesure les dossiers d'un disque.
pub fn scan(shared: Shared, root: String) {
    let (seen, stop, demo) = {
        let mut s = shared.lock();
        if s.clean.scanning {
            return;
        }
        s.clean.scanning = true;
        s.clean.place = None;
        s.clean.place_root.clone_from(&root);
        s.clean.seen.store(0, Relaxed);
        s.clean.stop.store(false, Relaxed);
        (s.clean.seen.clone(), s.clean.stop.clone(), s.demo)
    };
    std::thread::spawn(move || {
        let n = if demo { sample_place() } else { measure(Path::new(&format!("{root}\\")), root, 0, &stop, &seen) };
        let mut s = shared.lock();
        s.clean.scanning = false;
        if !stop.load(Relaxed) {
            s.clean.place = Some(n);
        }
    });
}

fn sample() -> Vec<Junk> {
    let j = |kind, mb: u64, files, top: &[(&str, u64)], note: Option<&str>| Junk { kind, size: mb << 20, files, top: top.iter().map(|t| (t.0.into(), t.1 << 20)).collect(), note: note.map(Into::into) };
    vec![
        j(Kind::Temp, 3_420, 5_210, &[("NVIDIA Corporation", 1_900), ("chocolatey", 640)], None),
        j(Kind::Navigateurs, 1_280, 9_800, &[("Edge", 1_280)], Some("Ferme Chrome pour inclure son cache.")),
        j(Kind::Plantages, 310, 6, &[("Discord.exe.9812.dmp", 210)], None),
        j(Kind::Jeux, 2_050, 420, &[], None),
        j(Kind::Corbeille, 5_600, 34, &[], None),
    ]
}

fn sample_place() -> Node {
    let n = |name: &str, gb: u64, kids: Vec<Node>| Node { name: name.into(), size: gb << 30, kids };
    n("C:", 312, vec![
        n("Program Files (x86)", 148, vec![n("Steam", 141, vec![n("steamapps", 140, vec![])])]),
        n("Users", 92, vec![n("Toi", 90, vec![n("Downloads", 41, vec![]), n("AppData", 30, vec![]), n("Videos", 12, vec![])])]),
        n("Windows", 38, vec![]),
        n("Program Files", 27, vec![]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("openperiph-menage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn put(p: PathBuf, n: usize) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![1u8; n]).unwrap();
        p
    }

    #[test]
    fn ne_touche_que_ce_qui_est_annonce() {
        let d = dir("cache");
        let local = d.join("Local");
        let chrome = local.join("Google/Chrome/User Data/Default");
        let cache = put(chrome.join("Cache/Cache_Data/f1"), 1000);
        let pass = put(chrome.join("Login Data"), 50);
        let fox = put(local.join("Mozilla/Firefox/Profiles/x.default/cache2/entries/a"), 300);
        // Un lien dans le cache mène ailleurs : ni compté, ni suivi, ni vidé.
        let out = put(d.join("Documents/important.txt"), 70);
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.join("Documents"), chrome.join("Cache/lien")).unwrap();
        let stop = AtomicBool::new(false);
        let j = handle(Kind::Navigateurs, false, &local, &d, &[], &stop);
        assert_eq!((j.size, j.files), (1300, 2));
        // Chrome ouvert : son cache attend.
        let j = handle(Kind::Navigateurs, true, &local, &d, &["chrome.exe".into()], &stop);
        assert_eq!((j.size, j.note.is_some(), cache.exists(), fox.exists()), (300, true, true, false));
        let j = handle(Kind::Navigateurs, true, &local, &d, &[], &stop);
        assert_eq!((j.size, cache.exists(), pass.exists(), out.exists()), (1000, false, true, true));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn les_fichiers_recents_restent() {
        let d = dir("temp");
        let t = d.join("Temp");
        let f = put(t.join("en-cours/a.tmp"), 10);
        let stop = AtomicBool::new(false);
        let j = handle(Kind::Temp, true, &d, &t, &[], &stop);
        assert_eq!((j.files, f.exists()), (0, true));
        // Un dossier temporaire qui n'en a pas le nom est refusé.
        assert!(roots(Kind::Temp, &d, &d).is_empty() && roots(Kind::Temp, &d, Path::new("/")).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn restes_des_marques() {
        let d = dir("marques");
        put(d.join("ProgramData/LGHUB/a"), 100);
        put(d.join("ProgramData/Razer/a"), 100);
        put(d.join("ProgramData/SteelSeries/a"), 100);
        let env = |v: &str| (v == "ProgramData").then(|| d.join("ProgramData"));
        let p = |n: &str, e: &str| Installed { name: n.into(), publisher: e.into(), ..Default::default() };
        let all = [p("SteelSeries GG 88.0.0", "SteelSeries ApS"), p("Cortex", "Razer Inc."), p("Mon jeu", "Studio")];
        let t = traces(&all, &env, &[]);
        assert_eq!(t.len(), 2, "{t:?}");
        assert_eq!((t[0].programs.len(), t[0].left.len()), (1, 0), "encore installé : on ne touche pas aux dossiers");
        assert_eq!((BRANDS[t[1].brand].name, t[1].left[0].1), ("Logitech G HUB", 100));
        // Un programme tourne depuis ce dossier.
        let run = d.join("ProgramData").join("LGHUB").join("agent.exe").to_string_lossy().to_lowercase();
        assert_eq!(traces(&all, &env, &[run]).len(), 1);
        assert!(!starts("é", "SteelSeries"));
        let s = |l: &str| split_line(l).map(|x| format!("{}|{}", x.0, x.1));
        assert_eq!(s(r#""C:\Program Files\SteelSeries\GG\uninst.exe" /a"#).as_deref(), Some(r"C:\Program Files\SteelSeries\GG\uninst.exe|/a"));
        assert_eq!(s("MsiExec.exe /I{12}").as_deref(), Some("MsiExec.exe|/X{12}"));
        assert_eq!(s(r"C:\P F\LGHUB\lghub_uninstaller.exe --full").as_deref(), Some(r"C:\P F\LGHUB\lghub_uninstaller.exe|--full"));
        assert_eq!(s(""), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn mesure_les_dossiers() {
        let d = dir("place");
        put(d.join("gros/film"), (SMALL + 5) as usize);
        put(d.join("petit/a"), 10);
        let n = measure(&d, "x".into(), 0, &AtomicBool::new(false), &AtomicU64::new(0));
        assert_eq!((n.size, n.kids.len(), n.kids[0].name.as_str(), n.kids[0].kids[0].name.as_str()), (SMALL + 15, 1, "gros", "film"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
