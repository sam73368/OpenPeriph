//! Le menu de gauche : sept sections, une seule dépliée à la fois. Sur une petite fenêtre,
//! ou à la demande, il se réduit aux icônes et les onglets passent en haut de la page.

use super::*;
use crate::sante::{self, many, Level};

type Entry = (Page, &'static str);

pub struct Section {
    pub name: &'static str,
    pub icon: &'static str,
    /// La première page s'ouvre au clic. Un nom vide : la section n'a qu'une page.
    pub pages: &'static [Entry],
}

pub const SECTIONS: [Section; 7] = [
    Section { name: "Bureau", icon: icons::KEYBOARD, pages: &[(Page::Home, "")] },
    Section { name: "Lumières", icon: icons::PALETTE, pages: &[(Page::Lights, "")] },
    // Toujours là, même sans manette : elle se règle avant d'être branchée.
    Section { name: "Manette", icon: icons::GAMEPAD_2, pages: &super::manette::PAGES },
    Section { name: "Son", icon: icons::VOLUME_2, pages: &[(Page::Audio, "")] },
    Section { name: "Automatismes", icon: icons::ZAP, pages: &[(Page::Routines, "Routines"), (Page::Keys, "Touches et macros"), (Page::Profiles, "Profils"), (Page::Alerts, "Minuteur et alertes"), (Page::Games, "Jeux en direct")] },
    Section { name: "Mon PC", icon: icons::CPU, pages: &[(Page::Pc, "Vue d'ensemble"), (Page::Health, "Santé"), (Page::Drivers, "Pilotes"), (Page::Software, "Logiciels"), (Page::Clean, "Ménage"), (Page::Usb, "Prises USB"), (Page::Tests, "Tests")] },
    Section { name: "Réglages", icon: icons::SETTINGS, pages: &[(Page::Settings, "Préférences"), (Page::Remote, "Télécommande"), (Page::Catalog, "Appareils compatibles"), (Page::Help, "Diagnostic")] },
];
const DESK: usize = 0;
const PC: usize = 5;
const PAD: usize = 2;

/// Pages rangées sous un appareil du bureau (voir appareil.rs).
pub const DEVICE: &[Entry] = &[(Page::Keyboard, "Couleurs du clavier"), (Page::Oled, "Petit écran du clavier"), (Page::Mouse, "Souris"), (Page::Headset, "Casque"), (Page::Colors, "Couleurs d'un appareil"), (Page::Info, "Fiche et photo d'un appareil"), (Page::Camera, "Webcam"), (Page::Screens, "Écrans"), (Page::Net, "Maison")];

/// Sur le bureau sans être dessinés dessus.
pub const APART: [(Page, &str, &str); 3] = [(Page::Camera, "Webcam", icons::CAMERA), (Page::Screens, "Écrans", icons::MONITOR), (Page::Net, "Maison", icons::HOUSE_WIFI)];

pub const WIDE: f32 = 224.0;
pub const RAIL: f32 = 66.0;
/// Sous cette largeur, le menu complet prendrait trop de place à la page.
const NARROW: f32 = 1080.0;

/// Un endroit de l'appli, pour y revenir.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    page: Page,
    device: String,
    hub: bool,
    compose: bool,
}

impl Spot {
    pub fn at(page: Page) -> Self {
        Self { page, device: String::new(), hub: false, compose: false }
    }

    /// Même endroit, ou la même page notée avant que son appareil soit trouvé.
    fn leads_to(&self, here: &Self) -> bool {
        self.page == here.page && self.compose == here.compose && (self.device.is_empty() || self.device == here.device)
    }
}

/// Ce qu'une page de Mon PC a trouvé : gravité, phrase, et nombre de choses à faire.
pub(super) fn status(p: Page, s: &State) -> Option<(Level, String, usize)> {
    let later = |busy: bool| (Level::Inconnu, if busy { "Recherche en cours…" } else { "Pas encore vérifié" }.to_string(), 0);
    Some(match p {
        Page::Health if !s.health.ready => (Level::Inconnu, "Lecture des journaux…".into(), 0),
        Page::Health => {
            let worn: Vec<Level> = s.health.drives.iter().map(|d| d.verdict().0).filter(|l| *l > Level::Bon).collect();
            let (disk, crash) = (worn.iter().copied().max().unwrap_or(Level::Bon), sante::verdict(&s.health.crashes, &s.health.drivers).0);
            // Un nombre au menu seulement pour du neuf ou un disque en danger : rien qui reste allumé un mois.
            let new = s.health.warn.is_some() as usize + worn.iter().filter(|l| **l == Level::Danger).count();
            match s.health.crashes.len() {
                _ if disk > crash => (disk, many(worn.len(), "disque à surveiller", "disques à surveiller"), new),
                0 => (Level::Bon, "Rien à signaler".into(), new),
                n => (crash, many(n, "plantage en 30 jours", "plantages en 30 jours"), new),
            }
        }
        Page::Drivers => {
            let broken = s.hub.devices.iter().filter(|d| d.problem != 0).count();
            match &s.hub.offers {
                _ if broken > 0 => (Level::Attention, many(broken, "appareil en panne", "appareils en panne"), broken),
                Some(l) if l.is_empty() => (Level::Bon, "Tout est à jour".into(), 0),
                Some(l) => (Level::Attention, many(l.len(), "mise à jour proposée", "mises à jour proposées"), l.len()),
                None => later(s.hub.busy.is_some()),
            }
        }
        Page::Software => match &s.soft.list {
            Some(l) => match l.iter().filter(|u| !s.soft.done.iter().any(|d| d.0 == u.id && d.1)).count() {
                0 => (Level::Bon, "Tout est à jour".into(), 0),
                n => (Level::Attention, many(n, "mise à jour", "mises à jour"), n),
            },
            None => later(s.soft.busy.is_some()),
        },
        Page::Clean => match &s.clean.junk {
            Some(l) => (Level::Bon, format!("{} à récupérer", bytes(l.iter().filter(|j| j.kind.usual()).map(|j| j.size).sum())), 0),
            None => later(s.clean.busy.is_some()),
        },
        Page::Usb if !s.usb.read => later(s.usb.busy),
        Page::Usb => match crate::usb::findings(&s.usb, sante::now()).len() {
            0 => (Level::Bon, "Rien à signaler".into(), 0),
            n => (Level::Attention, many(n, "point à regarder", "points à regarder"), 0),
        },
        Page::Tests => (Level::Inconnu, "Écran, souris, clavier, micro".into(), 0),
        _ => return None,
    })
}

/// Petit nombre à droite d'une ligne du menu.
fn count(ui: &Ui, right: Pos2, n: usize, warn: bool) {
    let g = ui.painter().layout_no_wrap(n.min(99).to_string(), semi(12.0), if warn { BG } else { TEXT });
    let b = Rect::from_center_size(right - vec2(11.0, 0.0), vec2((g.size().x + 11.0).max(21.0), 19.0));
    ui.painter().rect_filled(b, 9, if warn { WARN } else { Color32::from_white_alpha(38) });
    ui.painter().galley(b.center() - g.size() / 2.0, g, TEXT);
}

impl App {
    /// Le menu tient-il en entier ?
    pub(super) fn is_rail(&self, ctx: &egui::Context, s: &State) -> bool {
        s.cfg.settings.rail || ctx.content_rect().width() < NARROW
    }

    fn section(&self) -> usize {
        if self.in_device() { DESK } else { SECTIONS.iter().position(|t| t.pages.iter().any(|p| p.0 == self.page)).unwrap_or(DESK) }
    }

    /// Ouvre une page depuis le menu, la recherche ou une tuile.
    pub(super) fn go(&mut self, p: Page) {
        self.page = p;
        self.hub = false;
        self.compose &= p != Page::Lights;
        self.alone = None;
    }

    pub(super) fn side(&mut self, ui: &mut Ui, s: &mut State, rail: bool) {
        let here = self.section();
        // Changer de section replie les autres.
        if self.fold.0 != here {
            self.fold = (here, std::array::from_fn(|i| i == here));
        }
        let w = ui.available_width();
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        ui.add_space(12.0);
        self.brand(ui, s, rail);
        ui.add_space(6.0);
        self.search_button(ui, w, rail);
        ui.add_space(8.0);
        let foot = if rail { 140.0 } else if s.demo { 126.0 } else { 100.0 };
        ScrollArea::vertical().id_salt("menu").max_height(ui.available_height() - foot).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(w);
            for (i, t) in SECTIONS.iter().enumerate() {
                self.section_row(ui, s, i, t, here, rail);
                if rail {
                    continue;
                }
                let id = Id::unique("section").with(i);
                let mut body = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, self.fold.1[i]);
                body.set_open(self.fold.1[i]);
                body.show_body_unindented(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if i == DESK {
                        self.device_rows(ui, s);
                    } else if t.pages.len() > 1 {
                        for (p, name) in t.pages {
                            let n = status(*p, s).map_or(0, |x| x.2);
                            if self.row(ui, name, !self.in_device() && self.page == *p, n, *p == Page::Health).clicked() {
                                self.go(*p);
                            }
                        }
                    }
                    ui.add_space(4.0);
                });
            }
        });
        ui.with_layout(egui::Layout::bottom_up(Align::Center), |ui| {
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            self.power(ui, s, w, rail);
            self.profile_menu(ui, s, w, rail);
            if s.demo && !rail {
                ui.label(RichText::new("Appareils fictifs").color(WARN).size(12.5)).on_hover_text("Pour quitter la démo : Réglages, Diagnostic.");
            }
        });
    }

    fn brand(&mut self, ui: &mut Ui, s: &mut State, rail: bool) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if rail {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space((ui.available_width() - 30.0) / 2.0);
            }
            let logo = ui.add(Image::new(&self.logo).fit_to_exact_size(Vec2::splat(30.0)).sense(Sense::click()));
            logo.widget_info(|| WidgetInfo::labeled(Role::Button, true, "OpenPeriph, retour au bureau"));
            if logo.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.go(Page::Home);
            }
            if !rail {
                ui.label(RichText::new("OpenPeriph").font(display(17.0)));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if self.round(ui, icons::CHEVRON_LEFT, "Réduire le menu", DIM).clicked() {
                        s.cfg.settings.rail = true;
                    }
                });
            }
        });
        if rail && s.cfg.settings.rail && ui.ctx().content_rect().width() >= NARROW {
            ui.vertical_centered(|ui| {
                if self.round(ui, icons::CHEVRON_RIGHT, "Ouvrir le menu", DIM).clicked() {
                    s.cfg.settings.rail = false;
                }
            });
        }
    }

    fn round(&self, ui: &mut Ui, i: &str, tip: &str, col: Color32) -> Response {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        let hot = resp.hovered() || resp.has_focus();
        ui.painter().rect_filled(r, 10, if hot { Color32::from_white_alpha(26) } else { Color32::TRANSPARENT });
        ui.painter().text(r.center(), Align2::CENTER_CENTER, i, icon_font(17.0), if hot { TEXT } else { col });
        resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
    }

    fn section_row(&mut self, ui: &mut Ui, s: &State, i: usize, t: &Section, here: usize, rail: bool) {
        let on = i == here;
        let kids = i == DESK || t.pages.len() > 1;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if rail { 44.0 } else { 38.0 }), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, t.name));
        // La flèche regarde dans une section sans quitter la page.
        let arrow = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), Vec2::splat(28.0));
        let peek = (kids && !rail).then(|| ui.interact(arrow, resp.id.with("flèche"), Sense::click()));
        let hot = resp.hovered() || resp.has_focus();
        // La section seule est sélectionnée ; avec ses pages dépliées, c'est la page qui l'est.
        let full = on && (rail || !self.fold.1[i] || !kids || i == DESK && self.page == Page::Home);
        let t1 = ui.ctx().animate_bool_responsive(resp.id, full);
        let p = ui.painter();
        p.rect_filled(r, 11, Color32::from_white_alpha((28.0 * t1).max(if hot { 14.0 } else { 0.0 }) as u8));
        let ico = if rail { r.center() } else { pos2(r.left() + 20.0, r.center().y) };
        p.text(ico, Align2::CENTER_CENTER, t.icon, icon_font(if rail { 20.0 } else { 17.0 }), if on { blend(accent(), TEXT, 0.3) } else if hot { TEXT } else { DIM });
        if !rail {
            p.text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, t.name, semi(15.0), if on || hot { TEXT } else { DIM });
        }
        // Replié, la section dit elle-même ce qui l'attend.
        let n = match i {
            DESK => s.pending.len() + s.devices.iter().filter(|d| d.error.is_some()).count(),
            PAD => s.pad_souci.is_some() as usize,
            PC => t.pages.iter().filter_map(|p| status(p.0, s)).map(|x| x.2).sum(),
            _ => 0,
        };
        if n > 0 && (rail || !self.fold.1[i] || i == DESK) {
            if rail {
                ui.painter().circle_filled(r.center() + vec2(13.0, -12.0), 4.5, WARN);
            } else {
                count(ui, pos2(arrow.left() + 2.0, r.center().y), n, i == DESK);
            }
        }
        if let Some(a) = &peek {
            a.widget_info(|| WidgetInfo::selected(Role::Button, true, self.fold.1[i], format!("{} {}", if self.fold.1[i] { "Replier" } else { "Déplier" }, t.name)));
            let c = if self.fold.1[i] { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
            ui.painter().text(arrow.center(), Align2::CENTER_CENTER, c, icon_font(14.0), if a.hovered() || a.has_focus() { TEXT } else { DIM });
        }
        if peek.is_some_and(|a| a.on_hover_cursor(CursorIcon::PointingHand).clicked()) {
            self.fold.1[i] = !self.fold.1[i];
        } else {
            let resp = if rail { resp.on_hover_text(t.name) } else { resp };
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                let open = self.fold.1[i];
                // Un clic ouvre, le suivant referme, comme un dossier.
                let first = !on || i == DESK && self.page != Page::Home;
                if kids && !rail && (!first || open && !on) {
                    self.fold.1[i] = !open;
                } else {
                    self.fold.1[i] = true;
                    self.go(t.pages[0].0);
                }
            }
        }
    }

    /// Ligne d'une page, sous sa section.
    fn row(&self, ui: &mut Ui, name: &str, on: bool, n: usize, warn: bool) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
        self.plate(ui, r, &resp, on);
        let hot = resp.hovered() || resp.has_focus();
        ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(14.5), if on || hot { TEXT } else { DIM });
        if n > 0 {
            count(ui, pos2(r.right() - 6.0, r.center().y), n, warn);
        }
        resp.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn plate(&self, ui: &Ui, r: Rect, resp: &Response, on: bool) {
        let t = ui.ctx().animate_bool_responsive(resp.id, on);
        let hot = resp.hovered() || resp.has_focus();
        ui.painter().rect_filled(r, 10, Color32::from_white_alpha((28.0 * t).max(if hot { 14.0 } else { 0.0 }) as u8));
        if t > 0.02 {
            let bar = Rect::from_center_size(pos2(r.left() + 3.0, r.center().y), vec2(3.0, 18.0 * t));
            ui.painter().rect_filled(bar, 2, accent());
        }
    }

    /// Les appareils branchés, avec leurs vraies couleurs du moment.
    fn device_rows(&mut self, ui: &mut Ui, s: &State) {
        let inside = self.in_device();
        let apart = |p: Page| APART.iter().any(|a| a.0 == p);
        let (mut open, mut tab) = (None, None);
        for v in s.devices.iter().filter(|d| d.desc.kind != DeviceKind::Lamp) {
            let on = inside && !apart(self.page) && v.desc.key == self.selected;
            let name = appareil::short(v);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
            self.plate(ui, r, &resp, on);
            let pic = Rect::from_center_size(pos2(r.left() + 33.0, r.center().y), vec2(40.0, 28.0));
            let clip = ui.clip_rect();
            ui.set_clip_rect(pic.expand(5.0).intersect(clip));
            // Le halo du tapis déborde de son dessin : il lui faut plus de marge.
            let room = if v.desc.kind == DeviceKind::Mousepad { pic.shrink2(vec2(6.0, 4.0)) } else { pic };
            draw::device(ui, draw::fit(room, draw::aspect(v)), v, s.cfg.settings.iso_keyboard);
            ui.set_clip_rect(clip);
            let hot = resp.hovered() || resp.has_focus();
            let bad = v.error.is_some();
            let mut job = egui::text::LayoutJob::simple_singleline(name.into(), FontId::proportional(14.5), if bad { WARN } else if on || hot { TEXT } else { DIM });
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 72.0);
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(r.left() + 64.0, r.center().y - g.size().y / 2.0), g, TEXT);
            let resp = resp.on_hover_text(&v.desc.name).on_hover_cursor(CursorIcon::PointingHand);
            resp.context_menu(|ui| {
                ui.set_min_width(180.0);
                ui.spacing_mut().button_padding = vec2(12.0, 7.0);
                for (p, name) in appareil::tabs_of(v.desc.kind, v.desc.screen) {
                    if ui.selectable_label(on && self.page == *p, *name).clicked() {
                        tab = Some((v.desc.clone(), *p));
                    }
                }
            });
            if resp.clicked() {
                open = Some(v.desc.clone());
            }
        }
        if let Some((d, p)) = tab {
            self.open_device(&d, Some(p));
        }
        for (p, name, i) in APART {
            let on = self.page == p;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
            self.plate(ui, r, &resp, on);
            let c = if on || resp.hovered() || resp.has_focus() { TEXT } else { DIM };
            ui.painter().text(pos2(r.left() + 33.0, r.center().y), Align2::CENTER_CENTER, i, icon_font(16.0), c);
            ui.painter().text(pos2(r.left() + 64.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(14.5), c);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.go(p);
            }
        }
        if let Some(d) = open {
            self.swap_device(&d);
        }
    }

    fn search_button(&mut self, ui: &mut Ui, w: f32, rail: bool) {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Rechercher"));
        let hot = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        p.rect(r, 12, Color32::from_white_alpha(if hot { 24 } else { 11 }), Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
        p.text(if rail { r.center() } else { r.left_center() + vec2(20.0, 0.0) }, Align2::CENTER_CENTER, icons::SEARCH, icon_font(15.0), DIM);
        if !rail {
            p.text(r.left_center() + vec2(40.0, 0.0), Align2::LEFT_CENTER, "Rechercher", FontId::proportional(14.5), DIM);
            p.text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, "Ctrl K", FontId::proportional(12.5), DIM);
        }
        let resp = if rail { resp.on_hover_text("Rechercher (Ctrl + K)") } else { resp };
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.search = Some(Default::default());
        }
    }

    fn power(&self, ui: &mut Ui, s: &mut State, w: f32, rail: bool) {
        let (text, tip, col) = match (s.lights_on, s.idle) {
            (false, _) => ("Lumières éteintes", "Cliquer pour rallumer", DIM),
            (_, true) => ("Lumières en veille", "Elles reviennent dès que tu bouges", WARN),
            _ => ("Lumières allumées", "Cliquer pour tout éteindre", accent()),
        };
        let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Switch, true, s.lights_on, text));
        let hot = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        p.rect_filled(r, 11, Color32::from_white_alpha(if hot { 22 } else { 0 }));
        p.text(if rail { r.center() } else { r.left_center() + vec2(20.0, 0.0) }, Align2::CENTER_CENTER, icons::POWER, icon_font(17.0), col);
        if !rail {
            p.text(r.left_center() + vec2(40.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(14.5), if s.lights_on { TEXT } else { DIM });
        }
        let tip = if rail { format!("{text}. {tip}.") } else { tip.into() };
        if resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            s.lights_on = !s.lights_on;
        }
    }

    fn profile_menu(&mut self, ui: &mut Ui, s: &mut State, w: f32, rail: bool) {
        let cur = s.current();
        let auto = s.auto_profile.is_some();
        let name = s.cfg.profiles[cur].name.clone();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Profil {name}")));
        let hot = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        p.rect_filled(r, 11, Color32::from_white_alpha(if hot { 26 } else { 13 }));
        p.text(if rail { r.center() } else { r.left_center() + vec2(20.0, 0.0) }, Align2::CENTER_CENTER, icons::LAYERS, icon_font(16.0), if auto { accent() } else { DIM });
        if !rail {
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(14.5), TEXT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(w - 74.0);
            let g = p.layout_job(job);
            p.galley(pos2(r.left() + 40.0, r.center().y - g.size().y / 2.0), g, TEXT);
            p.text(r.right_center() - vec2(17.0, 0.0), Align2::CENTER_CENTER, icons::CHEVRON_UP, icon_font(14.0), DIM);
        }
        let tip = if auto { format!("Profil {name}, choisi par l'application ouverte") } else { format!("Profil {name}") };
        let resp = resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand);
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(200.0);
            ui.spacing_mut().button_padding = vec2(12.0, 7.0);
            for i in 0..s.cfg.profiles.len() {
                if ui.selectable_label(i == cur, s.cfg.profiles[i].name.clone()).clicked() {
                    s.cfg.active = i;
                    s.auto_profile = None;
                }
            }
            ui.separator();
            if ui.button("Gérer les profils").clicked() {
                self.go(Page::Profiles);
            }
        });
    }

    // ----------------------------------------------------------- Haut de page
    /// Titre de la page, précédé d'un retour. Menu réduit : les onglets de la section dessous.
    pub(super) fn head(&mut self, ui: &mut Ui, rail: bool) {
        // L'atelier de composition a son propre titre et son propre retour.
        if self.page == Page::Lights && self.compose {
            ui.add_space(10.0);
            return;
        }
        let t = &SECTIONS[self.section()];
        let name = t.pages.iter().find(|p| p.0 == self.page).map_or("", |p| p.1);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            self.back_button(ui);
            // La vue d'ensemble d'une section porte le nom de la section.
            ui.label(RichText::new(if rail || name.is_empty() || self.page == Page::Pad { t.name } else { name }).font(display(30.0)));
        });
        if rail && t.pages.len() > 1 {
            self.tabs_row(ui, t.pages);
        } else {
            ui.add_space(8.0);
        }
    }

    pub(super) fn back_button(&mut self, ui: &mut Ui) {
        if self.past.is_empty() {
            return;
        }
        if self.round(ui, icons::CHEVRON_LEFT, "Page précédente (Alt + ←, ou le bouton de côté de la souris)", DIM).clicked() {
            self.step_out(true);
        }
    }

    /// Retour ou suivant. Un dossier ouvert dans la page compte comme un endroit.
    pub(super) fn step_out(&mut self, back: bool) {
        if back && self.page == Page::Clean && self.place_path.pop().is_some() {
            return;
        }
        self.travel(back);
    }

    /// Onglet voisin : ceux de l'appareil ouvert, ou les pages de la section.
    pub(super) fn next_tab(&mut self, s: &State, back: bool) {
        let apart = APART.iter().any(|a| a.0 == self.page);
        let list: &[Entry] = match s.devices.iter().find(|d| d.desc.key == self.selected) {
            Some(v) if self.in_device() && !apart => appareil::tabs_of(v.desc.kind, v.desc.screen),
            _ if self.in_device() => return,
            _ => SECTIONS[self.section()].pages,
        };
        let Some(i) = list.iter().position(|p| p.0 == self.page) else { return };
        self.page = list[(i + if back { list.len() - 1 } else { 1 }) % list.len()].0;
    }

    /// Le même endroit qu'à l'image d'avant ?
    pub(super) fn moved(&self) -> bool {
        let now = self.spot();
        now.page != self.here.page || now.compose != self.here.compose || !now.device.is_empty() && !self.here.device.is_empty() && now.device != self.here.device
    }

    // ------------------------------------------------------------- Historique
    pub(super) fn spot(&self) -> Spot {
        let lone = !self.in_device() || APART.iter().any(|a| a.0 == self.page);
        Spot { page: self.page, device: if lone { String::new() } else { self.selected.clone() }, hub: self.hub && !lone, compose: self.compose && self.page == Page::Lights }
    }

    /// À appeler à la fin de chaque image : retient l'endroit quitté.
    pub(super) fn track(&mut self) {
        let now = self.spot();
        if now == self.here {
            return;
        }
        if self.here.page == now.page && self.here.compose == now.compose && !self.here.device.is_empty() && now.device.is_empty() {
            // Les appareils sont relus : le même revient dans un instant.
            return;
        }
        if self.travelled {
            self.travelled = false;
        } else if self.here.page == now.page && self.here.device.is_empty() && !now.device.is_empty() {
            // L'appareil de la page vient d'être trouvé : on n'a pas bougé.
        } else {
            self.past.push(self.here.clone());
            if self.past.len() > 50 {
                self.past.remove(0);
            }
            self.next.clear();
        }
        self.recent.retain(|p| *p != now.page);
        self.recent.insert(0, now.page);
        self.recent.truncate(6);
        self.here = now;
        // Un retour qui ramène au même endroit ne servirait à rien.
        while self.past.last().is_some_and(|x| x.leads_to(&self.here)) {
            self.past.pop();
        }
        while self.next.last().is_some_and(|x| x.leads_to(&self.here)) {
            self.next.pop();
        }
    }

    /// Page précédente ou suivante.
    pub(super) fn travel(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.past, &mut self.next) } else { (&mut self.next, &mut self.past) };
        let Some(x) = from.pop() else { return };
        to.push(self.here.clone());
        (self.page, self.hub, self.compose, self.alone) = (x.page, x.hub, x.compose, None);
        if !x.device.is_empty() {
            self.selected = x.device;
        }
        self.travelled = self.spot() != self.here;
    }

    // ---------------------------------------------------------------- Mon PC
    /// Où il y a quelque chose à faire : une tuile par page.
    pub(super) fn pc_tiles(&mut self, ui: &mut Ui, s: &State) {
        let pages = &SECTIONS[PC].pages[1..];
        let gap = 10.0;
        let w = (ui.available_width() - 2.0 * gap) / 3.0;
        for line in pages.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (p, name) in line {
                    let Some((level, text, _)) = status(*p, s) else { continue };
                    let i = match p {
                        Page::Health => icons::HEART_PULSE,
                        Page::Drivers => icons::CPU,
                        Page::Software => icons::APP_WINDOW,
                        Page::Clean => icons::BRUSH,
                        Page::Usb => icons::USB,
                        _ => icons::ACTIVITY,
                    };
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 66.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name} : {text}")));
                    let hot = resp.hovered() || resp.has_focus();
                    let q = ui.painter();
                    q.rect_filled(r, 16, if hot { RAISED } else { GLASS });
                    edge(q, r, 16.0);
                    let c = if level == Level::Inconnu { DIM } else { super::sante::color(level) };
                    q.text(r.left_center() + vec2(28.0, 0.0), Align2::CENTER_CENTER, i, icon_font(20.0), if hot { TEXT } else { DIM });
                    q.text(r.left_center() + vec2(54.0, -11.0), Align2::LEFT_CENTER, *name, semi(15.0), TEXT);
                    let mut x = 54.0;
                    if level != Level::Inconnu {
                        q.circle_filled(r.left_center() + vec2(58.0, 12.0), 4.0, c);
                        x += 14.0;
                    }
                    q.text(r.left_center() + vec2(x, 12.0), Align2::LEFT_CENTER, &text, FontId::proportional(13.5), DIM);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.go(*p);
                    }
                }
            });
        }
        ui.add_space(2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_page_a_une_seule_place() {
        let all: Vec<Page> = SECTIONS.iter().flat_map(|t| t.pages).chain(DEVICE).map(|p| p.0).collect();
        for p in ALL_PAGES {
            assert_eq!(all.iter().filter(|x| **x == p).count(), 1, "{p:?}");
        }
    }

    /// Mon PC annonce l'état de chacune de ses pages, même quand rien n'a encore été lu.
    #[test]
    fn chaque_page_de_mon_pc_a_un_etat() {
        let s = State::new(Default::default());
        for (p, name) in &SECTIONS[PC].pages[1..] {
            let (_, text, n) = status(*p, &s).unwrap_or_else(|| panic!("{name} sans état"));
            assert!(!text.is_empty() && n == 0, "{name}");
        }
        assert!(status(Page::Lights, &s).is_none());
    }
}
