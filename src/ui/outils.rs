//! Les outils du PC : logiciels, démarrage, routines, tests du matériel, jeux, télécommande et sauvegarde.

use super::*;
use crate::copie::{self, Backup};
use crate::jeux::{self, Gsi};
use crate::logiciels::{self, Startup, Upgrade};
use crate::pilotes::{self as hub, Back};
use crate::platform;
use crate::routines::{self, Routine, Then, When};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, Mutex};

/// Réponse d'une fenêtre de Windows ouverte à côté.
pub(super) enum Answer {
    Mood(Result<Option<(String, crate::effects::Lighting)>, String>),
    Saved(Result<Option<PathBuf>, String>),
    /// Fichier choisi, et la page qui l'attend.
    File(Option<PathBuf>, Page),
    Opened(Result<Option<Backup>, String>),
}

/// Test de la souris en cours.
pub(super) struct MouseTest {
    last: [Option<Instant>; 5],
    clicks: [u32; 5],
    ghosts: [u32; 5],
    notches: [u32; 2],
    /// Fréquence du moment et la plus haute, en messages par seconde.
    rate: Arc<Mutex<(u32, u32)>>,
    run: Arc<AtomicBool>,
}

impl Drop for MouseTest {
    fn drop(&mut self) {
        self.run.store(false, Relaxed);
    }
}

/// Un doigt ne refait pas un clic aussi vite : en dessous, c'est le bouton qui rebondit.
const GHOST: Duration = Duration::from_millis(65);
const BUTTONS: [(PointerButton, &str); 5] = [(PointerButton::Primary, "Gauche"), (PointerButton::Secondary, "Droit"), (PointerButton::Middle, "Molette"), (PointerButton::Extra1, "Précédent"), (PointerButton::Extra2, "Suivant")];

impl MouseTest {
    fn new() -> Self {
        let (rate, run) = (Arc::new(Mutex::new((0, 0))), Arc::new(AtomicBool::new(true)));
        let (r, on) = (rate.clone(), run.clone());
        std::thread::spawn(move || {
            let _ = platform::mouse_packets(&|| on.load(Relaxed), &mut |n| {
                let mut g = r.lock().unwrap();
                *g = (n * 10, g.1.max(n * 10));
            });
        });
        Self { last: [None; 5], clicks: [0; 5], ghosts: [0; 5], notches: [0; 2], rate, run }
    }
    fn press(&mut self, i: usize, now: Instant) {
        self.clicks[i] += 1;
        if self.last[i].is_some_and(|t| now.saturating_duration_since(t) < GHOST) {
            self.ghosts[i] += 1;
        }
        self.last[i] = Some(now);
    }
}

/// Fréquence de souris la plus proche parmi celles qui existent.
fn known_rate(n: u32) -> Option<u32> {
    (n >= 90).then(|| [125u32, 250, 500, 1000, 2000, 4000, 8000].into_iter().min_by_key(|r| ((n as f32 / *r as f32).ln().abs() * 1000.0) as u32).unwrap_or(125))
}

const SCREENS: [&str; 9] = ["Rouge", "Vert", "Bleu", "Blanc", "Noir", "Gris", "Dégradés", "Quadrillage", "Texte fin"];

impl App {
    /// Lance une tâche qui peut bloquer, sans figer la fenêtre.
    pub(super) fn aside(&mut self, job: impl FnOnce() -> Answer + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        self.aside = Some(rx);
    }

    /// Range la réponse d'une fenêtre ouverte à côté.
    pub(super) fn take_aside(&mut self, s: &mut State) {
        let Some(rx) = &self.aside else { return };
        let a = match rx.try_recv() {
            Ok(a) => a,
            Err(TryRecvError::Empty) => return,
            Err(_) => {
                self.aside = None;
                return;
            }
        };
        self.aside = None;
        match a {
            Answer::Mood(Ok(Some((name, l)))) => {
                s.cfg.colors_from = Default::default();
                self.wear(s, l.clone());
                self.surprise = Some((name, l));
                s.ripples.push(crate::state::Ripple { x: 0.5, y: 0.5, at: Instant::now() });
            }
            Answer::Saved(Ok(Some(f))) => self.say(format!("Enregistré : {}", f.display())),
            Answer::Opened(Ok(Some(b))) => self.restore = Some(b),
            Answer::File(Some(f), page) => self.receive(s, &f, page),
            Answer::Mood(Err(e)) | Answer::Saved(Err(e)) | Answer::Opened(Err(e)) => self.say(format!("Impossible : {e}")),
            _ => {}
        }
    }

    // -------------------------------------------------------- Couleurs d'une image
    pub(super) fn mood_from(&mut self, file: Option<PathBuf>) {
        self.aside(move || {
            let Some(f) = file.or_else(platform::pick_image) else { return Answer::Mood(Ok(None)) };
            let r = std::fs::read(&f).map_err(|e| e.to_string()).and_then(|b| crate::palette::read(&b).ok_or("cette image ne s'ouvre pas".to_string()));
            let name: String = f.file_stem().map_or("Mon image".into(), |n| n.to_string_lossy().chars().take(26).collect());
            Answer::Mood(r.map(|i| Some((name, crate::palette::mood(&crate::palette::of(&i))))))
        });
    }

    /// D'où viennent les couleurs : de l'ambiance, de la musique ou du fond d'écran.
    pub(super) fn color_source(&mut self, ui: &mut Ui, s: &mut State) {
        use crate::palette::From;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            ui.label(RichText::new("Couleurs").color(DIM));
            for (f, name, help) in [
                (From::Ambiance, "De l'ambiance", "Celles que tu as choisies"),
                (From::Chanson, "De la chanson", "Celles de la pochette du morceau en cours : Spotify, navigateur et autres lecteurs"),
                (From::FondEcran, "Du fond d'écran", "Celles de ton fond d'écran Windows, même en diaporama"),
            ] {
                if pill(ui, s.cfg.colors_from == f, name).on_hover_text(help).clicked() && s.cfg.colors_from != f {
                    s.cfg.colors_from = f;
                    s.palette = None;
                }
            }
            if s.cfg.colors_from != From::Ambiance {
                match &s.palette {
                    Some((_, c)) => {
                        for c in c {
                            let (r, _) = ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 9.0, c32(*c));
                        }
                        if let (From::Chanson, Some(p)) = (s.cfg.colors_from, &s.playing) {
                            dim(ui, &p.title);
                        }
                    }
                    None => {
                        dim(ui, if s.cfg.colors_from == From::Chanson { "Aucune pochette pour l'instant : les couleurs de l'ambiance restent." } else { "Fond d'écran sans image : les couleurs de l'ambiance restent." });
                    }
                }
            }
            if icon_button(ui, icons::IMAGE, "Depuis une image…").on_hover_text("Choisis une photo : ses couleurs deviennent une ambiance. Tu peux aussi la déposer ici.").clicked() {
                self.mood_from(None);
            }
        });
    }

    // ------------------------------------------------------------------ Logiciels
    pub(super) fn software(&mut self, ui: &mut Ui, s: &mut State) {
        if s.soft.startup.is_none() && !self.soft_read {
            self.soft_read = true;
            logiciels::read_startup(&self.shared);
        }
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 260.0);
                    let t = match &s.soft.list {
                        None => "Mets tous tes logiciels à jour".to_string(),
                        Some(l) if l.is_empty() => "Tous tes logiciels sont à jour".into(),
                        Some(l) if l.len() == 1 => "1 logiciel à mettre à jour".into(),
                        Some(l) => format!("{} logiciels à mettre à jour", l.len()),
                    };
                    ui.label(RichText::new(t).font(display(22.0)));
                    dim(ui, "Navigateurs, Discord, Steam, VLC… OpenPeriph passe par winget, l'outil officiel de Microsoft, qui télécharge chaque logiciel chez son éditeur.");
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(s.soft.busy.is_none(), |ui| {
                        if primary(ui, "Chercher les mises à jour").clicked() {
                            self.soft_off.clear();
                            self.soft_confirm = false;
                            self.later.push(Box::new(logiciels::search));
                        }
                    });
                });
            });
            if let Some(b) = s.soft.busy.clone() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&b);
                    if s.soft.list.is_some() && ui.button("Arrêter après celui-ci").clicked() {
                        s.soft.stop.store(true, Relaxed);
                    }
                });
            }
            if let Some(e) = &s.soft.error {
                ui.add(Label::new(RichText::new(e).color(WARN)).wrap());
            }
        });
        if let Some(list) = s.soft.list.clone().filter(|l| !l.is_empty()) {
            card(ui, |ui| self.upgrades(ui, s, &list));
        }
        card(ui, |ui| self.startup(ui, s));
    }

    fn upgrades(&mut self, ui: &mut Ui, s: &mut State, list: &[Upgrade]) {
        title(ui, "Nouvelles versions");
        let mut chosen = vec![];
        for u in list {
            ui.separator();
            let done = s.soft.done.iter().find(|d| d.0 == u.id).cloned();
            ui.horizontal(|ui| {
                let finished = done.as_ref().is_some_and(|d| d.1);
                let mut on = !finished && !self.soft_off.contains(&u.id);
                ui.add_enabled_ui(!finished && s.soft.busy.is_none(), |ui| {
                    if toggle(ui, &mut on, &u.name).changed() {
                        if on { self.soft_off.retain(|x| *x != u.id) } else { self.soft_off.push(u.id.clone()) }
                    }
                });
                if on {
                    chosen.push(u.clone());
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(&u.name).font(semi(15.0)));
                    match &done {
                        Some((_, ok, t)) => ui.label(RichText::new(t).color(if *ok { GOOD } else { WARN }).size(13.5)),
                        None => dim(ui, format!("{}  →  {}", u.have, u.new)),
                    };
                });
            });
        }
        ui.separator();
        let n = chosen.len();
        let what = if n == 1 { "1 logiciel".to_string() } else { format!("{n} logiciels") };
        ui.horizontal_wrapped(|ui| {
            if self.soft_confirm && n > 0 {
                ui.label(format!("Mettre à jour {what} ? Ferme-les d'abord. En continuant, tu acceptes leurs licences, et Windows peut demander ton accord pour certains."));
                if primary(ui, "Mettre à jour").clicked() {
                    self.soft_confirm = false;
                    self.later.push(Box::new(move |sh| logiciels::update(sh, chosen)));
                }
                if ui.button("Annuler").clicked() {
                    self.soft_confirm = false;
                }
            } else {
                ui.add_enabled_ui(n > 0 && s.soft.busy.is_none(), |ui| {
                    if primary(ui, &format!("Mettre à jour {what}")).clicked() {
                        self.soft_confirm = true;
                    }
                });
            }
        });
    }

    fn startup(&mut self, ui: &mut Ui, s: &mut State) {
        title(ui, "Au démarrage de Windows");
        let Some(list) = s.soft.startup.clone() else {
            dim(ui, "Lecture…");
            return;
        };
        let on = list.iter().filter(|x| x.on).count();
        let many = match on { 0 => "Aucun programme ne se lance".into(), 1 => "1 programme se lance".into(), n => format!("{n} programmes se lancent") };
        dim(ui, format!("{many} avec ta session. En désactiver un accélère le démarrage ; il s'ouvre toujours normalement quand tu en as besoin, et rien n'est effacé."));
        let mut change = None;
        for x in &list {
            ui.separator();
            let mut v = x.on;
            let exe = x.exe().rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
            let ours = !crate::conflits::found(&[exe.clone()]).is_empty();
            let mut help = if ours { "OpenPeriph fait déjà son travail pour tes périphériques. ".to_string() } else { String::new() };
            help += x.exe();
            if x.place.admin() {
                help += " (pour tout le PC : Windows demandera un administrateur)";
            }
            switch(ui, &mut v, x.name.trim_end_matches(".lnk"), &help);
            if v != x.on {
                change = Some((x.clone(), v));
            }
        }
        ui.separator();
        if ui.button("Applis du Microsoft Store").on_hover_text("Elles se règlent dans les Paramètres de Windows").clicked() {
            let _ = platform::launch("ms-settings:startupapps");
        }
        if let Some((x, v)) = change {
            self.set_startup(s, x, v);
        }
    }

    fn set_startup(&mut self, s: &mut State, x: Startup, on: bool) {
        // L'interrupteur bouge tout de suite ; la relecture corrige si Windows a refusé.
        if let Some(i) = s.soft.startup.iter_mut().flatten().find(|i| i.place == x.place && i.name == x.name) {
            i.on = on;
        }
        if s.demo {
            return;
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let r = if x.place.admin() {
                platform::run_as_admin_for(&format!("--au-demarrage {}", x.order(on)), 60_000).and_then(|c| if c == Some(0) { Ok(()) } else { Err("Windows a refusé".into()) })
            } else {
                platform::set_startup(x.place, &x.name, on)
            };
            if let Err(e) = r {
                shared.lock().note(format!("Démarrage : {} n'a pas changé ({e})", x.name));
            }
            logiciels::read_startup(&shared);
        });
    }

    // ------------------------------------------------------------------- Routines
    pub(super) fn routines(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Quand ceci arrive, fais cela. OpenPeriph s'en occupe, même fenêtre fermée.");
        let outputs: Vec<String> = self.media.view.lock().unwrap().endpoints.iter().filter(|e| !e.input).map(|e| e.name.clone()).collect();
        let (mut remove, mut test) = (None, None);
        for i in 0..s.cfg.routines.len() {
            card(ui, |ui| {
                let open = self.open_routine == Some(i);
                let r = &mut s.cfg.routines[i];
                let row = open_row(ui, |ui| {
                    toggle(ui, &mut r.on, &r.when.text());
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 290.0);
                        ui.label(RichText::new(r.when.text()).font(semi(15.5)));
                        let t: Vec<String> = r.then.iter().map(Then::text).collect();
                        dim(ui, if t.is_empty() { "Rien pour l'instant : ajoute une action.".into() } else { t.join(", puis ") });
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icons::TRASH_2, "").on_hover_text("Supprimer").clicked() {
                            remove = Some(i);
                        }
                        if ui.button(if open { "Fermer" } else { "Modifier" }).clicked() {
                            self.open_routine = if open { None } else { Some(i) };
                        }
                        if ui.button("Essayer").on_hover_text("Fait les actions tout de suite").clicked() {
                            test = Some(i);
                        }
                    });
                });
                if row.clicked() {
                    self.open_routine = if open { None } else { Some(i) };
                }
                if open {
                    ui.separator();
                    self.edit_routine(ui, s, i, &outputs);
                }
            });
        }
        if let Some(i) = test {
            let r = s.cfg.routines[i].clone();
            self.later.push(Box::new(move |sh| routines::run(&sh, &r)));
        }
        if let Some(i) = remove {
            s.cfg.routines.remove(i);
            self.open_routine = None;
            self.say_undo("Routine supprimée");
        }
        card(ui, |ui| {
            title(ui, "Ajouter une routine");
            let mood = |n: &str| crate::ambiances::ALL.iter().find(|a| a.name == n).map(|a| Then::Ambiance { nom: n.into(), lumiere: a.lighting() });
            let head = outputs.iter().find(|o| { let o = o.to_lowercase(); o.contains("casque") || o.contains("head") }).cloned().unwrap_or_default();
            let ideas: Vec<(&str, &str, Routine)> = vec![
                ("Discord sur le casque", "Le son passe sur le casque quand Discord s'ouvre", Routine { on: true, when: When::Ouvre { app: "discord.exe".into() }, then: vec![Then::Sortie { nom: head }, Then::Volume { niveau: 40 }] }),
                ("Soirée douce", "À 22 h, lumières chaudes et basses", Routine { on: true, when: When::Heure { heure: 22, minute: 0, jours: routines::ALL_DAYS }, then: mood("Lecture").into_iter().chain([Then::Luminosite { niveau: 30 }]).collect() }),
                ("Écran reposant", "À 20 h, l'écran baisse à 40 %", Routine { on: true, when: When::Heure { heure: 20, minute: 0, jours: routines::ALL_DAYS }, then: vec![Then::Ecran { niveau: 40 }] }),
                ("Bon matin", "À 7 h en semaine, tout se rallume", Routine { on: true, when: When::Heure { heure: 7, minute: 0, jours: 0x3E }, then: vec![Then::Lumieres { allumees: true }, Then::Luminosite { niveau: 100 }] }),
                ("Micro coupé en partant", "Le micro se coupe quand tu verrouilles Windows", Routine { on: true, when: When::Verrouille, then: vec![Then::Micro { coupe: true }] }),
            ];
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Partir de zéro").clicked() {
                    s.cfg.routines.push(Routine { on: true, when: When::Ouvre { app: s.foreground.clone().unwrap_or_default() }, then: vec![] });
                    self.open_routine = Some(s.cfg.routines.len() - 1);
                }
                for (name, help, r) in ideas {
                    if icon_button(ui, icons::PLUS, name).on_hover_text(help).clicked() {
                        s.cfg.routines.push(r);
                        self.open_routine = Some(s.cfg.routines.len() - 1);
                    }
                }
            });
        });
    }

    fn edit_routine(&mut self, ui: &mut Ui, s: &mut State, i: usize, outputs: &[String]) {
        let last = s.foreground.clone();
        let devices: Vec<(String, String)> = s.devices.iter().map(|d| (crate::drivers::base(&d.desc.key).to_string(), d.desc.name.clone())).chain(s.pending.iter().map(|p| (p.key.clone(), p.name.clone()))).collect();
        let profiles: Vec<String> = s.cfg.profiles.iter().map(|p| p.name.clone()).collect();
        let moods: Vec<(String, crate::effects::Lighting)> = s.cfg.effects.iter().map(|e| (e.effect_name.clone(), e.lighting.clone())).chain(crate::ambiances::ALL.iter().map(|a| (a.name.to_string(), a.lighting()))).collect();
        if !self.screens_read {
            self.screens_read = true;
            crate::ecran::post(crate::ecran::Cmd::Read);
        }
        let inputs: Vec<(String, u8)> = s.screens.list.iter().flat_map(|x| x.inputs.iter().map(|c| (x.name.clone(), *c))).collect();
        let r = &mut s.cfg.routines[i];
        ui.label(RichText::new("Quand").font(semi(14.5)));
        let first = devices.first().cloned().unwrap_or_default();
        let app = match &r.when { When::Ouvre { app } | When::Ferme { app } => app.clone(), _ => last.clone().unwrap_or_default() };
        let dev = match &r.when { When::Branche { appareil, nom } | When::Debranche { appareil, nom } => (appareil.clone(), nom.clone()), _ => first };
        let kinds: [(&str, When); 10] = [
            ("Un programme s'ouvre", When::Ouvre { app: app.clone() }),
            ("Un programme se ferme", When::Ferme { app }),
            ("À une heure précise", When::Heure { heure: 22, minute: 0, jours: routines::ALL_DAYS }),
            ("Un appareil est branché", When::Branche { appareil: dev.0.clone(), nom: dev.1.clone() }),
            ("Un appareil est débranché", When::Debranche { appareil: dev.0, nom: dev.1 }),
            ("Windows se verrouille", When::Verrouille),
            ("Windows se déverrouille", When::Deverrouille),
            ("Je m'absente", When::Absent { minutes: 10 }),
            ("Je reviens", When::Retour),
            ("OpenPeriph démarre", When::Demarre),
        ];
        ui.horizontal_wrapped(|ui| {
            for (name, w) in kinds {
                let on = std::mem::discriminant(&r.when) == std::mem::discriminant(&w);
                if pill(ui, on, name).clicked() && !on {
                    r.when = w;
                }
            }
        });
        ui.add_space(4.0);
        match &mut r.when {
            When::Ouvre { app } | When::Ferme { app } => {
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(app).hint_text("discord.exe").desired_width(240.0).margin(Margin::symmetric(12, 9)));
                    if let Some(l) = last.filter(|l| l != app) {
                        if icon_button(ui, icons::PLUS, &l).on_hover_text("Dernière application utilisée").clicked() {
                            *app = l;
                        }
                    }
                });
            }
            When::Heure { heure, minute, jours } => {
                ui.horizontal_wrapped(|ui| {
                    ui.add(DragValue::new(heure).range(0..=23).suffix(" h"));
                    ui.add(DragValue::new(minute).range(0..=59).suffix(" min"));
                    ui.add_space(8.0);
                    for (d, name) in [(1, "Lun"), (2, "Mar"), (3, "Mer"), (4, "Jeu"), (5, "Ven"), (6, "Sam"), (0, "Dim")] {
                        if pill(ui, *jours >> d & 1 == 1, name).clicked() {
                            *jours ^= 1 << d;
                        }
                    }
                });
            }
            When::Branche { appareil, nom } | When::Debranche { appareil, nom } => {
                ComboBox::from_id_salt(("appareil", i)).selected_text(if nom.is_empty() { "Choisir un appareil" } else { nom.as_str() }).width(300.0).show_ui(ui, |ui| {
                    for (k, n) in &devices {
                        if ui.selectable_label(k == appareil, n).clicked() {
                            (appareil.clone_from(k), nom.clone_from(n));
                        }
                    }
                });
            }
            When::Absent { minutes } => {
                ui.add(DragValue::new(minutes).range(1..=600).suffix(" min"));
            }
            _ => {}
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Alors").font(semi(14.5)));
        let mut out = None;
        for (n, t) in r.then.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if icon_button(ui, icons::X, "").on_hover_text("Retirer cette action").clicked() {
                    out = Some(n);
                }
                ui.label(format!("{}.", n + 1));
                let pick = |ui: &mut Ui, id: &str, now: &mut String, list: &mut dyn Iterator<Item = &String>, hint: &str| {
                    ComboBox::from_id_salt((id, i, n)).selected_text(if now.is_empty() { hint } else { now.as_str() }).width(320.0).show_ui(ui, |ui| {
                        for o in list {
                            ui.selectable_value(now, o.clone(), o);
                        }
                    });
                };
                match t {
                    Then::Profil { nom } => {
                        ui.label("Passer au profil");
                        pick(ui, "profil", nom, &mut profiles.iter(), "Choisir un profil");
                    }
                    Then::Ambiance { nom, lumiere } => {
                        ui.label("Mettre l'ambiance");
                        let was = nom.clone();
                        pick(ui, "ambiance", nom, &mut moods.iter().map(|m| &m.0), "Choisir une ambiance");
                        if *nom != was {
                            if let Some(m) = moods.iter().find(|m| m.0 == *nom) {
                                *lumiere = m.1.clone();
                            }
                        }
                    }
                    Then::Lumieres { allumees } => {
                        ui.label("Lumières");
                        for (v, name) in [(true, "Allumer"), (false, "Éteindre")] {
                            if pill(ui, *allumees == v, name).clicked() {
                                *allumees = v;
                            }
                        }
                    }
                    Then::Luminosite { niveau } => {
                        ui.label("Lumières à");
                        ui.add(Slider::new(niveau, 0..=100).suffix(" %"));
                    }
                    Then::Sortie { nom } => {
                        ui.label("Envoyer le son sur");
                        pick(ui, "sortie", nom, &mut outputs.iter(), "Choisir une sortie");
                    }
                    Then::Volume { niveau } => {
                        ui.label("Volume du PC à");
                        ui.add(Slider::new(niveau, 0..=100).suffix(" %"));
                    }
                    Then::Micro { coupe } => {
                        ui.label("Micro");
                        for (v, name) in [(true, "Couper"), (false, "Réactiver")] {
                            if pill(ui, *coupe == v, name).clicked() {
                                *coupe = v;
                            }
                        }
                    }
                    Then::Ouvrir { chemin } => {
                        ui.label("Ouvrir");
                        ui.add(TextEdit::singleline(chemin).hint_text("C:\\…\\programme.exe, un dossier ou une page web").desired_width(420.0).margin(Margin::symmetric(12, 9)));
                    }
                    Then::Minuteur { minutes } => {
                        ui.label("Démarrer un minuteur de");
                        ui.add(DragValue::new(minutes).range(1..=600).suffix(" min"));
                    }
                    Then::Ecran { niveau } => {
                        ui.label("Luminosité de l'écran à");
                        ui.add(Slider::new(niveau, 0..=100).suffix(" %"));
                    }
                    Then::Entree { ecran, entree } => {
                        ui.label("Mettre l'écran sur");
                        let now = if ecran.is_empty() { "Choisir une entrée".to_string() } else { format!("{ecran} : {}", crate::ecran::input_name(*entree)) };
                        ComboBox::from_id_salt(("entree", i, n)).selected_text(now).width(320.0).show_ui(ui, |ui| {
                            for (e, c) in &inputs {
                                if ui.selectable_label(e == ecran && c == entree, format!("{e} : {}", crate::ecran::input_name(*c))).clicked() {
                                    (*ecran, *entree) = (e.clone(), *c);
                                }
                            }
                        });
                        if inputs.is_empty() {
                            dim(ui, "Aucun écran n'a répondu : regarde la page Écrans.");
                        }
                    }
                }
            });
        }
        if let Some(n) = out {
            r.then.remove(n);
        }
        if r.then.len() < 12 {
            ui.horizontal_wrapped(|ui| {
                for (name, t) in [
                    ("Sortie audio", Then::Sortie { nom: String::new() }),
                    ("Volume", Then::Volume { niveau: 40 }),
                    ("Micro", Then::Micro { coupe: true }),
                    ("Profil", Then::Profil { nom: String::new() }),
                    ("Ambiance", Then::Ambiance { nom: String::new(), lumiere: Default::default() }),
                    ("Lumières", Then::Lumieres { allumees: true }),
                    ("Luminosité", Then::Luminosite { niveau: 50 }),
                    ("Ouvrir un programme", Then::Ouvrir { chemin: String::new() }),
                    ("Minuteur", Then::Minuteur { minutes: 25 }),
                    ("Écran", Then::Ecran { niveau: 40 }),
                    ("Entrée de l'écran", Then::Entree { ecran: String::new(), entree: 0 }),
                ] {
                    if icon_button(ui, icons::PLUS, name).clicked() {
                        r.then.push(t);
                    }
                }
            });
        }
    }

    // ----------------------------------------------------------- Tests du matériel
    pub(super) fn tests(&mut self, ui: &mut Ui, _s: &mut State) {
        page_header(ui, "Vérifie ton matériel avant d'acheter, de vendre ou de réparer.");
        card(ui, |ui| {
            title(ui, "Écran");
            dim(ui, "Neuf images plein écran pour trouver un pixel mort, une tache, une fuite de lumière ou un dégradé en escalier. Place d'abord cette fenêtre sur l'écran à tester.");
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Tester cet écran").clicked() {
                    self.screen_test = Some(0);
                    ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(true));
                }
                dim(ui, "Clic ou flèche droite : image suivante. Échap : terminer.");
            });
        });
        let t = self.mouse_test.get_or_insert_with(MouseTest::new);
        card(ui, |ui| {
            title(ui, "Souris");
            dim(ui, "Clique ici plusieurs fois avec chaque bouton, puis bouge la souris vite. Un « double clic fantôme » compte deux fois un seul appui : c'est le signe d'un bouton usé.");
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::click_and_drag());
            let p = ui.painter();
            p.rect(r, 14, Color32::from_white_alpha(10), Stroke::new(1.0, LINE), StrokeKind::Inside);
            let now = Instant::now();
            let (inside, events) = ui.input(|i| (i.pointer.latest_pos().is_some_and(|q| r.contains(q)), i.events.clone()));
            if inside {
                for e in events {
                    match e {
                        Event::PointerButton { button, pressed: true, .. } => {
                            if let Some(i) = BUTTONS.iter().position(|b| b.0 == button) {
                                t.press(i, now);
                            }
                        }
                        Event::MouseWheel { delta, .. } if delta.y != 0.0 => t.notches[(delta.y < 0.0) as usize] += 1,
                        _ => {}
                    }
                }
            }
            let w = r.width() / BUTTONS.len() as f32;
            for (i, (_, name)) in BUTTONS.iter().enumerate() {
                let c = Rect::from_min_size(r.min + vec2(w * i as f32, 0.0), vec2(w, r.height())).shrink(8.0);
                let hot = t.last[i].map_or(0.0, |x| 1.0 - (x.elapsed().as_secs_f32() / 0.25).min(1.0));
                let bad = t.ghosts[i] > 0;
                p.rect_filled(c, 10, blend(Color32::from_white_alpha(12), if bad { WARN } else { accent() }, hot * 0.7));
                p.text(c.center() - vec2(0.0, 32.0), Align2::CENTER_CENTER, name, semi(14.0), TEXT);
                p.text(c.center() + vec2(0.0, 2.0), Align2::CENTER_CENTER, t.clicks[i], display(28.0), TEXT);
                let (text, col) = match (t.clicks[i], t.ghosts[i]) {
                    (_, 1) => ("1 double clic fantôme".into(), WARN),
                    (_, g) if g > 1 => (format!("{g} doubles clics fantômes"), WARN),
                    (c, _) if c >= 10 => ("en bon état".into(), GOOD),
                    _ => ("clics".into(), DIM),
                };
                p.text(c.center() + vec2(0.0, 36.0), Align2::CENTER_CENTER, text, FontId::proportional(13.0), col);
            }
            ui.add_space(6.0);
            let (now, best) = *t.rate.lock().unwrap();
            ui.horizontal_wrapped(|ui| {
                ui.label("Fréquence réelle :");
                ui.label(RichText::new(known_rate(best).map_or("bouge la souris".into(), |r| format!("{r} Hz"))).font(semi(15.0)));
                dim(ui, format!("({now} messages par seconde en ce moment, {best} au plus haut)"));
                dim(ui, format!("Molette : {} vers le haut, {} vers le bas.", t.notches[0], t.notches[1]));
                if ui.button("Recommencer").clicked() {
                    (t.clicks, t.ghosts, t.last, t.notches) = ([0; 5], [0; 5], [None; 5], [0; 2]);
                    *t.rate.lock().unwrap() = (0, 0);
                }
            });
        });
        card(ui, |ui| {
            title(ui, "Autres tests");
            ui.horizontal_wrapped(|ui| {
                for (i, name, help, page) in [
                    (icons::KEYBOARD, "Clavier", "Touches muettes ou qui répètent", Page::Keys),
                    (icons::MIC, "Micro et son", "Niveau du micro et volumes", Page::Audio),
                    (icons::HEADPHONES, "Son 3D du casque", "Un bruit tourne autour de ta tête", Page::Headset),
                    (icons::CAMERA, "Webcam", "Image en direct", Page::Camera),
                ] {
                    if icon_button(ui, i, name).on_hover_text(help).clicked() {
                        self.page = page;
                    }
                }
            });
        });
    }

    /// Une image du test d'écran, sans rien d'autre dans la fenêtre.
    pub(super) fn screen_page(&mut self, ui: &mut Ui) {
        let Some(n) = self.screen_test else { return };
        let ctx = ui.ctx().clone();
        let r = ctx.content_rect();
        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("écran")));
        let solid = |c: Color32| p.rect_filled(r, 0, c);
        match n {
            0 => { solid(Color32::from_rgb(255, 0, 0)); }
            1 => { solid(Color32::from_rgb(0, 255, 0)); }
            2 => { solid(Color32::from_rgb(0, 0, 255)); }
            3 => { solid(Color32::WHITE); }
            4 => { solid(Color32::BLACK); }
            5 => { solid(Color32::from_gray(128)); }
            6 => {
                // Quatre bandes de 256 marches : une vraie dalle 8 bits les montre toutes.
                let mut m = Mesh::default();
                for (row, f) in [|v: u8| Color32::from_gray(v), |v| Color32::from_rgb(v, 0, 0), |v| Color32::from_rgb(0, v, 0), |v| Color32::from_rgb(0, 0, v)].iter().enumerate() {
                    for v in 0..=255u8 {
                        let (w, h) = (r.width() / 256.0, r.height() / 4.0);
                        m.add_colored_rect(Rect::from_min_size(r.min + vec2(v as f32 * w, row as f32 * h), vec2(w + 0.5, h)), f(v));
                    }
                }
                p.add(m);
            }
            7 => {
                solid(Color32::BLACK);
                let s = Stroke::new(1.0, Color32::WHITE);
                for i in 0..=16 {
                    p.vline(r.left() + r.width() * i as f32 / 16.0, r.y_range(), s);
                }
                for i in 0..=9 {
                    p.hline(r.x_range(), r.top() + r.height() * i as f32 / 9.0, s);
                }
                p.circle_stroke(r.center(), r.height() * 0.45, s);
            }
            _ => {
                solid(Color32::WHITE);
                p.rect_filled(Rect::from_min_max(r.center_top(), r.max), 0, Color32::BLACK);
                for (i, size) in [9.0f32, 11.0, 13.0, 16.0, 20.0, 28.0].into_iter().enumerate() {
                    let y = r.top() + r.height() * (0.18 + 0.12 * i as f32);
                    let t = "Voix ambiguë d'un cœur qui au zéphyr préfère les jattes de kiwis. 0123456789";
                    p.text(pos2(r.left() + r.width() * 0.25, y), Align2::CENTER_CENTER, t, FontId::proportional(size.min(r.width() / 60.0)), Color32::BLACK);
                    p.text(pos2(r.left() + r.width() * 0.75, y), Align2::CENTER_CENTER, t, FontId::proportional(size.min(r.width() / 60.0)), Color32::WHITE);
                }
            }
        }
        let (next, back, end, moved) = ctx.input(|i| (i.pointer.primary_clicked() || i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::Space), i.pointer.secondary_clicked() || i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::Escape), i.pointer.time_since_last_movement()));
        // Le nom disparaît dès que la souris s'arrête : il ne cache aucun pixel.
        if moved < 1.5 {
            let g = p.layout_no_wrap(format!("{} sur {}  {}   Clic : suivant   Échap : terminer", n + 1, SCREENS.len(), SCREENS[n]), semi(15.0), Color32::WHITE);
            let b = Rect::from_center_size(r.center_bottom() - vec2(0.0, 50.0), g.size() + vec2(32.0, 18.0));
            p.rect_filled(b, 12, Color32::from_black_alpha(200));
            p.rect_stroke(b, 12, Stroke::new(1.0, Color32::from_gray(120)), StrokeKind::Inside);
            p.galley(b.center() - g.size() / 2.0, g, Color32::WHITE);
        } else {
            ctx.set_cursor_icon(CursorIcon::None);
        }
        self.screen_test = if end || (next && n + 1 == SCREENS.len()) { None } else if next { Some(n + 1) } else if back { Some(n.saturating_sub(1)) } else { Some(n) };
        if self.screen_test.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    // ------------------------------------------------------------- Jeux en direct
    pub(super) fn games(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Ta vie et tes munitions sur les touches, quand le jeu sait les donner. OpenPeriph ne lit jamais la mémoire d'un jeu.");
        card(ui, |ui| {
            let help = if s.cfg.games.on { "Le jeu parle à OpenPeriph sur ce PC seulement. Rien ne passe par Internet." } else { "Pour Counter-Strike 2, Dota 2, League of Legends et les jeux compatibles SteelSeries GameSense. Le jeu parle à OpenPeriph sur ce PC seulement." };
            switch(ui, &mut s.cfg.games.on, "Jeux en direct", help);
            if !s.cfg.games.on {
                return;
            }
            switch(ui, &mut s.cfg.games.dim, "Baisser l'ambiance pendant la partie", "Les jauges se voient mieux.");
            switch(ui, &mut s.cfg.games.flashes, "Éclats", "Rouge quand tu es touché, doré quand tu marques.");
            ui.horizontal_wrapped(|ui| {
                if ui.button(if s.games_show { "Arrêter l'exemple" } else { "Voir un exemple" }).clicked() {
                    s.games_show = !s.games_show;
                    if s.games_show {
                        self.later.push(Box::new(|sh| {
                            std::thread::spawn(move || jeux::show(sh));
                        }));
                    }
                }
                dim(ui, "F1 à F12 : vie. Chiffres : munitions ou mana. Casque, souris et tapis : couleur de ta vie.");
            });
        });
        if !s.cfg.games.on {
            return;
        }
        let (port, token) = (s.games.port, s.cfg.games.token.clone());
        card(ui, |ui| {
            title(ui, "Tes jeux");
            if self.games_seen.as_ref().is_none_or(|g| g.0.elapsed() > Duration::from_secs(2)) {
                self.games_seen = Some((Instant::now(), Gsi::ALL.map(|g| g.folder().map(|d| port.is_some_and(|p| g.linked(&d, p, &token))))));
            }
            let seen = self.games_seen.as_ref().map(|g| g.1).unwrap_or_default();
            for (g, state) in Gsi::ALL.into_iter().zip(seen) {
                let heard = s.games.heard.contains_key(g.name());
                let help = match (state, heard) {
                    (None, _) => "Pas trouvé dans tes bibliothèques Steam.",
                    (Some(true), true) => "Branché : une partie a déjà parlé à OpenPeriph.",
                    (Some(true), false) if g == Gsi::Dota2 => "Prêt. Ajoute -gamestateintegration dans les options de lancement de Dota 2, sur Steam.",
                    (Some(true), false) => "Prêt. Redémarre le jeu s'il est ouvert.",
                    (Some(false), _) => "Ajoute un petit fichier de réglage dans le dossier du jeu, comme Valve le prévoit.",
                };
                setting(ui, g.name(), help, |ui| {
                    let Some(on) = state else {
                        ui.label("");
                        return;
                    };
                    if ui.button(if on { "Débrancher" } else { "Brancher" }).clicked() {
                        if let Err(e) = g.link(!on, port.unwrap_or(0), &token) {
                            self.toast = Some((format!("{} : {e}", g.name()), Instant::now()));
                        }
                        self.games_seen = None;
                    }
                });
            }
            setting(ui, "League of Legends", if s.games.heard.contains_key("League of Legends") { "Branché : une partie a déjà parlé à OpenPeriph." } else { "Rien à faire : reconnu tout seul pendant une partie." }, |ui| {
                ui.label("");
            });
            let help = match &s.games.sense {
                Some(Ok(())) => "Prêt : ils trouvent OpenPeriph à la place de SteelSeries GG.".to_string(),
                Some(Err(e)) => format!("En attente : {e}."),
                None => "Préparation…".into(),
            };
            setting(ui, "Jeux compatibles SteelSeries GameSense", &help, |ui| {
                ui.label("");
            });
            for n in s.games.heard.keys().filter(|n| !["Counter-Strike 2", "Dota 2", "League of Legends"].contains(&n.as_str())) {
                dim(ui, format!("{n} a déjà parlé à OpenPeriph."));
            }
        });
    }

    // --------------------------------------------------------------- Télécommande
    pub(super) fn remote(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Lumières, volume, musique, micro et profils depuis ton téléphone, sans rien installer dessus.");
        card(ui, |ui| {
            switch(ui, &mut s.cfg.remote.on, "Télécommande", "Éteinte, personne ne peut joindre OpenPeriph. La première fois, Windows demande d'autoriser OpenPeriph : coche « Réseaux privés ».");
        });
        if !s.cfg.remote.on {
            return;
        }
        let Some(url) = s.remote.url(&s.cfg.remote.key) else {
            card(ui, |ui| {
                ui.label("Ce PC n'est relié à aucun réseau privé. Connecte-le au Wi-Fi ou au câble de la maison.");
            });
            return;
        };
        card(ui, |ui| {
            ui.horizontal_top(|ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(230.0), Sense::hover());
                resp.widget_info(|| WidgetInfo::labeled(Role::Image, true, "QR code de la télécommande"));
                ui.painter().rect_filled(r, 14, Color32::WHITE);
                if let Some((w, m)) = crate::telecommande::qr(&url) {
                    let inner = r.shrink(22.0);
                    let k = inner.width() / w as f32;
                    let mut mesh = Mesh::default();
                    for i in m.iter().enumerate().filter(|x| *x.1).map(|x| x.0) {
                        mesh.add_colored_rect(Rect::from_min_size(inner.min + vec2((i % w) as f32, (i / w) as f32) * k, Vec2::splat(k + 0.3)), Color32::BLACK);
                    }
                    ui.painter().add(mesh);
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    title(ui, "Scanne ce code avec ton téléphone");
                    ui.label("Il doit être sur le même réseau Wi-Fi que ce PC. Une fois la page ouverte, « Ajouter à l'écran d'accueil » en fait une appli.");
                    ui.add_space(4.0);
                    dim(ui, format!("Adresse : {}", url.split('#').next().unwrap_or("")));
                    match s.remote.seen {
                        Some(t) if t.elapsed().as_secs() < 10 => ui.label(RichText::new("Un téléphone est connecté.").color(GOOD)),
                        Some(_) => dim(ui, "Un téléphone s'est déjà connecté."),
                        None => dim(ui, "Aucun téléphone pour l'instant."),
                    };
                    ui.add_space(4.0);
                    if ui.button("Changer la clé").on_hover_text("Déconnecte tous les téléphones déjà associés").clicked() {
                        s.cfg.remote.key = jeux::token();
                    }
                });
            });
            ui.add_space(6.0);
            dim(ui, "Le code contient une clé : ne le montre qu'aux gens de confiance. La liaison n'est pas chiffrée, donc réserve-la à ton Wi-Fi, pas à celui d'un café ou de l'école.");
        });
    }

    // ----------------------------------------------------------------- Sauvegarde
    pub(super) fn backup_card(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            title(ui, "Sauvegarde complète");
            if let Some(b) = self.restore.clone() {
                ui.label(format!("Cette sauvegarde vient {} (OpenPeriph {}). Elle contient : {}.", if b.same_pc { "de ce PC" } else { "d'un autre PC" }, b.version, b.summary()));
                dim(ui, "Tes réglages actuels seront remplacés. OpenPeriph en garde une copie avant, pour pouvoir revenir.");
                if !b.same_pc {
                    dim(ui, "Chaque appareil repassera par son essai de six secondes sur ce PC.");
                }
                let l = b.launches();
                if !l.is_empty() {
                    ui.add(Label::new(RichText::new(format!("Elle peut ouvrir ces programmes : {}. Continue seulement si tu les reconnais.", l.join(", "))).color(WARN)).wrap());
                }
                ui.horizontal(|ui| {
                    if primary(ui, "Reprendre cette sauvegarde").clicked() {
                        match b.apply(&s.cfg) {
                            Ok(c) => {
                                s.cfg = c;
                                s.auto_profile = None;
                                if let Some(i) = b.screen() {
                                    s.oled_image = Some(i);
                                }
                                s.want_rescan = true;
                                self.say("Sauvegarde reprise");
                            }
                            Err(e) => self.say(format!("Rien n'a changé : {e}")),
                        }
                        self.restore = None;
                    }
                    if ui.button("Annuler").clicked() {
                        self.restore = None;
                    }
                });
                return;
            }
            dim(ui, "Profils, ambiances, routines, macros, photos et pilotes ajoutés : tout dans un seul fichier, à reprendre sur ce PC ou sur un autre.");
            if s.cfg.connected.iter().any(|c| !c.key.is_empty()) {
                dim(ui, "Il contient aussi la clé de tes lampes Philips Hue : garde-le pour toi.");
            }
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Tout sauvegarder").clicked() {
                    let cfg = s.cfg.clone();
                    self.aside(move || Answer::Saved(match platform::save_as(&copie::name()) {
                        None => Ok(None),
                        Some(f) => copie::save(&cfg).and_then(|b| std::fs::write(&f, b).map_err(|e| e.to_string())).map(|_| Some(f)),
                    }));
                }
                if ui.button("Reprendre une sauvegarde").clicked() {
                    self.open_backup(None);
                }
                if let Some(f) = copie::previous() {
                    if ui.button("Revenir à avant la dernière reprise").clicked() {
                        self.open_backup(Some(f));
                    }
                }
            });
        });
    }

    pub(super) fn open_backup(&mut self, file: Option<PathBuf>) {
        self.aside(move || {
            let Some(f) = file.or_else(platform::pick_backup) else { return Answer::Opened(Ok(None)) };
            Answer::Opened(std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| copie::open(&b)).map(Some))
        });
    }

    // ------------------------------------------------------ Retour des anciens pilotes
    pub(super) fn old_drivers(&mut self, ui: &mut Ui, s: &mut State) {
        if s.hub.copies.is_empty() {
            return;
        }
        card(ui, |ui| {
            title(ui, "Revenir à un ancien pilote");
            dim(ui, "Un souci depuis une installation ? OpenPeriph a gardé les pilotes remplacés par ses trois dernières.");
            for c in s.hub.copies.clone() {
                for (i, r) in c.list.iter().enumerate() {
                    ui.separator();
                    let b = Back::Kept(c.stamp, i);
                    let help = format!("{} {}, remplacé par {}", r.provider, r.version, r.new);
                    self.back_line(ui, s, &r.name, &help, b);
                }
            }
        });
    }

    /// Bouton de retour, avec sa confirmation.
    pub(super) fn back_line(&mut self, ui: &mut Ui, s: &mut State, name: &str, help: &str, b: Back) {
        if self.drv_back.as_ref() == Some(&b) {
            ui.label(format!("Remettre l'ancien pilote de {name} ? Windows demandera l'accord d'un administrateur. L'écran ou le réseau peuvent couper quelques secondes."));
            ui.horizontal(|ui| {
                if primary(ui, "Remettre").clicked() {
                    self.drv_back = None;
                    self.go_back(s, b);
                }
                if ui.button("Annuler").clicked() {
                    self.drv_back = None;
                }
            });
            return;
        }
        setting(ui, name, help, |ui| {
            ui.add_enabled_ui(s.hub.busy.is_none(), |ui| {
                if ui.button("Remettre l'ancien").clicked() {
                    self.drv_back = Some(b);
                }
            });
        });
    }

    /// Pour un appareil dont OpenPeriph n'a pas gardé l'ancien pilote : Windows l'a peut-être.
    pub(super) fn back_by_windows(&mut self, ui: &mut Ui, s: &mut State, name: &str, inst: &str) {
        self.back_line(ui, s, name, "Windows remet le pilote qu'il avait avant, s'il l'a gardé.", Back::Windows(inst.into()));
    }

    fn go_back(&mut self, s: &mut State, b: Back) {
        s.hub.busy = Some("Windows remet l'ancien pilote. N'éteins pas le PC…".into());
        s.hub.message = None;
        let (shared, ctx, demo) = (self.shared.clone(), self.ctx.clone(), s.demo);
        std::thread::spawn(move || {
            let r = if demo {
                std::thread::sleep(Duration::from_millis(900));
                Ok(Some(hub::DONE))
            } else {
                platform::run_as_admin_for(&format!("--retour {}", b.text()), 20 * 60_000)
            };
            let fresh = (!demo).then(|| hub::tidy(platform::devices()));
            let mut s = shared.lock();
            s.hub.busy = None;
            let (ok, again, text) = match r {
                Ok(Some(c)) => hub::back_outcome(c),
                Ok(None) => (false, false, "C'est plus long que prévu. Attends un peu, puis relance OpenPeriph.".into()),
                Err(e) => (false, false, format!("Rien n'a changé : {e}.")),
            };
            s.note(format!("Pilotes : {text}"));
            s.hub.message = Some((ok, text));
            s.hub.restart |= again;
            if let Some(v) = fresh {
                s.hub.devices = v;
            }
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_doigt_ne_double_pas_si_vite() {
        let mut t = MouseTest::new();
        let a = Instant::now();
        for ms in [0, 200, 230, 330, 700] {
            t.press(0, a + Duration::from_millis(ms));
        }
        t.press(1, a + Duration::from_millis(210));
        assert_eq!((t.clicks[0], t.ghosts[0], t.ghosts[1]), (5, 1, 0));
    }

    #[test]
    fn frequences() {
        assert_eq!([0, 118, 260, 470, 990, 1010, 7600].map(known_rate), [None, Some(125), Some(250), Some(500), Some(1000), Some(1000), Some(8000)]);
    }
}
