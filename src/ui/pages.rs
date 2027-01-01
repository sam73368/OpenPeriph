use super::*;
use crate::config::{Follow, Painted, Profile};
use crate::device::Layout as DevLayout;
use crate::effects::{self, Direction, Effect, Inputs, Lighting, PALETTE};
use crate::media;
use crate::platform;

const SWATCHES: [Rgb; 12] = [
    Rgb::new(0xFF, 0x1E, 0x3C),
    Rgb::new(0xFF, 0x7A, 0x00),
    Rgb::new(0xFF, 0xD0, 0x00),
    Rgb::new(0x9D, 0xFF, 0x00),
    Rgb::new(0x00, 0xFF, 0x6A),
    Rgb::new(0x00, 0xFF, 0xD5),
    Rgb::new(0x00, 0xA2, 0xFF),
    Rgb::new(0x2B, 0x3D, 0xFF),
    Rgb::new(0x8A, 0x2B, 0xFF),
    Rgb::new(0xFF, 0x2B, 0xD6),
    Rgb::new(0xFF, 0xB4, 0x6B),
    Rgb::new(0xFF, 0xFF, 0xFF),
];

fn swatches(ui: &mut Ui) -> Option<Rgb> {
    let mut hit = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for c in SWATCHES {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Couleur {}", c.hex())));
            ui.painter().circle_filled(r.center(), if resp.hovered() || resp.has_focus() { 12.0 } else { 10.0 }, c32(c));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                hit = Some(c);
            }
        }
    });
    hit
}

/// Éclairage, mesures et instant à montrer dans un aperçu, même quand rien ne joue.
pub(super) fn sample_of(ui: &Ui, l: &Lighting, inp: &Inputs, moving: bool) -> (Lighting, Inputs, f32) {
    let t = if moving { ui.input(|i| i.time) as f32 % 4000.0 * effects::rate(0.5) + 3.0 } else {
        // Un instant où l'effet se reconnaît bien, même figé.
        match l.effect {
            Effect::Respiration => 1.43,
            Effect::Comete => 2.0,
            Effect::Etoiles => 5.2,
            Effect::Scanner => 1.0,
            _ => 3.4,
        }
    };
    let mut l = l.clone();
    let mut inp = inp.clone();
    match l.effect {
        Effect::Musique if inp.bands == [0.0; 3] => {
            let b = |k: f32| (0.55 + 0.4 * (t * k).sin()).max(0.1);
            inp.bands = [b(2.1), b(1.4), b(2.9)];
        }
        Effect::Spectre if inp.spectrum == [0.0; 16] => {
            inp.spectrum = std::array::from_fn(|i| 0.45 + 0.4 * (t * 2.3 + i as f32 * 0.8).sin() * (t + i as f32 * 1.7).cos());
        }
        Effect::Charge => inp.cpu = 0.55 + 0.3 * (t * 1.3).sin(),
        Effect::Reactif => {
            let n = (t * 3.0) as i32;
            inp.presses = (0..4).map(|i| (((n - i) * 7 % 18).rem_euclid(18) as f32 / 17.0, ((n - i) * 3).rem_euclid(5) as f32 / 4.0, (t * 3.0).fract() / 3.0 + i as f32 / 3.0)).collect();
        }
        Effect::Frappe => inp.presses = vec![(0.35, 0.5, (t * 0.6).fract() * 1.4), (0.75, 0.25, (t * 0.6 + 0.5).fract() * 1.4)],
        Effect::Ecran if inp.screen.is_empty() => {
            l.effect = Effect::Plasma;
            l.colors = PALETTE.to_vec();
        }
        _ => {}
    }
    (l, inp, t)
}

/// Aperçu animé d'un effet, dessiné avec le vrai code de l'effet.
fn preview(ui: &Ui, r: Rect, l: &Lighting, inp: &Inputs, moving: bool) {
    let (nx, ny) = (18, 5);
    let (l, inp, t) = sample_of(ui, l, inp, moving);
    let (w, h) = (r.width() / nx as f32, r.height() / ny as f32);
    for i in 0..nx * ny {
        let (x, y) = (i % nx, i / nx);
        let c = effects::sample(&l, x as f32 / (nx - 1) as f32, y as f32 / (ny - 1) as f32, i, t, &inp);
        let q = Rect::from_min_size(r.min + vec2(x as f32 * w, y as f32 * h), vec2(w, h)).shrink(1.0);
        ui.painter().rect_filled(q, 2, blend(Color32::from_rgb(0x1C, 0x20, 0x2D), c32(c), (c.r.max(c.g).max(c.b) as f32 / 70.0).min(1.0)));
    }
}

fn effect_tiles(ui: &mut Ui, l: &mut Lighting, inp: &Inputs) {
    let n = ((ui.available_width() + 10.0) / 148.0).floor().max(2.0);
    let w = (ui.available_width() + 10.0) / n - 10.0;
    let rows = Effect::ALL.chunks(n as usize);
    for row in rows {
        ui.horizontal(|ui| {
            for &e in row {
                let sel = l.effect == e;
                let (r, resp) = ui.allocate_exact_size(vec2(w, 78.0), Sense::click());
                let m = e.meta();
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, sel, m.name));
                let hot = resp.hovered() || resp.has_focus();
                let fill = if sel { blend(CARD, accent(), 0.28) } else if hot { RAISED } else { blend(CARD, RAISED, 0.45) };
                ui.painter().rect(r, 10, fill, Stroke::new(if sel { 2.0 } else { 0.0 }, accent()), StrokeKind::Inside);
                let mut demo = l.clone();
                demo.set_effect(e);
                preview(ui, Rect::from_min_size(r.min + vec2(9.0, 9.0), vec2(w - 18.0, 36.0)), &demo, inp, sel || hot);
                ui.painter().text(pos2(r.left() + 11.0, r.bottom() - 16.0), Align2::LEFT_CENTER, m.name, if sel { semi(13.5) } else { FontId::proportional(13.5) }, TEXT);
                if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(m.help).clicked() {
                    l.set_effect(e);
                }
            }
        });
    }
}

pub(super) fn percent(ui: &mut Ui, v: &mut f32, name: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = ui.available_width() - 56.0;
        ui.spacing_mut().interact_size.y = 24.0;
        let r = ui.add(Slider::new(v, 0.0..=1.0).show_value(false));
        r.widget_info(|| WidgetInfo::slider(true, *v as f64 * 100.0, name));
        ui.label(RichText::new(format!("{:.0} %", *v * 100.0)).color(DIM));
        r
    })
    .inner
}

fn lighting_options(ui: &mut Ui, l: &mut Lighting, level: (&str, &mut f32)) {
    let m = l.effect.meta();
    title(ui, m.name);
    dim(ui, m.help);
    ui.add_space(8.0);
    if m.colors.1 > 0 {
        ui.label(if m.colors.1 == 1 { "Couleur" } else { "Couleurs" });
        let mut remove = None;
        let n = l.colors.len().min(m.colors.1);
        for i in 0..n {
            ui.horizontal(|ui| {
                color_edit(ui, &mut l.colors[i], ("couleur", i));
                if n > m.colors.0 && icon_button(ui, icons::X, "").on_hover_text("Retirer").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            l.colors.remove(i);
        }
        if n < m.colors.1 && icon_button(ui, icons::PLUS, "Ajouter une couleur").clicked() {
            l.colors.truncate(n);
            let next = PALETTE.iter().find(|c| !l.colors.contains(c)).copied().unwrap_or(Rgb::WHITE);
            l.colors.push(next);
        }
        if n == 1 {
            if let Some(c) = swatches(ui) {
                l.colors[0] = c;
            }
        }
        ui.add_space(6.0);
    }
    if m.speed {
        ui.label("Vitesse");
        percent(ui, &mut l.speed, "Vitesse");
        ui.add_space(4.0);
    }
    if m.direction {
        ui.label("Direction");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for d in Direction::ALL {
                if pill(ui, l.direction == d, d.arrow()).clicked() {
                    l.direction = d;
                }
            }
        });
        ui.add_space(4.0);
    }
    ui.label(level.0);
    percent(ui, level.1, level.0);
}

impl App {
    pub(super) fn no_device(&mut self, ui: &mut Ui, s: &mut State, i: &str, what: &str) {
        if !s.pending.is_empty() {
            let names: Vec<_> = s.pending.iter().map(|p| p.name.as_str()).collect();
            empty(ui, i, &format!("Pas encore de {what} accepté"), &format!("OpenPeriph a reconnu : {}. Il attend un essai réussi avant de leur envoyer des couleurs.", names.join(", ")));
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                if primary(ui, "Faire l'essai").clicked() {
                    self.page = Page::Home;
                }
            });
            return;
        }
        empty(ui, i, &format!("Aucun {what} détecté"), "Vérifie qu'il est branché en USB et que le logiciel du fabricant est fermé. La page Diagnostic montre tout ce qu'OpenPeriph voit.");
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            if icon_button(ui, icons::REFRESH_CW, "Chercher à nouveau").clicked() {
                s.want_rescan = true;
            }
        });
    }

    // ----------------------------------------------------------- Éclairage
    pub(super) fn lights(&mut self, ui: &mut Ui, s: &mut State) {
        ui.horizontal(|ui| {
            if ui.add(Button::new(icon(icons::CHEVRON_LEFT, 18.0).color(DIM)).frame(false)).on_hover_text("Retour aux ambiances (Échap)").clicked() {
                self.compose = false;
            }
            ui.label(RichText::new("Composer").font(display(24.0)));
            ui.add_space(6.0);
            self.undo_buttons(ui, s);
        });
        ui.add_space(4.0);
        let cur = s.current();
        if s.devices.is_empty() {
            return self.no_device(ui, s, icons::LIGHTBULB, "appareil lumineux");
        }
        let iso = s.cfg.settings.iso_keyboard;
        if self.alone.as_ref().is_some_and(|k| !s.devices.iter().any(|d| d.desc.key == *k)) {
            self.alone = None;
        }
        // Tout le bureau, ou un seul appareil.
        ui.horizontal_wrapped(|ui| {
            if pill(ui, self.alone.is_none(), "Tout le bureau").clicked() {
                self.alone = None;
            }
            for d in s.devices.iter().filter(|d| !d.desc.leds.is_empty()) {
                if pill(ui, self.alone.as_deref() == Some(&d.desc.key), super::appareil::short(d).to_string()).on_hover_text("Composer ses couleurs à lui seul").clicked() {
                    self.alone = Some(d.desc.key.clone());
                }
            }
        });
        if let Some(k) = &self.alone {
            let p = &mut s.cfg.profiles[cur];
            let common = p.lighting.clone();
            let d = p.device(k);
            if d.follow != Follow::Own {
                // On part de l'effet commun plutôt que d'un réglage vide.
                if d.lighting == Lighting::default() {
                    d.lighting = common;
                }
                dim(ui, "Cet appareil suit le bureau. Dès que tu changes quelque chose ici, il garde ses propres couleurs.");
            }
        }
        ui.add_space(6.0);
        let w = ui.available_width();
        match self.alone.as_ref().and_then(|k| s.devices.iter().find(|d| d.desc.key == *k)) {
            None => {
                let (r, _) = ui.allocate_exact_size(vec2(w, (w * 0.36).min(400.0)), Sense::hover());
                draw::desk(ui, r, &s.devices, iso);
            }
            Some(v) => {
                let (r, _) = ui.allocate_exact_size(vec2(w, 280.0), Sense::hover());
                draw::table(ui.painter(), r);
                draw::device(ui, draw::fit(r.shrink(18.0), draw::aspect(v)), v, iso);
            }
        }
        ui.add_space(8.0);

        let inputs = s.inputs.clone();
        let p = &mut s.cfg.profiles[cur];
        let mut brightness = p.brightness;
        let mut whole = match &self.alone {
            None => p.lighting.clone(),
            Some(k) => p.device(k).lighting.clone(),
        };
        let was = whole.clone();
        self.layer_row(ui, &mut whole);
        self.layer_options(ui, &mut whole, &s.devices, iso);
        ui.add_space(4.0);
        let mut opacity = 1.0;
        let layer = self.layer.checked_sub(1).filter(|i| *i < whole.layers.len());
        let l = match layer {
            Some(i) => {
                opacity = whole.layers[i].opacity;
                &mut whole.layers[i].light
            }
            None => &mut whole,
        };
        let side = 290.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(w - side - 16.0, 0.0), egui::Layout::top_down(Align::Min), |ui| effect_tiles(ui, l, &inputs));
            ui.allocate_ui_with_layout(vec2(side, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                card(ui, |ui| {
                    lighting_options(ui, l, if layer.is_some() { ("Intensité du calque", &mut opacity) } else { ("Luminosité", &mut brightness) });
                    let note = match l.effect {
                        Effect::Musique | Effect::Spectre => Some(s.audio_error.as_ref().map_or("OpenPeriph écoute la sortie audio par défaut. Rien n'est enregistré.".into(), |e| format!("Son indisponible : {e}"))),
                        Effect::Ecran => Some("Fonctionne sur l'écran principal. Certains jeux en plein écran exclusif restent noirs : utilise le mode fenêtré sans bordure.".into()),
                        Effect::Reactif | Effect::Frappe => Some("Pendant cet effet seulement, OpenPeriph regarde quelles touches sont enfoncées. Rien n'est gardé ni envoyé.".into()),
                        Effect::Temperature if inputs.gpu_temp.is_none() => Some("Aucune carte NVIDIA détectée.".to_string()),
                        _ => None,
                    };
                    if let Some(n) = note {
                        ui.add_space(6.0);
                        dim(ui, n);
                    }
                });
            });
        });
        if let Some(i) = layer {
            whole.layers[i].opacity = opacity;
        }
        ui.add_space(6.0);
        self.saved_effects(ui, &mut s.cfg.effects, &mut whole);
        let p = &mut s.cfg.profiles[cur];
        match &self.alone {
            None => p.lighting = whole,
            Some(k) if whole != was => {
                let d = p.device(k);
                (d.lighting, d.follow) = (whole, Follow::Own);
            }
            _ => {}
        }
        p.brightness = brightness;
        let painted: usize = p.devices.values().map(|d| d.painted.len()).sum();
        if painted > 0 {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                dim(ui, many(painted, "touche peinte reste par-dessus l'ambiance.", "touches peintes restent par-dessus l'ambiance."));
                if ui.button("Voir le clavier").clicked() {
                    self.page = Page::Keyboard;
                }
            });
        }
    }

    // ------------------------------------------------------------- Clavier
    pub(super) fn keyboard(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let Some(v) = s.devices.iter().find(|d| d.desc.key == self.selected && d.desc.kind == DeviceKind::Keyboard) else {
            return self.no_device(ui, s, icons::KEYBOARD, "clavier");
        };
        if let Some(e) = &v.error {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.label(e);
            });
        }
        let key = v.desc.key.clone();
        let n = v.desc.leds.len();
        let w = ui.available_width();
        let Some(b) = (match v.desc.layout { DevLayout::Keys(b) if b.each => Some(b), _ => None }) else {
            self.portrait(ui, s, vec2(w, 300.0));
            ui.add_space(6.0);
            dim(ui, "Ce clavier s'éclaire par zones : il ne se peint pas touche par touche. ");
            self.own_light(ui, s);
            return;
        };
        let iso = s.cfg.settings.iso_keyboard;
        let (r, resp) = ui.allocate_exact_size(vec2(w, ((w - 32.0) / draw::view_aspect(v, b) + 32.0).min(430.0)), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Clavier à peindre"));
        draw::table(ui.painter(), r);
        let keys = draw::board_view(ui.painter(), r.shrink(16.0), v, b, iso);
        let hover = resp.hover_pos().and_then(|p| keys.iter().find(|k| k.1.contains(p)).copied());
        let painted = &mut s.cfg.profiles[cur].device(&key).painted;
        if let Some((k, kr)) = hover {
            let led = k.led;
            let c = if self.eraser { TEXT } else { c32(self.brush) };
            ui.painter().rect_stroke(kr, 5, Stroke::new(2.5, c), StrokeKind::Outside);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if ui.input(|i| i.pointer.primary_down()) || resp.clicked() {
                paint(painted, [led], (!self.eraser).then_some(self.brush));
            }
        }
        ui.add_space(6.0);
        dim(ui, "Clique sur une touche, ou glisse sur plusieurs, pour les peindre par-dessus l'ambiance.");
        ui.add_space(6.0);

        ui.columns(2, |c| {
            card(&mut c[0], |ui| {
                title(ui, "Pinceau");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if pill(ui, !self.eraser, "Peindre").clicked() {
                        self.eraser = false;
                    }
                    if pill(ui, self.eraser, "Gommer").clicked() {
                        self.eraser = true;
                    }
                });
                ui.add_space(4.0);
                let old = self.brush;
                ui.horizontal(|ui| color_edit(ui, &mut self.brush, "pinceau"));
                if let Some(c) = swatches(ui) {
                    self.brush = c;
                }
                if self.brush != old {
                    self.eraser = false;
                }
            });
            card(&mut c[1], |ui| {
                title(ui, "Peindre un groupe");
                ui.add_space(4.0);
                let mut group: Option<Vec<usize>> = None;
                ui.horizontal_wrapped(|ui| {
                    for (name, leds) in b.groups(iso) {
                        if ui.button(name).clicked() {
                            group = Some(leds);
                        }
                    }
                    if ui.button("Tout").clicked() {
                        group = Some((0..n).collect());
                    }
                });
                if let Some(g) = group {
                    paint(painted, g, (!self.eraser).then_some(self.brush));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(!painted.is_empty(), |ui| icon_button(ui, icons::TRASH_2, "Tout effacer")).inner.clicked() {
                        painted.clear();
                    }
                    dim(ui, if painted.is_empty() { "Aucune touche peinte".into() } else { many(painted.len(), "touche peinte", "touches peintes") });
                });
            });
        });
        ui.add_space(6.0);
        self.own_light(ui, s);
        card(ui, |ui| {
            switch(ui, &mut s.cfg.settings.iso_keyboard, "Clavier avec une touche à gauche du Z", "Active-le si ta touche Entrée a une forme de L (format ISO).");
        });
    }

    // -------------------------------------------------------------- Souris
    pub(super) fn mouse(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let Some(v) = s.devices.iter().find(|d| d.desc.key == self.selected && d.desc.kind == DeviceKind::Mouse) else {
            return self.no_device(ui, s, icons::MOUSE, "souris");
        };
        if let Some(e) = &v.error {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.add(Label::new(e).wrap());
            });
            ui.add_space(6.0);
        }
        let desc = v.desc.clone();
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(270.0, 400.0), Sense::hover());
            draw::table(ui.painter(), r);
            draw::device(ui, if draw::pictured(v) { r.shrink2(vec2(18.0, 34.0)).translate(vec2(0.0, -12.0)) } else { r.shrink(12.0).translate(vec2(0.0, -10.0)) }, v, false);
            let g = fitted(ui.painter(), &desc.name, FontId::proportional(13.0), DIM, r.width() - 24.0);
            ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 24.0 - g.size().y / 2.0), g, DIM);
            ui.allocate_ui_with_layout(vec2(w - 280.0, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                card(ui, |ui| {
                    title(ui, "Sensibilité (DPI)");
                    let Some(d) = &desc.dpi else {
                        dim(ui, "OpenPeriph ne peut pas régler les DPI de cette souris.");
                        return;
                    };
                    let cfg = s.cfg.profiles[cur].device(&desc.key);
                    let mut dpi = cfg.dpi.unwrap_or(d.current);
                    ui.label(RichText::new(format!("{dpi}")).font(display(38.0)));
                    ui.spacing_mut().slider_width = ui.available_width() - 10.0;
                    let max = if dpi > 6400 { d.max } else { d.max.min(6400) };
                    let r = ui.add(Slider::new(&mut dpi, d.min..=max).step_by(d.step as f64).show_value(false));
                    r.widget_info(|| WidgetInfo::slider(true, dpi as f64, "DPI"));
                    let mut changed = r.changed();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for v in [400, 800, 1200, 1600, 2400, 3200, 6400, 12800].into_iter().filter(|v| (d.min..=d.max).contains(v)) {
                            if pill(ui, dpi == v, v.to_string()).clicked() {
                                dpi = v;
                                changed = true;
                            }
                        }
                    });
                    if changed {
                        cfg.dpi = Some(dpi);
                    }
                    ui.add_space(2.0);
                    if cfg.dpi.is_some() {
                        ui.horizontal(|ui| {
                            dim(ui, format!("La souris indique {} DPI.", d.current));
                            if ui.button("Laisser la souris décider").clicked() {
                                cfg.dpi = None;
                            }
                        });
                    } else {
                        dim(ui, "Valeur lue dans la souris. OpenPeriph n'y touche pas tant que tu ne la changes pas.");
                    }
                    if desc.vendor == "Razer" {
                        dim(ui, "Une souris Razer garde ce réglage, même sans OpenPeriph. Il est envoyé une seule fois, quand tu lâches le curseur.");
                    }
                });
                if !desc.rates.is_empty() {
                    card(ui, |ui| {
                        title(ui, "Fréquence d'interrogation");
                        dim(ui, "Plus elle est haute, plus le curseur réagit vite.");
                        let cfg = s.cfg.profiles[cur].device(&desc.key);
                        ui.horizontal_wrapped(|ui| {
                            for &r in &desc.rates {
                                if pill(ui, cfg.rate.unwrap_or(desc.rate) == r, format!("{r} Hz")).clicked() {
                                    cfg.rate = Some(r);
                                }
                            }
                        });
                        if cfg.rate.is_some() && ui.button("Laisser la souris décider").clicked() {
                            cfg.rate = None;
                        }
                    });
                }
                if desc.host_mode.is_some() {
                    card(ui, |ui| {
                        switch(
                            ui,
                            &mut s.cfg.settings.host_mode,
                            "Contrôle logiciel",
                            "À activer seulement si la souris ignore tes réglages. Ses boutons de DPI et ses profils internes sont en pause pendant ce temps, et reviennent quand tu fermes OpenPeriph.",
                        );
                    });
                }
            });
        });
        ui.add_space(6.0);
        self.buttons(ui, s);
    }

    // -------------------------------------------------------------- Webcam
    pub(super) fn camera(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Les réglages s'appliquent partout : Discord, OBS, navigateur.");
        let media = self.media.view.clone();
        let mut m = media.lock().unwrap();
        ui.horizontal(|ui| {
            if icon_button(ui, icons::REFRESH_CW, "Actualiser").clicked() {
                self.media.send(Cmd::ScanCameras);
            }
            #[cfg(windows)]
            if icon_button(ui, icons::CAMERA, "Ouvrir l'application Caméra").clicked() {
                platform::open_path(std::path::Path::new("microsoft.windows.camera:"));
            }
        });
        if let Some(e) = &m.error {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.label(e);
            });
        }
        use std::sync::atomic::Ordering::Relaxed;
        let on = self.media.preview.load(Relaxed);
        if m.cameras.is_empty() {
            let t = if m.scanned { "Aucune webcam détectée" } else { "Recherche des webcams…" };
            empty(ui, icons::CAMERA, t, "Branche-la, puis clique sur Actualiser.");
            return;
        }
        let m = &mut *m;
        if on {
            if let Some(p) = m.picture.as_ref().filter(|_| self.picture.as_ref().is_none_or(|x| x.0 != m.picture_rev)) {
                let img = ColorImage::from_rgb([p.width, p.height], &p.rgb);
                match &mut self.picture {
                    Some((rev, t)) => {
                        t.set(img, TextureOptions::LINEAR);
                        *rev = m.picture_rev;
                    }
                    None => self.picture = Some((m.picture_rev, ui.ctx().load_texture("webcam", img, TextureOptions::LINEAR))),
                }
            }
        }
        for (i, cam) in m.cameras.iter_mut().enumerate() {
            card(ui, |ui| {
                let (mut reset, seen) = (false, on && m.filming == cam.name);
                ui.horizontal(|ui| {
                    title(ui, &cam.name);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        reset = !cam.controls.is_empty() && ui.button("Valeurs par défaut").clicked();
                        let (i, t) = if seen { (icons::SQUARE, "Arrêter l'aperçu") } else { (icons::PLAY, "Voir l'image") };
                        if icon_button(ui, i, t).on_hover_text("Une autre application ne peut pas utiliser la webcam en même temps").clicked() {
                            self.picture = None;
                            m.picture = None;
                            if seen {
                                self.media.preview.store(false, Relaxed);
                            } else {
                                m.error = None;
                                m.filming.clone_from(&cam.name);
                                self.media.start_preview(cam.name.clone());
                            }
                        }
                    });
                });
                if seen {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), Sense::hover());
                    ui.painter().rect_filled(r, 14, Color32::BLACK);
                    match &self.picture {
                        Some((_, t)) => Image::new(t).paint_at(ui, draw::fit(r, t.aspect_ratio())),
                        None => {
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Ouverture de la webcam…", FontId::proportional(15.0), DIM);
                        }
                    }
                }
                if cam.controls.is_empty() {
                    dim(ui, "Cette caméra n'offre aucun réglage.");
                }
                ui.add_space(4.0);
                for k in &mut cam.controls {
                    let before = (k.value, k.auto);
                    if reset && k.default >= k.min {
                        k.value = k.default;
                        k.auto = k.can_auto;
                    }
                    if !k.choices.is_empty() {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(190.0, 34.0), Sense::hover());
                            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, k.name, FontId::proportional(14.5), TEXT);
                            for (i, c) in k.choices.iter().enumerate() {
                                if pill(ui, k.value == i as i32, *c).clicked() {
                                    k.value = i as i32;
                                }
                            }
                        });
                        if !k.note.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(198.0);
                                dim(ui, k.note);
                            });
                        }
                        ui.add_space(2.0);
                    } else {
                        ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(190.0, 30.0), Sense::hover());
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, k.name, FontId::proportional(14.5), TEXT);
                        ui.spacing_mut().interact_size.y = 24.0;
                        ui.spacing_mut().slider_width = (ui.available_width() - 190.0).max(120.0);
                        ui.add_enabled_ui(!k.auto && k.can_manual, |ui| {
                            let r = ui.add(Slider::new(&mut k.value, k.min..=k.max).step_by(k.step as f64).show_value(false));
                            r.widget_info(|| WidgetInfo::slider(true, k.value as f64, k.name));
                        });
                        let (r, _) = ui.allocate_exact_size(vec2(46.0, 30.0), Sense::hover());
                        ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, k.value, FontId::proportional(13.5), DIM);
                        if k.can_auto {
                            ui.add_space(6.0);
                            toggle(ui, &mut k.auto, &format!("{} automatique", k.name));
                            ui.label(RichText::new("Auto").color(DIM).size(13.0));
                        }
                        });
                    }
                    if (k.value, k.auto) != before {
                        self.media.send(Cmd::Cam { cam: i, control: k.name, value: k.value, auto: k.auto });
                        media::remember(&mut s.cfg, &cam.name, k.name, k.value, k.auto);
                    }
                }
            });
        }
        card(ui, |ui| {
            switch(ui, &mut s.cfg.settings.restore_cameras, "Remettre mes réglages au démarrage", "Beaucoup de webcams oublient leurs réglages quand on les débranche ou qu'on redémarre.");
        });
    }

    // --------------------------------------------------------------- Audio
    pub(super) fn audio(&mut self, ui: &mut Ui, s: &mut State) {
        let view = self.media.view.clone();
        let mut m = view.lock().unwrap();
        if m.endpoints.is_empty() {
            self.media.send(Cmd::WatchAudio(true));
            empty(ui, icons::VOLUME_2, "Recherche des appareils audio…", "");
            return;
        }
        if let Some(e) = &m.error {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.label(e);
            });
        }
        let mut choose = None;
        let mic_level = m.mic_level;
        for (input, name) in [(false, "Sorties"), (true, "Micros")] {
            card(ui, |ui| {
                title(ui, name);
                ui.add_space(4.0);
                for e in m.endpoints.iter_mut().filter(|e| e.input == input) {
                    if let Some((id, v, t)) = &self.volume_hold {
                        if *id == e.id && t.elapsed() < Duration::from_millis(1500) {
                            e.volume = *v;
                        }
                    }
                    ui.horizontal(|ui| {
                        let i = match (input, e.muted) {
                            (false, false) => icons::VOLUME_2,
                            (false, true) => icons::VOLUME_X,
                            (true, false) => icons::MIC,
                            (true, true) => icons::MIC_OFF,
                        };
                        let b = ui.add(Button::new(icon(i, 17.0).color(if e.muted { BAD } else { TEXT })).min_size(Vec2::splat(36.0)));
                        let tip = if e.muted { "Réactiver le son" } else { "Couper le son" };
                        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{tip} : {}", e.name)));
                        if b.on_hover_text(tip).clicked() {
                            e.muted = !e.muted;
                            self.media.send(Cmd::Mute(e.id.clone(), e.muted));
                        }
                        let w = ui.available_width();
                        ui.allocate_ui_with_layout(vec2(w * 0.42, 36.0), egui::Layout::left_to_right(Align::Center), |ui| {
                            ui.set_width(w * 0.42);
                            ui.add(Label::new(&e.name).truncate());
                            if e.default {
                                ui.label(RichText::new("par défaut").color(GOOD).size(12.5));
                            } else if ui.add(Button::new(RichText::new("Utiliser").size(12.5)).min_size(vec2(0.0, 24.0))).on_hover_text("En faire l'appareil par défaut de Windows").clicked() {
                                choose = Some(e.id.clone());
                            }
                        });
                        if percent(ui, &mut e.volume, &format!("Volume : {}", e.name)).changed() {
                            self.volume_hold = Some((e.id.clone(), e.volume, Instant::now()));
                            self.media.send(Cmd::Volume(e.id.clone(), e.volume));
                        }
                    });
                    let live = if input && e.default { e.peak.max(mic_level) } else { e.peak };
                    meter(ui, if e.muted { 0.0 } else { live });
                }
                if input {
                    use std::sync::atomic::Ordering::Relaxed;
                    let on = self.media.mic_test.load(Relaxed);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if icon_button(ui, if on { icons::SQUARE } else { icons::MIC }, if on { "Arrêter le test" } else { "Tester le micro" }).clicked() {
                            if on {
                                self.media.mic_test.store(false, Relaxed);
                            } else {
                                self.media.start_mic_test();
                            }
                        }
                        dim(ui, if on { "Parle : la barre du micro par défaut doit bouger." } else { "Mesure seulement le niveau, sans rien enregistrer." });
                    });
                }
            });
        }
        if let Some(id) = choose {
            self.media.send(Cmd::Default(id));
        }
        card(ui, |ui| {
            title(ui, "Applications");
            if m.sessions.is_empty() {
                dim(ui, "Aucune application n'utilise le son en ce moment.");
            }
            let outs: Vec<(String, String)> = m.endpoints.iter().filter(|e| !e.input).map(|e| (e.id.clone(), e.name.clone())).collect();
            for a in m.sessions.iter_mut() {
                if let Some((id, v, t)) = &self.volume_hold {
                    if *id == a.id && t.elapsed() < Duration::from_millis(1500) {
                        a.volume = *v;
                    }
                }
                ui.horizontal(|ui| {
                    let b = ui.add(Button::new(icon(if a.muted { icons::VOLUME_X } else { icons::VOLUME_2 }, 17.0).color(if a.muted { BAD } else { TEXT })).min_size(Vec2::splat(36.0)));
                    let mut send = b.on_hover_text(if a.muted { "Réactiver le son" } else { "Couper le son" }).clicked();
                    if send {
                        a.muted = !a.muted;
                    }
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(w * 0.24, 36.0), egui::Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(w * 0.24);
                        ui.add(Label::new(&a.name).truncate());
                    });
                    // Sortie réservée à cette application.
                    if outs.len() > 1 && a.name != "Sons système" {
                        let key = a.name.to_lowercase();
                        let now = a.out.as_ref().and_then(|o| outs.iter().find(|x| x.0 == *o)).map(|x| x.1.clone()).or_else(|| s.cfg.app_outputs.get(&key).cloned());
                        let mut pick = None;
                        ComboBox::from_id_salt(("sortie", &a.id)).selected_text(now.as_deref().unwrap_or("Sortie du PC")).width(w * 0.27).truncate().show_ui(ui, |ui| {
                            if ui.selectable_label(now.is_none(), "Sortie du PC").clicked() {
                                pick = Some(String::new());
                            }
                            for (_, n) in &outs {
                                if ui.selectable_label(now.as_ref() == Some(n), n).clicked() {
                                    pick = Some(n.clone());
                                }
                            }
                        });
                        if let Some(n) = pick {
                            a.out = outs.iter().find(|x| x.1 == n).map(|x| x.0.clone());
                            if n.is_empty() {
                                s.cfg.app_outputs.remove(&key);
                            } else {
                                s.cfg.app_outputs.insert(key, n.clone());
                            }
                            self.media.send(Cmd::AppOutput(a.name.clone(), n));
                        }
                    }
                    if percent(ui, &mut a.volume, &format!("Volume : {}", a.name)).changed() {
                        self.volume_hold = Some((a.id.clone(), a.volume, Instant::now()));
                        send = true;
                    }
                    if send {
                        self.media.send(Cmd::Session(a.id.clone(), a.volume, a.muted));
                    }
                });
            }
            if outs.len() > 1 && !m.sessions.is_empty() {
                dim(ui, "Donne à chaque application sa sortie : Discord dans le casque, la musique dans les haut-parleurs. Certaines ne changent qu'au morceau suivant ou une fois rouvertes.");
            }
        });
        card(ui, |ui| {
            let c = &mut s.cfg.settings;
            switch(ui, &mut c.show_mic, "Voyant de micro coupé", "Impr. écran, Arrêt défil et Pause s'allument sur le clavier Apex quand le micro par défaut est coupé.");
            if c.show_mic {
                ui.horizontal(|ui| color_edit(ui, &mut c.mic_color, "voyant micro"));
            }
        });
        if s.devices.iter().any(|d| d.desc.kind == DeviceKind::Headset) && icon_button(ui, icons::HEADPHONES, "Égaliseur et son 3D du casque").clicked() {
            self.go(Page::Headset);
        }
        #[cfg(windows)]
        if icon_button(ui, icons::SETTINGS, "Paramètres de son de Windows").clicked() {
            platform::open_path(std::path::Path::new("ms-settings:sound"));
        }
    }

    // -------------------------------------------------------------- Mon PC
    pub(super) fn pc(&mut self, ui: &mut Ui, s: &mut State) {
        self.look_around(s);
        self.review_card(ui, s);
        self.pc_tiles(ui, s);
        let st = &s.stats;
        let big = |ui: &mut Ui, v: String, unit: &str| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(v).font(semi(30.0)));
                ui.label(RichText::new(unit).color(DIM).size(15.0));
            });
        };
        // L'essentiel d'un coup d'œil, le détail dessous.
        const CPU: Color32 = Color32::from_rgb(0x00, 0xD1, 0xFF);
        const GPU: Color32 = Color32::from_rgb(0x2B, 0xE3, 0x7C);
        const HEAT: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x3D);
        const RAM: Color32 = Color32::from_rgb(0xA9, 0x7B, 0xFF);
        card(ui, |ui| {
            let disk = st.disks.iter().find(|d| d.name.starts_with('C')).or(st.disks.first());
            ui.columns(4, |c| {
                dial(&mut c[0], "Processeur", st.cpu / 100.0, format!("{:.0} %", st.cpu), CPU);
                match &st.gpu {
                    Some(g) => dial(&mut c[1], "Carte graphique", g.usage / 100.0, format!("{:.0} %", g.usage), GPU),
                    None => dial(&mut c[1], "Carte graphique", 0.0, "Non lue".into(), DIM),
                }
                dial(&mut c[2], "Mémoire", st.ram_used as f32 / st.ram_total.max(1) as f32, bytes(st.ram_used), RAM);
                match disk {
                    Some(d) => { let k = d.used as f32 / d.total.max(1) as f32; dial(&mut c[3], &format!("Disque {}", d.name.trim_end_matches(':')), k, format!("{:.0} %", k * 100.0), if k > 0.9 { WARN } else { HEAT }) }
                    None => dial(&mut c[3], "Disque", 0.0, "Non lu".into(), DIM),
                }
            });
        });
        // Sans carte lue, le processeur prend toute la largeur.
        ui.columns(1 + st.gpu.is_some() as usize, |c| {
            card(&mut c[0], |ui| {
                title(ui, "Processeur");
                dim(ui, &st.cpu_name);
                big(ui, format!("{:.0}", st.cpu), "%");
                graph(ui, &st.cpu_hist, 100.0, Color32::from_rgb(0x00, 0xD1, 0xFF), 84.0);
                let n = st.cores.len().max(1);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                let w = r.width() / n as f32;
                for (i, v) in st.cores.iter().enumerate() {
                    let b = Rect::from_min_size(r.min + vec2(i as f32 * w, 0.0), vec2(w, r.height())).shrink2(vec2((w * 0.12).min(3.0), 0.0));
                    ui.painter().rect_filled(b, 3, BG);
                    let f = Rect::from_min_max(pos2(b.left(), b.bottom() - b.height() * (v / 100.0).clamp(0.04, 1.0)), b.max);
                    ui.painter().rect_filled(f, 3, Color32::from_rgb(0x00, 0xD1, 0xFF));
                }
                dim(ui, format!("Charge des {n} fils d'exécution"));
            });
            if let Some(g) = &st.gpu {
                card(&mut c[1], |ui| {
                    title(ui, "Carte graphique");
                    dim(ui, &g.name);
                    ui.horizontal(|ui| {
                        big(ui, format!("{:.0}", g.usage), "%");
                        ui.add_space(20.0);
                        big(ui, format!("{:.0}", g.temp), "°C");
                    });
                    graph(ui, &st.gpu_hist, 100.0, GPU, 84.0);
                    graph(ui, &st.temp_hist, 100.0, HEAT, 34.0);
                    let mut d = vec![format!("Mémoire {} / {}", bytes(g.mem_used), bytes(g.mem_total))];
                    d.extend(g.watts.map(|w| format!("{w:.0} W")));
                    d.extend(g.fan.map(|f| format!("Ventilateur {f} %")));
                    d.extend(g.clock.map(|c| format!("{c} MHz")));
                    dim(ui, d.join("   "));
                });
            }
        });
        ui.add_space(4.0);
        card(ui, |ui| {
            title(ui, "Mémoire vive");
            big(ui, format!("{} / {}", bytes(st.ram_used), bytes(st.ram_total)), "");
            graph(ui, &st.ram_hist, 100.0, Color32::from_rgb(0xA9, 0x7B, 0xFF), 84.0);
            if st.self_ram > 0 {
                dim(ui, format!("OpenPeriph en utilise {}.", bytes(st.self_ram)));
            }
        });
        ui.columns(2, |c| {
            card(&mut c[0], |ui| {
                title(ui, "Réseau");
                let speed = |v: f32| if v >= 1e6 { format!("{:.1} Mo/s", v / 1e6).replace('.', ",") } else { format!("{:.0} ko/s", v / 1e3) };
                ui.horizontal(|ui| {
                    ui.label(icon(icons::DOWNLOAD, 17.0).color(DIM));
                    ui.label(RichText::new(speed(st.net.0)).font(semi(20.0)));
                    ui.add_space(16.0);
                    ui.label(icon(icons::UPLOAD, 17.0).color(DIM));
                    ui.label(RichText::new(speed(st.net.1)).font(semi(20.0)));
                });
                let top = st.net_hist.iter().copied().fold(1e5, f32::max);
                graph(ui, &st.net_hist, top * 1.1, Color32::from_rgb(0xFF, 0x5C, 0xA8), 84.0);
            });
            card(&mut c[1], |ui| {
                title(ui, "Disques");
                for d in &st.disks {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&d.name).font(semi(14.5)));
                        dim(ui, format!("{} libres sur {}", bytes(d.total.saturating_sub(d.used)), bytes(d.total)));
                    });
                    meter(ui, d.used as f32 / d.total.max(1) as f32);
                }
                let (d, h, m) = (st.uptime / 86400, st.uptime / 3600 % 24, st.uptime / 60 % 60);
                dim(ui, if d > 0 { format!("PC allumé depuis {d} j {h} h") } else { format!("PC allumé depuis {h} h {m:02}") });
            });
        });
        dim(ui, "Seules les cartes graphiques NVIDIA sont lues. La température du processeur n'est pas affichée : la lire exige un pilote installé au cœur de Windows, ce qu'OpenPeriph évite.");
    }

    // ------------------------------------------------------------- Profils
    pub(super) fn profiles(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Un profil garde l'éclairage, les touches peintes et les réglages de la souris.");
        let cur = s.current();
        ui.horizontal_wrapped(|ui| {
            for i in 0..s.cfg.profiles.len() {
                if pill(ui, i == cur, s.cfg.profiles[i].name.clone()).clicked() {
                    s.cfg.active = i;
                    s.auto_profile = None;
                    self.confirm_delete = false;
                }
            }
            if icon_button(ui, icons::PLUS, "Nouveau").clicked() {
                let name = s.cfg.free_name("Profil", None);
                s.cfg.profiles.push(Profile { name, ..Default::default() });
                s.cfg.active = s.cfg.profiles.len() - 1;
                s.auto_profile = None;
                self.confirm_delete = false;
            }
            if icon_button(ui, icons::FOLDER_OPEN, "Importer").on_hover_text("Un profil reçu, en fichier .toml. Tu peux aussi le glisser dans la fenêtre.").clicked() {
                self.aside(|| super::outils::Answer::File(platform::pick_profile(), Page::Profiles));
            }
        });
        ui.add_space(8.0);
        let cur = s.current();
        let count = s.cfg.profiles.len();
        let fg = s.foreground.clone();
        let mut action = None;
        let mut message = None;
        card(ui, |ui| {
            let p = &mut s.cfg.profiles[cur];
            title(ui, "Nom");
            let before = p.name.clone();
            let r = ui.add(TextEdit::singleline(&mut p.name).char_limit(28).desired_width(300.0).margin(Margin::symmetric(12, 9)));
            // Cliquer sur un autre profil termine aussi la saisie : on retient lequel est renommé.
            if r.changed() && self.old_name.as_ref().is_none_or(|o| o.0 != cur) {
                self.old_name = Some((cur, before));
            }
            if self.old_name.as_ref().is_some_and(|o| o.0 != cur || !r.has_focus()) {
                self.commit_name(s);
            }
            let p = &mut s.cfg.profiles[cur];
            ui.add_space(10.0);
            title(ui, "Activer avec un jeu ou une application");
            dim(ui, "Quand un de ces programmes est au premier plan, OpenPeriph passe à ce profil, puis revient au tien.");
            let mut remove = None;
            if !p.apps.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (i, a) in p.apps.iter().enumerate() {
                        if icon_button(ui, icons::X, a).on_hover_text("Retirer").clicked() {
                            remove = Some(i);
                        }
                    }
                });
            }
            if let Some(i) = remove {
                p.apps.remove(i);
            }
            let mut add = None;
            ui.horizontal(|ui| {
                let r = ui.add(TextEdit::singleline(&mut self.new_app).hint_text("cs2.exe").desired_width(220.0).margin(Margin::symmetric(12, 9)));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (icon_button(ui, icons::PLUS, "Ajouter").clicked() || enter) && !self.new_app.trim().is_empty() {
                    add = Some(std::mem::take(&mut self.new_app).trim().to_lowercase());
                }
            });
            if let Some(f) = fg.filter(|f| !p.apps.contains(f)) {
                ui.horizontal(|ui| {
                    dim(ui, "Dernière application utilisée :");
                    if icon_button(ui, icons::PLUS, &f).clicked() {
                        add = Some(f);
                    }
                });
            }
            if let Some(a) = add {
                if !p.apps.contains(&a) {
                    p.apps.push(a);
                }
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if icon_button(ui, icons::COPY, "Dupliquer").clicked() {
                    action = Some(true);
                }
                if icon_button(ui, icons::DOWNLOAD, "Exporter").on_hover_text("Crée un fichier à envoyer à un ami").clicked() {
                    message = Some(match s.cfg.profiles[cur].export() {
                        Ok(f) => {
                            if let Some(d) = f.parent() {
                                platform::open_path(d);
                            }
                            format!("Profil enregistré dans {}", f.display())
                        }
                        Err(e) => format!("Exportation impossible : {e}"),
                    });
                }
                if count > 1 {
                    let text = if self.confirm_delete { "Confirmer la suppression" } else { "Supprimer" };
                    if icon_button(ui, icons::TRASH_2, text).clicked() {
                        if self.confirm_delete {
                            action = Some(false);
                        }
                        self.confirm_delete = !self.confirm_delete;
                    }
                }
            });
        });
        if let Some(m) = message {
            self.say(m);
        }
        match action {
            Some(true) => {
                let mut p = s.cfg.profiles[cur].clone();
                p.name = s.cfg.free_name(&format!("{} (copie)", p.name.chars().take(20).collect::<String>().trim_end()), None);
                p.apps.clear();
                s.cfg.profiles.insert(cur + 1, p);
                s.cfg.active = cur + 1;
                s.auto_profile = None;
            }
            Some(false) => {
                let p = s.cfg.profiles.remove(cur);
                s.cfg.active = cur.min(s.cfg.profiles.len() - 1);
                s.auto_profile = None;
                self.say_undo(format!("Profil « {} » supprimé", p.name));
            }
            None => {}
        }
        card(ui, |ui| {
            switch(ui, &mut s.cfg.settings.auto_profiles, "Changement automatique", "Suivre le programme au premier plan.");
        });
    }

    /// Fin de la saisie d'un nom de profil.
    pub(super) fn commit_name(&mut self, s: &mut State) {
        if let Some((i, old)) = self.old_name.take() {
            s.cfg.rename_profile(i, &old);
        }
    }

    // ------------------------------------------------------------ Réglages
    pub(super) fn settings(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "");
        let mut message = None;
        let mut rescan = false;
        card(ui, |ui| {
            title(ui, "Démarrage et fenêtre");
            ui.add_space(4.0);
            let c = &mut s.cfg.settings;
            let was = c.autostart;
            switch(ui, &mut c.autostart, "Démarrer avec Windows", "Tes couleurs reviennent dès l'ouverture de ta session.");
            if c.autostart != was {
                if let Err(e) = platform::set_autostart(c.autostart) {
                    c.autostart = was;
                    message = Some(format!("Impossible de changer le démarrage : {e}"));
                }
            }
            switch(ui, &mut c.start_hidden, "Démarrer discrètement", "Au démarrage de Windows, OpenPeriph reste près de l'horloge sans ouvrir de fenêtre.");
            switch(ui, &mut c.close_to_tray, "Garder OpenPeriph actif quand je ferme la fenêtre", "Les effets continuent. Pour quitter vraiment : clic droit sur l'icône près de l'horloge.");
        });
        card(ui, |ui| {
            title(ui, "Lumières");
            switch(ui, &mut s.cfg.settings.live_accent, "Fenêtre assortie", "Les boutons d'OpenPeriph prennent la couleur de ton éclairage.");
            ui.add_space(4.0);
            let c = &mut s.cfg.settings;
            setting(ui, "Fluidité des effets", "Plus d'images par seconde utilisent un peu plus le processeur.", |ui| {
                ComboBox::from_id_salt("fps").selected_text(format!("{} images/s", c.fps)).width(150.0).show_ui(ui, |ui| {
                    for f in [15, 20, 30, 45, 60] {
                        ui.selectable_value(&mut c.fps, f, format!("{f} images/s"));
                    }
                });
            });
            let was = c.motherboard;
            switch(ui, &mut c.motherboard, "Contrôler la carte mère Gigabyte", "Remplace RGB Fusion. OpenPeriph change seulement les couleurs du moment, jamais la mémoire permanente de la carte.");
            rescan = c.motherboard != was;
            switch(ui, &mut c.show_caps, "Voyant Verr. Maj", "La touche change de couleur sur le clavier Apex quand les majuscules sont verrouillées.");
            if c.show_caps {
                ui.horizontal(|ui| color_edit(ui, &mut c.caps_color, "voyant maj"));
            }
        });
        card(ui, |ui| {
            title(ui, "Logiciels en conflit");
            let c = &mut s.cfg.settings;
            switch(ui, &mut c.warn_conflicts, "Avertir des logiciels en conflit", "SteelSeries GG, Razer Synapse, G HUB, RGB Fusion, OpenRGB, SignalRGB et d'autres.");
            switch(ui, &mut c.close_conflicts, "Les fermer tout seul au démarrage", "Seulement dans les trois minutes après l'ouverture d'OpenPeriph, et sans droits d'administrateur. À éviter si tu fais des mises à jour d'appareils avec ces logiciels.");
        });
        card(ui, |ui| {
            title(ui, "Quand le PC ne sert pas");
            ui.add_space(4.0);
            let c = &mut s.cfg.settings;
            setting(ui, "Éteindre après une absence", "Les lumières reviennent dès que tu touches la souris ou le clavier.", |ui| {
                let t = |m: u32| if m == 0 { "Jamais".to_string() } else { format!("{m} minutes") };
                ComboBox::from_id_salt("veille").selected_text(t(c.idle_minutes)).width(150.0).show_ui(ui, |ui| {
                    for m in [0, 5, 10, 15, 30, 60] {
                        ui.selectable_value(&mut c.idle_minutes, m, t(m));
                    }
                });
            });
            switch(ui, &mut c.dark_end, "Éteindre quand le PC s'arrête", "Tes appareils ne restent plus allumés toute la nuit. Vaut aussi pour un redémarrage.");
            switch(ui, &mut c.dark_sleep, "Éteindre en veille", "Les couleurs reviennent au réveil.");
            switch(ui, &mut c.dark_lock, "Éteindre quand Windows est verrouillé", "Avec Windows + L, par exemple. Tout se rallume quand tu ouvres ta session.");
        });
        card(ui, |ui| {
            title(ui, "Nuit");
            ui.add_space(4.0);
            let c = &mut s.cfg.settings;
            switch(ui, &mut c.night, "Baisser les lumières la nuit", "Le changement se fait en douceur.");
            if c.night {
                for (name, v) in [("Début", &mut c.night_from), ("Fin", &mut c.night_to)] {
                    setting(ui, name, "", |ui| {
                        ComboBox::from_id_salt(name).selected_text(format!("{v} h")).width(150.0).show_ui(ui, |ui| {
                            for h in 0..24 {
                                ui.selectable_value(v, h, format!("{h} h"));
                            }
                        });
                    });
                }
                ui.label("Luminosité la nuit");
                percent(ui, &mut c.night_level, "Luminosité la nuit");
            }
        });
        self.pack_card(ui, s);
        self.updates(ui, s);
        self.backup_card(ui, s);
        card(ui, |ui| {
            title(ui, "À propos");
            dim(
                ui,
                format!(
                    "OpenPeriph {}. Logiciel libre sous licence GPL-3.0-or-later : gratuit, sans publicité et sans compte. Les protocoles viennent des projets OpenRGB, OpenRazer, libratbag, apex-tux, Linux-Arctis-Manager, cameractrls et EarTrumpet.",
                    env!("CARGO_PKG_VERSION")
                ),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if icon_button(ui, icons::FOLDER_OPEN, "Dossier des réglages").clicked() {
                    let _ = std::fs::create_dir_all(crate::config::Config::dir());
                    platform::open_path(&crate::config::Config::dir());
                }
                if icon_button(ui, icons::POWER, "Quitter OpenPeriph").clicked() {
                    (self.quit)();
                }
            });
        });
        s.want_rescan |= rescan;
        if let Some(m) = message {
            self.say(m);
        }
    }

    // ---------------------------------------------------------- Diagnostic
    pub(super) fn help(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Un appareil manque ou réagit mal ? Copie le rapport et envoie-le à Claude pour ajouter ou corriger son pilote.");
        ui.horizontal_wrapped(|ui| {
            let b = primary(ui, "Copier le rapport");
            if b.clicked() {
                ui.ctx().copy_text(report(s));
                self.say("Rapport copié");
            }
            if icon_button(ui, icons::REFRESH_CW, "Chercher à nouveau").clicked() {
                s.want_rescan = true;
            }
            let t = if s.demo { "Quitter la démo" } else { "Mode démo" };
            if icon_button(ui, icons::SPARKLES, t).clicked() {
                s.demo = !s.demo;
                s.want_rescan = true;
            }
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            title(ui, "Appareils reconnus");
            if s.devices.is_empty() {
                dim(ui, "Aucun pour l'instant.");
            }
            for p in &s.pending {
                let t = match &p.check { Ok(_) => "à essayer depuis le Bureau".to_string(), Err(e) => e.clone() };
                dim(ui, format!("{}  {}  {t}", p.name, p.key.to_uppercase()));
            }
            let mut again = None;
            for d in &s.devices {
                ui.horizontal(|ui| {
                    ui.label(icon(kind_icon(d.desc.kind), 17.0));
                    ui.label(&d.desc.name);
                    dim(ui, format!("{}   {}", d.desc.key.to_uppercase(), many(d.desc.leds.len(), "lumière", "lumières")));
                    if s.cfg.approved.iter().any(|k| k == crate::drivers::base(&d.desc.key)) && ui.button("Refaire l'essai").on_hover_text("Si ses couleurs ne sont pas les bonnes").clicked() {
                        again = Some(crate::drivers::base(&d.desc.key).to_string());
                    }
                });
                if let Some(e) = &d.error {
                    ui.add(Label::new(RichText::new(e).color(WARN).size(13.0)).wrap());
                }
            }
            if let Some(k) = again {
                s.cfg.approved.retain(|x| *x != k);
                s.cfg.color_order.remove(&k);
                s.want_rescan = true;
                self.page = Page::Home;
            }
        });
        self.files(ui, s);
        card(ui, |ui| {
            title(ui, "Journal");
            if s.log.is_empty() {
                dim(ui, "Rien à signaler.");
            }
            for l in s.log.iter().rev().take(12) {
                ui.add(Label::new(RichText::new(l).monospace().color(DIM)).wrap());
            }
        });
        if !s.hid.is_empty() {
            card(ui, |ui| {
                title(ui, "Tous les périphériques USB vus par OpenPeriph");
                for h in &s.hid {
                    let col = if h.supported { GOOD } else { DIM };
                    ui.add(Label::new(RichText::new(format!("{}  {}", h.id, h.text)).monospace().color(col)).wrap());
                }
            });
        }
    }
}

/// Cadran : un arc de trois quarts de tour, la valeur au centre.
fn dial(ui: &mut Ui, name: &str, k: f32, value: String, col: Color32) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
    let k = ui.ctx().animate_value_with_time(resp.id, k.clamp(0.0, 1.0), 0.4);
    let (c, rad) = (r.center_top() + vec2(0.0, 66.0), 54.0f32);
    let arc = |to: f32| -> Vec<Pos2> { (0..=60).map(|i| c + Vec2::angled((135.0 + 270.0 * to * i as f32 / 60.0).to_radians()) * rad).collect() };
    let p = ui.painter();
    p.add(Shape::line(arc(1.0), Stroke::new(9.0, Color32::from_white_alpha(16))));
    if k > 0.004 {
        let a = arc(k);
        p.add(Shape::line(a.clone(), Stroke::new(17.0, col.gamma_multiply(0.16))));
        p.circle_filled(a[0], 4.5, col);
        p.circle_filled(a[60], 4.5, col);
        p.add(Shape::line(a, Stroke::new(9.0, col)));
    }
    p.text(c, Align2::CENTER_CENTER, value, display(22.0), TEXT);
    p.text(pos2(c.x, r.bottom() - 12.0), Align2::CENTER_CENTER, name, semi(14.0), DIM);
}

/// Barre fine : niveau sonore ou espace utilisé.
fn meter(ui: &mut Ui, v: f32) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let v = ui.ctx().animate_value_with_time(resp.id, v.clamp(0.0, 1.0), 0.1);
    ui.painter().rect_filled(r, 3, BG);
    if v > 0.004 {
        let c = if v > 0.92 { BAD } else if v > 0.75 { WARN } else { GOOD };
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * v, r.height())), 3, c);
    }
}

fn paint(v: &mut Vec<Painted>, leds: impl IntoIterator<Item = usize>, c: Option<Rgb>) {
    for led in leds {
        match (v.iter().position(|p| p.led == led), c) {
            (Some(i), Some(color)) => v[i].color = color,
            (None, Some(color)) => v.push(Painted { led, color }),
            (Some(i), None) => {
                v.remove(i);
            }
            _ => {}
        }
    }
}

fn report(s: &State) -> String {
    let mut o = format!("OpenPeriph {} sur {}\n\nAppareils\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
    for d in &s.devices {
        o += &format!(
            "- {} [{}] lumières={} dpi={:?} fréquences={:?} mode_logiciel={:?} erreur={} image={:.1} ms liaison={} éclairage={:?} mémoire={}\n",
            d.desc.name,
            d.desc.key,
            d.desc.leds.len(),
            d.desc.dpi,
            d.desc.rates,
            d.desc.host_mode,
            d.error.as_deref().unwrap_or("aucune"),
            d.write_ms,
            d.health.as_deref().unwrap_or("-"),
            s.cfg.profiles.get(s.current()).map(|p| (if p.own(&d.desc.key) { crate::config::Follow::Own } else { crate::config::Follow::Desk }, p.lighting_for(&d.desc.key).effect, p.lighting_for(&d.desc.key).speed)),
            match &d.onboard {
                None => "non lue".to_string(),
                Some(Err(e)) => e.clone(),
                Some(Ok(p)) => format!("secteur {} de {} octets, {:02X?}", p.sector, p.raw.len(), &p.raw[..p.raw.len().min(96)]),
            }
        );
    }
    for (d, t) in s.devices.iter().filter_map(|d| Some((d, d.trace.as_ref()?))) {
        o += &format!("  {} : {t}\n", d.desc.name);
    }
    if !s.tuned.is_empty() {
        o += &format!("  Réglage guidé du casque : {}\n", s.tuned.join(" ; "));
    }
    o += &format!("Lumières allumées : {} ; absence : {} ; nuit : {}\n", s.lights_on, s.idle, s.night);
    for p in &s.pending {
        o += &format!("- {} [{}] pas accepté ; messages={:?} ; dernier essai={:?}\n", p.name, p.key, p.check, s.tried.get(&p.key));
    }
    if !s.cfg.color_order.is_empty() {
        o += &format!("Ordre des couleurs : {:?}\n", s.cfg.color_order);
    }
    o += &format!("\nLogiciels en conflit : {}\n\nPériphériques USB\n", if s.conflicts.is_empty() { "aucun".into() } else { crate::conflits::names(&s.conflicts) });
    for h in &s.hid {
        o += &format!("{}  {}{}\n", h.id, h.text, if h.supported { "  [pris en charge]" } else { "" });
    }
    if let Some(l) = &s.hub.offers {
        o += "\nRecherche de pilotes\n";
        l.iter().for_each(|x| o += &format!("+ {} [{}] version={} en place={} date={:?} générique={} {}\n", x.title, x.source.name(), x.version, x.have, x.date, x.generic, x.hardware));
        s.hub.checked.iter().for_each(|c| o += &format!("- {} : {}\n", c.0, c.1));
        s.hub.failed.iter().for_each(|f| o += &format!("! {f}\n"));
    }
    o += "\nJournal\n";
    for l in &s.log {
        o += &format!("{l}\n");
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peindre_et_gommer() {
        let mut v = vec![];
        paint(&mut v, [1, 2, 2], Some(Rgb::WHITE));
        assert_eq!(v.len(), 2);
        paint(&mut v, [1], Some(Rgb::BLACK));
        assert_eq!(v[0].color, Rgb::BLACK);
        paint(&mut v, [1, 9], None);
        assert_eq!(v.len(), 1);
    }
}
