//! Page Souris : sensibilité, paliers du bouton de DPI et témoins du côté.

use super::*;
use crate::device::{DeviceDesc, Side};
use crate::state::Job;

/// Nom d'un bouton de souris, d'après sa place dans la mémoire interne.
fn button_name(d: &DeviceDesc, b: u8) -> String {
    if d.mouse.buttons as usize == extra::G502.len() && d.name.contains("G502") { extra::G502[b as usize % extra::G502.len()].into() } else { format!("Bouton {}", b + 1) }
}

/// Un palier : clic pour l'utiliser, × pour l'enlever.
fn chip(ui: &mut Ui, on: bool, text: &str, removable: bool) -> (bool, bool) {
    let fg = if on { on_accent() } else { TEXT };
    let g = ui.painter().layout_no_wrap(text.into(), semi(14.5), fg);
    let w = g.size().x + if removable { 46.0 } else { 28.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Palier de {text} DPI")));
    let bg = if on { accent() } else if resp.hovered() { blend(RAISED, TEXT, 0.12) } else { RAISED };
    ui.painter().rect_filled(r, 16, bg);
    ui.painter().galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, fg);
    let mut gone = false;
    if removable {
        let x = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), vec2(24.0, 26.0));
        let c = ui.interact(x, resp.id.with("enlever"), Sense::click()).on_hover_text("Enlever ce palier").on_hover_cursor(CursorIcon::PointingHand);
        c.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Enlever le palier de {text} DPI")));
        ui.painter().text(x.center(), Align2::CENTER_CENTER, icons::X, icon_font(13.0), if c.hovered() { fg } else { fg.gamma_multiply(0.6) });
        gone = c.clicked();
    }
    let used = resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !gone;
    (used, gone)
}

impl App {
    /// Sensibilité et paliers.
    pub(super) fn dpi_cards(&mut self, ui: &mut Ui, s: &mut State, desc: &DeviceDesc) {
        let cur = s.current();
        let Some(d) = &desc.dpi else {
            card(ui, |ui| {
                title(ui, "Sensibilité (DPI)");
                dim(ui, "OpenPeriph ne peut pas régler les DPI de cette souris. Son bouton de DPI continue de marcher comme d'habitude.");
            });
            return;
        };
        let m = &desc.mouse;
        // Un bouton de la souris a pu changer la sensibilité sans prévenir.
        let busy = s.devices.iter().any(|v| v.desc.key == desc.key && v.busy);
        if !busy && self.looked.elapsed() > Duration::from_secs(1) {
            self.looked = Instant::now();
            s.jobs.push((desc.key.clone(), Job::Look));
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        let cfg = s.cfg.profiles[cur].device(&desc.key);
        let mut job = None;
        card(ui, |ui| {
            title(ui, "Sensibilité (DPI)");
            let mut dpi = cfg.dpi.unwrap_or(d.current);
            ui.label(RichText::new(format!("{dpi}")).font(display(38.0)));
            ui.spacing_mut().slider_width = ui.available_width() - 10.0;
            let max = if dpi > 6400 { d.max } else { d.max.min(6400) };
            let r = ui.add(Slider::new(&mut dpi, d.min..=max).step_by(d.step as f64).show_value(false));
            r.widget_info(|| WidgetInfo::slider(true, dpi as f64, "DPI"));
            let mut changed = r.changed();

            let own = !cfg.steps.is_empty();
            let mut list = if own {
                cfg.steps.clone()
            } else if !m.levels.is_empty() {
                m.levels.clone()
            } else {
                [400, 800, 1600, 3200].into_iter().filter(|v| (d.min..=d.max).contains(v)).collect()
            };
            list.sort_unstable();
            list.dedup();
            let before = list.clone();
            ui.add_space(4.0);
            ui.label("Paliers de DPI");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for v in before.iter().copied() {
                    let (used, gone) = chip(ui, v == dpi, &v.to_string(), before.len() > 1);
                    if used {
                        (dpi, changed) = (v, true);
                    }
                    if gone {
                        list.retain(|x| *x != v);
                    }
                }
                if !list.contains(&dpi) && list.len() < 5 && icon_button(ui, icons::PLUS, &format!("Ajouter {dpi}")).clicked() {
                    list.push(dpi);
                    list.sort_unstable();
                }
            });
            if list != before {
                cfg.steps = list.clone();
            }
            let hears = m.buttons > 0;
            let help = match (own, hears, m.store) {
                (true, true, _) => "Le bouton de DPI de ta souris passe d'un palier à l'autre, en boucle, tant qu'OpenPeriph est ouvert.",
                (false, true, _) => "Ce sont les paliers de ta souris. Règle la sensibilité puis ajoute-la comme palier, ou enlève ceux dont tu ne veux pas.",
                (_, false, true) => "Enregistre ces paliers dans la souris pour que son bouton de DPI les utilise.",
                _ => "Clique sur un palier, ou donne un raccourci à « Palier de DPI suivant » dans Touches et macros : cette souris ne laisse pas OpenPeriph changer les paliers de son propre bouton.",
            };
            dim(ui, help);
            ui.horizontal_wrapped(|ui| {
                let differs = m.store && { let mut l = m.levels.clone(); l.sort_unstable(); l != list };
                if differs {
                    let t = if self.levels_ask { "Oui, écrire dans la souris" } else { "Enregistrer dans la souris" };
                    let hint = "Les paliers marchent alors même sans OpenPeriph. Ceux d'avant sont gardés en copie.";
                    if ui.add_enabled_ui(!busy, |ui| if self.levels_ask { primary(ui, t) } else { icon_button(ui, icons::SAVE, t) }).inner.on_hover_text(hint).clicked() {
                        if self.levels_ask {
                            job = Some(Job::Levels(list.clone()));
                        }
                        self.levels_ask = !self.levels_ask;
                    }
                } else {
                    self.levels_ask = false;
                }
                if own && !m.levels.is_empty() && icon_button(ui, icons::UNDO_2, "Reprendre ceux de la souris").clicked() {
                    cfg.steps.clear();
                    self.levels_ask = false;
                }
                if cfg.dpi.is_some() && ui.button("Laisser la souris décider").on_hover_text("OpenPeriph n'impose plus de sensibilité").clicked() {
                    cfg.dpi = None;
                    changed = false;
                }
            });
            if changed {
                cfg.dpi = Some(dpi);
            }
            if cfg.dpi.is_some_and(|v| v.abs_diff(d.current) > d.step) && !changed {
                dim(ui, format!("La souris indique {} DPI.", d.current));
            }
            if desc.vendor == "Razer" {
                dim(ui, "Une souris Razer garde la sensibilité, même sans OpenPeriph. Elle est envoyée une seule fois, quand tu lâches le curseur.");
            }
        });

        if m.buttons > 0 {
            card(ui, |ui| {
                title(ui, "Bouton de DPI");
                let names: Vec<String> = m.dpi_buttons.iter().filter(|b| Some(**b) != cfg.step_button).chain(cfg.step_button.iter()).map(|b| button_name(desc, *b)).collect();
                if names.is_empty() {
                    dim(ui, "Aucun bouton ne change les DPI dans le profil de ta souris. Choisis-en un ici.");
                } else {
                    dim(ui, format!("Change de palier : {}.", names.join(" et ")));
                }
                ui.add_space(4.0);
                match self.step_wait {
                    Some(n) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Appuie sur un bouton de la souris…").color(WARN));
                            if ui.button("Annuler").clicked() {
                                self.step_wait = None;
                            }
                        });
                        dim(ui, "Les clics gauche et droit ne comptent pas.");
                        ui.ctx().request_repaint_after(Duration::from_millis(50));
                        if let Some(b) = m.last.filter(|b| m.heard != n && *b > 1) {
                            self.step_wait = None;
                            cfg.step_button = (!m.dpi_buttons.contains(&b)).then_some(b);
                        }
                    }
                    None => {
                        ui.horizontal_wrapped(|ui| {
                            if icon_button(ui, icons::MOUSE, "Choisir un bouton").clicked() {
                                self.step_wait = Some(m.heard);
                            }
                            if cfg.step_button.is_some() && ui.button("Enlever mon choix").clicked() {
                                cfg.step_button = None;
                            }
                        });
                        if let Some(b) = m.last {
                            dim(ui, format!("Dernier bouton entendu : {}.", button_name(desc, b)));
                        } else {
                            dim(ui, "Clique avec la souris : son dernier bouton s'affichera ici, pour vérifier qu'OpenPeriph l'entend.");
                        }
                    }
                }
                if cfg.step_button.is_some() {
                    dim(ui, "Ce bouton garde aussi son rôle habituel. Pour l'enlever, désactive-le plus bas, dans les boutons enregistrés.");
                }
            });
        } else {
            self.step_wait = None;
        }

        if let Some(l) = &m.side {
            card(ui, |ui| {
                title(ui, "Lumières du côté");
                dim(ui, "Les petites lumières qui montrent le palier de DPI. Leur couleur se règle dans Couleurs, zone « Molette et DPI ».");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (v, t) in [(Side::Toutes, "Toutes allumées"), (Side::Palier, "Montrer le palier"), (Side::Souris, "Comme la souris veut")] {
                        if pill(ui, cfg.side == v, t).clicked() {
                            cfg.side = v;
                        }
                    }
                });
                if cfg.side != Side::Souris && l.lit == Some(false) {
                    ui.add(Label::new(RichText::new("La souris n'a pas confirmé qu'elles sont allumées.").color(WARN)).wrap());
                }
                if l.can_keep {
                    ui.add_space(6.0);
                    ui.label("Quand OpenPeriph est fermé");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (v, t) in [(4u8, "Au changement de DPI"), (2, "Toujours allumées")] {
                            let r = ui.add_enabled_ui(!busy, |ui| pill(ui, l.keep == Some(v), t)).inner;
                            if r.on_hover_text("S'enregistre dans la souris").clicked() && l.keep != Some(v) {
                                job = Some(Job::KeepSide(v));
                            }
                        }
                    });
                    dim(ui, "Ce choix-là est gardé dans la souris, comme l'option « DPI toujours allumé » de Logitech.");
                }
            });
        }
        if m.paused {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.add(Label::new("Ce modèle met ses fonctions internes en pause pendant qu'OpenPeriph commande ses couleurs. Les paliers de DPI sont donc gérés par OpenPeriph ; les raccourcis enregistrés dans la souris reviennent quand tu le fermes.").wrap());
            });
        }
        if let Some(j) = job {
            if let Some(v) = s.devices.iter_mut().find(|v| v.desc.key == desc.key) {
                v.busy = true;
            }
            s.jobs.push((desc.key.clone(), j));
        }
    }
}
