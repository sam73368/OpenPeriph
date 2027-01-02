//! Page des touches : un clavier dessiné pour changer leur rôle, un testeur, et les raccourcis.

use super::extra::vk_name;
use super::*;
use crate::config::{HotAction, Hotkey};
use crate::device::Layout as DevLayout;
use crate::keymap;
use crate::macros::{self, Action, Macro, Repeat, Step, MODS};
use crate::sonde::Verdict;

/// Relevé en cours.
#[derive(Clone, Copy, PartialEq)]
pub enum Cap {
    /// Touche qui déclenche la macro.
    Trigger(usize),
    /// Touche envoyée à la place.
    Target(usize),
    Step(usize),
    Record(usize),
    /// Touche envoyée par un bouton de la manette.
    Pad(usize),
    /// Raccourci d'une commande.
    Hot(HotAction),
}

/// Touches absentes de la plupart des claviers, ou difficiles à relever.
#[rustfmt::skip]
const EXTRA: [u16; 20] = [0x13, 0x91, 0x2C, 0x5D, 0xAF, 0xAE, 0xAD, 0xB3, 0xB0, 0xB1, 0x7C, 0x7D, 0x7E, 0x7F, 0x80, 0x81, 0x82, 0x83, 0x86, 0x87];

/// Touches multimédias, dessinées au-dessus du pavé numérique.
const MEDIA: [(u16, &str); 4] = [(0xAD, "Muet"), (0xAE, "Vol −"), (0xAF, "Vol +"), (0xB3, "Lecture")];

pub(super) fn key_label(mods: u32, vk: u16) -> String {
    if vk == 0 {
        return "à choisir".into();
    }
    let name = vk_name(vk as u32);
    MODS.iter().filter(|m| mods & m.0 != 0).map(|m| m.2.to_string()).chain([name]).collect::<Vec<_>>().join(" + ")
}

/// Touche qui déclenche le rôle.
fn source_label(m: &Macro) -> String {
    match m.signal.split(':').next() {
        Some(id) if !m.signal.is_empty() => format!("Touche spéciale {}", brand(id)),
        _ => key_label(m.mods, m.vk),
    }
}

/// Marque d'après l'identifiant USB, pour les appareils qu'OpenPeriph ne gère pas.
fn brand(id: &str) -> String {
    let b = match &id[..id.len().min(4)] {
        "1038" => "SteelSeries",
        "046D" => "Logitech",
        "1532" => "Razer",
        "1B1C" => "Corsair",
        "0951" | "03F0" => "HyperX",
        "0B05" => "ASUS",
        "3434" => "Keychron",
        "258A" | "" => return id.to_string(),
        _ => return id.to_string(),
    };
    format!("{b} ({id})")
}

/// Rôle en un mot, pour tenir sur une touche.
fn brief(a: &Action) -> String {
    match a {
        Action::Touche { vk: 0, .. } => "?".into(),
        Action::Touche { mods, vk } => {
            let k = vk_name(*vk as u32).replace(" gauche", "").replace(" droite", "").replace(" (pavé)", "");
            MODS.iter().filter(|m| mods & m.0 != 0).map(|m| format!("{}+", m.2)).chain([k]).collect()
        }
        Action::Texte { .. } => "Texte".into(),
        Action::Lancer { .. } => "Ouvre".into(),
        Action::Suite { .. } => "Macro".into(),
        Action::Commande { action } => match action {
            HotAction::Lumieres => "Lumières",
            HotAction::ProfilSuivant => "Profil",
            HotAction::PlusLumineux => "Lum. +",
            HotAction::MoinsLumineux => "Lum. −",
            HotAction::DpiSuivant => "DPI",
            HotAction::MicroCoupe => "Micro",
            HotAction::SortieSuivante => "Sortie",
            HotAction::Minuteur => "Minuteur",
            HotAction::Ouvrir => "Appli",
            HotAction::EcranPlus => "Écran +",
            HotAction::EcranMoins => "Écran −",
            HotAction::EntreeEcran => "Entrée",
            HotAction::LireEcran => "Texte",
        }
        .into(),
        Action::Rien => "Coupée".into(),
    }
}

fn step_label(s: &Step) -> String {
    match s {
        Step::Touche { mods, vk } => format!("Appuyer sur {}", key_label(*mods, *vk)),
        Step::Enfoncer { vk } => format!("Enfoncer {}", key_label(0, *vk)),
        Step::Relacher { vk } => format!("Relâcher {}", key_label(0, *vk)),
        Step::Pause { ms } => format!("Attendre {ms} ms"),
        Step::Texte { text } => format!("Écrire « {} »", short(text)),
    }
}

fn short(t: &str) -> String {
    let t = t.replace('\n', " ");
    if t.chars().count() > 32 { format!("{}…", t.chars().take(31).collect::<String>()) } else { t }
}

fn summary(a: &Action) -> String {
    match a {
        Action::Touche { mods, vk } => format!("devient {}", key_label(*mods, *vk)),
        Action::Texte { text } => format!("écrit « {} »", short(text)),
        Action::Lancer { path } if path.is_empty() => "ouvre un programme".into(),
        Action::Lancer { path } => format!("ouvre {}", short(path)),
        Action::Suite { steps } => format!("joue {}", many(steps.len(), "étape", "étapes")),
        Action::Commande { action } => HotAction::ALL.iter().find(|x| x.0 == *action).map_or("", |x| x.1).to_lowercase(),
        Action::Rien => "ne fait plus rien".into(),
    }
}

/// Première combinaison complète du relevé : une touche avec ses modificateurs,
/// ou un modificateur seul s'il est relâché sans rien d'autre.
fn combo(rec: &[(u16, bool, u32)]) -> Option<(u32, u16)> {
    let bit = |vk: u16| match vk {
        0xA2 | 0xA3 => 2,
        0xA4 | 0xA5 => 1,
        0xA0 | 0xA1 => 4,
        0x5B | 0x5C => 8,
        _ => 0,
    };
    let mut mods = 0;
    for (vk, down, _) in rec {
        match (bit(*vk), down) {
            (0, true) => return Some((mods, *vk)),
            (b, true) => mods |= b,
            // Sur un clavier français, AltGr arrive comme Ctrl puis Alt.
            (b, false) if b != 0 => return Some((0, *vk)),
            _ => {}
        }
    }
    None
}

impl App {
    fn capture(&mut self, s: &mut State, c: Cap) {
        s.captured.clear();
        s.capture = true;
        self.cap = Some(c);
    }

    pub(super) fn stop_capture(&mut self, s: &mut State) {
        s.capture = false;
        self.cap = None;
    }

    /// Bouton qui relève une touche. Retourne vrai s'il vient d'être cliqué.
    pub(super) fn key_button(&mut self, ui: &mut Ui, s: &mut State, c: Cap, mods: u32, vk: u16) {
        let busy = self.cap == Some(c);
        let t = if busy { "Appuie sur la touche…".to_string() } else { key_label(mods, vk) };
        if ui.button(RichText::new(t).color(if busy { WARN } else { TEXT }).font(semi(14.5))).on_hover_text("Cliquer, puis appuyer sur la touche").clicked() {
            if busy { self.stop_capture(s) } else { self.capture(s, c) }
        }
    }

    pub(super) fn extra_menu(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, vk: &mut u16) {
        ComboBox::from_id_salt(id).selected_text("Autres touches").width(150.0).show_ui(ui, |ui| {
            for v in EXTRA {
                if ui.selectable_label(*vk == v, vk_name(v as u32)).clicked() {
                    *vk = v;
                }
            }
        });
    }

    /// Range une touche choisie, au clavier ou sur le dessin, là où elle était attendue.
    fn assign(&mut self, s: &mut State, c: Cap, mods: u32, vk: u16) {
        match c {
            Cap::Trigger(i) => {
                if let Some(m) = s.cfg.macros.get_mut(i) {
                    (m.mods, m.vk) = (mods, vk);
                    m.signal.clear();
                }
            }
            Cap::Target(i) => {
                if let Some(Macro { action: Action::Touche { mods: a, vk: b }, .. }) = s.cfg.macros.get_mut(i) {
                    (*a, *b) = (mods, vk);
                }
            }
            Cap::Step(i) => {
                if let Some(Macro { action: Action::Suite { steps }, .. }) = s.cfg.macros.get_mut(i) {
                    steps.push(Step::Touche { mods, vk });
                }
            }
            Cap::Hot(a) => {
                if vk == 0x1B && mods == 0 {
                    // Échap seule annule.
                } else if vk < 0x100 && (mods & 0b1011 != 0 || keymap::quiet(vk) || (0x70..=0x7B).contains(&vk)) {
                    s.cfg.hotkeys.retain(|h| h.action != a && (h.mods, h.vk) != (mods, vk as u32));
                    s.cfg.hotkeys.push(Hotkey { action: a, mods, vk: vk as u32 });
                } else {
                    self.say("Seule, cette touche ne servirait plus à écrire : ajoute Ctrl ou Alt");
                    s.captured.clear();
                    return;
                }
            }
            Cap::Pad(i) => manette::assign(s, i, mods, vk),
            Cap::Record(_) => {}
        }
        self.stop_capture(s);
    }

    /// Ouvre le rôle d'une touche, ou en prépare un nouveau.
    fn edit_key(&mut self, s: &mut State, vk: u16) {
        self.tidy(s);
        let found = s.cfg.macros.iter().enumerate().filter(|(_, m)| m.vk == vk && m.signal.is_empty()).min_by_key(|(_, m)| m.mods).map(|x| x.0);
        self.open_macro = Some(found.unwrap_or_else(|| {
            s.cfg.macros.push(Macro { vk, action: Action::Touche { mods: 0, vk: 0 }, ..Default::default() });
            s.cfg.macros.len() - 1
        }));
    }

    /// Oublie les touches ouvertes puis laissées sans rôle.
    pub(super) fn tidy(&mut self, s: &mut State) {
        self.open_macro = None;
        s.cfg.macros.retain(Macro::complete);
    }

    /// Le clavier dessiné : touches enfoncées, rôles changés, et choix à la souris.
    fn board(&mut self, ui: &mut Ui, s: &mut State) {
        // Le dessin de ton modèle, avec ses lumières du moment ; sinon, un clavier neutre.
        // Avec deux claviers, celui dont on regarde la fiche.
        let first = |d: &&crate::state::DevView| self.hub && d.desc.key == self.selected;
        let mine = s.devices.iter().filter(first).chain(s.devices.iter()).find_map(|d| match d.desc.layout {
            DevLayout::Keys(b) if b.keys(false).iter().filter(|k| k.hid != 0).count() > 20 => Some((d, b)),
            _ => None,
        });
        let real = mine.is_some();
        let mine_screen = mine.is_some_and(|m| m.0.desc.screen && m.1.numpad());
        let b = mine.map_or_else(|| crate::clavier::apex(false), |m| m.1);
        let iso = s.cfg.settings.iso_keyboard;
        let view = loupe::show(ui, mine.map(|m| m.0), b, iso, true, 430.0);
        let clip = view.clip.intersect(ui.clip_rect());

        // (code, place HID, étiquette, place à l'écran)
        let mut keys: Vec<(Option<u16>, u8, String, loupe::Placed)> = view
            .keys
            .iter()
            .filter(|k| k.key.hid != 0 && k.key.hid != 0xF0)
            .map(|q| {
                let k = q.key;
                let code = keymap::at(k.hid);
                // Les touches qui écrivent portent la lettre de la langue choisie dans Windows.
                let own = code.filter(|_| matches!(k.hid, 4..=0x27 | 0x2D..=0x38 | 0x64)).and_then(crate::platform::key_char);
                (code, k.hid, own.map_or_else(|| k.label.to_string(), |c| c.to_uppercase().collect()), *q)
            })
            .collect();
        if !real {
            let one = keys.first().map(|k| k.3.key);
            keys.extend(MEDIA.iter().enumerate().filter_map(|(i, (vk, n))| {
                let x = 18.5 + i as f32;
                let quad = [view.at(x + 0.04, 0.04), view.at(x + 0.96, 0.04), view.at(x + 0.96, 0.96), view.at(x + 0.04, 0.96)];
                Some((Some(*vk), 0, n.to_string(), loupe::Placed { key: one?, quad }))
            }));
        }
        let cur = s.cfg.profiles[s.current()].name.clone();
        let picking = self.cap.filter(|c| matches!(c, Cap::Trigger(_) | Cap::Target(_) | Cap::Step(_)));
        let mut hit = None;
        for (code, hid, label, q) in keys {
            let seen = q.rect().intersect(clip);
            if !seen.is_positive() {
                continue;
            }
            let (r, u) = (q.inner(), q.unit());
            let role = code.and_then(|c| {
                let of = |m: &&Macro| m.vk == c && m.signal.is_empty() && m.complete();
                s.cfg.macros.iter().filter(of).min_by_key(|m| m.mods)
            });
            // Le « \ » a deux codes selon le clavier.
            let same = |h: u8| if h == 0x32 { 0x31 } else { h };
            let down = s.keys_down.iter().any(|k| Some(k.0) == code || k.1 != 0 && same(k.1) == same(hid));
            let open = self.open_macro.and_then(|i| s.cfg.macros.get(i)).is_some_and(|m| Some(m.vk) == code && m.signal.is_empty());
            let resp = ui.interact(seen, ui.scope_id().with(("touche", code, hid, q.key.led)), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, code.map_or(label.clone(), |c| vk_name(c as u32))));
            let hot = resp.hovered() || resp.has_focus();
            let live = role.is_some_and(|m| m.on && (m.profile.is_empty() || m.profile == cur));
            let (mut fill, mut ink) = match role {
                Some(_) if live => (accent(), on_accent()),
                _ => (if hot { LINE } else { RAISED }, TEXT),
            };
            if down {
                (fill, ink) = (Color32::WHITE, Color32::from_rgb(0x12, 0x13, 0x18));
            }
            let p = &ui.painter().with_clip_rect(clip);
            if down {
                q.outline(p, Stroke::new(u * 0.10, accent().gamma_multiply(0.55)));
            }
            // Sur le vrai clavier, une touche ordinaire garde son image et sa lumière.
            let plain = real && !down && !live;
            if !plain {
                q.fill(p, fill);
            } else if hot {
                q.outline(p, Stroke::new(2.0, Color32::from_white_alpha(190)));
            }
            if real && live {
                // Un liseré clair la détache des lumières, même de la même couleur.
                q.outline(p, Stroke::new(1.5, Color32::from_white_alpha(120)));
            }
            if open || role.is_some() && !live || hot && live {
                q.outline(p, Stroke::new(2.0, if open || hot { Color32::WHITE } else { accent() }));
            }
            let line = |t: &str, size: f32, col: Color32| {
                let mut j = text::LayoutJob::simple(t.to_string(), semi(size), col, r.width() - 4.0);
                j.wrap = text::TextWrapping { max_width: r.width() - 4.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                j.halign = Align::Center;
                p.layout_job(j)
            };
            match role {
                Some(m) => {
                    if plain {
                        // Rôle en pause : le nom d'origine reste lisible dessous.
                        q.fill(p, Color32::from_black_alpha(190));
                    }
                    p.galley(pos2(r.center().x, r.top() + u * 0.10), line(&label, u * 0.20, ink.gamma_multiply(0.72)), ink);
                    let n = if m.mods == 0 { brief(&m.action) } else { format!("+ {}", brief(&m.action)) };
                    // Un mot long rapetisse un peu avant d'être coupé.
                    let wide = p.layout_no_wrap(n.clone(), semi(u * 0.225), ink).size().x;
                    let g = line(&n, u * 0.225 * ((r.width() - 6.0) / wide).clamp(0.72, 1.0), ink);
                    p.galley(pos2(r.center().x, r.bottom() - u * 0.15 - g.size().y), g, ink);
                }
                None if plain => {}
                None => {
                    let g = line(&label, u * if label.chars().count() > 2 { 0.22 } else { 0.33 }, ink);
                    p.galley(pos2(r.center().x, r.center().y - g.size().y / 2.0), g, ink);
                }
            }
            let tip = match (code, role) {
                (None, _) => "Cette touche n'a pas de code connu : essaie-la dans le testeur, plus bas".to_string(),
                (Some(_), Some(m)) => format!("{} {}", source_label(m), summary(&m.action)),
                (Some(_), None) => String::new(),
            };
            let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                hit = code;
            }
        }
        // La molette de l'Apex règle le son : elle s'allume quand elle tourne.
        if mine_screen && s.keys_down.iter().any(|k| matches!(k.0, 0xAD..=0xAF | 0xB3)) {
            let r = Rect::from_two_pos(view.at(21.52, 0.14), view.at(22.38, 0.86));
            ui.painter().with_clip_rect(clip).rect_stroke(r, 9, Stroke::new(3.0, accent()), StrokeKind::Outside);
        }
        if let Some(vk) = hit {
            match picking {
                Some(c) => self.assign(s, c, 0, vk),
                None => {
                    self.stop_capture(s);
                    // Recliquer sur la touche ouverte la referme.
                    if self.open_macro.and_then(|i| s.cfg.macros.get(i)).is_some_and(|m| m.vk == vk && m.signal.is_empty()) {
                        self.tidy(s);
                    } else {
                        self.edit_key(s, vk);
                    }
                }
            }
        }
    }

    /// Relevé d'une touche : à appeler au début des pages qui en demandent une.
    pub(super) fn take_capture(&mut self, s: &mut State) {
        if self.cap.is_some() && !s.capture {
            self.cap = None; // la fenêtre a perdu le premier plan
        }
        // Relevé terminé : on range la touche au bon endroit.
        if let (Some(c), Some((mods, vk))) = (self.cap.filter(|c| !matches!(c, Cap::Record(_))), combo(&s.captured)) {
            self.assign(s, c, mods, vk);
        }
    }

    pub(super) fn macros(&mut self, ui: &mut Ui, s: &mut State) {
        self.take_capture(s);
        if !ui.input(|i| i.focused) {
            s.keys_down.clear();
            if s.capture {
                self.stop_capture(s);
            }
        }
        // Les touches enfoncées s'affichent en direct.
        ui.ctx().request_repaint_after(Duration::from_millis(30));

        self.board(ui, s);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            match (self.cap, s.last_key) {
                (Some(Cap::Trigger(_) | Cap::Target(_) | Cap::Step(_)), _) => {
                    ui.label(RichText::new("Appuie sur la touche voulue, ou clique dessus ici.").color(WARN));
                    if ui.button("Annuler").clicked() {
                        self.stop_capture(s);
                    }
                }
                (_, Some(k)) => {
                    dim(ui, "Dernière touche :");
                    ui.label(RichText::new(vk_name(k as u32)).font(semi(15.0)));
                    let has = s.cfg.macros.iter().any(|m| m.vk == k && m.signal.is_empty() && m.complete());
                    if ui.button(if has { "Modifier son rôle" } else { "Lui donner un rôle" }).clicked() {
                        self.edit_key(s, k);
                    }
                }
                _ => {
                    dim(ui, "Clique sur une touche pour changer son rôle, ou appuie dessus sur ton vrai clavier.");
                }
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                self.undo_buttons(ui, s);
                let mut vk = 0;
                Self::extra_menu(ui, "autre touche", &mut vk);
                if vk != 0 {
                    self.edit_key(s, vk);
                }
            });
        });

        // Pendant un test, seulement le clavier et ce qu'il envoie.
        if s.keys_test {
            return self.tester(ui, s);
        }
        if let Some(i) = self.open_macro.filter(|i| *i < s.cfg.macros.len()) {
            card(ui, |ui| self.macro_editor(ui, s, i));
        }
        self.role_list(ui, s);
        self.tester(ui, s);
        card(ui, |ui| {
            switch(
                ui,
                &mut s.cfg.settings.macros_in_game,
                "Garder ces rôles dans les jeux",
                "Désactivé, OpenPeriph cesse d'écouter le clavier dès qu'un programme est en plein écran. Certains jeux en ligne interdisent les macros et peuvent bannir un compte : lis leurs règles avant d'activer.",
            );
            if s.cfg.settings.macros_in_game {
                ui.label(RichText::new("Les rôles et les macros restent actifs en jeu.").color(WARN));
            }
            dim(ui, "Un jeu en fenêtre n'est pas reconnu comme un jeu. Un rôle ne marche pas non plus dans un programme lancé en administrateur.");
        });
    }

    fn role_list(&mut self, ui: &mut Ui, s: &mut State) {
        if !s.cfg.macros.iter().any(Macro::complete) {
            return;
        }
        card(ui, |ui| {
            title(ui, "Touches changées");
            let (mut remove, mut open, mut close) = (None, None, false);
            for i in 0..s.cfg.macros.len() {
                let m = &mut s.cfg.macros[i];
                if !m.complete() {
                    continue;
                }
                let row = open_row(ui, |ui| {
                    toggle(ui, &mut m.on, "Rôle actif");
                    ui.label(RichText::new(source_label(m)).font(semi(15.0)));
                    ui.label(icon(icons::ARROW_RIGHT, 14.0).color(DIM));
                    ui.label(summary(&m.action));
                    if !m.profile.is_empty() {
                        if s.cfg.profiles.iter().any(|p| p.name == m.profile) {
                            dim(ui, format!("profil {}", m.profile));
                        } else {
                            ui.label(RichText::new("inactif : son profil n'existe plus").color(WARN));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icons::TRASH_2, "").on_hover_text("Rendre sa fonction d'origine").clicked() {
                            remove = Some(i);
                        }
                        let now = self.open_macro == Some(i);
                        if ui.button(if now { "Fermer" } else { "Modifier" }).clicked() {
                            (open, close) = ((!now).then_some(i), now);
                        }
                    });
                });
                if row.clicked() {
                    let now = self.open_macro == Some(i);
                    (open, close) = ((!now).then_some(i), now);
                }
            }
            if close {
                self.stop_capture(s);
                self.tidy(s);
            }
            if let Some(i) = remove {
                s.cfg.macros.remove(i);
                self.open_macro = None;
                self.stop_capture(s);
                self.say_undo("La touche a repris sa fonction d'origine");
            } else if let Some(i) = open {
                self.stop_capture(s);
                self.open_macro = Some(i);
            }
            dim(ui, "Fermer OpenPeriph remet le clavier comme avant.");
        });
    }

    /// Montre tout ce que Windows reçoit, pour comprendre une touche muette.
    fn tester(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, "Tester une touche");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if s.keys_test {
                        if ui.button("Arrêter le test").clicked() {
                            s.keys_test = false;
                            self.mute_help = false;
                        }
                    } else if primary(ui, "Démarrer le test").clicked() {
                        self.stop_capture(s);
                        s.probe = Default::default();
                        s.keys_test = true;
                        self.mute_help = false;
                    }
                });
            });
            if !s.keys_test && s.probe.rows.is_empty() {
                dim(ui, "Une touche semble morte ou n'est pas reconnue ? Le test montre tout ce que ton clavier envoie, même les touches spéciales de la marque.");
                return;
            }
            if s.keys_test {
                dim(ui, "Appuie sur n'importe quelle touche. Pendant le test, aucun rôle ne se déclenche. Les touches affichées ne sont ni enregistrées ni envoyées.");
            }
            let now = Instant::now();
            let mut make = None;
            for r in s.probe.rows.iter().take(12) {
                ui.separator();
                let v = r.verdict(now);
                let name = if r.code != 0 { vk_name(r.code as u32) } else { "Touche spéciale".into() };
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 190.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(name).font(semi(16.0)));
                            if r.hits > 1 {
                                dim(ui, format!("{} fois", r.hits));
                            }
                            let dev = s.devices.iter().find(|d| !r.dev.is_empty() && d.desc.key.starts_with(&r.dev.to_lowercase())).map(|d| d.desc.name.clone());
                            dim(ui, dev.unwrap_or_else(|| brand(&r.dev)));
                            dim(ui, if r.code != 0 { format!("code {:02X}, balayage {}{:02X}", r.vk, if r.ext { "E0 " } else { "" }, r.scan) } else { short(r.signal.split_once(':').map_or("", |x| x.1)) });
                        });
                        let (c, t) = match v {
                            Verdict::Good => (GOOD, "Windows la reçoit bien. Tu peux lui donner n'importe quel rôle."),
                            Verdict::Stolen => (WARN, "Le clavier l'envoie, mais un autre logiciel semble la retenir. Ferme les logiciels de clavier ou de macros."),
                            Verdict::Again => (DIM, "Le clavier l'envoie. Garde-la enfoncée un instant pour confirmer que Windows la reçoit."),
                            Verdict::Injected => (WARN, "Un logiciel l'a fabriquée : elle ne vient pas directement du clavier."),
                            Verdict::Special => (GOOD, "Touche hors du clavier standard. Elle peut lancer un rôle, mais garde aussi sa fonction d'origine."),
                            Verdict::Wait => (DIM, "Vérification…"),
                        };
                        ui.label(RichText::new(t).color(c).size(13.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Lui donner un rôle").clicked() {
                            make = Some((r.code, r.signal.clone()));
                        }
                    });
                });
            }
            if let Some((code, signal)) = make {
                s.keys_test = false;
                if code != 0 {
                    self.edit_key(s, code);
                } else {
                    self.tidy(s);
                    let found = s.cfg.macros.iter().position(|m| m.signal == signal);
                    self.open_macro = Some(found.unwrap_or_else(|| {
                        s.cfg.macros.push(Macro { signal, action: Action::Commande { action: HotAction::Lumieres }, ..Default::default() });
                        s.cfg.macros.len() - 1
                    }));
                }
                self.reveal = true;
            }
            ui.separator();
            ui.horizontal(|ui| {
                if s.keys_test && ui.button("Ma touche n'apparaît pas").clicked() {
                    self.mute_help = true;
                }
                if icon_button(ui, icons::COPY, "Copier le résultat").clicked() {
                    ui.ctx().copy_text(key_report(s));
                    self.say("Résultat copié : colle-le à Claude si une touche reste muette");
                }
            });
            if self.mute_help {
                let any = !s.probe.rows.is_empty();
                ui.label(RichText::new(if any { "Les autres touches arrivent, mais pas celle-là : elle ne quitte pas le clavier." } else { "Aucune touche n'arrive pour l'instant." }).color(WARN));
                if !s.conflicts.is_empty() {
                    dim(ui, "• Un logiciel de la marque est ouvert et peut la retenir : ferme-le depuis le Bureau, puis recommence.");
                }
                dim(ui, "• Essaie-la en tenant Fn : sur certains claviers, la touche a deux fonctions.");
                dim(ui, "• Débranche puis rebranche le clavier : un ancien réglage de la marque peut rester actif.");
                dim(ui, "• Si elle a été désactivée dans la mémoire du clavier par le logiciel de la marque, seul ce logiciel peut la réactiver.");
                dim(ui, "• Sinon, choisis une autre touche, comme Arrêt défil.");
            }
        });
    }

    /// Raccourcis des commandes d'OpenPeriph.
    pub(super) fn hotkeys(&mut self, ui: &mut Ui, s: &mut State) {
        self.macros(ui, s);
        if s.keys_test {
            return;
        }
        self.text_card(ui, s);
        card(ui, |ui| {
            title(ui, "Raccourcis d'OpenPeriph");
            dim(ui, "Ils marchent partout dans Windows, même en jeu.");
            for (a, name) in HotAction::ALL {
                let found = s.cfg.hotkeys.iter().position(|h| h.action == a);
                let bad = found.is_some_and(|i| s.bad_hotkeys.contains(&i));
                let help = if bad { "Un autre programme utilise déjà cette combinaison." } else { "" };
                let busy = self.cap == Some(Cap::Hot(a));
                let (mut remove, mut pick) = (false, false);
                setting(ui, name, help, |ui| {
                    if found.is_some() {
                        remove = icon_button(ui, icons::X, "").on_hover_text("Retirer").clicked();
                    }
                    let t = match found.map(|i| s.cfg.hotkeys[i]) {
                        _ if busy => "Appuie sur les touches…".into(),
                        Some(h) => key_label(h.mods, h.vk as u16),
                        None => "Choisir".into(),
                    };
                    pick = ui.button(RichText::new(t).color(if bad || busy { WARN } else { TEXT })).clicked();
                });
                if pick {
                    if busy { self.stop_capture(s) } else { self.capture(s, Cap::Hot(a)) }
                }
                if remove {
                    s.cfg.hotkeys.retain(|h| h.action != a);
                }
            }
        });
        dim(ui, "Astuce : dans les boutons de la souris, donne F13 à F24 à un bouton, puis un rôle à cette touche ici.");
    }

    fn macro_editor(&mut self, ui: &mut Ui, s: &mut State, i: usize) {
        let names: Vec<String> = s.cfg.profiles.iter().map(|p| p.name.clone()).collect();
        let m = s.cfg.macros[i].clone();
        let mut close = false;
        let head = ui.horizontal(|ui| {
            ui.label(RichText::new("Quand j'appuie sur").font(display(18.0)));
            if m.signal.is_empty() {
                self.key_button(ui, s, Cap::Trigger(i), m.mods, m.vk);
                dim(ui, "avec");
                for (bit, _, n) in MODS {
                    if pill(ui, m.mods & bit != 0, n).clicked() {
                        s.cfg.macros[i].mods ^= bit;
                    }
                }
            } else {
                ui.label(RichText::new(source_label(&m)).font(semi(15.0)));
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                close = if m.complete() { primary(ui, "Terminé") } else { ui.button("Fermer") }.clicked();
            });
        });
        if std::mem::take(&mut self.reveal) {
            head.response.scroll_to_me(Some(Align::Center));
        }
        if close {
            self.stop_capture(s);
            self.tidy(s);
            return;
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let is = |a: &Action| std::mem::discriminant(a) == std::mem::discriminant(&m.action);
            for (name, a) in [
                ("Une commande", Action::Commande { action: HotAction::Lumieres }),
                ("Une autre touche", Action::Touche { mods: 0, vk: 0 }),
                ("Un texte", Action::Texte { text: String::new() }),
                ("Un programme", Action::Lancer { path: String::new() }),
                ("Une suite", Action::Suite { steps: vec![] }),
                ("Rien", Action::Rien),
            ] {
                // Une touche spéciale ne peut pas être coupée.
                if a == Action::Rien && !m.signal.is_empty() {
                    continue;
                }
                if pill(ui, is(&a), name).clicked() && !is(&a) {
                    s.cfg.macros[i].action = a;
                }
            }
        });
        ui.add_space(4.0);
        match s.cfg.macros[i].action.clone() {
            Action::Touche { mods, vk } => {
                ui.horizontal(|ui| {
                    ui.label("Elle devient");
                    self.key_button(ui, s, Cap::Target(i), mods, vk);
                    if let Action::Touche { mods, vk } = &mut s.cfg.macros[i].action {
                        let old = *vk;
                        Self::extra_menu(ui, ("cible", i), vk);
                        if *vk != old {
                            *mods = 0;
                        }
                    }
                });
                if vk == 0 && self.cap != Some(Cap::Target(i)) {
                    dim(ui, "Clique sur « à choisir », puis appuie sur la touche ou clique dessus sur le clavier.");
                }
            }
            Action::Texte { .. } => {
                if let Action::Texte { text } = &mut s.cfg.macros[i].action {
                    ui.add(TextEdit::multiline(text).hint_text("Texte à écrire").char_limit(2000).desired_rows(3).desired_width(520.0).margin(Margin::symmetric(12, 9)));
                    dim(ui, "N'y mets pas de mot de passe : ce texte est enregistré en clair dans les réglages.");
                }
            }
            Action::Lancer { .. } => {
                if let Action::Lancer { path } = &mut s.cfg.macros[i].action {
                    ui.add(TextEdit::singleline(path).hint_text("C:\\Program Files\\…\\appli.exe, un dossier ou https://…").desired_width(520.0).margin(Margin::symmetric(12, 9)));
                }
            }
            Action::Suite { steps } => self.steps(ui, s, i, &steps),
            Action::Commande { action } => {
                ui.horizontal_wrapped(|ui| {
                    for (v, n) in HotAction::ALL {
                        if pill(ui, v == action, n).clicked() {
                            s.cfg.macros[i].action = Action::Commande { action: v };
                        }
                    }
                });
                dim(ui, if s.cfg.macros[i].global().is_some_and(|k| !s.refused.contains(&k)) { "Marche partout, même en jeu." } else { "Coupée en plein écran, sauf si tu l'autorises plus bas." });
            }
            Action::Rien => {
                dim(ui, "Pratique pour la touche Windows en plein jeu, ou Verr. Maj.");
            }
        }
        let m = &mut s.cfg.macros[i];
        if matches!(m.action, Action::Suite { .. }) {
            ui.horizontal_wrapped(|ui| {
                ui.label("Répéter");
                for (r, n) in [(Repeat::UneFois, "Une fois"), (Repeat::Tenue, "Tant que je tiens la touche"), (Repeat::Bascule, "Jusqu'au prochain appui")] {
                    if pill(ui, m.repeat == r, n).clicked() {
                        m.repeat = r;
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Active dans");
            ComboBox::from_id_salt(("profil", i)).selected_text(if m.profile.is_empty() { "Tous les profils" } else { &m.profile }).width(200.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut m.profile, String::new(), "Tous les profils");
                for n in names {
                    ui.selectable_value(&mut m.profile, n.clone(), n);
                }
            });
        });
        ui.add_space(6.0);
    }

    fn steps(&mut self, ui: &mut Ui, s: &mut State, i: usize, now: &[Step]) {
        let mut new = now.to_vec();
        let (mut remove, mut up) = (None, None);
        let recording = self.cap == Some(Cap::Record(i));
        if !recording {
            ScrollArea::vertical().id_salt(("etapes", i)).max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                for (n, st) in new.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        dim(ui, format!("{}.", n + 1));
                        match st {
                            Step::Pause { ms } => {
                                ui.label("Attendre");
                                ui.add(DragValue::new(ms).range(0..=macros::MAX_PAUSE).speed(5).suffix(" ms"));
                            }
                            Step::Texte { text } => {
                                ui.label("Écrire");
                                ui.add(TextEdit::singleline(text).desired_width(300.0).margin(Margin::symmetric(10, 7)));
                            }
                            o => {
                                ui.label(step_label(o));
                            }
                        }
                        if n > 0 && ui.add(Button::new(icon(icons::CHEVRON_UP, 14.0)).frame(false)).on_hover_text("Monter").clicked() {
                            up = Some(n);
                        }
                        if ui.add(Button::new(icon(icons::X, 14.0)).frame(false)).on_hover_text("Retirer").clicked() {
                            remove = Some(n);
                        }
                    });
                }
            });
        }
        if let Some(n) = up {
            new.swap(n, n - 1);
        }
        if let Some(n) = remove {
            new.remove(n);
        }
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            if recording {
                let n = s.captured.iter().filter(|c| c.1).count();
                ui.label(RichText::new(format!("Enregistrement : {}. Tape ta suite.", many(n, "touche", "touches"))).color(WARN));
                done = primary(ui, "Terminer").clicked();
                ui.ctx().request_repaint_after(Duration::from_millis(80));
            } else {
                if primary(ui, "Enregistrer mes touches").clicked() {
                    self.capture(s, Cap::Record(i));
                }
                ui.checkbox(&mut self.record_timing, "avec les délais");
                if self.cap == Some(Cap::Step(i)) {
                    ui.label(RichText::new("Appuie sur la touche…").color(WARN));
                } else if icon_button(ui, icons::PLUS, "Touche").clicked() {
                    self.capture(s, Cap::Step(i));
                }
                if icon_button(ui, icons::PLUS, "Pause").clicked() {
                    new.push(Step::Pause { ms: 200 });
                }
                if icon_button(ui, icons::PLUS, "Texte").clicked() {
                    new.push(Step::Texte { text: String::new() });
                }
                if !new.is_empty() && icon_button(ui, icons::TRASH_2, "Vider").clicked() {
                    new.clear();
                }
            }
        });
        if done {
            new.extend(macros::from_recording(&s.captured, self.record_timing));
            self.stop_capture(s);
        }
        new.truncate(macros::MAX_STEPS);
        if new != now {
            s.cfg.macros[i].action = Action::Suite { steps: new };
        }
    }
}

/// Résultat du test, à coller dans une conversation.
fn key_report(s: &State) -> String {
    use std::fmt::Write;
    let mut t = format!("Test des touches, OpenPeriph {}\n", crate::update::VERSION);
    let now = Instant::now();
    for r in &s.probe.rows {
        let name = if r.code != 0 { vk_name(r.code as u32) } else { "signal".into() };
        let _ = writeln!(t, "- {name} x{} : {:?}, vk {:02X}, balayage {}{:02X}, appareil {}, {}", r.hits, r.verdict(now), r.vk, if r.ext { "E0 " } else { "" }, r.scan, if r.dev.is_empty() { "inconnu" } else { &r.dev }, r.signal);
    }
    let _ = writeln!(t, "Ignorés (messages continus) : {}", s.probe.muted.join(", "));
    let _ = writeln!(t, "Logiciels en conflit : {}", s.conflicts.len());
    for (id, page, usage) in crate::platform::raw_devices() {
        let _ = writeln!(t, "- entrée {id} {page:04X}:{usage:04X}");
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releve_une_combinaison() {
        assert_eq!(combo(&[(0xA2, true, 0), (0xA0, true, 9), (0x41, true, 9)]), Some((6, 0x41)));
        assert_eq!(combo(&[(0xA2, true, 0)]), None, "on attend la suite");
        assert_eq!(combo(&[(0xA3, true, 0), (0xA3, false, 60)]), Some((0, 0xA3)));
        // La touche relâchée juste avant le relevé (clic au clavier) ne compte pas.
        assert_eq!(combo(&[(0x0D, false, 0), (0x14, true, 30)]), Some((0, 0x14)));
        assert_eq!(key_label(2, 0x43), "Ctrl + C");
        assert_eq!(combo(&[(0x13, true, 0)]), Some((0, 0x13)), "Pause seule");
    }
}
