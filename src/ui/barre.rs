//! Barre du haut : cinq onglets, le profil, la recherche et l'interrupteur des lumières.

use super::*;

pub const TABS: [(&str, &[(Page, &str)]); 5] = [
    ("Bureau", &[(Page::Home, ""), (Page::Keyboard, "Clavier"), (Page::Oled, "Petit écran"), (Page::Mouse, "Souris"), (Page::Camera, "Webcam"), (Page::Net, "Maison")]),
    ("Lumières", &[(Page::Lights, "")]),
    ("Son", &[(Page::Audio, "Volumes"), (Page::Headset, "Casque")]),
    ("Automatismes", &[(Page::Profiles, "Profils et jeux"), (Page::Keys, "Touches et macros"), (Page::Alerts, "Minuteur et alertes")]),
    ("Mon PC", &[(Page::Pc, "État"), (Page::Drivers, "Pilotes")]),
];

pub const GEAR: &[(Page, &str)] = &[(Page::Settings, "Réglages"), (Page::Help, "Diagnostic")];

/// Pages sœurs de celle-ci.
fn family(p: Page) -> &'static [(Page, &'static str)] {
    TABS.iter().map(|t| t.1).find(|t| t.iter().any(|x| x.0 == p)).unwrap_or(GEAR)
}

impl App {
    pub(super) fn top_bar(&mut self, ui: &mut Ui, s: &mut State) {
        let small = ui.available_width() < 1040.0;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let logo = ui.add(Image::new(&self.logo).fit_to_exact_size(Vec2::splat(30.0)).sense(Sense::click()));
            logo.widget_info(|| WidgetInfo::labeled(Role::Button, true, "OpenPeriph, retour au bureau"));
            if logo.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.page = Page::Home;
            }
            ui.add_space(10.0);
            for (name, pages) in TABS {
                let on = pages.iter().any(|p| p.0 == self.page);
                let g = ui.painter().layout_no_wrap(name.into(), semi(15.0), TEXT);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 38.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
                let t = ui.ctx().animate_bool_responsive(resp.id, on);
                let h = ui.ctx().animate_bool_responsive(resp.id.with("h"), resp.hovered() || resp.has_focus());
                ui.painter().rect_filled(r, 10, RAISED.gamma_multiply((t + h * 0.5).min(1.0)));
                let col = blend(DIM, TEXT, t.max(h));
                ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0, g, col);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    // Revenir sur un onglet ouvert ramène à sa première page.
                    self.page = pages[0].0;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let gear = matches!(self.page, Page::Settings | Page::Help);
                if self.round(ui, icons::SETTINGS, "Réglages", gear, TEXT).clicked() {
                    self.page = Page::Settings;
                }
                let (tip, col) = match (s.lights_on, s.idle) {
                    (false, _) => ("Lumières éteintes : cliquer pour rallumer", DIM),
                    (_, true) => ("Lumières en veille : elles reviennent dès que tu bouges", WARN),
                    _ => ("Éteindre les lumières", accent()),
                };
                if self.round(ui, icons::POWER, tip, false, col).clicked() {
                    s.lights_on = !s.lights_on;
                }
                self.search_button(ui, small);
                self.profile_menu(ui, s);
                if s.demo {
                    ui.label(RichText::new("Démo").color(WARN).size(13.0)).on_hover_text("Appareils fictifs. Pour quitter : Réglages, Diagnostic.");
                }
            });
        });
    }

    fn round(&self, ui: &mut Ui, i: &str, tip: &str, on: bool, col: Color32) -> Response {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        let hot = resp.hovered() || resp.has_focus();
        ui.painter().rect_filled(r, 10, if on || hot { RAISED } else { Color32::TRANSPARENT });
        ui.painter().text(r.center(), Align2::CENTER_CENTER, i, icon_font(18.0), col);
        resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
    }

    fn search_button(&mut self, ui: &mut Ui, small: bool) {
        if small {
            if self.round(ui, icons::SEARCH, "Rechercher (Ctrl + K)", false, TEXT).clicked() {
                self.search = Some(Default::default());
            }
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(178.0, 38.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Rechercher"));
        let hot = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        p.rect(r, 10, if hot { RAISED } else { CARD }, Stroke::new(1.0, LINE), StrokeKind::Inside);
        p.text(r.left_center() + vec2(18.0, 0.0), Align2::CENTER_CENTER, icons::SEARCH, icon_font(15.0), DIM);
        p.text(r.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, "Rechercher", FontId::proportional(14.0), DIM);
        p.text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, "Ctrl K", FontId::proportional(12.5), DIM);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.search = Some(Default::default());
        }
    }

    fn profile_menu(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let auto = s.auto_profile.is_some();
        let mut name = s.cfg.profiles[cur].name.clone();
        if name.chars().count() > 16 {
            name = name.chars().take(15).chain(['…']).collect();
        }
        let col = if auto { accent() } else { TEXT };
        let mut j = text::LayoutJob::default();
        j.append(&name, 0.0, TextFormat { font_id: FontId::proportional(14.5), color: col, valign: Align::Center, ..Default::default() });
        j.append(icons::CHEVRON_DOWN, 7.0, TextFormat { font_id: icon_font(14.0), color: DIM, valign: Align::Center, ..Default::default() });
        let r = ui.menu_button(j, |ui| {
            ui.set_min_width(200.0);
            ui.spacing_mut().button_padding = vec2(12.0, 7.0);
            for i in 0..s.cfg.profiles.len() {
                if ui.selectable_label(i == cur, s.cfg.profiles[i].name.clone()).clicked() {
                    s.cfg.active = i;
                    s.auto_profile = None;
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Gérer les profils").clicked() {
                self.page = Page::Profiles;
                ui.close();
            }
        });
        r.response.on_hover_text(if auto { "Profil choisi par l'application ouverte" } else { "Profil actif" });
    }

    /// Sous-pages, quand l'onglet en a plusieurs.
    pub(super) fn sub_tabs(&mut self, ui: &mut Ui, s: &State) {
        let all = family(self.page);
        if all.len() < 2 || self.page == Page::Home {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            for (p, name) in all {
                if *p == Page::Home {
                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 38.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Retour au bureau"));
                    let col = if resp.hovered() || resp.has_focus() { TEXT } else { DIM };
                    ui.painter().text(pos2(r.left() + 9.0, r.bottom() - 13.0), Align2::CENTER_CENTER, icons::CHEVRON_LEFT, icon_font(20.0), col);
                    if resp.on_hover_text("Retour au bureau (Échap)").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.page = Page::Home;
                    }
                    continue;
                }
                // Le petit écran n'existe que sur certains claviers.
                if *p == Page::Oled && self.page != Page::Oled && !s.devices.iter().any(|d| d.desc.screen) {
                    continue;
                }
                let on = self.page == *p;
                let g = ui.painter().layout_no_wrap((*name).into(), display(if on { 24.0 } else { 17.0 }), TEXT);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x, 38.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *name));
                let col = if on || resp.hovered() || resp.has_focus() { TEXT } else { DIM };
                ui.painter().galley_with_override_text_color(pos2(r.left(), r.bottom() - g.size().y), g, col);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.page = *p;
                }
            }
        });
        ui.add_space(10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_page_a_une_seule_place() {
        let all: Vec<Page> = TABS.iter().flat_map(|t| t.1).chain(GEAR).map(|p| p.0).collect();
        for p in ALL_PAGES {
            assert_eq!(all.iter().filter(|x| **x == p).count(), 1, "{p:?}");
        }
    }
}
