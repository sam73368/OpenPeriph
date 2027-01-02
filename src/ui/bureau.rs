//! L'accueil : le bureau en grand. On clique sur un appareil pour le régler, sur la table
//! pour envoyer une vague de lumière.

use super::*;
use crate::ambiances;
use crate::effects::{self, Direction, Lighting};
use crate::state::Ripple;

/// Place d'un clic sur le bureau que voit le moteur.
fn on_desk(s: &State, hit: Option<(usize, Rect)>, scene: Rect, at: Pos2) -> (f32, f32) {
    let (r, [x, y, w, h]) = match hit {
        Some((i, r)) => (r, crate::engine::desk(s.devices[i].desc.kind)),
        None => (scene, [0.0, 0.0, 1.0, 1.0]),
    };
    let k = (at - r.min) / r.size();
    (x + k.x.clamp(0.0, 1.0) * w, y + k.y.clamp(0.0, 1.0) * h)
}

/// Aperçu fondu d'un éclairage, dans une tuile vraiment arrondie.
pub(super) fn mood(ui: &Ui, r: Rect, round: f32, l: &Lighting, inp: &effects::Inputs, moving: bool) {
    let (l, inp, t) = super::pages::sample_of(ui, l, inp, moving);
    let phases = vec![t; l.layers.len() + 1];
    // Rangées serrées dans les coins, espacées ailleurs.
    let k = round / r.height();
    let arc = [0.0f32, 0.04, 0.13, 0.29, 0.5, 0.75, 1.0].map(|x| x * k);
    let rows: Vec<f32> = arc.into_iter().chain([0.28f32, 0.42, 0.58, 0.72].into_iter().filter(|y| *y > k && *y < 1.0 - k)).chain(arc.iter().rev().map(|x| 1.0 - x)).collect();
    let nx = 20usize;
    let mut m = Mesh::default();
    for (j, v) in rows.iter().enumerate() {
        let edge = (v.min(1.0 - v) * r.height()).min(round);
        let inset = round - (round * round - (round - edge).powi(2)).max(0.0).sqrt();
        for i in 0..nx {
            let x = egui::lerp(r.left() + inset..=r.right() - inset, i as f32 / (nx - 1) as f32);
            let u = (x - r.left()) / r.width();
            let spot = effects::Spot { x: u, y: *v, seed: ((v * 7.0) as usize * nx + i) as i32, kind: DeviceKind::Keyboard, led: j * nx + i };
            m.colored_vertex(pos2(x, r.top() + v * r.height()), blend(Color32::from_rgb(0x12, 0x13, 0x18), c32(effects::compose(&l, spot, &phases, &inp)), 0.92));
            if i > 0 && j > 0 {
                let k = (j * nx + i) as u32;
                let n = nx as u32;
                m.add_triangle(k, k - 1, k - n);
                m.add_triangle(k - 1, k - n, k - n - 1);
            }
        }
    }
    ui.painter().add(m);
}

/// Tuile d'ambiance. Le nom reste lisible sur n'importe quelle couleur.
pub(super) fn tile(ui: &mut Ui, size: Vec2, name: &str, l: &Lighting, inp: &effects::Inputs, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let hot = resp.hovered() || resp.has_focus();
    let t = ui.ctx().animate_bool_responsive(resp.id, hot);
    let r = r.shrink(1.5 - 1.5 * t);
    mood(ui, r, 15.0, l, inp, on || hot);
    let p = ui.painter();
    // Pastille sombre sous le nom.
    let g = fitted(p, name, semi(if size.y < 80.0 { 13.0 } else { 14.0 }), Color32::WHITE, r.width() - 26.0);
    let b = Rect::from_min_size(r.left_bottom() + vec2(8.0, -8.0 - g.size().y - 8.0), g.size() + vec2(18.0, 8.0));
    p.rect_filled(b.intersect(r.shrink(4.0)), 9, Color32::from_black_alpha(150));
    p.with_clip_rect(r.shrink(6.0).intersect(p.clip_rect())).galley(b.min + vec2(9.0, 4.0), g, Color32::WHITE);
    p.rect_stroke(r, 15, Stroke::new(if on { 3.0 } else { 1.5 }, if on { Color32::WHITE } else { Color32::from_white_alpha(28 + (90.0 * t) as u8) }), StrokeKind::Inside);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

impl App {
    /// Applique un éclairage à tout le bureau.
    pub(super) fn wear(&mut self, s: &mut State, l: Lighting) {
        let cur = s.current();
        let p = &mut s.cfg.profiles[cur];
        p.lighting = l;
        s.lights_on = true;
        self.layer = 0;
    }

    pub(super) fn surprise(&mut self, s: &mut State) {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        let (name, l) = ambiances::surprise(seed);
        self.wear(s, l.clone());
        self.new_effect.clone_from(&name);
        self.surprise = Some((name, l));
        // Une vague accompagne le changement.
        s.ripples.push(Ripple { x: 0.5, y: 0.5, at: Instant::now() });
    }

    /// Nom de l'éclairage en cours, s'il en a un.
    pub(super) fn mood_name(&self, s: &State) -> Option<String> {
        let p = &s.cfg.profiles[s.current()];
        let l = &p.lighting;
        s.cfg.effects.iter().find(|e| e.lighting == *l).map(|e| e.effect_name.clone())
            .or_else(|| ambiances::ALL.iter().find(|a| a.lighting() == *l).map(|a| a.name.to_string()))
            .or_else(|| self.surprise.as_ref().filter(|x| x.1 == *l).map(|x| x.0.clone()))
    }

    pub(super) fn home(&mut self, ui: &mut Ui, s: &mut State, rail: bool) {
        let full = ui.available_rect_before_wrap();
        // Messages et essais au-dessus de la scène, dans une marge normale.
        let inner = full.shrink2(vec2(26.0, 0.0));
        let mut top = ui.new_child(UiBuilder::new().max_rect(inner));
        // Un essai commencé garde la liste ouverte pour le suivant.
        self.show_pending |= s.trial.is_some();
        // Avec un bureau déjà en marche, les appareils à essayer tiennent sur une ligne.
        let quiet = !s.devices.is_empty() && s.trial.is_none() && !s.pending.is_empty() && !self.show_pending;
        let waiting = !quiet && (s.trial.is_some() || !s.pending.is_empty());
        let (mut notices, devices) = (Rect::from_min_size(inner.min, Vec2::ZERO), !s.devices.is_empty());
        if waiting || !devices {
            let h = if devices { (full.height() - 330.0).max(200.0) } else { full.height() };
            ScrollArea::vertical().id_salt("essais").max_height(h).show(&mut top, |ui| {
                ui.set_max_width(ui.available_width().min(1080.0));
                self.banners(ui, s);
                self.trials(ui, s);
                if devices && s.trial.is_none() && ui.button("Plus tard").clicked() {
                    self.show_pending = false;
                }
                if !devices && !waiting {
                    self.nobody(ui, s);
                }
            });
            notices = top.min_rect();
        } else if quiet || self.has_banner(s) {
            self.banners(&mut top, s);
            if quiet {
                top.horizontal(|ui| {
                    ui.set_min_height(44.0);
                    ui.label(icon(icons::LIGHTBULB, 16.0).color(accent()));
                    ui.label(if s.pending.len() == 1 { format!("{} attend son essai de 6 secondes.", s.pending[0].name) } else { format!("{} appareils attendent leur essai de 6 secondes.", s.pending.len()) });
                    if ui.button("Voir").clicked() {
                        self.show_pending = true;
                    }
                });
            }
            notices = top.min_rect();
        }
        if !devices {
            return;
        }
        let strip = 166.0;
        let scene = Rect::from_min_max(pos2(full.left(), notices.bottom()), pos2(full.right(), full.bottom() - strip));
        self.scene(ui, s, scene, rail);
        let mut low = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(scene.left_bottom(), full.max).shrink2(vec2(26.0, 0.0))));
        self.strip(&mut low, s);
    }

    fn scene(&mut self, ui: &mut Ui, s: &mut State, scene: Rect, rail: bool) {
        let resp = ui.interact(scene, ui.scope_id().with("bureau"), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Ton bureau"));
        let places = draw::scene(ui, scene, &s.devices, s.cfg.settings.iso_keyboard, &self.air);
        let at = resp.hover_pos().or(resp.interact_pointer_pos());
        let hit = at.and_then(|p| places.iter().find(|x| x.1.contains(p)).copied());
        let p = ui.painter();

        // Étiquette de chaque appareil : au survol, ou s'il a un souci.
        for (n, (i, r)) in places.iter().enumerate() {
            // Une paire d'enceintes compte deux places, mais un seul nom.
            if places[..n].iter().any(|x| x.0 == *i) {
                continue;
            }
            let v = &s.devices[*i];
            let hot = hit.is_some_and(|h| h.0 == *i);
            let t = ui.ctx().animate_bool_responsive(resp.id.with(i), hot);
            let bad = v.error.is_some();
            let name = super::appareil::short(v);
            let text = if bad {
                format!("{name} : à vérifier")
            } else if let Some(h) = (v.desc.kind == DeviceKind::Gamepad).then(|| crate::manette::service::vue(&v.desc.key)).flatten().and_then(|v| v.sante) {
                format!("{name}, {} %", h.batterie)
            } else {
                name.to_string()
            };
            let mut job = egui::text::LayoutJob::simple_singleline(text, semi(13.5), if bad { WARN } else { TEXT });
            // Un nom trop long ne passe pas sur celui du voisin.
            let room = places.iter().filter(|x| x.0 != *i && (x.1.bottom() - r.bottom()).abs() < 24.0).map(|x| (x.1.center().x - r.center().x).abs()).fold(f32::MAX, f32::min);
            job.wrap = egui::text::TextWrapping::truncate_at_width(if hot { 400.0 } else { (room - 26.0).max(60.0) });
            let g = p.layout_job(job);
            // Toujours visible, sous l'appareil ; plus vive au survol.
            let y = (r.bottom() + 4.0).min(scene.bottom() - 34.0);
            let size = g.size() + vec2(22.0, 10.0);
            // Au bord du bureau, l'étiquette reste entière.
            let half = size.x / 2.0 + 6.0;
            let x = r.center().x.min(scene.right() - half).max(scene.left() + half);
            let b = Rect::from_center_size(pos2(x, y + 2.0), size);
            p.rect_filled(b, 11, Color32::from_black_alpha(120 + (90.0 * t) as u8));
            if t > 0.02 {
                p.rect_stroke(b, 11, Stroke::new(1.5, accent().gamma_multiply(t)), StrokeKind::Inside);
            }
            p.galley(b.center() - g.size() / 2.0, g, TEXT);
        }
        if hit.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        // Une vague au clic, et une traînée de vagues en glissant.
        let mut wave = resp.clicked();
        if resp.dragged() {
            let now = ui.input(|i| i.time);
            let last = ui.data(|d| d.get_temp::<f64>(resp.id)).unwrap_or(0.0);
            if now - last > 0.13 {
                ui.data_mut(|d| d.insert_temp(resp.id, now));
                wave = true;
            }
        }
        if let (true, Some(a)) = (wave, at) {
            let (x, y) = on_desk(s, hit, scene, a);
            s.ripples.push(Ripple { x, y, at: Instant::now() });
            if s.ripples.len() > 12 {
                s.ripples.remove(0);
            }
            self.waved = true;
        }
        if resp.clicked() {
            if let Some((i, _)) = hit {
                let d = s.devices[i].desc.clone();
                self.open_device(&d, None);
            }
        }

        // Ce qui n'est pas dessiné est dans le menu ; réduit, il reste à portée de clic ici.
        if rail {
            let mut corner = ui.new_child(UiBuilder::new().max_rect(scene.shrink2(vec2(20.0, 14.0))).layout(egui::Layout::top_down(Align::Min)));
            for (p, name, i) in barre::APART {
                if icon_button(&mut corner, i, name).clicked() {
                    self.go(p);
                }
            }
        }
        if !self.waved {
            ui.painter().text(scene.center_bottom() - vec2(0.0, 8.0), Align2::CENTER_BOTTOM, "Clique sur un appareil pour le régler, ou sur la table pour envoyer une vague", FontId::proportional(13.0), DIM);
        }
    }

    /// Bande du bas : ambiances et luminosité.
    fn strip(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let name = self.mood_name(s).unwrap_or_else(|| "Sur mesure".into());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).font(display(22.0)));
            ui.add_space(6.0);
            self.undo_buttons(ui, s);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let b = &mut s.cfg.profiles[cur].brightness;
                ui.add_sized([44.0, 20.0], Label::new(RichText::new(format!("{:.0} %", *b * 100.0)).color(DIM)));
                ui.spacing_mut().slider_width = 180.0;
                let r = ui.add(Slider::new(b, 0.0..=1.0).show_value(false));
                r.widget_info(|| WidgetInfo::slider(true, *b as f64 * 100.0, "Luminosité"));
                ui.label(icon(icons::SUN, 17.0).color(DIM)).on_hover_text("Luminosité");
            });
        });
        ui.add_space(4.0);
        let inputs = s.inputs.clone();
        let now = s.cfg.profiles[cur].lighting.clone();
        let size = vec2(152.0, 92.0);
        let mut pick = None;
        // La molette fait défiler la rangée, sans tenir Maj.
        ui.style_mut().always_scroll_the_only_direction = true;
        ScrollArea::horizontal().id_salt("ambiances").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if self.surprise_tile(ui, size).clicked() {
                    self.surprise(s);
                }
                let mine = s.cfg.effects.iter().map(|e| (e.effect_name.as_str(), e.lighting.clone()));
                for (name, l) in mine.chain(ambiances::ALL.iter().map(|a| (a.name, a.lighting()))) {
                    let on = l == now;
                    if tile(ui, size, name, &l, &inputs, on).clicked() {
                        pick = Some(l);
                    }
                }
            });
            ui.add_space(8.0);
        });
        if let Some(l) = pick {
            self.wear(s, l);
        }
    }

    pub(super) fn surprise_tile(&self, ui: &mut Ui, size: Vec2) -> Response {
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Surprends-moi"));
        let hot = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        p.rect(r, 14, if hot { RAISED } else { CARD }, Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { accent() } else { LINE }), StrokeKind::Inside);
        p.text(r.center() - vec2(0.0, 11.0), Align2::CENTER_CENTER, icons::DICES, icon_font(26.0), accent());
        p.text(r.center() + vec2(0.0, 23.0), Align2::CENTER_CENTER, "Surprends-moi", semi(14.0), TEXT);
        resp.on_hover_text("Invente une ambiance. Autant de fois que tu veux.").on_hover_cursor(CursorIcon::PointingHand)
    }

    fn nobody(&mut self, ui: &mut Ui, s: &mut State) {
        let msg = if s.scanning { "Recherche des appareils…" } else { "Aucun appareil compatible trouvé" };
        empty(ui, icons::LINK, msg, "Branche ton clavier, ta souris, ton casque ou ton tapis, et ferme SteelSeries GG, Razer Synapse et G HUB. Tu peux aussi essayer OpenPeriph avec des appareils fictifs.");
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 540.0).max(0.0) / 2.0);
                if icon_button(ui, icons::REFRESH_CW, "Chercher à nouveau").clicked() {
                    s.want_rescan = true;
                }
                if icon_button(ui, icons::SEARCH, "Appareils compatibles").clicked() {
                    self.page = Page::Catalog;
                }
                if icon_button(ui, icons::SPARKLES, "Essayer en démo").clicked() {
                    s.demo = true;
                    s.want_rescan = true;
                }
            });
        });
    }

    // ------------------------------------------------------------ Galerie
    /// Page Lumières, vue simple : les ambiances en grand, et de quoi les ajuster.
    pub(super) fn gallery(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let inputs = s.inputs.clone();
        let name = self.mood_name(s);
        // Le bureau en direct : chaque ambiance essayée se voit tout de suite dessus.
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, (w * 0.30).clamp(210.0, 300.0)), Sense::hover());
        draw::desk(ui, r, &s.devices, s.cfg.settings.iso_keyboard);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(name.clone().unwrap_or_else(|| "Sur mesure".into())).font(display(28.0)));
            ui.add_space(6.0);
            self.undo_buttons(ui, s);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, icons::SLIDERS_HORIZONTAL, "Composer").on_hover_text("Effets, calques et zones").clicked() {
                    self.compose = true;
                }
                let kept = s.cfg.effects.iter().position(|e| e.lighting == s.cfg.profiles[cur].lighting);
                if let Some(i) = kept {
                    self.kept_menu(ui, s, i);
                }
                // Une ambiance d'origine est déjà dans la liste.
                let stock = ambiances::ALL.iter().any(|a| a.lighting() == s.cfg.profiles[cur].lighting);
                if kept.is_none() && !stock && icon_button(ui, icons::HEART, "Garder").on_hover_text("L'ajouter à tes ambiances").clicked() {
                    let base = name.clone().or(self.surprise.as_ref().map(|x| x.0.clone())).unwrap_or_else(|| "Mon ambiance".into());
                    let mut n = base.clone();
                    let mut i = 2;
                    while s.cfg.effects.iter().any(|e| e.effect_name == n) {
                        n = format!("{base} {i}");
                        i += 1;
                    }
                    s.cfg.effects.push(crate::config::SavedEffect { effect_name: n.clone(), lighting: s.cfg.profiles[cur].lighting.clone() });
                    self.say(format!("« {n} » gardée"));
                }
            });
        });
        ui.add_space(6.0);
        self.quick(ui, &mut s.cfg.profiles[cur]);
        ui.add_space(4.0);
        self.color_source(ui, s);
        self.apart_note(ui, s);
        ui.add_space(14.0);
        let now = s.cfg.profiles[cur].lighting.clone();
        let w = ui.available_width();
        let (mut pick, mut surprise) = (None, false);
        let mine: Vec<(String, Lighting)> = s.cfg.effects.iter().map(|e| (e.effect_name.clone(), e.lighting.clone())).collect();
        let all = ambiances::ALL.iter().map(|a| (a.name.to_string(), a.lighting()));
        let items: Vec<Option<(String, Lighting)>> = std::iter::once(None).chain(mine.into_iter().chain(all).map(Some)).collect();
        // Une colonne de plus si la dernière rangée en est mieux remplie.
        let least = ((w + 14.0) / 212.0).floor().clamp(2.0, 6.0) as usize;
        let empty = |n: usize| (n - items.len() % n) % n;
        let n = if empty(least + 1) < empty(least) { least + 1 } else { least };
        let size = vec2((w + 14.0) / n as f32 - 14.0, 118.0);
        ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
        for row in items.chunks(n) {
            ui.horizontal(|ui| {
                for x in row {
                    match x {
                        None => surprise |= self.surprise_tile(ui, size).clicked(),
                        Some((name, l)) => {
                            if tile(ui, size, name, l, &inputs, *l == now).clicked() {
                                pick = Some(l.clone());
                            }
                        }
                    }
                }
            });
        }
        if surprise {
            self.surprise(s);
        }
        if let Some(l) = pick {
            self.wear(s, l);
        }
    }

    /// Renommer, partager ou retirer l'ambiance gardée qui est affichée.
    fn kept_menu(&mut self, ui: &mut Ui, s: &mut State, i: usize) {
        let b = icon_button(ui, icons::PENCIL, "Modifier").on_hover_text("Renommer, partager ou retirer cette ambiance");
        if b.clicked() {
            self.mood_edit.clone_from(&s.cfg.effects[i].effect_name);
        }
        egui::Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(240.0);
            let r = ui.add(TextEdit::singleline(&mut self.mood_edit).hint_text("Nom de l'ambiance").char_limit(28).desired_width(220.0).margin(Margin::symmetric(12, 9)));
            let name = self.mood_edit.trim().to_string();
            let taken = s.cfg.effects.iter().enumerate().any(|(j, e)| j != i && e.effect_name == name);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let can = !name.is_empty() && !taken && name != s.cfg.effects[i].effect_name;
            if taken {
                ui.label(RichText::new("Une autre ambiance a déjà ce nom.").color(WARN).size(13.0));
            }
            let rename = ui.add_enabled_ui(can, |ui| icon_button(ui, icons::CHECK, "Renommer")).inner.clicked();
            if can && (rename || enter) {
                let old = std::mem::replace(&mut s.cfg.effects[i].effect_name, name.clone());
                for t in s.cfg.routines.iter_mut().flat_map(|r| r.then.iter_mut()) {
                    if let crate::routines::Then::Ambiance { nom, .. } = t {
                        if *nom == old {
                            nom.clone_from(&name);
                        }
                    }
                }
                ui.close();
            }
            if icon_button(ui, icons::UPLOAD, "Partager").on_hover_text("Crée un fichier à envoyer à un ami").clicked() {
                self.share_mood(&s.cfg.effects[i].clone());
                ui.close();
            }
            if icon_button(ui, icons::TRASH_2, "Retirer de tes ambiances").clicked() {
                let e = s.cfg.effects.remove(i);
                self.say_undo(format!("« {} » retirée", e.effect_name));
                ui.close();
            }
        });
    }

    /// Rappelle quels appareils ne suivent pas l'ambiance du bureau.
    fn apart_note(&mut self, ui: &mut Ui, s: &mut State) {
        use crate::config::Follow;
        let cur = s.current();
        let p = &s.cfg.profiles[cur];
        let list: Vec<(String, String)> = s.devices.iter().filter(|d| p.devices.get(&d.desc.key).is_some_and(|c| c.follow != Follow::Desk)).map(|d| (d.desc.key.clone(), super::appareil::short(d).to_string())).collect();
        if list.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let names: Vec<_> = list.iter().map(|x| x.1.as_str()).collect();
            dim(ui, format!("À part : {}.", names.join(", ")));
            if ui.button("Tout réunir").clicked() {
                list.iter().for_each(|x| s.cfg.profiles[cur].device(&x.0).follow = Follow::Desk);
            }
        });
    }

    /// Couleurs, vitesse, direction et luminosité de l'ambiance en cours, sur une ligne.
    fn quick(&mut self, ui: &mut Ui, p: &mut crate::config::Profile) {
        let l = &mut p.lighting;
        let m = l.effect.meta();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let n = l.colors.len().min(m.colors.1);
            for c in &mut l.colors[..n] {
                let mut a = [c.r, c.g, c.b];
                ui.scope(|ui| {
                    ui.spacing_mut().interact_size = vec2(38.0, 32.0);
                    if ui.color_edit_button_srgb(&mut a).on_hover_text("Changer cette couleur").changed() {
                        *c = Rgb::new(a[0], a[1], a[2]);
                    }
                });
            }
            if n > 1 && icon_button(ui, icons::SHUFFLE, "").on_hover_text("Tourner les couleurs").clicked() {
                l.colors[..n].rotate_right(1);
            }
            ui.add_space(8.0);
            ui.spacing_mut().slider_width = 150.0;
            if m.speed {
                ui.label(RichText::new("Vitesse").color(DIM));
                ui.add(Slider::new(&mut l.speed, 0.0..=1.0).show_value(false));
            }
            if m.direction {
                for d in Direction::ALL {
                    if pill(ui, l.direction == d, d.arrow()).clicked() {
                        l.direction = d;
                    }
                }
            }
            ui.add_space(8.0);
            ui.label(icon(icons::SUN, 16.0).color(DIM)).on_hover_text("Luminosité");
            ui.add(Slider::new(&mut p.brightness, 0.0..=1.0).show_value(false));
        });
    }
}
