//! Page Alertes : minuteur et évènements du PC qui font clignoter le bureau.

use super::atelier::{zone_editor, zone_text};
use super::*;
use crate::alerts::{self, Alert, Style, When};

const STYLES: [(Style, &str); 3] = [(Style::Pulser, "Pulser"), (Style::Clignoter, "Clignoter"), (Style::Fixe, "Rester allumée")];

impl App {
    pub(super) fn alerts(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Tes lumières te préviennent, même quand tu es en plein écran.");
        card(ui, |ui| {
            title(ui, "Minuteur");
            ui.add_space(2.0);
            if let Some(t) = s.timer {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(alerts::clock(t.left())).font(display(38.0)));
                    ui.add_space(8.0);
                    if icon_button(ui, icons::CIRCLE_STOP, "Arrêter").clicked() {
                        s.timer = None;
                    }
                });
                let done = 1.0 - t.left().as_secs_f32() / t.total.as_secs_f32().max(1.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                ui.painter().rect_filled(r, 4, RAISED);
                ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * done, 8.0)), 4, accent());
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for m in [5, 10, 15, 25, 45, 60] {
                        if pill(ui, s.cfg.timer == m, format!("{m} min")).clicked() {
                            s.cfg.timer = m;
                        }
                    }
                    ui.label(RichText::new("ou").color(DIM));
                    ui.add(DragValue::new(&mut s.cfg.timer).range(1..=600).suffix(" min"));
                    if primary(ui, "Démarrer").clicked() {
                        let m = s.cfg.timer;
                        s.start_timer(m);
                    }
                });
            }
            dim(ui, "Le temps restant s'affiche aussi sur l'écran du clavier. Un raccourci peut le démarrer : Automatismes, puis Touches et macros.");
        });

        let iso = s.cfg.settings.iso_keyboard;
        let last = s.foreground.clone();
        let (mut remove, mut test) = (None, None);
        for i in 0..s.cfg.alerts.len() {
            let a = &mut s.cfg.alerts[i];
            card(ui, |ui| {
                let row = open_row(ui, |ui| {
                    toggle(ui, &mut a.on, a.when.label());
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 7.0, c32(a.color));
                    title(ui, a.when.label());
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icons::TRASH_2, "").on_hover_text("Supprimer").clicked() {
                            remove = Some(i);
                        }
                        let open = self.open_alert == Some(i);
                        if ui.button(if open { "Fermer" } else { "Modifier" }).clicked() {
                            self.open_alert = if open { None } else { Some(i) };
                        }
                        if ui.button("Essayer").clicked() {
                            test = Some(i);
                        }
                    });
                });
                if row.clicked() {
                    self.open_alert = if self.open_alert == Some(i) { None } else { Some(i) };
                }
                let what = match a.when {
                    When::Appli if a.apps.is_empty() => "N'importe quelle application. ".to_string(),
                    When::Appli => format!("{}. ", a.apps.join(", ")),
                    w => w.limit().map_or(String::new(), |l| format!("Au-dessus de {:.0} {} pendant 10 secondes. ", a.limit, l.3)),
                };
                dim(ui, format!("{what}{}, {} secondes.", zone_text(&a.zone), a.seconds));
                if self.open_alert != Some(i) {
                    return;
                }
                ui.separator();
                if a.when == When::Appli {
                    dim(ui, "OpenPeriph réagit quand le bouton d'une application clignote dans la barre des tâches, par exemple pour un message Discord ou Teams. Il voit le nom de l'application, jamais le message.");
                    let mut out = None;
                    ui.horizontal_wrapped(|ui| {
                        for (n, x) in a.apps.iter().enumerate() {
                            if icon_button(ui, icons::X, x).on_hover_text("Retirer").clicked() {
                                out = Some(n);
                            }
                        }
                    });
                    if let Some(n) = out {
                        a.apps.remove(n);
                    }
                    let mut add = None;
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut self.new_app).hint_text("discord.exe").desired_width(200.0).margin(Margin::symmetric(12, 9)));
                        if icon_button(ui, icons::PLUS, "Ajouter").clicked() && !self.new_app.trim().is_empty() {
                            add = Some(std::mem::take(&mut self.new_app).trim().to_lowercase());
                        }
                        if let Some(l) = last.as_ref().filter(|l| !a.apps.contains(l)) {
                            if icon_button(ui, icons::PLUS, l).on_hover_text("Dernière application utilisée").clicked() {
                                add = Some(l.clone());
                            }
                        }
                    });
                    if let Some(x) = add.filter(|x| !a.apps.contains(x)) {
                        a.apps.push(x);
                    }
                }
                if let Some((min, max, _, unit)) = a.when.limit() {
                    ui.horizontal(|ui| {
                        ui.label("Limite");
                        ui.add(Slider::new(&mut a.limit, min..=max).step_by(1.0).suffix(format!(" {unit}")));
                    });
                }
                ui.horizontal(|ui| color_edit(ui, &mut a.color, ("alerte", i)));
                ui.horizontal_wrapped(|ui| {
                    for (st, name) in STYLES {
                        if pill(ui, a.style == st, name).clicked() {
                            a.style = st;
                        }
                    }
                    ui.add_space(8.0);
                    ui.label("Durée");
                    ui.add(DragValue::new(&mut a.seconds).range(2..=60).suffix(" s"));
                });
                switch(ui, &mut a.oled, "Écrire aussi sur l'écran du clavier", "");
                CollapsingHeader::new(format!("Où : {}", zone_text(&a.zone))).id_salt(("zone alerte", i)).show(ui, |ui| zone_editor(ui, &s.devices, &mut a.zone, iso));
            });
        }
        if let Some(i) = test {
            let a = s.cfg.alerts[i].clone();
            let t = a.when.label().to_string();
            alerts::show(s, a, t);
        }
        if let Some(i) = remove {
            s.cfg.alerts.remove(i);
            self.open_alert = None;
            self.say_undo("Alerte supprimée");
        }
        card(ui, |ui| {
            title(ui, "Ajouter une alerte");
            ui.horizontal_wrapped(|ui| {
                for (w, name) in When::ALL {
                    if icon_button(ui, icons::PLUS, name).clicked() {
                        s.cfg.alerts.push(Alert::new(w));
                        self.open_alert = Some(s.cfg.alerts.len() - 1);
                    }
                }
            });
            if s.devices.iter().all(|d| d.desc.leds.is_empty()) {
                dim(ui, "Aucun appareil lumineux n'est géré pour l'instant : les alertes resteront invisibles.");
            }
        });
    }
}
