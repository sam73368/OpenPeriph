//! Banc d'essai de l'interface, sans fenêtre : chaque page dans plusieurs tailles, puis des clics au hasard.
//! Il cherche les plantages, les textes coupés ou superposés et les identifiants en double.

use super::*;
use crate::config::Config;
use std::collections::BTreeMap;
use std::sync::Arc;

struct Bench {
    ctx: egui::Context,
    app: App,
    shared: Shared,
    frame: eframe::Frame,
    size: Vec2,
    t: f64,
    demo: bool,
    quit: Arc<std::sync::atomic::AtomicBool>,
}

fn view(desc: crate::device::DeviceDesc) -> crate::state::DevView {
    let frame = vec![Rgb::new(90, 60, 255); desc.leds.len()];
    crate::state::DevView { desc, frame, error: None, onboard: None, busy: false, write_ms: 0.0, health: None, trace: None, dark: false }
}

struct Seen {
    text: String,
    rect: Rect,
    clip: Rect,
    size: f32,
}

fn collect(s: &Shape, clip: Rect, out: &mut Vec<Seen>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, out)),
        Shape::Text(t) if t.angle == 0.0 && t.opacity_factor > 0.05 && !t.galley.text().trim().is_empty() => {
            let r = t.galley.mesh_bounds.translate(t.pos.to_vec2());
            // Les icônes n'ont pas de texte à lire.
            let icon = t.galley.job.sections.iter().all(|s| matches!(&s.format.font_id.family, FontFamily::Name(n) if &**n == "icons"));
            if !icon && r.is_positive() && r.intersect(clip).is_positive() {
                out.push(Seen { text: t.galley.text().into(), rect: r, clip, size: t.galley.job.sections.first().map_or(14.0, |s| s.format.font_id.size) });
            }
        }
        _ => {}
    }
}

impl Bench {
    fn new(size: Vec2, demo: bool) -> Self {
        let ctx = egui::Context::default();
        let shared = Shared::new(Config::default());
        {
            let mut s = shared.lock();
            s.demo = demo;
            s.cfg.settings.idle_minutes = 0;
            if demo {
                s.devices = crate::drivers::demo().iter().map(|d| view(d.desc().clone())).collect();
            }
        }
        let media = MediaHandle::start(&shared.lock().cfg.clone(), shared.clone());
        let quit = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let q = quit.clone();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let app = App::new(&cc, shared.clone(), media, Box::new(move || q.store(true, std::sync::atomic::Ordering::Relaxed)));
        let mut b = Self { ctx, app, shared, frame: eframe::Frame::_new_kittest(), size, t: 0.0, demo, quit };
        b.step(vec![]);
        b.step(vec![]);
        b
    }

    fn step(&mut self, events: Vec<Event>) -> Vec<Seen> {
        self.t += 0.05;
        // Le banc ne quitte jamais la démo : hors d'elle, un clic pourrait agir pour vrai.
        self.shared.lock().demo = self.demo;
        let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.t), predicted_dt: 0.05, events, focused: true, ..Default::default() };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let ctx = self.ctx.clone();
        let mut out = self.ctx.run_ui(raw, |ui| {
            eframe::App::logic(app, &ctx, frame);
            eframe::App::ui(app, ui, frame);
        });
        out.textures_delta.clear();
        let mut v = vec![];
        for c in &out.shapes {
            collect(&c.shape, c.clip_rect, &mut v);
        }
        v
    }

    fn settle(&mut self, n: usize) -> Vec<Seen> {
        let mut v = vec![];
        for _ in 0..n {
            v = self.step(vec![]);
        }
        v
    }

    fn click(&mut self, p: Pos2) {
        let b = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.step(vec![Event::PointerMoved(p)]);
        self.step(vec![b(true)]);
        self.step(vec![b(false)]);
    }

    /// Tout ce qui se clique, dans la partie visible.
    fn targets(&self) -> Vec<(Rect, Sense)> {
        let screen = Rect::from_min_size(Pos2::ZERO, self.size);
        self.ctx.viewport(|v| {
            let w = &v.prev_pass.widgets;
            let top = w.layers().any(|(l, _)| l.order >= Order::Foreground);
            w.layers()
                .filter(|(l, _)| !top || l.order >= Order::Foreground)
                .flat_map(|(_, r)| r.iter())
                .filter(|r| r.enabled && r.sense.interactive())
                .map(|r| (r.interact_rect.intersect(screen), r.sense))
                .filter(|r| r.0.width() > 2.0 && r.0.height() > 2.0)
                .collect()
        })
    }
}

/// Défauts visibles d'une image.
fn faults(v: &[Seen], screen: Rect, home: bool) -> Vec<String> {
    let mut out = vec![];
    let cut = |t: &str| t.chars().take(60).collect::<String>().replace('\n', " ");
    for s in v {
        if s.text.contains(" ID ") && (s.text.starts_with("First use") || s.text.starts_with("Double use")) {
            out.push(format!("identifiant en double : {}", cut(&s.text)));
        }
        // La bande des ambiances de l'accueil défile : la dernière tuile dépasse toujours.
        if home && s.rect.top() > screen.bottom() - 110.0 {
            continue;
        }
        if s.rect.left() < s.clip.left() - 1.5 || s.rect.right() > s.clip.right() + 1.5 || s.rect.right() > screen.right() + 1.5 {
            out.push(format!("coupé : « {} » {:.0}..{:.0} dans {:.0}..{:.0}", cut(&s.text), s.rect.left(), s.rect.right(), s.clip.left(), s.clip.right().min(screen.right())));
        }
    }
    for (i, a) in v.iter().enumerate() {
        for b in &v[..i] {
            // Les légendes des touches et l'écran du clavier font partie du dessin.
            if a.size < 11.0 || b.size < 11.0 {
                continue;
            }
            let (ra, rb) = (a.rect.intersect(a.clip), b.rect.intersect(b.clip));
            let x = ra.intersect(rb);
            if x.width() > 2.0 && x.height() > 3.0 && x.area() > 0.12 * ra.area().min(rb.area()) {
                out.push(format!("superposé : « {} » et « {} »", cut(&b.text), cut(&a.text)));
            }
        }
    }
    out
}

fn show(b: &mut Bench, p: Page) {
    b.app.compose = false;
    b.app.go(p);
}

/// Une page très haute montre tout son contenu d'un coup, sans défiler.
fn tour(demo: bool, sizes: &[f32], fill: impl Fn(&mut Bench)) -> BTreeMap<String, Vec<String>> {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for &w in sizes {
        for rail in [false, true] {
            let mut b = Bench::new(vec2(w, 5000.0), demo);
            b.shared.lock().cfg.settings.rail = rail;
            fill(&mut b);
            for p in ALL_PAGES {
                // Les étiquettes du bureau dépendent du dessin : une fenêtre normale.
                b.size.y = if p == Page::Home { 800.0 } else { 5000.0 };
                show(&mut b, p);
                b.settle(4);
                std::thread::sleep(Duration::from_millis(15));
                let v = b.settle(8);
                assert!(!v.is_empty(), "{p:?} vide");
                for f in faults(&v, Rect::from_min_size(Pos2::ZERO, b.size), p == Page::Home) {
                    all.entry(format!("{p:?} {f}")).or_default().push(format!("{w}{}", if rail { "r" } else { "" }));
                }
            }
        }
    }
    all
}

fn report(name: &str, all: &BTreeMap<String, Vec<String>>) {
    println!("==== {name} : {} défaut(s)", all.len());
    for (k, v) in all {
        println!("{k}   [{}]", v.join(" "));
    }
}

/// Des données partout, avec des noms longs.
fn full(b: &mut Bench) {
    use crate::config::Profile;
    crate::sante::read(&b.shared);
    crate::usb::read(&b.shared);
    let long = "Mégamix du samedi soir à WWW";
    let mut s = b.shared.lock();
    for n in ["Travail", long, "Jeu du soir avec les amis"] {
        let p = Profile { name: n.into(), ..s.cfg.profiles[0].clone() };
        s.cfg.profiles.push(p);
    }
    s.cfg.active = 2;
    let l = s.cfg.profiles[0].lighting.clone();
    s.cfg.effects.push(crate::config::SavedEffect { effect_name: long.into(), lighting: l });
    s.devices[1].desc.name = "Logitech G502 X PLUS LIGHTSPEED Wireless Gaming Mouse".into();
    // Une manette en direct, trois jeux et des effets gardés.
    let pad = crate::manette::pilote::simulated(0x0CE6);
    s.devices.push(view(pad.desc().clone()));
    Box::leak(Box::new(pad));
    use crate::manette::{gachettes, jeux, virtuel, Garde, Reglages};
    s.cfg.pad.virtuelle = virtuel::Mode::Auto;
    s.cfg.pad.gauche = gachettes::PRETS[5].1;
    s.cfg.pad.droite = gachettes::Effet::capture(gachettes::PRETS[2].1.encode()).unwrap();
    s.cfg.pad_effets = vec![Garde { nom: "Mitraillette du samedi".into(), effet: s.cfg.pad.droite }, Garde { nom: "Arc".into(), effet: gachettes::PRETS[4].1 }];
    let j = |exe: &str, nom: &str, own: bool| jeux::Jeu { exe: exe.into(), nom: nom.into(), reglages: own.then(|| Box::new(Reglages::default())), fiche: own.then(|| jeux::Fiche { page: nom.into(), dualsense: true, gachettes: true, vibrations: true, ..Default::default() }), ..Default::default() };
    s.cfg.pad_jeux = vec![j("cyberpunk2077.exe", "Cyberpunk 2077", true), j("g.exe", "Marvel's Guardians of the Galaxy, édition de luxe", true), j("hk.exe", "Hollow Knight", false)];
    s.pad_jeu = Some("g.exe".into());
    s.pad_portee = s.pad_jeu.clone();
    s.devices[2].error = Some("L'appareil ne répond plus depuis dix secondes. Débranche-le, rebranche-le, puis cherche à nouveau.".into());
}

#[test]
#[ignore]
fn ui_tour() {
    let sizes = [960.0, 1084.0, 1200.0, 1920.0];
    report("sans appareil", &tour(false, &sizes, |_| {}));
    report("démo", &tour(true, &sizes, |_| {}));
    report("rempli", &tour(true, &sizes, full));
}

/// Version courte, à chaque compilation : aucun texte coupé ni superposé, menu entier ou réduit.
#[test]
fn aucun_texte_coupe() {
    let all = tour(true, &[1084.0], full);
    report("aucun_texte_coupe", &all);
    assert!(all.is_empty());
}

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

#[test]
#[ignore]
fn ui_singe() {
    let n = |k: &str, or: u64| std::env::var(k).ok().and_then(|x| x.parse().ok()).unwrap_or(or);
    let all = monkey(n("GRAINE", 1), n("ESSAIS", 12), n("PAS", 400) as usize);
    report("singe", &all);
    assert!(all.is_empty());
}

#[test]
fn clics_au_hasard() {
    let all = monkey(7, 2, 150);
    report("clics_au_hasard", &all);
    assert!(all.is_empty());
}

/// Clique, tape, défile et change de taille au hasard. Un plantage arrête tout : la graine le rejoue.
fn monkey(from: u64, runs: u64, steps: usize) -> BTreeMap<String, Vec<String>> {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for seed in from..from + runs {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut b = Bench::new(vec2([960.0, 1200.0, 1500.0][r.n(3)], [620.0, 800.0, 1000.0][r.n(3)]), true);
        let e = crate::engine::Engine::start(b.shared.clone());
        if seed % 2 == 0 {
            std::thread::sleep(Duration::from_millis(600));
            full(&mut b);
        }
        let mut e = e;
        for k in 0..steps {
            let page = b.app.page;
            // Mémoire du dernier geste, pour retrouver un plantage.
            let _ = std::fs::write(std::env::temp_dir().join("banc-dernier.txt"), format!("graine {seed} pas {k} page {page:?}"));
            match r.n(20) {
                0 => show(&mut b, ALL_PAGES[r.n(ALL_PAGES.len())]),
                1 => {
                    let k = [Key::Escape, Key::Tab, Key::Enter, Key::ArrowDown, Key::Space, Key::K, Key::Z, Key::Y, Key::ArrowLeft, Key::Delete][r.n(10)];
                    let m = [Modifiers::NONE, Modifiers::COMMAND, Modifiers::ALT][r.n(3)];
                    b.step(vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }]);
                    b.step(vec![Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m }]);
                }
                2 => {
                    b.step(vec![Event::Text(["a", "é", "12", "disque", " ", "😀", "192.168.1.20", "#ff0000"][r.n(8)].into())]);
                }
                3 => {
                    let d = vec2(0.0, [-900.0, 400.0, -300.0][r.n(3)]);
                    b.step(vec![Event::PointerMoved(pos2(b.size.x * 0.6, b.size.y * 0.5))]);
                    b.step(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: d, phase: TouchPhase::Move, source: MouseWheelSource::Wheel, modifiers: Modifiers::NONE }]);
                }
                4 => {
                    b.size = vec2([960.0, 1079.0, 1081.0, 1200.0, 1700.0][r.n(5)], [620.0, 800.0][r.n(2)]);
                }
                _ => {
                    let t = b.targets();
                    if t.is_empty() {
                        continue;
                    }
                    let (q, sense) = t[r.n(t.len())];
                    let p = q.lerp_inside(vec2(0.1 + 0.8 * r.n(100) as f32 / 100.0, 0.5));
                    if sense.senses_drag() && r.n(2) == 0 {
                        let b1 = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
                        let to = p + vec2(r.n(200) as f32 - 100.0, r.n(60) as f32 - 30.0);
                        b.step(vec![Event::PointerMoved(p)]);
                        b.step(vec![b1(p, true)]);
                        b.step(vec![Event::PointerMoved(to)]);
                        b.step(vec![b1(to, false)]);
                    } else {
                        b.click(p);
                    }
                }
            }
            // La souris s'écarte : une bulle d'aide cache normalement ce qui est dessous.
            b.step(vec![Event::PointerGone]);
            let v = b.settle(14);
            // Un menu ou la recherche couvre la page : rien à juger dessous.
            let over = b.app.search.is_some() || b.app.toast.is_some() || b.app.screen_test.is_some() || egui::Popup::is_any_open(&b.ctx);
            if !over {
                let page = b.app.page;
                for f in faults(&v, Rect::from_min_size(Pos2::ZERO, b.size), page == Page::Home) {
                    let l = all.entry(format!("{page:?} {f}")).or_default();
                    if l.len() < 4 {
                        l.push(format!("{seed}:{k}:{}", b.size.x));
                    }
                }
            }
            // Revenir en arrière change toujours d'endroit, et y revenir aussi.
            if k % 25 == 0 && !b.app.past.is_empty() && b.app.search.is_none() && b.app.screen_test.is_none() {
                let was = format!("{:?}", b.app.spot());
                b.app.travel(true);
                b.settle(2);
                let there = format!("{:?}", b.app.spot());
                b.app.travel(false);
                b.settle(2);
                let back = format!("{:?}", b.app.spot());
                if was == there || was != back {
                    all.entry(format!("retour : {was} → {there} → {back}")).or_default().push(format!("{seed}:{k}"));
                }
            }
            if b.quit.swap(false, std::sync::atomic::Ordering::Relaxed) {
                all.entry(format!("quitte depuis {page:?}")).or_default().push(format!("{seed}:{k}"));
            }
        }
        e.stop();
    }
    all
}

/// Quels claviers se règlent sur leur photo, et lesquels gardent leur dessin.
#[test]
fn claviers_en_photo() {
    let pack = crate::modeles::Pack::best().unwrap();
    let (mut yes, mut no) = (0, vec![]);
    for d in crate::drivers::showcase() {
        let crate::device::Layout::Keys(b) = d.layout else { continue };
        if let Some(i) = pack.find(&d.name) {
            if pack.photos[i].clear((b.w, b.h)) { yes += 1 } else { no.push(d.name.clone()) }
        }
    }
    println!("{yes} en photo, {} dessinés : {}", no.len(), no.join(", "));
    assert!(yes > 150, "{yes}");
}
