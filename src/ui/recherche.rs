//! Recherche (Ctrl + K) et retour en arrière (Ctrl + Z).

use super::barre::{DEVICE, SECTIONS};
use super::*;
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
    /// Un réglage précis dans une page.
    Find(Page, &'static str),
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

/// Réglages qu'on peut chercher par leur nom : page, titre tel qu'il est écrit, autres mots.
const FINDS: &[(Page, &str, &str)] = &[
    (Page::Settings, "Démarrer avec Windows", "autostart ouverture session"),
    (Page::Settings, "Démarrer discrètement", "caché réduit horloge"),
    (Page::Settings, "Garder OpenPeriph actif quand je ferme la fenêtre", "quitter fermer barre des tâches"),
    (Page::Settings, "Fenêtre assortie", "couleur boutons thème accent"),
    (Page::Settings, "Éteindre après une absence", "veille inactivité minutes lumières"),
    (Page::Settings, "Fluidité des effets", "images par seconde fps"),
    (Page::Settings, "Avertir des logiciels en conflit", "gg synapse ghub"),
    (Page::Settings, "Les fermer tout seul au démarrage", "conflit fermer gg synapse ghub"),
    (Page::Settings, "Contrôler la carte mère Gigabyte", "rgb fusion aorus"),
    (Page::Settings, "Contrôler les lumières de la carte graphique", "gpu nvidia rgb"),
    (Page::Settings, "Éteindre quand le PC s'arrête", "lumières fermer nuit allumé"),
    (Page::Settings, "Éteindre en veille", "lumières sommeil"),
    (Page::Settings, "Éteindre quand Windows est verrouillé", "lumières session"),
    (Page::Settings, "Baisser les lumières la nuit", "soir heure luminosité"),
    (Page::Settings, "Voyant Verr. Maj", "majuscules caps lock"),
    (Page::Settings, "Mises à jour", "nouvelle version openperiph"),
    (Page::Settings, "Vérifier une fois par jour", "mise à jour automatique"),
    (Page::Settings, "Sauvegarde complète", "exporter importer copie restaurer"),
    (Page::Settings, "Photos des appareils", "paquet image dessin modèle"),
    (Page::Audio, "Sorties", "haut-parleur volume casque"),
    (Page::Audio, "Micros", "volume tester niveau"),
    (Page::Audio, "Applications", "volume mélangeur discord spotify sortie par application"),
    (Page::Audio, "Voyant de micro coupé", "muet mute clavier"),
    (Page::Headset, "Égaliseur du casque", "basses aigus voix eq"),
    (Page::Headset, "Entendre sa propre voix", "retour micro sidetone"),
    (Page::Headset, "Son 3D (surround 7.1)", "spatial atmos dts"),
    (Page::Mouse, "Sensibilité (DPI)", "vitesse souris"),
    (Page::Mouse, "Bouton de DPI", "palier preset choisir bouton souris"),
    (Page::Mouse, "Lumières du côté", "dpi témoins led g502 allumées"),
    (Page::Mouse, "Fréquence d'interrogation", "hz polling"),
    (Page::Mouse, "Boutons et DPI enregistrés dans la souris", "mémoire g502"),
    (Page::PadLight, "Barre lumineuse", "manette ps5 dualsense led couleur arc-en-ciel respiration"),
    (Page::PadLight, "Petits voyants", "manette ps5 led joueur micro"),
    (Page::Pad, "Mods de jeux (DSX)", "dualsensex gâchettes adaptatives"),
    (Page::Pad, "Laisser la manette au jeu", "ps5 pause"),
    (Page::Triggers, "Adoucir les gâchettes", "adaptatives ps5 résistance l2 r2"),
    (Page::Triggers, "Prendre l'effet d'un jeu", "gâchettes capture"),
    (Page::Triggers, "Tes effets", "gâchettes bibliothèque arc pistolet"),
    (Page::PadHaptics, "Vibrations", "haptique manette ps5 rumble"),
    (Page::PadHaptics, "Vibrer avec le son", "haptique basses musique jeu"),
    (Page::PadKeys, "Boutons de la manette", "remapper reprogrammer ps5 dualsense"),
    (Page::PadTouch, "Pavé tactile en souris", "touchpad ps5"),
    (Page::PadGyro, "Viser au gyroscope", "gyro mouvement ps5"),
    (Page::PadSound, "Haut-parleur de la manette", "ps5 son volume casque"),
    (Page::PadGames, "Tes jeux et leur manette", "ps5 par jeu steam réglages"),
    (Page::PadTest, "Sticks", "manette dérive drift tester circularité"),
    (Page::PadGame, "Ce que les jeux voient", "manette virtuelle xbox 360 dualshock ps4 émuler xinput"),
    (Page::PadGame, "Cacher la vraie manette", "hidhide double entrée doublon ps5"),
    (Page::PadGame, "Le jeu choisit la lumière et les gâchettes", "ps5 dualsense adaptatives"),
    (Page::Keyboard, "Pinceau", "peindre couleur touche"),
    (Page::Keyboard, "Peindre un groupe", "wasd flèches"),
    (Page::Keyboard, "Clavier avec une touche à gauche du Z", "iso azerty canadien"),
    (Page::Oled, "Pages, dans l'ordre", "petit écran horloge musique"),
    (Page::Camera, "Remettre mes réglages au démarrage", "webcam garder"),
    (Page::Keys, "Touches changées", "remapper reprogrammer"),
    (Page::Keys, "Tester une touche", "clavier muette"),
    (Page::Keys, "Raccourcis d'OpenPeriph", "hotkey commande"),
    (Page::Keys, "Copier du texte à l'écran", "ocr capture lire image"),
    (Page::Profiles, "Changement automatique", "application jeu premier plan"),
    (Page::Alerts, "Minuteur", "pomodoro compte à rebours"),
    (Page::Alerts, "Ajouter une alerte", "notification"),
    (Page::Routines, "Ajouter une routine", "automatiser quand"),
    (Page::Games, "Tes jeux", "steam brancher"),
    (Page::Remote, "Télécommande", "téléphone qr"),
    (Page::Drivers, "Revenir à un ancien pilote", "restaurer annuler désinstaller"),
    (Page::Software, "Au démarrage de Windows", "programmes lents désactiver autostart"),
    (Page::Health, "État des disques", "smart ssd usure température"),
    (Page::Health, "M'avertir d'un plantage ou d'un disque qui faiblit", "alerte"),
    (Page::Clean, "Logiciels qu'OpenPeriph remplace", "désinstaller synapse ghub gg"),
    (Page::Clean, "Où part la place", "gros dossiers espace disque"),
    (Page::Usb, "Économie d'énergie USB", "suspension coupure"),
    (Page::Usb, "Derniers branchements", "historique débranché"),
    (Page::Tests, "Écran", "pixels morts"),
    (Page::Tests, "Souris", "double clic fréquence"),
    (Page::Pc, "Processeur", "cpu charge"),
    (Page::Pc, "Carte graphique", "gpu température"),
    (Page::Pc, "Mémoire vive", "ram"),
    (Page::Pc, "Modèles exacts", "carte mère motherboard gpu marque"),
    (Page::Pc, "Réseau", "débit internet"),
    (Page::Net, "Ajouter une lumière", "wled hue govee"),
    (Page::Help, "Journal", "erreurs"),
    (Page::Help, "Appareils reconnus", "liste usb"),
];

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
        c.pad.clone_from(&self.0.pad);
        c.pad_effets.clone_from(&self.0.pad_effets);
        // Seulement les réglages : la liste des jeux et leurs fiches vivent leur vie.
        for j in &mut c.pad_jeux {
            if let Some(old) = self.0.pad_jeux.iter().find(|x| x.exe == j.exe) {
                j.reglages.clone_from(&old.reglages);
            }
        }
    }

    fn same(&self, c: &Config) -> bool {
        self.0.profiles == c.profiles && self.0.active == c.active && self.0.effects == c.effects && self.0.macros == c.macros && self.0.alerts == c.alerts && self.0.routines == c.routines && self.0.oled == c.oled && self.0.pad == c.pad && self.0.pad_effets == c.pad_effets && c.pad_jeux.iter().all(|j| self.0.pad_jeux.iter().find(|x| x.exe == j.exe).is_none_or(|x| x.reglages == j.reglages))
    }
}

/// Nom de la page où se trouve un réglage.
fn place(p: Page) -> &'static str {
    SECTIONS.iter().flat_map(|t| t.pages.iter().map(move |x| (x.0, if x.1.is_empty() { t.name } else { x.1 }))).chain(DEVICE.iter().copied()).find(|x| x.0 == p).map_or("", |x| x.1)
}

impl App {
    /// À appeler après chaque image : retient l'état d'avant un geste.
    pub(super) fn remember(&mut self, before: &Config, now: &Config) {
        if Snap(before.clone()).same(now) || std::mem::take(&mut self.jumped) {
            return;
        }
        // « Annuler » dans le message ne vaut que pour la suppression annoncée.
        match &mut self.undo_toast {
            Some((_, ready)) if !*ready => *ready = true,
            t => *t = None,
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
        self.old_name = None;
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
        // Une touche attendue par un réglage, même Échap, ne doit rien faire d'autre.
        let busy = self.cap.is_some() || s.keys_test || self.draft.as_ref().is_some_and(|d| d.capture.is_some());
        if self.step_wait.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.step_wait = None;
        }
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
            self.escape(ctx, s);
        }
        let tab = ctx.input_mut(|i| if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab) { Some(true) } else { i.consume_key(Modifiers::COMMAND, Key::Tab).then_some(false) });
        if let Some(back) = tab {
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            self.next_tab(s, back);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            if matches!(self.page, Page::Catalog | Page::Drivers) {
                self.find_here = true;
            } else {
                self.search = Some(Default::default());
            }
        }
        // Alt + flèches et boutons de côté de la souris : comme dans un navigateur.
        if self.mouse_test.is_none() {
            let (back, next) = ctx.input_mut(|i| {
                let side = |b| i.pointer.button_clicked(b);
                let (a, b) = (side(PointerButton::Extra1), side(PointerButton::Extra2));
                (a | i.consume_key(Modifiers::ALT, Key::ArrowLeft) | i.consume_key(Modifiers::NONE, Key::BrowserBack), b | i.consume_key(Modifiers::ALT, Key::ArrowRight))
            });
            if back || next {
                self.step_out(back);
            }
        }
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7].into_iter().enumerate() {
            if ctx.input_mut(|x| x.consume_key(Modifiers::COMMAND, k)) {
                self.go(SECTIONS[i].pages[0].0);
            }
        }
    }

    /// Échap referme ce qui est ouvert, une chose à la fois, puis ramène au bureau.
    fn escape(&mut self, ctx: &egui::Context, s: &mut State) {
        let asks = std::mem::take(&mut self.confirm_delete)
            | std::mem::take(&mut self.clean_ask)
            | std::mem::take(&mut self.soft_confirm)
            | std::mem::take(&mut self.drv_confirm)
            | std::mem::take(&mut self.levels_ask)
            | self.brand_ask.take().is_some()
            | self.input_ask.take().is_some()
            | self.drv_back.take().is_some()
            | self.to_close.take().is_some()
            | self.trial_ask.take().is_some()
            | self.restore.take().is_some();
        let open = match self.page {
            _ if asks => true,
            Page::Keys if self.open_macro.is_some() => {
                self.tidy(s);
                true
            }
            Page::Alerts => self.open_alert.take().is_some(),
            Page::Routines => self.open_routine.take().is_some(),
            Page::Drivers => self.drv_open.take().is_some(),
            Page::Clean => self.place_path.pop().is_some(),
            Page::Usb => self.usb_pick.take().is_some(),
            _ => false,
        };
        if open {
        } else if loupe::zoomed(ctx) {
            loupe::reset(ctx);
        } else if self.page == Page::Lights && self.compose {
            self.compose = false;
        } else {
            self.go(Page::Home);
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
            Page::Pad => "ps5 dualsense playstation batterie",
            Page::Triggers => "ps5 adaptatives dualsense l2 r2",
            Page::PadHaptics => "ps5 haptique manette rumble",
            Page::PadLight => "manette ps5 dualsense led couleur",
            Page::PadGyro => "manette ps5 viser mouvement",
            Page::PadTouch => "manette ps5 touchpad souris",
            Page::PadSound => "manette ps5 dualsense audio",
            Page::PadGames => "manette ps5 profil jeu",
            Page::PadTest => "ps5 dérive drift sticks",
            Page::PadKeys => "manette ps5 remapper",
            Page::PadGame => "xbox 360 ps4 dualshock émuler usbip hidhide",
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
            Page::Usb => "carte mindmap schéma prise port hub concentrateur vitesse déconnexion débranché coupure",
            Page::Tests => "écran pixel mort souris double clic fréquence hz",
            Page::Routines => "automatisation quand si heure discord sortie audio",
            Page::Games => "counter strike cs2 dota league gamesense vie munitions",
            Page::Remote => "téléphone qr code android iphone distance",
            Page::Pc => "température processeur carte graphique mémoire disque réseau",
            Page::Settings => "démarrage windows mise à jour nuit conflit démo",
            Page::Catalog => "modèles pris en charge liste marque razer logitech steelseries corsair",
            Page::Help => "rapport journal essai usb problème",
        };
        for t in &SECTIONS {
            for (p, name) in t.pages {
                add(t.icon, if name.is_empty() { t.name } else { *name }.to_string(), if name.is_empty() { "Page" } else { t.name }, words(*p), Do::Go(*p));
            }
        }
        for d in s.devices.iter().filter(|d| d.desc.kind != DeviceKind::Lamp) {
            add(kind_icon(d.desc.kind), d.desc.name.clone(), "Appareil", appareil::kind_name(d.desc.kind), Do::Device(d.desc.key.clone()));
        }
        for (p, name) in DEVICE {
            add(icons::ARROW_RIGHT, name.to_string(), "Bureau", words(*p), Do::Go(*p));
        }
        for (p, name, more) in FINDS {
            add(icons::SLIDERS_HORIZONTAL, name.to_string(), place(*p), more, Do::Find(*p, name));
        }
        add(icons::SLIDERS_HORIZONTAL, "Composer un éclairage".into(), "Lumières", "calque effet zone", Do::Compose);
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
            Do::Go(p) => self.go(p),
            Do::Find(p, name) => {
                self.go(p);
                seek(&self.ctx, name);
            }
            Do::Device(k) => {
                if let Some(d) = s.devices.iter().find(|d| d.desc.key == k) {
                    self.open_device(&d.desc, None);
                }
            }
            Do::Compose => {
                self.go(Page::Lights);
                self.compose = true;
            }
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
                s.start_timer(m);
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
        // Rien de tapé : les dernières pages ouvertes d'abord, sans celle où l'on est.
        if q.text.trim().is_empty() {
            let when = |i: &Item| match i.run {
                Do::Go(p) if p != self.page => self.recent.iter().position(|r| *r == p),
                _ => None,
            };
            items.sort_by_key(|x| when(&x.1).unwrap_or(usize::MAX));
            for x in &mut items {
                if when(&x.1).is_some() {
                    x.1.icon = icons::CLOCK;
                }
            }
        }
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
                let r = ui.add(TextEdit::singleline(&mut q.text).hint_text("Une page, un réglage, une ambiance, « minuteur 10 »…").font(FontId::proportional(18.0)).frame(Frame::NONE).margin(Margin::symmetric(12, 10)).desired_width(f32::INFINITY));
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
                    let g = p.text(r.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, i.group, FontId::proportional(13.0), DIM);
                    let name = fitted(p, &i.name, FontId::proportional(15.0), TEXT, g.left() - r.left() - 60.0);
                    p.galley(pos2(r.left() + 44.0, r.center().y - name.size().y / 2.0), name, TEXT);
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

    /// Un réglage renommé dans une page doit l'être aussi dans la recherche.
    #[test]
    fn chaque_reglage_cherche_existe() {
        let src = [include_str!("pages.rs"), include_str!("casque.rs"), include_str!("extra.rs"), include_str!("touches.rs"), include_str!("alertes.rs"), include_str!("outils.rs"), include_str!("sante.rs"), include_str!("menage.rs"), include_str!("reseau.rs"), include_str!("maj.rs"), include_str!("appareil.rs"), include_str!("souris.rs"), include_str!("manette.rs"), include_str!("manette_pages.rs")].concat();
        for (p, name, _) in FINDS {
            let ok = src.lines().any(|l| l.contains(&format!("\"{name}\"")) && (l.contains("title(") || l.contains("switch(") || l.contains("setting(") || l.contains("for (")));
            assert!(ok, "« {name} » n'est plus dans la page {p:?}");
            assert!(!place(*p).is_empty());
        }
    }

    #[test]
    fn trouve_un_reglage_par_un_autre_mot() {
        let best = |q: &str| FINDS.iter().filter_map(|f| Some((score(q, f.1, f.2)?, f.1))).min().map(|x| x.1);
        assert_eq!(best("fps"), Some("Fluidité des effets"));
        assert_eq!(best("egaliseur"), Some("Égaliseur du casque"));
        assert_eq!(best("ocr"), Some("Copier du texte à l'écran"));
        assert_eq!(best("pixels morts"), Some("Écran"));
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
