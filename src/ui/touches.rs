//! Touches reprogrammées et macros, dans la page Touches.

use super::extra::vk_name;
use super::*;
use crate::config::HotAction;
use crate::macros::{self, Action, Macro, Repeat, Step, MODS};

/// Relevé en cours.
#[derive(Clone, Copy, PartialEq)]
pub enum Cap {
    /// Touche qui déclenche la macro.
    Trigger(usize),
    /// Touche envoyée à la place.
    Target(usize),
    Step(usize),
    Record(usize),
}

/// Touches absentes de la plupart des claviers, ou difficiles à relever.
const EXTRA: [(u16, &str); 19] = [
    (0xAF, "Volume plus"), (0xAE, "Volume moins"), (0xAD, "Son coupé"), (0xB3, "Lecture ou pause"), (0xB0, "Morceau suivant"), (0xB1, "Morceau précédent"), (0x2C, "Impr. écran"),
    (0x7C, "F13"), (0x7D, "F14"), (0x7E, "F15"), (0x7F, "F16"), (0x80, "F17"), (0x81, "F18"), (0x82, "F19"), (0x83, "F20"), (0x84, "F21"), (0x85, "F22"), (0x86, "F23"), (0x87, "F24"),
];

fn key_label(mods: u32, vk: u16) -> String {
    if vk == 0 {
        return "à choisir".into();
    }
    let name = EXTRA.iter().find(|e| e.0 == vk).map(|e| e.1.to_string()).unwrap_or_else(|| vk_name(vk as u32));
    MODS.iter().filter(|m| mods & m.0 != 0).map(|m| m.2.to_string()).chain([name]).collect::<Vec<_>>().join(" + ")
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
        Action::Suite { steps } => format!("joue {} étape(s)", steps.len()),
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
    fn key_button(&mut self, ui: &mut Ui, s: &mut State, c: Cap, mods: u32, vk: u16) {
        let busy = self.cap == Some(c);
        let t = if busy { "Appuie sur la touche…".to_string() } else { key_label(mods, vk) };
        if ui.button(RichText::new(t).color(if busy { WARN } else { TEXT }).font(semi(14.5))).on_hover_text("Cliquer, puis appuyer sur la touche").clicked() {
            if busy { self.stop_capture(s) } else { self.capture(s, c) }
        }
    }

    fn extra_menu(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, vk: &mut u16) {
        ComboBox::from_id_salt(id).selected_text("Autres touches").width(150.0).show_ui(ui, |ui| {
            for (v, n) in EXTRA {
                if ui.selectable_label(*vk == v, n).clicked() {
                    *vk = v;
                }
            }
        });
    }

    pub(super) fn macros(&mut self, ui: &mut Ui, s: &mut State) {
        if self.cap.is_some() && !s.capture {
            self.cap = None; // la fenêtre a perdu le premier plan
        }
        // Relevé terminé : on range la touche au bon endroit.
        if let (Some(c), Some((mods, vk))) = (self.cap.filter(|c| !matches!(c, Cap::Record(_))), combo(&s.captured)) {
            match c {
                Cap::Trigger(i) => {
                    if let Some(m) = s.cfg.macros.get_mut(i) {
                        (m.mods, m.vk) = (mods, vk);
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
                Cap::Record(_) => {}
            }
            self.stop_capture(s);
        }

        card(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, "Touches reprogrammées et macros");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, "Ajouter").clicked() {
                        s.cfg.macros.push(Macro { action: Action::Touche { mods: 0, vk: 0 }, ..Default::default() });
                        self.open_macro = Some(s.cfg.macros.len() - 1);
                    }
                });
            });
            dim(ui, "Une touche peut en devenir une autre, écrire un texte, ouvrir un programme ou jouer une suite. Fermer OpenPeriph remet le clavier comme avant.");
            let mut remove = None;
            for i in 0..s.cfg.macros.len() {
                ui.separator();
                let m = &mut s.cfg.macros[i];
                let open = self.open_macro == Some(i);
                ui.horizontal(|ui| {
                    toggle(ui, &mut m.on, "Macro active");
                    ui.label(RichText::new(key_label(m.mods, m.vk)).font(semi(15.0)));
                    ui.label(icon(icons::ARROW_RIGHT, 14.0).color(DIM));
                    ui.label(summary(&m.action));
                    if !m.profile.is_empty() {
                        if s.cfg.profiles.iter().any(|p| p.name == m.profile) {
                            dim(ui, format!("profil {}", m.profile));
                        } else {
                            ui.label(RichText::new("inactive : son profil n'existe plus").color(WARN));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icons::TRASH_2, "").on_hover_text("Supprimer").clicked() {
                            remove = Some(i);
                        }
                        if ui.button(if open { "Fermer" } else { "Modifier" }).clicked() {
                            self.open_macro = if open { None } else { Some(i) };
                        }
                    });
                });
                if open {
                    self.macro_editor(ui, s, i);
                }
            }
            if let Some(i) = remove {
                s.cfg.macros.remove(i);
                self.open_macro = None;
                self.stop_capture(s);
            }
        });
        card(ui, |ui| {
            switch(
                ui,
                &mut s.cfg.settings.macros_in_game,
                "Garder ces touches dans les jeux",
                "Désactivé, OpenPeriph cesse complètement d'écouter le clavier dès qu'un programme est en plein écran. Certains jeux en ligne interdisent les macros et peuvent bannir un compte : lis leurs règles avant d'activer.",
            );
            if s.cfg.settings.macros_in_game {
                ui.label(RichText::new("Les macros restent actives en jeu.").color(WARN));
            }
            dim(ui, "Un jeu en fenêtre n'est pas reconnu comme un jeu : coupe tes macros ou limite-les à un profil. Une macro ne marche pas non plus dans un programme lancé en administrateur.");
        });
    }

    fn macro_editor(&mut self, ui: &mut Ui, s: &mut State, i: usize) {
        let names: Vec<String> = s.cfg.profiles.iter().map(|p| p.name.clone()).collect();
        let m = s.cfg.macros[i].clone();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Quand j'appuie sur");
            self.key_button(ui, s, Cap::Trigger(i), m.mods, m.vk);
            let mut vk = m.vk;
            Self::extra_menu(ui, ("declencheur", i), &mut vk);
            if vk != m.vk {
                (s.cfg.macros[i].vk, s.cfg.macros[i].mods) = (vk, 0);
            }
        });
        dim(ui, "Pour un bouton de souris : donne-lui F13 à F24 dans la page Souris, puis choisis la même touche ici.");
        ui.horizontal_wrapped(|ui| {
            let is = |a: &Action| std::mem::discriminant(a) == std::mem::discriminant(&m.action);
            for (name, a) in [
                ("Une autre touche", Action::Touche { mods: 0, vk: 0 }),
                ("Un texte", Action::Texte { text: String::new() }),
                ("Un programme", Action::Lancer { path: String::new() }),
                ("Une suite", Action::Suite { steps: vec![] }),
                ("Une commande d'OpenPeriph", Action::Commande { action: HotAction::Lumieres }),
                ("Rien", Action::Rien),
            ] {
                if pill(ui, is(&a), name).clicked() && !is(&a) {
                    s.cfg.macros[i].action = a;
                }
            }
        });
        ui.add_space(4.0);
        match s.cfg.macros[i].action.clone() {
            Action::Touche { mods, vk } => {
                ui.horizontal(|ui| {
                    ui.label("Envoyer");
                    self.key_button(ui, s, Cap::Target(i), mods, vk);
                    if let Action::Touche { mods, vk } = &mut s.cfg.macros[i].action {
                        let old = *vk;
                        Self::extra_menu(ui, ("cible", i), vk);
                        if *vk != old {
                            *mods = 0;
                        }
                    }
                });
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
                let mut a = action;
                ComboBox::from_id_salt(("commande", i)).selected_text(HotAction::ALL.iter().find(|x| x.0 == a).map_or("", |x| x.1)).width(300.0).show_ui(ui, |ui| {
                    for (v, n) in HotAction::ALL {
                        ui.selectable_value(&mut a, v, n);
                    }
                });
                s.cfg.macros[i].action = Action::Commande { action: a };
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
                ui.label(RichText::new(format!("Enregistrement : {n} touche(s). Tape ta suite.")).color(WARN));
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
    }
}
