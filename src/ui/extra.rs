//! Pages Écran et Raccourcis, et boutons enregistrés dans la souris.

use super::*;
use crate::config::{HotAction, Hotkey, OledPage, Profile};
use crate::device::{Action, Onboard, ScreenBits, SCREEN_H, SCREEN_W};
use crate::engine;
use crate::state::Job;

/// Modification en cours des boutons de la souris.
pub struct Draft {
    key: String,
    /// Ce que contenait la souris quand la modification a commencé.
    base: Onboard,
    new: Onboard,
    /// Bouton qui attend une combinaison de touches.
    capture: Option<usize>,
    confirm: bool,
}

// ------------------------------------------------------------------- Touches

/// Codes HID : indépendants de la langue du clavier.
fn hid(k: Key) -> Option<u8> {
    use Key::*;
    Some(match k {
        A => 4, B => 5, C => 6, D => 7, E => 8, F => 9, G => 10, H => 11, I => 12, J => 13, K => 14, L => 15, M => 16,
        N => 17, O => 18, P => 19, Q => 20, R => 21, S => 22, T => 23, U => 24, V => 25, W => 26, X => 27, Y => 28, Z => 29,
        Num1 => 30, Num2 => 31, Num3 => 32, Num4 => 33, Num5 => 34, Num6 => 35, Num7 => 36, Num8 => 37, Num9 => 38, Num0 => 39,
        Enter => 0x28, Escape => 0x29, Backspace => 0x2A, Tab => 0x2B, Space => 0x2C, Minus => 0x2D, Equals => 0x2E,
        OpenBracket => 0x2F, CloseBracket => 0x30, Backslash => 0x31, Semicolon => 0x33, Quote => 0x34, Backtick => 0x35,
        Comma => 0x36, Period => 0x37, Slash => 0x38,
        F1 => 0x3A, F2 => 0x3B, F3 => 0x3C, F4 => 0x3D, F5 => 0x3E, F6 => 0x3F, F7 => 0x40, F8 => 0x41, F9 => 0x42,
        F10 => 0x43, F11 => 0x44, F12 => 0x45,
        Insert => 0x49, Home => 0x4A, PageUp => 0x4B, Delete => 0x4C, End => 0x4D, PageDown => 0x4E,
        ArrowRight => 0x4F, ArrowLeft => 0x50, ArrowDown => 0x51, ArrowUp => 0x52,
        _ => return None,
    })
}

fn hid_name(code: u8) -> String {
    match code {
        4..=29 => ((b'A' + code - 4) as char).to_string(),
        30..=38 => (code - 29).to_string(),
        39 => "0".into(),
        0x3A..=0x45 => format!("F{}", code - 0x39),
        0x68..=0x73 => format!("F{}", code - 0x68 + 13),
        0x28 => "Entrée".into(),
        0x29 => "Échap".into(),
        0x2A => "Retour arrière".into(),
        0x2B => "Tab".into(),
        0x2C => "Espace".into(),
        0x46 => "Impr. écran".into(),
        0x49 => "Inser".into(),
        0x4A => "Début".into(),
        0x4B => "Page préc.".into(),
        0x4C => "Suppr".into(),
        0x4D => "Fin".into(),
        0x4E => "Page suiv.".into(),
        0x4F => "Droite".into(),
        0x50 => "Gauche".into(),
        0x51 => "Bas".into(),
        0x52 => "Haut".into(),
        c => format!("touche {c:#04X}"),
    }
}

/// Codes virtuels de Windows, pour les raccourcis globaux.
fn vk(k: Key) -> Option<u32> {
    use Key::*;
    Some(match k {
        Enter => 0x0D, Escape => 0x1B, Backspace => 0x08, Tab => 0x09, Space => 0x20,
        PageUp => 0x21, PageDown => 0x22, End => 0x23, Home => 0x24, ArrowLeft => 0x25, ArrowUp => 0x26, ArrowRight => 0x27,
        ArrowDown => 0x28, Insert => 0x2D, Delete => 0x2E,
        _ => match hid(k)? {
            c @ 4..=29 => 0x41 + c as u32 - 4,
            39 => 0x30,
            c @ 30..=38 => 0x31 + c as u32 - 30,
            c @ 0x3A..=0x45 => 0x70 + c as u32 - 0x3A,
            _ => return None,
        },
    })
}

pub(super) fn vk_name(v: u32) -> String {
    let h = match v {
        0x41..=0x5A | 0x30..=0x39 => return char::from_u32(v).unwrap_or('?').to_string(),
        0x70..=0x87 => return format!("F{}", v - 0x6F),
        0x0D => 0x28, 0x1B => 0x29, 0x08 => 0x2A, 0x09 => 0x2B, 0x20 => 0x2C,
        0x21 => 0x4B, 0x22 => 0x4E, 0x23 => 0x4D, 0x24 => 0x4A, 0x25 => 0x50, 0x26 => 0x52, 0x27 => 0x4F, 0x28 => 0x51, 0x2D => 0x49, 0x2E => 0x4C,
        0xA0 => return "Maj gauche".into(),
        0xA1 => return "Maj droite".into(),
        0xA2 => return "Ctrl gauche".into(),
        0xA3 => return "Ctrl droite".into(),
        0xA4 => return "Alt".into(),
        0xA5 => return "Alt Gr".into(),
        0x5B => return "Win gauche".into(),
        0x5C => return "Win droite".into(),
        0x14 => return "Verr. Maj".into(),
        _ => return crate::platform::key_name(v as u16).unwrap_or_else(|| format!("touche {v:#04X}")),
    };
    hid_name(h)
}

/// Prochaine touche enfoncée. `physical` : sa position plutôt que son symbole.
fn pressed(ui: &Ui, physical: bool) -> Option<(Modifiers, Key)> {
    ui.input_mut(|i| {
        let ctrl = Modifiers { ctrl: true, command: true, ..i.modifiers };
        let mut hit = None;
        i.events.retain(|e| {
            let (m, k) = match e {
                Event::Key { key, physical_key, pressed: true, repeat: false, modifiers } => (*modifiers, if physical { physical_key.unwrap_or(*key) } else { *key }),
                // egui transforme ces combinaisons en commandes d'édition.
                Event::Copy => (ctrl, Key::C),
                Event::Cut => (ctrl, Key::X),
                Event::Paste(_) => (ctrl, Key::V),
                _ => return true,
            };
            // Ctrl, Maj et Alt arrivent aussi comme des touches : on attend la suite.
            if hit.is_none() && hid(k).is_some() {
                hit = Some((m, k));
            }
            false
        });
        hit
    })
}

// ------------------------------------------------------------------- Boutons

const MOUSE: [(u8, &str); 5] = [(1, "Clic gauche"), (2, "Clic droit"), (3, "Clic du milieu"), (4, "Précédent"), (5, "Suivant")];
const SPECIAL: [(u8, &str); 8] = [
    (3, "DPI plus haut"),
    (4, "DPI plus bas"),
    (5, "Faire défiler les DPI"),
    (6, "DPI de départ"),
    (7, "Mode précision (maintenir)"),
    (1, "Molette vers la gauche"),
    (2, "Molette vers la droite"),
    (10, "Changer de profil interne"),
];
const MEDIA: [(u16, &str); 8] = [
    (0xCD, "Lecture / pause"),
    (0xB5, "Morceau suivant"),
    (0xB6, "Morceau précédent"),
    (0xB7, "Arrêter la musique"),
    (0xE9, "Volume plus haut"),
    (0xEA, "Volume plus bas"),
    (0xE2, "Couper le son"),
    (0x192, "Calculatrice"),
];
/// Ordre des boutons de la G502 d'après libratbag. À confirmer sur la vraie souris.
const G502: [&str; 11] =
    ["Gauche", "Droit", "Molette (clic)", "Pouce arrière", "Pouce avant", "Précision (pouce)", "Index, DPI −", "Index, DPI +", "Derrière la molette", "Molette à gauche", "Molette à droite"];

pub fn action_name(a: &Action) -> String {
    let find = |l: &[(u8, &str)], v: u8| l.iter().find(|x| x.0 == v).map(|x| x.1.to_string());
    match *a {
        Action::Mouse(n) => find(&MOUSE, n).unwrap_or_else(|| format!("Bouton {n}")),
        Action::Special(n) => find(&SPECIAL, n).unwrap_or_else(|| format!("Fonction interne {n}")),
        Action::Media(n) => MEDIA.iter().find(|x| x.0 == n).map_or_else(|| format!("Média {n:#X}"), |x| x.1.into()),
        Action::Key { mods, key } => {
            let mut v: Vec<String> = [(1, "Ctrl"), (2, "Maj"), (4, "Alt"), (8, "Win")].iter().filter(|m| mods & m.0 != 0).map(|m| m.1.to_string()).collect();
            v.push(hid_name(key));
            v.join(" + ")
        }
        Action::Disabled => "Désactivé".into(),
        Action::Raw(_) => "Macro existante (conservée)".into(),
    }
}

impl App {
    /// Carte des boutons, dans la page Souris.
    pub(super) fn buttons(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(v) = s.devices.iter_mut().find(|d| d.desc.key == self.selected && d.desc.vendor == "Logitech" && d.desc.host_mode.is_some()) else { return };
        let key = v.desc.key.clone();
        card(ui, |ui| {
            title(ui, "Boutons et DPI enregistrés dans la souris");
            dim(ui, "Ces réglages restent dans la souris : ils marchent même quand OpenPeriph est fermé, et sur un autre PC.");
            ui.add_space(4.0);
            let ask = |v: &mut crate::state::DevView, jobs: &mut Vec<(String, Job)>, j: Job| {
                v.busy = true;
                jobs.push((v.desc.key.clone(), j));
            };
            let got = match &v.onboard {
                None => {
                    let t = if v.busy { "Lecture en cours…" } else { "Lire la souris" };
                    if ui.add_enabled_ui(!v.busy, |ui| primary(ui, t)).inner.clicked() {
                        ask(v, &mut s.jobs, Job::ReadOnboard);
                    }
                    return;
                }
                Some(Err(e)) => {
                    ui.add(Label::new(RichText::new(format!("La mémoire de la souris n'a pas répondu comme prévu : {e}")).color(WARN)).wrap());
                    if ui.add_enabled_ui(!v.busy, |ui| icon_button(ui, icons::REFRESH_CW, "Relire la souris")).inner.clicked() {
                        ask(v, &mut s.jobs, Job::ReadOnboard);
                    }
                    return;
                }
                Some(Ok(p)) => p.clone(),
            };
            // La souris vient d'être lue ou écrite : on repart de son contenu.
            if self.draft.as_ref().is_none_or(|d| d.key != key || d.base != got) {
                self.draft = Some(Draft { key: key.clone(), base: got.clone(), new: got, capture: None, confirm: false });
            }
            let Some(d) = &mut self.draft else { return };
            if let Some(i) = d.capture {
                if let Some((m, k)) = pressed(ui, true) {
                    if let Some(code) = hid(k) {
                        d.new.buttons[i] = Action::Key { mods: m.ctrl as u8 | (m.shift as u8) << 1 | (m.alt as u8) << 2, key: code };
                    }
                    d.capture = None;
                }
            }
            let n = d.new.buttons.len();
            ui.columns(2, |c| {
                for i in 0..n {
                    let ui = &mut c[usize::from(i >= n.div_ceil(2))];
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(138.0, 32.0), Sense::hover());
                        let name = if n == G502.len() { G502[i].to_string() } else { format!("Bouton {}", i + 1) };
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(14.0), DIM);
                        let b = &mut d.new.buttons[i];
                        let changed = *b != d.base.buttons[i];
                        let text = if d.capture == Some(i) { "Appuie sur une touche…".to_string() } else { action_name(b) };
                        let text = RichText::new(text).color(if changed || d.capture == Some(i) { WARN } else { TEXT });
                        ComboBox::from_id_salt(("bouton", i)).selected_text(text).width(ui.available_width() - 6.0).height(380.0).show_ui(ui, |ui| {
                            let mut group = |ui: &mut Ui, name: &str, l: Vec<(Action, &str)>| {
                                ui.label(RichText::new(name).color(DIM).size(12.5));
                                for (a, t) in l {
                                    ui.selectable_value(b, a, t);
                                }
                                ui.add_space(4.0);
                            };
                            group(ui, "Souris", MOUSE.map(|x| (Action::Mouse(x.0), x.1)).to_vec());
                            group(ui, "DPI et molette", SPECIAL.map(|x| (Action::Special(x.0), x.1)).to_vec());
                            group(ui, "Musique et son", MEDIA.map(|x| (Action::Media(x.0), x.1)).to_vec());
                            ui.label(RichText::new("Clavier").color(DIM).size(12.5));
                            if ui.selectable_label(false, "Choisir une touche ou un raccourci…").clicked() {
                                d.capture = Some(i);
                            }
                            for f in 0..12u8 {
                                let a = Action::Key { mods: 0, key: 0x68 + f };
                                let t = action_name(&a);
                                ui.selectable_value(b, a, t);
                            }
                            ui.add_space(4.0);
                            ui.selectable_value(b, Action::Disabled, "Désactivé");
                        });
                    });
                }
            });
            ui.add_space(8.0);
            ui.label("Paliers de DPI");
            let (min, max) = v.desc.dpi.as_ref().map_or((100, 16000), |d| (d.min, d.max));
            ui.horizontal_wrapped(|ui| {
                for i in 0..5 {
                    let mut x = d.new.dpi[i];
                    ui.add(DragValue::new(&mut x).speed(20).range(0..=max).custom_formatter(|v, _| if v == 0.0 { "—".into() } else { format!("{v:.0}") }));
                    // 0 = palier inutilisé
                    d.new.dpi[i] = if x == 0 { 0 } else { (x / 50 * 50).max(min) };
                }
                dim(ui, "Glisse ou double-clique pour changer. 0 = palier vide.");
            });
            let used: Vec<usize> = (0..5).filter(|i| d.new.dpi[*i] != 0).collect();
            for (name, v) in [("Au démarrage", &mut d.new.default_dpi), ("En mode précision", &mut d.new.shift_dpi)] {
                ui.horizontal_wrapped(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(138.0, 32.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(14.0), DIM);
                    for &i in &used {
                        if pill(ui, *v as usize == i, d.new.dpi[i].to_string()).clicked() {
                            *v = i as u8;
                        }
                    }
                });
            }
            ui.add_space(8.0);
            let dirty = d.new != d.base;
            let problem = if !d.new.buttons.contains(&Action::Mouse(1)) {
                Some("Garde au moins un bouton pour le clic gauche.")
            } else if d.new.dpi.get(d.new.default_dpi as usize).is_none_or(|v| *v == 0) {
                Some("Choisis un palier de DPI pour le démarrage.")
            } else {
                None
            };
            if let Some(p) = problem {
                ui.label(RichText::new(p).color(WARN));
            }
            d.confirm &= dirty;
            ui.horizontal(|ui| {
                if v.busy {
                    ui.add(Spinner::new());
                    ui.label("Écriture et vérification… Ne débranche pas la souris.");
                    return;
                }
                let t = if d.confirm { "Oui, écrire dans la souris" } else { "Enregistrer dans la souris" };
                if ui.add_enabled_ui(dirty && problem.is_none(), |ui| primary(ui, t)).inner.clicked() {
                    if d.confirm {
                        ask(v, &mut s.jobs, Job::WriteOnboard(Box::new(d.new.clone())));
                    }
                    d.confirm = !d.confirm;
                }
                if dirty && ui.button("Annuler").clicked() {
                    d.new = d.base.clone();
                    d.confirm = false;
                }
                if !dirty && icon_button(ui, icons::REFRESH_CW, "Relire").clicked() {
                    ask(v, &mut s.jobs, Job::ReadOnboard);
                    self.backups = None;
                }
            });
            dim(ui, "Avant chaque écriture, OpenPeriph garde une copie exacte de l'ancien contenu, puis relit la souris pour vérifier.");
            let list = self.backups.get_or_insert_with(|| (Instant::now(), engine::list_backups(&key)));
            if list.0.elapsed() > Duration::from_secs(3) {
                *list = (Instant::now(), engine::list_backups(&key));
            }
            if !list.1.is_empty() {
                let mut pick = None;
                ComboBox::from_id_salt("copies").selected_text("Restaurer une copie…").width(230.0).show_ui(ui, |ui| {
                    for f in &list.1 {
                        let name = f.file_stem().map(|n| n.to_string_lossy().splitn(3, '_').nth(2).unwrap_or("copie").replace('_', " à ")).unwrap_or_default();
                        if ui.selectable_label(false, name).clicked() {
                            pick = Some(f.clone());
                        }
                    }
                });
                if let Some(f) = pick {
                    match std::fs::read(&f).ok().and_then(|b| crate::drivers::logitech::from_backup(&b, d.base.buttons.len())) {
                        Some(p) => {
                            // Rien n'est écrit tant qu'on n'a pas cliqué sur Enregistrer.
                            d.new = p;
                            self.toast = Some(("Copie chargée : vérifie, puis enregistre dans la souris".into(), Instant::now()));
                        }
                        None => self.toast = Some(("Cette copie est illisible".into(), Instant::now())),
                    }
                }
            }
        });
    }

    // --------------------------------------------------------------- Écran
    pub(super) fn oled(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Écran du clavier", "Choisis ce que montre le petit écran de ton clavier Apex.");
        if !s.devices.iter().any(|d| d.desc.screen) {
            empty(ui, icons::MONITOR, "Aucun clavier avec écran détecté", "Cette page sert aux Apex 5, Apex 7 et Apex Pro de première génération.");
            return;
        }
        let w = ui.available_width();
        let k = (w / (SCREEN_W as f32 + 14.0)).min(5.0).floor().max(3.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, SCREEN_H as f32 * k + 44.0), Sense::hover());
        ui.painter().rect_filled(r, 14, Color32::from_rgb(0x11, 0x13, 0x1C));
        let q = Rect::from_center_size(r.center(), vec2(SCREEN_W as f32, SCREEN_H as f32) * k);
        ui.painter().rect_filled(q.expand(8.0), 6, Color32::BLACK);
        if let Some(b) = &s.oled_frame {
            screen(ui.painter(), q, k, b);
        }
        ui.add_space(8.0);
        let o = &mut s.cfg.oled;
        card(ui, |ui| {
            switch(ui, &mut o.on, "Afficher les pages d'OpenPeriph", "L'écran s'éteint avec les lumières et pendant ton absence. L'image bouge d'un pixel chaque minute pour ménager l'écran.");
            if o.on {
                setting(ui, "Durée de chaque page", "", |ui| {
                    ComboBox::from_id_salt("durée").selected_text(format!("{} secondes", o.seconds)).width(150.0).show_ui(ui, |ui| {
                        for v in [3, 5, 8, 15, 30, 60] {
                            ui.selectable_value(&mut o.seconds, v, format!("{v} secondes"));
                        }
                    });
                });
            }
        });
        card(ui, |ui| {
            title(ui, "Pages, dans l'ordre");
            let mut act = None;
            let n = o.pages.len();
            for (i, p) in o.pages.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = OledPage::ALL.iter().find(|x| x.0 == *p).map_or("", |x| x.1);
                    let (r, _) = ui.allocate_exact_size(vec2(190.0, 32.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, format!("{}.  {name}", i + 1), FontId::proportional(14.5), TEXT);
                    if ui.add_enabled_ui(i > 0, |ui| icon_button(ui, icons::CHEVRON_UP, "")).inner.on_hover_text("Monter").clicked() {
                        act = Some((i, -1));
                    }
                    if ui.add_enabled_ui(i + 1 < n, |ui| icon_button(ui, icons::CHEVRON_DOWN, "")).inner.on_hover_text("Descendre").clicked() {
                        act = Some((i, 1));
                    }
                    if icon_button(ui, icons::X, "").on_hover_text("Retirer").clicked() {
                        act = Some((i, 0));
                    }
                });
            }
            match act {
                Some((i, 0)) => {
                    o.pages.remove(i);
                }
                Some((i, d)) => o.pages.swap(i, (i as i32 + d) as usize),
                None => {}
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (p, name) in OledPage::ALL {
                    if !o.pages.contains(&p) && icon_button(ui, icons::PLUS, name).clicked() {
                        o.pages.push(p);
                    }
                }
            });
        });
        if o.pages.contains(&OledPage::Texte) {
            card(ui, |ui| {
                title(ui, "Texte");
                ui.add(TextEdit::singleline(&mut o.text).char_limit(120).desired_width(420.0).margin(Margin::symmetric(12, 9)));
            });
        }
        card(ui, |ui| {
            title(ui, "Image");
            dim(ui, "Glisse une image (PNG, JPG, GIF, BMP ou WebP) dans la fenêtre. OpenPeriph la recadre en 128 × 40 et la convertit en noir et blanc.");
        });
    }

    // ---------------------------------------------------------- Raccourcis
    pub(super) fn hotkeys(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Touches", "Des raccourcis pour OpenPeriph, et un nouveau rôle pour les touches de ton clavier.");
        self.macros(ui, s);
        if let Some(a) = self.hot_capture {
            if let Some((m, k)) = pressed(ui, false) {
                let mods = m.alt as u32 | (m.ctrl as u32) << 1 | (m.shift as u32) << 2;
                match vk(k) {
                    _ if k == Key::Escape && mods == 0 => self.hot_capture = None,
                    // Sans Ctrl ni Alt, la touche ne servirait plus à écrire.
                    Some(v) if mods & 3 != 0 || (0x70..=0x87).contains(&v) => {
                        s.cfg.hotkeys.retain(|h| h.action != a && (h.mods, h.vk) != (mods, v));
                        s.cfg.hotkeys.push(Hotkey { action: a, mods, vk: v });
                        self.hot_capture = None;
                    }
                    Some(_) => self.say("Ajoute Ctrl ou Alt à la combinaison"),
                    None => self.say("Cette touche n'est pas offerte"),
                }
            }
        }
        card(ui, |ui| {
            title(ui, "Raccourcis d'OpenPeriph");
            dim(ui, "Ils marchent partout dans Windows, même en jeu.");
            for (a, name) in HotAction::ALL {
                let found = s.cfg.hotkeys.iter().position(|h| h.action == a);
                let bad = found.is_some_and(|i| s.bad_hotkeys.contains(&i));
                let help = if bad { "Un autre programme utilise déjà cette combinaison." } else { "" };
                let mut remove = false;
                setting(ui, name, help, |ui| {
                    if found.is_some() {
                        remove = icon_button(ui, icons::X, "").on_hover_text("Retirer").clicked();
                    }
                    let t = match found.map(|i| s.cfg.hotkeys[i]) {
                        _ if self.hot_capture == Some(a) => "Appuie sur les touches…".into(),
                        Some(h) => {
                            let mut v: Vec<String> = [(2, "Ctrl"), (1, "Alt"), (4, "Maj")].iter().filter(|m| h.mods & m.0 != 0).map(|m| m.1.to_string()).collect();
                            v.push(vk_name(h.vk));
                            v.join(" + ")
                        }
                        None => "Choisir".into(),
                    };
                    let c = if bad || self.hot_capture == Some(a) { WARN } else { TEXT };
                    if ui.button(RichText::new(t).color(c)).clicked() {
                        self.hot_capture = if self.hot_capture == Some(a) { None } else { Some(a) };
                    }
                });
                if remove {
                    s.cfg.hotkeys.retain(|h| h.action != a);
                }
            }
        });
        dim(ui, "Astuce : dans la page Souris, donne F13 à F24 à un bouton. Presque aucun clavier n'a ces touches : elles ne gênent rien dans tes jeux.");
    }

    /// Fichiers glissés dans la fenêtre : un profil partagé ou une image pour l'écran.
    pub(super) fn dropped(&mut self, ctx: &egui::Context, s: &mut State) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        for f in files.iter().map(|f| f.path()) {
            let r = if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")) {
                std::fs::read_to_string(f).map_err(|e| e.to_string()).and_then(|t| {
                    if let Ok(e) = crate::config::SavedEffect::import(&t) {
                        let name = e.effect_name.clone();
                        s.cfg.effects.retain(|x| x.effect_name != name);
                        s.cfg.effects.push(e);
                        self.page = Page::Lights;
                        return Ok(format!("Effet « {name} » ajouté à Mes effets"));
                    }
                    let p = Profile::import(&t)?;
                    let name = p.name.clone();
                    s.cfg.profiles.push(p);
                    s.cfg.active = s.cfg.profiles.len() - 1;
                    s.auto_profile = None;
                    self.page = Page::Profiles;
                    Ok(format!("Profil « {name} » ajouté"))
                })
            } else {
                crate::oled::from_image(f).and_then(|b| {
                    let dir = crate::config::Config::dir();
                    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("ecran.bin"), b)).map_err(|e| e.to_string())?;
                    s.oled_image = Some(b);
                    if !s.cfg.oled.pages.contains(&OledPage::Image) {
                        s.cfg.oled.pages.push(OledPage::Image);
                    }
                    self.page = Page::Oled;
                    Ok("Image ajoutée à l'écran".to_string())
                })
            };
            self.say(r.unwrap_or_else(|e| format!("Fichier non reconnu : {e}")));
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("glisser")));
            let r = ctx.content_rect();
            p.rect_filled(r, 0, Color32::from_black_alpha(190));
            p.text(r.center(), Align2::CENTER_CENTER, "Dépose un profil, un effet (.toml) ou une image pour l'écran du clavier", semi(19.0), TEXT);
        }
    }
}

fn screen(p: &Painter, r: Rect, k: f32, b: &ScreenBits) {
    let mut m = Mesh::default();
    for i in 0..SCREEN_W * SCREEN_H {
        if b[i / 8] & (0x80 >> (i % 8)) != 0 {
            let q = r.min + vec2((i % SCREEN_W) as f32, (i / SCREEN_W) as f32) * k;
            m.add_colored_rect(Rect::from_min_size(q, Vec2::splat(k - 0.6)), Color32::from_rgb(0xE8, 0xF1, 0xFF));
        }
    }
    p.add(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_des_touches() {
        assert_eq!(action_name(&Action::Key { mods: 3, key: hid(Key::T).unwrap() }), "Ctrl + Maj + T");
        assert_eq!(action_name(&Action::Key { mods: 0, key: 0x68 }), "F13");
        assert_eq!((vk(Key::A), vk(Key::Num0), vk(Key::Num9), vk(Key::F12)), (Some(0x41), Some(0x30), Some(0x39), Some(0x7B)));
        assert_eq!((vk_name(0x26).as_str(), vk_name(0x7B).as_str(), vk_name(0x4C).as_str()), ("Haut", "F12", "L"));
        assert_eq!(vk(Key::Semicolon), None);
    }
}
