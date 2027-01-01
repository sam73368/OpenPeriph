//! Bilan complet du PC : tout vérifier d'un coup, et en faire un rapport qu'on peut garder ou envoyer.

use crate::platform;
use crate::sante::{self, Level};
use crate::state::{Shared, State};
use std::time::{Duration, Instant};

/// Page à ouvrir pour régler un point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    Sante,
    Usb,
    Ecrans,
    Pilotes,
    Logiciels,
    Menage,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub level: Level,
    pub title: String,
    pub text: String,
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub at: u64,
    /// Composants du PC : nom et valeur.
    pub parts: Vec<(String, String)>,
    pub points: Vec<Point>,
    pub good: Vec<String>,
}

#[derive(Default)]
pub struct Review {
    pub busy: Option<String>,
    pub last: Option<Report>,
}

/// « Gigabyte X570 AORUS ELITE » : le fabricant sans sa raison sociale, puis le modèle.
pub fn board_name((maker, model): &(String, String)) -> String {
    let l = maker.to_lowercase();
    let brand = [("gigabyte", "Gigabyte"), ("micro-star", "MSI"), ("msi", "MSI"), ("asustek", "ASUS"), ("asrock", "ASRock"), ("biostar", "Biostar"), ("evga", "EVGA"), ("dell", "Dell"), ("hewlett", "HP"), ("hp", "HP"), ("lenovo", "Lenovo"), ("acer", "Acer")];
    let brand = brand.iter().find(|b| l.starts_with(b.0)).map_or(maker.as_str(), |b| b.1);
    // Certains BIOS laissent un texte d'usine.
    if model.is_empty() || model.to_lowercase().contains("to be filled") || model.to_lowercase().starts_with("default") { String::new() } else { format!("{brand} {model}").trim().into() }
}

/// « Gigabyte GeForce RTX 2070 SUPER Gaming OC », ou la marque et la puce si le modèle exact n'est pas connu.
pub fn card_name(c: &crate::drivers::gpu::Card) -> String {
    c.known().map_or_else(|| [c.maker().unwrap_or(""), c.name.trim_start_matches("NVIDIA ")].join(" ").trim().to_string(), |m| m.name.to_string())
}

fn go(n: u64) -> u64 {
    n >> 30
}

/// Tire le bilan de ce qui vient d'être relu. `updates` : logiciels à mettre à jour, si Microsoft a répondu.
pub fn make(s: &State, broken: &[(String, u32)], updates: Option<usize>, conflicts: &[usize]) -> Report {
    let mut r = Report { at: sante::now(), ..Default::default() };
    let mut p = |level, title: String, text: String, fix| r.points.push(Point { level, title, text, fix });

    // Plantages et disques.
    let (l, t, x) = sante::verdict(&s.health.crashes, &s.health.drivers);
    if l > Level::Bon {
        p(l, t, x, Some(Fix::Sante));
    } else {
        r.good.push("Aucun plantage en 30 jours".into());
    }
    let mut p = |level, title: String, text: String, fix| r.points.push(Point { level, title, text, fix });
    for t in &s.health.hardware {
        p(Level::Attention, "Le matériel a signalé des erreurs".into(), t.clone(), Some(Fix::Sante));
    }
    let bad: Vec<_> = s.health.drives.iter().filter(|d| d.verdict().0 > Level::Bon).collect();
    for d in &bad {
        let (l, t) = d.verdict();
        p(l, format!("Disque {}", d.name), t, Some(Fix::Sante));
    }
    let known = s.health.drives.iter().filter(|d| d.read).count();
    if bad.is_empty() && known > 0 {
        r.good.push(if known == 1 { "Le disque est en bonne santé".into() } else { format!("Les {known} disques lus sont en bonne santé") });
    }
    let mut p = |level, title: String, text: String, fix| r.points.push(Point { level, title, text, fix });
    let mut full = false;
    for d in &s.stats.disks {
        let free = d.total.saturating_sub(d.used);
        if d.total > 0 && (free * 100 / d.total < 8 || (d.name.starts_with('C') && go(free) < 15)) {
            full = true;
            p(if go(free) < 5 { Level::Danger } else { Level::Attention }, format!("Le disque {} est presque plein", d.name), format!("Il reste {} Go sur {}. Windows ralentit quand la place manque.", go(free), go(d.total)), Some(Fix::Menage));
        }
    }
    // Appareils et USB.
    for (name, code) in broken {
        p(Level::Attention, format!("{name} ne marche pas bien"), format!("Windows signale : {}.", crate::pilotes::problem_text(*code)), Some(Fix::Pilotes));
    }
    let usb = crate::usb::findings(&s.usb, r.at);
    for f in &usb {
        p(f.level, f.title.clone(), f.text.clone(), Some(Fix::Usb));
    }
    for x in &s.screens.list {
        if let Some(b) = x.better_rate() {
            p(Level::Attention, format!("{} tourne à {} Hz", x.name, x.hz), format!("Il sait faire {b} Hz : l'image serait plus fluide."), Some(Fix::Ecrans));
        }
    }
    // Logiciels et habitudes.
    match updates {
        Some(n) if n > 0 => p(Level::Attention, if n == 1 { "1 logiciel à mettre à jour".into() } else { format!("{n} logiciels à mettre à jour") }, "Les nouvelles versions corrigent des bugs et des failles.".into(), Some(Fix::Logiciels)),
        _ => {}
    }
    let auto = s.soft.startup.iter().flatten().filter(|x| x.on).count();
    if auto > 10 {
        p(Level::Attention, format!("{auto} programmes se lancent avec Windows"), "Désactive ceux dont tu n'as pas besoin tout de suite : le PC démarrera plus vite.".into(), Some(Fix::Logiciels));
    }
    if !conflicts.is_empty() {
        p(Level::Attention, "Deux logiciels commandent les mêmes appareils".into(), format!("{} tourne en même temps qu'OpenPeriph. Les lumières peuvent clignoter.", crate::conflits::names(conflicts)), Some(Fix::Menage));
    }
    let days = s.stats.uptime / 86_400;
    if days >= 10 {
        p(Level::Attention, format!("Le PC n'a pas redémarré depuis {days} jours"), "Un redémarrage termine les mises à jour et libère la mémoire.".into(), None);
    }
    let ram = s.stats.ram_used * 100 / s.stats.ram_total.max(1);
    if ram >= 90 {
        p(Level::Attention, format!("La mémoire est pleine à {ram} %"), "Ferme des programmes ou des onglets. Si c'est toujours le cas, ajoute de la mémoire.".into(), None);
    }
    r.points.sort_by_key(|p| std::cmp::Reverse(p.level));

    if !full && !s.stats.disks.is_empty() {
        r.good.push("Assez de place sur les disques".into());
    }
    if broken.is_empty() {
        r.good.push("Tous les appareils ont un pilote qui marche".into());
    }
    if usb.is_empty() && !s.usb.hubs.is_empty() {
        r.good.push("Rien à signaler en USB".into());
    }
    if updates == Some(0) {
        r.good.push("Logiciels à jour".into());
    }
    if ram < 90 && s.stats.ram_total > 0 {
        r.good.push("Assez de mémoire".into());
    }

    let mut part = |n: &str, v: String| {
        if !v.trim().is_empty() {
            r.parts.push((n.into(), v));
        }
    };
    part("Processeur", s.stats.cpu_name.clone());
    part("Carte mère", board_name(&s.board));
    part("Carte graphique", s.cards.first().map(card_name).or_else(|| s.stats.gpu.as_ref().map(|g| g.name.clone())).unwrap_or_default());
    part("Mémoire", if s.stats.ram_total > 0 { format!("{} Go", (s.stats.ram_total + (1 << 29)) >> 30) } else { String::new() });
    for d in &s.health.drives {
        part("Disque", format!("{} ({}, {} Go)", d.name, d.kind.name(), d.size / 1_000_000_000));
    }
    for x in &s.screens.list {
        part("Écran", format!("{} ({} × {}, {} Hz)", x.name, x.width, x.height, x.hz));
    }
    r
}

/// Constat général.
pub fn head(r: &Report) -> (Level, String) {
    let bad = r.points.iter().filter(|p| p.level == Level::Danger).count();
    match (bad, r.points.len()) {
        (_, 0) => (Level::Bon, "Ton PC va bien".into()),
        (0, 1) => (Level::Attention, "Ton PC va bien, avec 1 point à regarder".into()),
        (0, n) => (Level::Attention, format!("Ton PC va bien, avec {n} points à regarder")),
        (1, _) => (Level::Danger, "1 problème à régler".into()),
        (n, _) => (Level::Danger, format!("{n} problèmes à régler")),
    }
}

/// Relit tout, une partie après l'autre.
pub fn start(shared: Shared) {
    {
        let mut s = shared.lock();
        if s.review.busy.is_some() {
            return;
        }
        s.review.busy = Some("Plantages et disques…".into());
    }
    std::thread::spawn(move || {
        let say = |t: &str| shared.lock().review.busy = Some(t.into());
        let demo = shared.lock().demo;
        let wait = |ready: &dyn Fn(&State) -> bool, secs: u64| {
            let end = Instant::now() + Duration::from_secs(secs);
            while Instant::now() < end && !shared.flags.quit.load(std::sync::atomic::Ordering::Relaxed) && !ready(&shared.lock()) {
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        // Une lecture déjà en route finit d'abord.
        wait(&|s| !s.health.busy, 60);
        sante::read(&shared);
        say("Prises USB et écrans…");
        crate::usb::read(&shared);
        crate::ecran::post(crate::ecran::Cmd::Read);
        std::thread::sleep(Duration::from_millis(200));
        wait(&|s| !s.usb.busy && !s.screens.busy, 25);
        say("Appareils et pilotes…");
        let broken: Vec<(String, u32)> = if demo { vec![] } else { platform::devices().into_iter().filter(|d| !matches!(d.problem, 0 | 22 | 24 | 45)).map(|d| (if d.name.is_empty() { "Un appareil inconnu".into() } else { d.name }, d.problem)).collect() };
        crate::logiciels::read_startup(&shared);
        say("Logiciels. C'est la partie la plus longue…");
        crate::logiciels::search(shared.clone());
        wait(&|s| s.soft.busy.is_none() && s.soft.startup.is_some(), 90);
        let open = crate::conflits::found(&platform::processes());
        let mut s = shared.lock();
        let updates = s.soft.list.as_ref().map(Vec::len);
        let r = make(&s, &broken, updates, &open);
        s.note(format!("Bilan du PC : {}", head(&r).1));
        s.review = Review { busy: None, last: Some(r) };
    });
}

fn safe(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Rapport en une seule page web, lisible partout. Ni nom d'utilisateur, ni numéro de série.
pub fn html(r: &Report) -> String {
    let mark = |l: Level| match l {
        Level::Danger => ("#c8253a", "À régler"),
        Level::Attention => ("#a86400", "À regarder"),
        _ => ("#187a45", "Bon"),
    };
    let points: String = r.points.iter().map(|p| {
        let (c, w) = mark(p.level);
        format!("<li><b style=\"color:{c}\">{w}</b><h3>{}</h3><p>{}</p></li>", safe(&p.title), safe(&p.text))
    }).collect();
    let good: String = r.good.iter().map(|g| format!("<li>{}</li>", safe(g))).collect();
    let parts: String = r.parts.iter().map(|(a, b)| format!("<tr><th>{}</th><td>{}</td></tr>", safe(a), safe(b))).collect();
    let (_, h) = head(r);
    format!(
        "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Bilan du PC</title><style>body{{font:16px/1.5 'Segoe UI',system-ui,sans-serif;color:#15171d;max-width:46rem;margin:2.5rem auto;padding:0 1.2rem}}h1{{font-size:2rem;line-height:1.2;margin:0}}h2{{font-size:1.15rem;margin:2rem 0 .4rem}}h3{{font-size:1rem;margin:.1rem 0}}p{{margin:0}}.d{{color:#5b6070}}ul{{padding:0;list-style:none;margin:0}}.p li{{border-top:1px solid #d9dce4;padding:.8rem 0}}.g li{{padding:.15rem 0}}.g li::before{{content:'\\2713';color:#187a45;margin-right:.6rem}}th{{text-align:left;font-weight:400;color:#5b6070;padding:.2rem 1.5rem .2rem 0;vertical-align:top;white-space:nowrap}}</style><h1>{}</h1><p class=\"d\">Bilan fait {} par OpenPeriph {}</p>{}{}<h2>Le PC</h2><table>{parts}</table><p class=\"d\" style=\"margin-top:2rem\">Ce rapport vient des journaux de Windows et des relevés du matériel sur 30 jours. Il ne remplace pas une copie de tes fichiers.</p></html>",
        safe(&h),
        safe(&sante::when_text(r.at)),
        env!("CARGO_PKG_VERSION"),
        if points.is_empty() { String::new() } else { format!("<h2>Ce qu'il faut regarder</h2><ul class=\"p\">{points}</ul>") },
        if good.is_empty() { String::new() } else { format!("<h2>Ce qui va bien</h2><ul class=\"g\">{good}</ul>") },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Disk;

    #[test]
    fn noms_des_cartes() {
        let b = |a: &str, m: &str| board_name(&(a.into(), m.into()));
        assert_eq!(b("Gigabyte Technology Co., Ltd.", "X570 AORUS ELITE"), "Gigabyte X570 AORUS ELITE");
        assert_eq!(b("Micro-Star International Co., Ltd.", "B450 TOMAHAWK MAX (MS-7C02)"), "MSI B450 TOMAHAWK MAX (MS-7C02)");
        assert_eq!((b("x", "To be filled by O.E.M."), b("", "")), (String::new(), String::new()));
        let c = |sub| card_name(&crate::drivers::gpu::Card { name: "NVIDIA GeForce RTX 2070 SUPER".into(), dev: 0x1E84, sub });
        assert_eq!(c((0x1462, 0x373E)), "MSI GeForce RTX 2070 SUPER Gaming X");
        assert_eq!(c((0x3842, 1)), "EVGA GeForce RTX 2070 SUPER");
    }

    #[test]
    fn bilan_d_un_pc_sain_et_d_un_pc_malade() {
        let mut s = State::default();
        s.stats.ram_total = 32 << 30;
        s.stats.ram_used = 8 << 30;
        s.stats.disks = vec![Disk { name: "C:".into(), used: 200 << 30, total: 900 << 30 }];
        let r = make(&s, &[], Some(0), &[]);
        assert_eq!((head(&r).0, r.points.len()), (Level::Bon, 0));
        assert!(r.good.contains(&"Logiciels à jour".to_string()) && !html(&r).contains("Ce qu'il faut regarder"));
        s.stats.disks[0].used = 897 << 30;
        s.stats.uptime = 20 * 86_400;
        s.health.drives = vec![sante::Drive { name: "X<1>".into(), serial: "SECRET-SERIE".into(), pending: 3, read: true, ..Default::default() }];
        let r = make(&s, &[("Carte son".into(), 10)], Some(3), &[0]);
        assert_eq!(head(&r), (Level::Danger, "2 problèmes à régler".into()));
        assert_eq!(r.points.len(), 6, "{:?}", r.points);
        assert!(r.points.windows(2).all(|w| w[0].level >= w[1].level), "le plus grave en premier");
        let h = html(&r);
        assert!(h.contains("X&lt;1&gt;") && !h.contains("X<1>") && !h.contains("SECRET-SERIE"));
        // Microsoft n'a pas répondu : ni bon, ni mauvais.
        assert!(!make(&s, &[], None, &[]).good.contains(&"Logiciels à jour".to_string()));
    }
}
