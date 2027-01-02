//! Un appareil, une place : tout ce qui se règle sur lui est ici, sous des onglets.

use super::*;
use crate::state::Tuning;
use crate::ambiances;
use crate::config::Follow;
use crate::device::Layout as DevLayout;
use crate::photos::{self, Photo};
use crate::state::{DevView, Ripple};
use std::path::PathBuf;
use std::sync::mpsc;

pub type Tab = (Page, &'static str);

const NONE: &[Tab] = &[];
const KEYBOARD: &[Tab] = &[(Page::Keyboard, "Couleurs"), (Page::Keys, "Touches et macros"), (Page::Info, "Fiche et photo")];
const KEYBOARD_SCREEN: &[Tab] = &[(Page::Keyboard, "Couleurs"), (Page::Keys, "Touches et macros"), (Page::Oled, "Petit écran"), (Page::Info, "Fiche et photo")];
const MOUSE: &[Tab] = &[(Page::Mouse, "Sensibilité et boutons"), (Page::Colors, "Couleurs"), (Page::Info, "Fiche et photo")];
const HEADSET: &[Tab] = &[(Page::Headset, "Son"), (Page::Colors, "Couleurs"), (Page::Info, "Fiche et photo")];
const PAD: &[Tab] = &[(Page::Pad, "En direct"), (Page::Triggers, "Gâchettes et vibrations"), (Page::PadKeys, "Boutons et gyroscope"), (Page::PadGame, "Dans les jeux"), (Page::Colors, "Couleurs"), (Page::Info, "Fiche et photo")];
const OTHER: &[Tab] = &[(Page::Colors, "Couleurs"), (Page::Info, "Fiche et photo")];

/// Onglets d'un appareil. Le premier est celui qui s'ouvre au clic.
pub fn tabs_of(kind: DeviceKind, screen: bool) -> &'static [Tab] {
    match kind {
        DeviceKind::Keyboard if screen => KEYBOARD_SCREEN,
        DeviceKind::Keyboard => KEYBOARD,
        DeviceKind::Mouse => MOUSE,
        DeviceKind::Headset => HEADSET,
        DeviceKind::Gamepad => PAD,
        DeviceKind::Lamp => NONE,
        _ => OTHER,
    }
}

/// Le type d'appareil que montre une page.
fn kind_of(p: Page) -> Option<DeviceKind> {
    match p {
        Page::Keyboard | Page::Keys | Page::Oled => Some(DeviceKind::Keyboard),
        Page::Mouse => Some(DeviceKind::Mouse),
        Page::Headset => Some(DeviceKind::Headset),
        Page::Pad | Page::Triggers | Page::PadKeys | Page::PadGame => Some(DeviceKind::Gamepad),
        _ => None,
    }
}

pub(super) fn kind_name(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Keyboard => "Clavier",
        DeviceKind::Mouse => "Souris",
        DeviceKind::Headset => "Casque",
        DeviceKind::Mousepad => "Tapis",
        DeviceKind::Motherboard => "Carte mère",
        DeviceKind::Gpu => "Carte graphique",
        DeviceKind::Gamepad => "Manette",
        DeviceKind::Speaker => "Enceintes",
        DeviceKind::Microphone => "Micro",
        DeviceKind::Lamp => "Lampe",
        DeviceKind::Other => "Éclairage",
    }
}

/// Nom sans la marque, qu'elle soit devant ou derrière.
pub(super) fn short(v: &DevView) -> &str {
    let (n, m) = (v.desc.name.as_str(), v.desc.vendor.as_str());
    let t = n.strip_prefix(m).or(n.strip_suffix(m)).unwrap_or(n).trim();
    let t = t.strip_prefix("GeForce ").unwrap_or(t);
    if t.is_empty() { n } else { t }
}

impl App {
    /// Pages qui appartiennent toujours à un appareil, et celles qu'on a ouvertes depuis lui.
    pub(super) fn in_device(&self) -> bool {
        matches!(self.page, Page::Keyboard | Page::Oled | Page::Mouse | Page::Colors | Page::Info | Page::Headset | Page::Pad | Page::Triggers | Page::PadKeys | Page::PadGame | Page::Camera | Page::Screens | Page::Net) || self.hub && self.page == Page::Keys
    }

    /// Webcam, écrans et maison : sur le bureau, mais sans fiche d'appareil.
    fn is_apart(&self) -> bool {
        barre::APART.iter().any(|a| a.0 == self.page)
    }

    /// Passe à un autre appareil en gardant le même onglet quand il l'a aussi.
    pub(super) fn swap_device(&mut self, d: &crate::device::DeviceDesc) {
        let keep = match self.page {
            Page::Info => Some(Page::Info),
            Page::Colors | Page::Keyboard if d.key != self.selected => Some(Page::Colors),
            _ => None,
        };
        self.open_device(d, keep);
    }

    /// Ouvre un appareil sur son premier onglet, ou sur l'onglet demandé s'il l'a.
    pub(super) fn open_device(&mut self, d: &crate::device::DeviceDesc, want: Option<Page>) {
        self.selected.clone_from(&d.key);
        self.hub = true;
        let tabs = tabs_of(d.kind, d.screen);
        self.page = want.filter(|w| tabs.iter().any(|t| t.0 == *w)).or(tabs.first().map(|t| t.0)).unwrap_or(Page::Net);
    }

    /// L'appareil montré : celui qu'on a choisi, ou le premier du bon type.
    pub(super) fn choose_device(&mut self, s: &State) {
        if !self.in_device() || self.is_apart() {
            return;
        }
        let ok = |d: &&DevView| if let Some(k) = kind_of(self.page) { d.desc.kind == k } else { d.desc.kind != DeviceKind::Lamp };
        if !s.devices.iter().filter(ok).any(|d| d.desc.key == self.selected) {
            self.selected = s.devices.iter().find(ok).map(|d| d.desc.key.clone()).unwrap_or_default();
        }
        // Les couleurs d'un clavier se peignent touche par touche, dans leur propre page.
        if self.page == Page::Colors && s.devices.iter().any(|d| d.desc.key == self.selected && d.desc.kind == DeviceKind::Keyboard) {
            self.page = Page::Keyboard;
        }
    }

    /// La rangée d'appareils, puis le nom et les onglets de celui qui est ouvert.
    pub(super) fn device_head(&mut self, ui: &mut Ui, s: &mut State, rail: bool) {
        // Ses onglets restent ici, même quand la page existe aussi ailleurs.
        self.hub = true;
        if rail {
            ui.add_space(8.0);
            self.device_strip(ui, s);
        } else {
            ui.add_space(10.0);
        }
        if let Some((_, name, _)) = barre::APART.iter().find(|x| x.0 == self.page) {
            ui.horizontal(|ui| {
                self.back_button(ui);
                ui.label(RichText::new(*name).font(display(30.0)));
            });
            ui.add_space(8.0);
            return;
        }
        let v = s.devices.iter().find(|d| d.desc.key == self.selected);
        let (kind, screen) = v.map_or((kind_of(self.page).unwrap_or(DeviceKind::Other), false), |v| (v.desc.kind, v.desc.screen));
        ui.horizontal(|ui| {
            self.back_button(ui);
            // La marque et l'état gardent leur place à côté d'un nom très long.
            let g = fitted(ui.painter(), v.map_or(kind_name(kind), short), display(30.0), TEXT, (ui.available_width() - 230.0).max(200.0));
            ui.add(Label::new(g).extend());
            if let Some(v) = v {
                ui.add_space(4.0);
                let (t, c) = if v.error.is_some() { ("À vérifier", WARN) } else if s.demo { ("Fictif", WARN) } else { ("Connecté", GOOD) };
                let maker = if v.desc.vendor.is_empty() { String::new() } else { format!("{}, ", v.desc.vendor) };
                let (r, _) = ui.allocate_exact_size(vec2(9.0, 30.0), Sense::hover());
                ui.painter().circle_filled(r.center() + vec2(0.0, 2.0), 4.0, c);
                ui.label(RichText::new(format!("{maker}{}", t.to_lowercase())).color(DIM));
            }
        });
        ui.add_space(2.0);
        self.tabs_row(ui, tabs_of(kind, screen || self.page == Page::Oled));
    }

    /// Menu réduit : tous les appareils en rangée.
    fn device_strip(&mut self, ui: &mut Ui, s: &State) {
        let mut open = None;
        // Beaucoup d'appareils : les vignettes maigrissent avant de défiler.
        let wide = |v: &DevView| (46.0 * draw::aspect(v)).clamp(72.0, 118.0) + 26.0;
        let all = || s.devices.iter().filter(|d| d.desc.kind != DeviceKind::Lamp);
        let need = all().map(wide).sum::<f32>() + 98.0 * barre::APART.len() as f32;
        let gaps = 10.0 * (all().count() + barre::APART.len()) as f32;
        let k = ((ui.available_width() - gaps) / need).clamp(0.62, 1.0);
        // La molette fait défiler la rangée, sans tenir Maj.
        ui.style_mut().always_scroll_the_only_direction = true;
        ScrollArea::horizontal().id_salt("appareils").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let lone = self.is_apart();
                for v in all() {
                    let on = !lone && v.desc.key == self.selected;
                    let w = wide(v) * k;
                    let r = chip(ui, w, on, short(v));
                    let area = Rect::from_min_max(r.rect.min + vec2(11.0, 8.0), r.rect.max - vec2(11.0, 25.0));
                    let clip = ui.clip_rect();
                    ui.set_clip_rect(r.rect.shrink(2.0).intersect(clip));
                    draw::device(ui, draw::fit(area, draw::aspect(v)), v, s.cfg.settings.iso_keyboard);
                    ui.set_clip_rect(clip);
                    if r.on_hover_text(&v.desc.name).clicked() {
                        open = Some(v.desc.clone());
                    }
                }
                for (p, name, i) in barre::APART {
                    let r = chip(ui, 98.0 * k, self.page == p, name);
                    ui.painter().text(r.rect.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, i, icon_font(22.0), if self.page == p { TEXT } else { DIM });
                    if r.on_hover_text(name).clicked() {
                        self.page = p;
                    }
                }
            });
            ui.add_space(4.0);
        });
        if let Some(d) = open {
            self.swap_device(&d);
        }
        ui.add_space(8.0);
    }

    /// Onglets d'une page : mots simples, trait de couleur sous celui qui est ouvert.
    pub(super) fn tabs_row(&mut self, ui: &mut Ui, tabs: &[Tab]) {
        let row = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 26.0;
            for (p, name) in tabs {
                let on = self.page == *p;
                let g = ui.painter().layout_no_wrap((*name).into(), semi(16.0), TEXT);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x, 38.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *name));
                let hot = resp.hovered() || resp.has_focus();
                ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0 - vec2(0.0, 2.0), g, if on || hot { TEXT } else { DIM });
                let t = ui.ctx().animate_bool_responsive(resp.id, on);
                if t > 0.01 {
                    let bar = Rect::from_center_size(pos2(r.center().x, r.bottom() - 1.5), vec2(r.width() * t, 3.0));
                    ui.painter().rect_filled(bar, 2, accent());
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.page = *p;
                }
            }
        });
        let y = row.response.rect.bottom();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, Color32::from_white_alpha(14)));
        ui.add_space(12.0);
    }

    /// L'appareil en grand sur son coin de bureau.
    pub(super) fn portrait(&self, ui: &mut Ui, s: &State, size: Vec2) {
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        draw::table(ui.painter(), r);
        if let Some(v) = s.devices.iter().find(|d| d.desc.key == self.selected) {
            draw::device(ui, draw::fit(r.shrink(20.0), draw::aspect(v)), v, s.cfg.settings.iso_keyboard);
        }
    }

    // ----------------------------------------------------------- Couleurs
    pub(super) fn colors(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(v) = s.devices.iter().find(|d| d.desc.key == self.selected) else {
            return self.no_device(ui, s, icons::LIGHTBULB, "appareil lumineux");
        };
        let ratio = draw::aspect(v);
        let w = ui.available_width();
        if ratio > 1.6 {
            self.portrait(ui, s, vec2(w, (w / ratio).min(330.0)));
            ui.add_space(10.0);
            self.own_light(ui, s);
        } else {
            let side = (w * 0.36).clamp(250.0, 380.0);
            ui.horizontal_top(|ui| {
                self.portrait(ui, s, vec2(side, 430.0));
                ui.allocate_ui_with_layout(vec2(w - side - 10.0, 0.0), egui::Layout::top_down(Align::Min), |ui| self.own_light(ui, s));
            });
        }
    }

    /// Suivre le bureau, avoir ses propres couleurs, ou rester éteint.
    pub(super) fn own_light(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let key = self.selected.clone();
        let Some(v) = s.devices.iter().find(|d| d.desc.key == key) else { return };
        if v.desc.leds.is_empty() {
            card(ui, |ui| {
                title(ui, "Ses lumières");
                dim(ui, "Cet appareil n'a pas d'éclairage réglable.");
            });
            return;
        }
        let kind = kind_name(v.desc.kind).to_lowercase();
        let headset = v.desc.kind == crate::device::DeviceKind::Headset && v.desc.leds.len() > 1;
        // Le pilote de l'Arctis 5 : le seul qui range ses couleurs oreille par oreille.
        let ears = v.health.is_some() && headset;
        let inputs = s.inputs.clone();
        let (mut pick, mut compose, mut desk) = (None, false, false);
        card(ui, |ui| {
            title(ui, "Ses lumières");
            let p = &mut s.cfg.profiles[cur];
            let common = p.lighting.clone();
            let d = p.device(&key);
            ui.horizontal_wrapped(|ui| {
                for (f, name, help) in [
                    (Follow::Desk, "Avec le bureau", "Il suit l'ambiance choisie pour tout le bureau"),
                    (Follow::Own, "Ses propres couleurs", "Il garde son ambiance à lui"),
                    (Follow::Off, "Éteint", "Le reste du bureau continue"),
                ] {
                    if pill(ui, d.follow == f, name).on_hover_text(help).clicked() && d.follow != f {
                        // La première fois, on part de ce qui est déjà affiché.
                        if f == Follow::Own && d.lighting == Default::default() {
                            d.lighting = common.clone();
                        }
                        d.follow = f;
                    }
                }
            });
            if d.follow != Follow::Off {
                ui.add_space(4.0);
                ui.label("Luminosité");
                super::pages::percent(ui, &mut d.level, "Luminosité de l'appareil");
                if headset {
                    ui.add_space(4.0);
                    switch(ui, &mut d.pair, "Même couleur des deux côtés", "Décoché, les vagues passent d'une oreille à l'autre, comme sur le reste du bureau.");
                }
            }
            match d.follow {
                Follow::Desk => {
                    ui.horizontal_wrapped(|ui| {
                        dim(ui, "Il change avec tout le bureau.");
                        desk = ui.button("Changer l'ambiance du bureau").clicked();
                    });
                }
                Follow::Off => {
                    dim(ui, "Ses lumières reviennent dès que tu choisis autre chose.");
                }
                Follow::Own => {
                    ui.add_space(6.0);
                    let now = d.lighting.clone();
                    let w = ui.available_width();
                    let n = ((w + 10.0) / 150.0).floor().max(2.0) as usize;
                    let size = vec2((w + 10.0) / n as f32 - 10.0, 74.0);
                    let mine = s.cfg.effects.iter().map(|e| (e.effect_name.clone(), e.lighting.clone()));
                    let all: Vec<_> = mine.chain(ambiances::ALL.iter().map(|a| (a.name.to_string(), a.lighting()))).collect();
                    ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                    for row in all.chunks(n) {
                        ui.horizontal(|ui| {
                            for (name, l) in row {
                                if super::bureau::tile(ui, size, name, l, &inputs, *l == now).clicked() {
                                    pick = Some(l.clone());
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        compose = icon_button(ui, icons::SLIDERS_HORIZONTAL, "Composer ses couleurs").on_hover_text(format!("Effet, couleurs et calques de ce {kind} seulement")).clicked();
                    });
                }
            }
        });
        if ears {
            card(ui, |ui| tuning(ui, s, &key));
        }
        if let Some(l) = pick {
            s.cfg.profiles[cur].device(&key).lighting = l;
            s.lights_on = true;
        }
        if compose || desk {
            self.alone = compose.then_some(key);
            self.compose = compose;
            self.page = Page::Lights;
        }
    }

    // ------------------------------------------------------ Fiche et photo
    pub(super) fn info(&mut self, ui: &mut Ui, s: &mut State) {
        self.take_picked(s);
        let Some(v) = s.devices.iter().find(|d| d.desc.key == self.selected).cloned() else {
            return self.no_device(ui, s, icons::LINK, "appareil");
        };
        let key = v.desc.key.clone();
        let w = ui.available_width();
        let ratio = draw::aspect(&v);
        // Les lumières se placent en les glissant directement sur la photo.
        let has = s.cfg.photos.contains_key(&key);
        let h = if has { (w / ratio).min(460.0) } else { (w / ratio).min(300.0) };
        let (r, resp) = ui.allocate_exact_size(vec2(w, h.max(220.0)), Sense::click_and_drag());
        draw::table(ui.painter(), r);
        let at = draw::fit(r.shrink(16.0), ratio);
        draw::device(ui, at, &v, s.cfg.settings.iso_keyboard);
        if let Some(p) = s.cfg.photos.get_mut(&key) {
            self.handles(ui, at, &resp, &v, p);
        }
        ui.add_space(10.0);
        card(ui, |ui| {
            title(ui, "Ta photo");
            self.photo_card(ui, s, &v);
        });
        card(ui, |ui| {
            title(ui, "Fiche");
            let line = |ui: &mut Ui, a: &str, b: String| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(200.0, 20.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, a, FontId::proportional(14.5), DIM);
                    ui.label(b);
                });
            };
            line(ui, "Modèle", v.desc.name.clone());
            line(ui, "Type", kind_name(v.desc.kind).into());
            line(ui, "Lumières réglables", match v.desc.leds.len() { 0 => "Aucune".into(), n => n.to_string() });
            if let DevLayout::Keys(b) = v.desc.layout {
                line(ui, "Éclairage", if b.each { "Touche par touche".into() } else { "Par zones".into() });
            }
            line(ui, "Identifiant USB", v.desc.key.to_uppercase());
            if let Some(c) = draw::credit(&v) {
                line(ui, "Photo", c);
            }
            if v.write_ms > 0.0 {
                line(ui, "Temps d'envoi d'une image", format!("{:.1} ms", v.write_ms).replace('.', ","));
            }
            if let Some(h) = &v.health {
                line(ui, "Liaison", h.replace('.', ","));
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if !v.desc.leds.is_empty() && icon_button(ui, icons::SPARKLES, "Repérer").on_hover_text("Une vague blanche passe sur cet appareil").clicked() {
                    let [x, y, w, h] = crate::engine::desk(v.desc.kind);
                    s.ripples.push(Ripple { x: x + w / 2.0, y: y + h / 2.0, at: Instant::now() });
                }
                if icon_button(ui, icons::DOWNLOAD, "Voir son pilote Windows").clicked() {
                    self.drv_find = short(&v).to_string();
                    self.page = Page::Drivers;
                }
                let base = crate::drivers::base(&key).to_string();
                if s.cfg.approved.contains(&base) && icon_button(ui, icons::REFRESH_CW, "Refaire l'essai").on_hover_text("Si ses couleurs ne sont pas les bonnes").clicked() {
                    s.cfg.approved.retain(|x| *x != base);
                    s.cfg.color_order.remove(&base);
                    s.want_rescan = true;
                    self.page = Page::Home;
                }
            });
        });
    }

    fn photo_card(&mut self, ui: &mut Ui, s: &mut State, v: &DevView) {
        let key = &v.desc.key;
        let mut pick = false;
        let Some(p) = s.cfg.photos.get_mut(key) else {
            dim(ui, "Prends ton appareil en photo, vu de dessus, sur un fond uni. OpenPeriph l'affiche à la place du dessin et fait briller ses lumières dessus. La photo reste sur ton PC.");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                pick = primary(ui, "Utiliser ma photo").clicked();
                dim(ui, "ou glisse-la dans cette fenêtre (JPG, PNG ou WebP)");
            });
            if pick {
                self.pick_photo(key.clone());
            }
            return;
        };
        let few = v.desc.leds.len() <= 12;
        dim(ui, if v.desc.leds.is_empty() {
            "Cet appareil n'a pas de lumière à placer."
        } else if few {
            "Glisse chaque point sur la photo, là où se trouve la lumière."
        } else {
            "Glisse les deux coins pour encadrer la partie lumineuse, par exemple toutes les touches du clavier."
        });
        ui.add_space(4.0);
        let mut again = false;
        ui.horizontal_wrapped(|ui| {
            pick = icon_button(ui, icons::CAMERA, "Changer de photo").clicked();
            if icon_button(ui, icons::REDO_2, "Tourner").clicked() {
                p.rotate();
                again = true;
            }
        });
        ui.add_space(4.0);
        ui.label("Effacer le fond uni");
        let r = super::pages::percent(ui, &mut p.cut, "Effacer le fond");
        again |= r.drag_stopped() || r.changed() && !r.dragged();
        if !v.desc.leds.is_empty() {
            ui.label("Taille des lueurs");
            super::pages::percent(ui, &mut p.glow, "Taille des lueurs");
            p.glow = p.glow.clamp(0.02, 0.8);
        }
        if again {
            if let Err(e) = photos::develop(key, p) {
                self.toast = Some((e, Instant::now()));
            }
        }
        ui.add_space(4.0);
        if icon_button(ui, icons::TRASH_2, "Revenir au dessin").clicked() {
            s.cfg.photos.remove(key);
            photos::remove(key);
        }
        if pick {
            self.pick_photo(key.clone());
        }
    }

    /// Poignées pour placer les lumières.
    fn handles(&mut self, ui: &mut Ui, at: Rect, resp: &Response, v: &DevView, p: &mut Photo) {
        let n = v.desc.leds.len();
        if n == 0 {
            return;
        }
        let few = n <= 12;
        let mut pts: Vec<Pos2> = if few {
            v.desc.leds.iter().enumerate().map(|(i, l)| { let (x, y) = p.place(i, l.x, l.y); at.lerp_inside(vec2(x, y)) }).collect()
        } else {
            let [a, b, c, d] = p.area;
            vec![at.lerp_inside(vec2(a, b)), at.lerp_inside(vec2(c, d))]
        };
        let near = |q: Pos2| (0..pts.len()).map(|i| (i, pts[i].distance(q))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| x.1 < 26.0).map(|x| x.0);
        let hot = resp.hover_pos().and_then(near);
        if resp.drag_started() {
            self.held = resp.interact_pointer_pos().and_then(near);
        }
        if let (Some(i), true, Some(q)) = (self.held.filter(|i| *i < pts.len()), resp.dragged(), resp.interact_pointer_pos()) {
            let k = ((q - at.min) / at.size()).clamp(Vec2::ZERO, Vec2::splat(1.0));
            pts[i] = at.lerp_inside(k);
            if few {
                p.spots.retain(|s| s.0 != i);
                p.spots.push((i, k.x, k.y));
            } else if i == 0 {
                (p.area[0], p.area[1]) = (k.x.min(p.area[2] - 0.05), k.y.min(p.area[3] - 0.05));
            } else {
                (p.area[2], p.area[3]) = (k.x.max(p.area[0] + 0.05), k.y.max(p.area[1] + 0.05));
            }
        }
        if resp.drag_stopped() {
            self.held = None;
        }
        let q = ui.painter();
        if !few {
            q.rect_stroke(Rect::from_two_pos(pts[0], pts[1]), 6, Stroke::new(1.5, Color32::from_white_alpha(150)), StrokeKind::Middle);
        }
        for (i, c) in pts.iter().enumerate() {
            let on = self.held == Some(i) || self.held.is_none() && hot == Some(i);
            q.circle(*c, if on { 10.0 } else { 8.0 }, Color32::from_black_alpha(110), Stroke::new(2.0, Color32::WHITE));
            if few && on {
                q.text(*c + vec2(0.0, 24.0), Align2::CENTER_CENTER, &v.desc.leds[i].name, semi(13.5), TEXT);
            }
        }
        if hot.is_some() || self.held.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    /// Ouvre la fenêtre de Windows pour choisir un fichier, sans bloquer l'interface.
    fn pick_photo(&mut self, key: String) {
        let (tx, rx) = mpsc::channel();
        self.picked = Some((key, rx));
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::platform::pick_image());
            ctx.request_repaint();
        });
    }

    fn take_picked(&mut self, s: &mut State) {
        let Some((key, rx)) = &self.picked else { return };
        match rx.try_recv() {
            Ok(f) => {
                let key = key.clone();
                self.picked = None;
                if let Some(f) = f {
                    self.use_photo(s, &key, f);
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => self.picked = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Réglages : le paquet de photos des modèles.
    pub(super) fn pack_card(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            title(ui, "Photos des appareils");
            let size = draw::pack_size();
            let Some((photos, models, built_in)) = size else {
                dim(ui, "Avec un paquet de photos, chaque appareil connu se montre en vrai, et ses lumières brillent par-dessus en direct. C'est un seul fichier, et il reste sur ton PC.");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Ajouter un paquet de photos").clicked() {
                        self.aside(|| super::outils::Answer::File(crate::platform::pick_photos(), Page::Settings));
                    }
                    dim(ui, "ou glisse le fichier .opphotos dans cette fenêtre");
                });
                return;
            };
            switch(ui, &mut s.cfg.settings.photos, "Montrer les photos", "Sans elles, OpenPeriph utilise ses dessins. Une photo que tu as prise toi-même passe toujours devant.");
            dim(ui, format!("{photos} photos pour {models} modèles{}. Les autres gardent leur dessin.", if built_in { ", livrées avec OpenPeriph" } else { ", d'un paquet que tu as ajouté" }));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if icon_button(ui, icons::IMAGE, if built_in { "Utiliser un autre paquet" } else { "Changer de paquet" }).clicked() {
                    self.aside(|| super::outils::Answer::File(crate::platform::pick_photos(), Page::Settings));
                }
                if !built_in && icon_button(ui, icons::REDO_2, "Revenir aux photos d'origine").clicked() {
                    crate::modeles::remove();
                    draw::use_pack(ui.ctx(), crate::modeles::Pack::best());
                    self.say("Photos d'origine remises. Le fichier que tu avais choisi n'est pas touché.");
                }
            });
        });
    }

    pub(super) fn use_pack(&mut self, s: &mut State, f: &std::path::Path) {
        match crate::modeles::install(f) {
            Ok(p) => {
                self.say(format!("{} photos ajoutées", p.photos.len()));
                s.cfg.settings.photos = true;
                draw::use_pack(&self.ctx, Some(p));
            }
            Err(e) => self.say(e),
        }
    }

    pub(super) fn use_photo(&mut self, s: &mut State, key: &str, f: PathBuf) {
        match photos::import(key, &f) {
            Ok(mut p) => {
                let n = s.devices.iter().find(|d| d.desc.key == key).map_or(0, |d| d.desc.leds.len());
                p.glow = if n > 40 { 0.045 } else if n > 12 { 0.08 } else { 0.16 };
                s.cfg.photos.insert(key.into(), p);
                self.say("Photo ajoutée. Place maintenant les lumières dessus.");
            }
            Err(e) => self.say(e),
        }
    }
}

/// Vignette de la rangée d'appareils.
fn chip(ui: &mut Ui, w: f32, on: bool, name: &str) -> Response {
    let g = fitted(ui.painter(), name, semi(12.0), TEXT, w - 12.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 80.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    p.rect_filled(r, 14, if on { Color32::from_white_alpha(26) } else if hot { Color32::from_white_alpha(16) } else { Color32::from_white_alpha(7) });
    if on {
        p.rect_stroke(r, 14, Stroke::new(2.0, accent()), StrokeKind::Inside);
    }
    p.galley_with_override_text_color(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 21.0), g, if on || hot { TEXT } else { DIM });
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Réglage guidé du casque : l'utilisateur regarde, et dit ce qu'il voit.
fn tuning(ui: &mut Ui, s: &mut State, key: &str) {
    use crate::device::Off;
    title(ui, "Réglage du casque");
    let Some(t) = s.tuning.clone().filter(|t| t.key == key) else {
        dim(ui, "Une oreille reste allumée, ou change en retard ? OpenPeriph essaie plusieurs façons de parler à ton casque. Tu regardes, et il garde celle qui marche.");
        ui.horizontal(|ui| {
            if primary(ui, "Régler le casque").clicked() {
                s.tuned.clear();
                s.tuning = Some(Tuning::new(key));
            }
            if s.cfg.settings.headset != Default::default() && ui.button("Revenir au réglage d'origine").clicked() {
                s.cfg.settings.headset = Default::default();
            }
        });
        return;
    };
    let lit = t.color() != Rgb::BLACK;
    let (part, ask, yes, no) = if t.sync {
        ("2 sur 2 : les deux oreilles", "Tout le bureau passe du rouge au bleu. Les deux oreilles changent-elles ensemble, en même temps que la souris ?", "Oui, ensemble", "Non, une est en retard")
    } else {
        ("1 sur 2 : l'extinction", "Le casque s'allume en orange deux secondes, puis s'éteint quatre secondes. Regarde bien quand c'est écrit « éteint ».", "Oui, complètement éteint", "Non, il reste allumé")
    };
    ui.label(RichText::new(format!("Étape {part}")).font(semi(15.5)));
    ui.label(ask);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        ui.painter().circle(r.center(), 9.0, c32(t.color()), Stroke::new(1.5, LINE));
        let now = if t.sync { if t.color().r > 0 { "En ce moment : rouge" } else { "En ce moment : bleu" } } else if lit { "En ce moment : allumé" } else { "En ce moment : éteint" };
        ui.label(RichText::new(now).font(semi(15.0)));
        dim(ui, format!("Façon {} sur {}", t.way + 1, t.ways()));
    });
    ui.add_space(4.0);
    let mut answer = None;
    ui.horizontal_wrapped(|ui| {
        if primary(ui, yes).clicked() {
            answer = Some("oui");
        }
        if ui.button(no).clicked() {
            answer = Some("non");
        }
        if !t.sync && ui.button("Presque : une faible lueur").clicked() {
            answer = Some("lueur");
        }
        if ui.button("Arrêter").clicked() {
            s.tuning = None;
        }
    });
    let Some(a) = answer else { return };
    s.tuned.push(format!("{} façon {} : {a}", if t.sync { "synchro" } else { "extinction" }, t.way + 1));
    let mut n = Tuning { since: Instant::now(), ..t.clone() };
    if a == "oui" {
        if t.sync {
            s.cfg.settings.headset = t.tune();
            s.tuning = None;
            s.note(format!("Casque réglé : {:?}", t.tune()));
            return;
        }
        (n.sync, n.way, n.off) = (true, 0, t.tune().off);
    } else if t.way + 1 < t.ways() {
        n.way += 1;
    } else if !t.sync {
        // Rien n'éteint complètement : la lueur est ce qui s'en approche le plus.
        (n.sync, n.way, n.off) = (true, 0, Off::Lueur);
    } else {
        s.cfg.settings.headset = crate::device::Tune { off: t.off, ..Default::default() };
        s.tuning = None;
        s.note("Casque : aucune façon n'a synchronisé les deux oreilles. Copie le rapport de Diagnostic.");
        return;
    }
    s.tuning = Some(n);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Depuis un appareil, on atteint tout ce qui le concerne.
    #[test]
    fn tout_est_sous_l_appareil() {
        let has = |k, s, p| tabs_of(k, s).iter().any(|t| t.0 == p);
        assert!(has(DeviceKind::Keyboard, true, Page::Keys) && has(DeviceKind::Keyboard, true, Page::Oled) && !has(DeviceKind::Keyboard, false, Page::Oled));
        assert!(has(DeviceKind::Headset, false, Page::Headset) && has(DeviceKind::Mouse, false, Page::Mouse));
        for k in [DeviceKind::Mouse, DeviceKind::Headset, DeviceKind::Mousepad, DeviceKind::Motherboard, DeviceKind::Gpu, DeviceKind::Gamepad, DeviceKind::Speaker, DeviceKind::Microphone, DeviceKind::Other] {
            assert!(has(k, false, Page::Colors) && has(k, false, Page::Info));
        }
    }
}
