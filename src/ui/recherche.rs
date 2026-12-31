//! Recherche (Ctrl + K) et retour en arrière (Ctrl + Z).

use super::barre::{DEVICE, GEAR, TABS};
use super::*;
use crate::alerts::{Alert, Timer, When};
use crate::ambiances;
use crate::config::{Config, HotAction};

#[derive(Default)]
pub struct Search {
    text: String,
    row: usize,
    opened: bool,
}

#[derive(Clone)]
enum Do {
    Go(Page),
    Device(String),
    Mood(usize),
    Mine(usize),
    Profile(usize),
    Act(HotAction),
    Surprise,
    Compose,
    Timer(u32),
    Light(f32),
    Dpi(u16),
    Undo,
}

struct Item {
    icon: &'static str,
    name: String,
    group: &'static str,
    words: String,
    run: Do,
}

/// Minuscules sans accents : « éclairage » se trouve en tapant « ecl ».
fn fold(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Note d'un résultat : `None` s'il manque un mot. Plus c'est petit, mieux c'est.
fn score(q: &str, name: &str, words: &str) -> Option<usize> {
    let (name, all) = (fold(name), fold(&format!("{name} {words}")));
    let mut total = 0;
    for w in fold(q).split_whitespace() {
        total += match (name.starts_with(w), name.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w)), all.contains(w)) {
            (true, ..) => 0,
            (_, true, _) => 1,
            (_, _, true) => 3,
            _ => return None,
        };
    }
    Some(total)
}

/// Commandes avec un nombre : « minuteur 10 », « luminosité 40 », « dpi 1600 ».
fn numbered(q: &str) -> Option<(String, Do)> {
    let q = fold(q);
    let n: u32 = q.split(|c: char| !c.is_ascii_digit()).find(|x| !x.is_empty())?.parse().ok()?;
    let word = q.split(|c: char| !c.is_alphabetic()).find(|x| !x.is_empty())?;
    let is = |k: &str| word.len() >= 3 && k.starts_with(word);
    if is("minuteur") || is("minutes") {
        let n = n.clamp(1, 600);
        Some((format!("Démarrer un minuteur de {n} min"), Do::Timer(n)))
    } else if is("luminosite") {
        let n = n.min(100);
        Some((format!("Luminosité à {n} %"), Do::Light(n as f32 / 100.0)))
    } else if is("dpi") || is("sensibilite") {
        Some((format!("Souris à {n} DPI"), Do::Dpi(n.min(u16::MAX as u32) as u16)))
    } else {
        None
    }
}

/// Partie des réglages qu'« Annuler » peut reprendre. Jamais les accords ni les réglages système.
#[derive(Clone)]
pub struct Snap(Config);

impl Snap {
    fn restore(&self, c: &mut Config) {
        c.profiles.clone_from(&self.0.profiles);
        c.active = self.0.active.min(c.profiles.len() - 1);
        c.effects.clone_from(&self.0.effects);
        c.macros.clone_from(&self.0.macros);
        c.alerts.clone_from(&self.0.alerts);
        c.routines.clone_from(&self.0.routines);
        c.oled.clone_from(&self.0.oled);
    }

    fn same(&self, c: &Config) -> bool {
        self.0.profiles == c.profiles && self.0.active == c.active && self.0.effects == c.effects && self.0.macros == c.macros && self.0.alerts == c.alerts && self.0.routines == c.routines && self.0.oled == c.oled
    }
}

impl App {
    /// À appeler après chaque image : retient l'état d'avant un geste.
    pub(super) fn remember(&mut self, before: &Config, now: &Config) {
        if Snap(before.clone()).same(now) || std::mem::take(&mut self.jumped) {
            return;
        }
        // Un curseur qu'on glisse ne compte que pour un seul geste.
        if self.changed.elapsed() > Duration::from_millis(900) {
            self.undo.push(Snap(before.clone()));
            if self.undo.len() > 40 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.changed = Instant::now();
    }

    pub(super) fn step_back(&mut self, s: &mut State, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(x) = from.pop() else { return };
        to.push(Snap(s.cfg.clone()));
        x.restore(&mut s.cfg);
        self.jumped = true;
        self.changed = Instant::now() - Duration::from_secs(5);
        self.open_macro = None;
        self.open_alert = None;
        self.say(if back { "Annulé" } else { "Rétabli" });
    }

    pub(super) fn undo_buttons(&mut self, ui: &mut Ui, s: &mut State) {
        for (back, i, tip) in [(true, icons::UNDO_2, "Annuler (Ctrl + Z)"), (false, icons::REDO_2, "Rétablir (Ctrl + Y)")] {
            let any = if back { !self.undo.is_empty() } else { !self.redo.is_empty() };
            if any && ui.add(Button::new(icon(i, 17.0).color(DIM)).frame(false)).on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.step_back(s, back);
            }
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context, s: &mut State) {
        let busy = self.cap.is_some() || s.keys_test;
        if !busy && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.search = if self.search.is_some() { None } else { Some(Default::default()) };
        }
        // Dans un champ de texte, Ctrl + Z appartient au texte.
        if busy || self.search.is_some() || ctx.text_edit_focused() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
            self.step_back(s, true);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y)) {
            self.step_back(s, false);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !egui::Popup::is_any_open(ctx) {
            if self.page == Page::Lights && self.compose {
                self.compose = false;
            } else {
                self.page = Page::Home;
            }
        }
    }

    fn items(&self, s: &State) -> Vec<Item> {
        let mut v = vec![];
        let mut add = |icon, name: String, group, words: &str, run| v.push(Item { icon, name, group, words: words.into(), run });
        add(icons::DICES, "Surprends-moi".into(), "Ambiance", "hasard aléatoire nouveau", Do::Surprise);
        let words = |p: Page| match p {
            Page::Home => "accueil",
            Page::Keyboard => "peindre touches couleur iso",
            Page::Oled => "oled heure image texte",
            Page::Mouse => "dpi sensibilité fréquence boutons g502",
            Page::Camera => "luminosité contraste zoom",
            Page::Colors => "lumière tapis casque carte mère éteindre un seul",
            Page::Info => "photo image modèle logo pilote identifiant",
            Page::Net => "wled hue govee lampe",
            Page::Lights => "éclairage effet couleur rgb",
            Page::Audio => "son micro volume sortie haut-parleur",
            Page::Headset => "égaliseur basses surround arctis",
            Page::Profiles => "jeu application automatique partager",
            Page::Keys => "raccourci macro reprogrammer remapper powertoys pause tester clavier muette",
            Page::Alerts => "notification discord teams pomodoro",
            Page::Drivers => "drivers pilotes mise à jour nvidia amd intel realtek gestionnaire de périphériques micrologiciel firmware",
            Page::Software => "winget application mise à jour démarrage autostart lent désactiver",
            Page::Clean => "nettoyer temporaire cache corbeille désinstaller synapse ghub steelseries place espace dossier",
            Page::Health => "bilan rapport plantage écran bleu bsod crash disque smart ssd usure panne figé",
            Page::Screens => "moniteur luminosité contraste entrée hdmi displayport hertz fréquence ddc",
            Page::Usb => "prise port hub concentrateur vitesse déconnexion débranché coupure",
            Page::Tests => "écran pixel mort souris double clic fréquence hz",
            Page::Routines => "automatisation quand si heure discord sortie audio",
            Page::Games => "counter strike cs2 dota league gamesense vie munitions",
            Page::Remote => "téléphone qr code android iphone distance",
            Page::Pc => "température processeur carte graphique mémoire disque réseau",
            Page::Settings => "démarrage windows mise à jour nuit conflit démo",
            Page::Catalog => "modèles pris en charge liste marque razer logitech steelseries corsair",
            Page::Help => "rapport journal essai usb problème",
        };
        for (tab, pages) in TABS {
            for (p, name) in pages {
                add(icons::ARROW_RIGHT, if name.is_empty() { tab.to_string() } else { name.to_string() }, "Aller à", words(*p), Do::Go(*p));
            }
        }
        for d in s.devices.iter().filter(|d| d.desc.kind != DeviceKind::Lamp) {
            add(kind_icon(d.desc.kind), d.desc.name.clone(), "Appareil", appareil::kind_name(d.desc.kind), Do::Device(d.desc.key.clone()));
        }
        for (p, name) in DEVICE.iter().chain(GEAR) {
            add(icons::ARROW_RIGHT, name.to_string(), "Aller à", words(*p), Do::Go(*p));
        }
        add(icons::SLIDERS_HORIZONTAL, "Composer un éclairage".into(), "Aller à", "calque effet zone", Do::Compose);
        for (i, e) in s.cfg.effects.iter().enumerate() {
            add(icons::HEART, e.effect_name.clone(), "Tes ambiances", "", Do::Mine(i));
        }
        for (i, a) in ambiances::ALL.iter().enumerate() {
            add(icons::SPARKLES, a.name.into(), "Ambiance", a.words, Do::Mood(i));
        }
        for (i, p) in s.cfg.profiles.iter().enumerate() {
            add(icons::LAYERS, format!("Profil {}", p.name), "Profil", "", Do::Profile(i));
        }
        for (a, name) in HotAction::ALL {
            if a != HotAction::Ouvrir {
                add(icons::ZAP, name.into(), "Commande", "", Do::Act(a));
            }
        }
        for m in [5, 25] {
            add(icons::TIMER, format!("Minuteur de {m} min"), "Commande", "pomodoro pause", Do::Timer(m));
        }
        if !self.undo.is_empty() {
            add(icons::UNDO_2, "Annuler le dernier changement".into(), "Commande", "retour", Do::Undo);
        }
        v
    }

    fn run(&mut self, s: &mut State, d: Do) {
        let cur = s.current();
        match d {
            Do::Go(p) => (self.page, self.hub) = (p, false),
            Do::Device(k) => {
                if let Some(d) = s.devices.iter().find(|d| d.desc.key == k) {
                    self.open_device(&d.desc, None);
                }
            }
            Do::Compose => (self.page, self.compose) = (Page::Lights, true),
            Do::Mood(i) => self.wear(s, ambiances::ALL[i].lighting()),
            Do::Mine(i) => self.wear(s, s.cfg.effects[i].lighting.clone()),
            Do::Surprise => self.surprise(s),
            Do::Profile(i) => {
                s.cfg.active = i;
                s.auto_profile = None;
            }
            // Le moteur prend lui-même le verrou : on attend la fin de l'image.
            Do::Act(a) => self.todo.push(a),
            Do::Timer(m) => {
                s.timer = Some(Timer::start(m));
                if !s.cfg.alerts.iter().any(|a| a.on && a.when == When::Minuteur) {
                    s.cfg.alerts.push(Alert::new(When::Minuteur));
                }
                self.say(format!("Minuteur de {m} min démarré"));
            }
            Do::Light(v) => s.cfg.profiles[cur].brightness = v,
            Do::Dpi(v) => {
                let m = s.devices.iter().find(|d| d.desc.dpi.is_some()).map(|d| (d.desc.key.clone(), d.desc.dpi.clone()));
                match m {
                    Some((k, Some(i))) => {
                        let step = i.step.max(1);
                        let v = (v.clamp(i.min, i.max) / step * step).max(i.min);
                        s.cfg.profiles[cur].device(&k).dpi = Some(v);
                        self.say(format!("Souris à {v} DPI"));
                    }
                    _ => self.say("Aucune souris réglable"),
                }
            }
            Do::Undo => self.step_back(s, true),
        }
    }

    pub(super) fn search_window(&mut self, ctx: &egui::Context, s: &mut State) {
        let Some(mut q) = self.search.take() else { return };
        let mut items: Vec<(usize, Item)> = self.items(s).into_iter().filter_map(|i| Some((score(&q.text, &i.name, &i.words)?, i))).collect();
        items.sort_by_key(|x| x.0);
        if let Some((name, run)) = numbered(&q.text) {
            items.insert(0, (0, Item { icon: icons::ZAP, name, group: "Commande", words: String::new(), run }));
        }
        items.truncate(9);
        let (down, up, enter, esc) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)));
        q.row = (q.row + down as usize).saturating_sub(up as usize).min(items.len().saturating_sub(1));
        let mut chosen = enter.then(|| items.get(q.row).map(|x| x.1.run.clone())).flatten();
        let mut close = esc;

        let screen = ctx.content_rect();
        let back = Area::new(Id::unique("voile")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, 0, Color32::from_black_alpha(150));
            resp.clicked()
        });
        close |= back.inner;
        Area::new(Id::unique("recherche")).order(Order::Tooltip).anchor(Align2::CENTER_TOP, [0.0, 90.0]).show(ctx, |ui| {
            Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE)).corner_radius(16).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(560.0f32.min(screen.width() - 60.0));
                let r = ui.add(TextEdit::singleline(&mut q.text).hint_text("Une page, une ambiance, « minuteur 10 », « dpi 1600 »…").font(FontId::proportional(18.0)).frame(Frame::NONE).margin(Margin::symmetric(12, 10)).desired_width(f32::INFINITY));
                if !q.opened {
                    r.request_focus();
                    q.opened = true;
                }
                if r.changed() {
                    q.row = 0;
                }
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                if items.is_empty() {
                    dim(ui, "   Rien trouvé. Essaie un autre mot.");
                    ui.add_space(8.0);
                }
                for (n, (_, i)) in items.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, n == q.row, &i.name));
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                        q.row = n;
                    }
                    let p = ui.painter();
                    if n == q.row {
                        p.rect_filled(r, 10, RAISED);
                    }
                    p.text(r.left_center() + vec2(22.0, 0.0), Align2::CENTER_CENTER, i.icon, icon_font(16.0), if n == q.row { accent() } else { DIM });
                    p.text(r.left_center() + vec2(44.0, 0.0), Align2::LEFT_CENTER, &i.name, FontId::proportional(15.0), TEXT);
                    p.text(r.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, i.group, FontId::proportional(13.0), DIM);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        chosen = Some(i.run.clone());
                    }
                }
            });
        });
        if let Some(d) = chosen {
            self.run(s, d);
        } else if !close {
            self.search = Some(q);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trouve_sans_accents_ni_majuscules() {
        assert_eq!(score("ecl", "Éclairage", ""), Some(0));
        assert_eq!(score("boreale", "Aurore boréale", ""), Some(1));
        assert_eq!(score("vert", "Aurore boréale", "vert nord"), Some(3));
        assert_eq!(score("aurore jaune", "Aurore boréale", "vert"), None);
        assert_eq!(score("", "Souris", ""), Some(0));
    }

    #[test]
    fn comprend_les_nombres() {
        assert!(matches!(numbered("minuteur 10"), Some((_, Do::Timer(10)))));
        assert!(matches!(numbered("10 min"), Some((_, Do::Timer(10)))));
        assert!(matches!(numbered("Luminosité 140"), Some((_, Do::Light(v))) if v == 1.0));
        assert!(matches!(numbered("DPI 99999"), Some((_, Do::Dpi(65535)))));
        assert!(numbered("bonjour 5").is_none() && numbered("5").is_none() && numbered("dpi").is_none());
    }

    #[test]
    fn annuler_ne_touche_pas_aux_accords() {
        let mut c = Config::default();
        let old = Snap(c.clone());
        c.profiles[0].brightness = 0.2;
        c.approved.push("1038:161c".into());
        c.settings.autostart = !c.settings.autostart;
        let auto = c.settings.autostart;
        assert!(!old.same(&c));
        old.restore(&mut c);
        assert!(old.same(&c));
        assert_eq!((c.approved.len(), c.settings.autostart), (1, auto));
    }
}
