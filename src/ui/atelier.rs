//! Composition d'effets : calques, choix d'une zone du bureau, effets gardés.

use super::*;
use crate::config::SavedEffect;
use crate::device::Layout as DevLayout;
use crate::drivers::steelseries as ss;
use crate::effects::{Blend, Layer, Lighting, Zone, MAX_LAYERS};
use crate::platform;
use crate::state::DevView;

pub(super) fn kind_name(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Mouse => "Souris",
        DeviceKind::Keyboard => "Clavier",
        DeviceKind::Headset => "Casque",
        DeviceKind::Mousepad => "Tapis",
        DeviceKind::Motherboard => "Carte mère",
        DeviceKind::Lamp => "Maison",
        DeviceKind::Other => "Autres",
    }
}

pub(super) fn zone_text(z: &Zone) -> String {
    if z.0.is_empty() {
        return "Tout le bureau".into();
    }
    z.0.iter()
        .map(|(k, l)| match l.len() {
            0 => kind_name(*k).to_string(),
            1 => format!("{} (1 lumière)", kind_name(*k)),
            n => format!("{} ({n} lumières)", kind_name(*k)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Choisir une partie du bureau. Les touches se cliquent ou se balaient.
pub(super) fn zone_editor(ui: &mut Ui, devs: &[DevView], z: &mut Zone, iso: bool) {
    let mut kinds: Vec<DeviceKind> = devs.iter().filter(|d| !d.desc.leds.is_empty()).map(|d| d.desc.kind).collect();
    kinds.extend(z.0.keys());
    kinds.sort();
    kinds.dedup();
    ui.horizontal_wrapped(|ui| {
        if pill(ui, z.0.is_empty(), "Tout le bureau").clicked() {
            z.0.clear();
        }
        for k in kinds {
            let on = z.0.contains_key(&k);
            if pill(ui, on, kind_name(k)).clicked() {
                if on { z.0.remove(&k) } else { z.0.insert(k, vec![]) };
            }
        }
    });
    let Some(list) = z.0.get_mut(&DeviceKind::Keyboard) else { return };
    let Some(v) = devs.iter().find(|d| d.desc.kind == DeviceKind::Keyboard && matches!(d.desc.layout, DevLayout::Apex { .. })) else {
        return;
    };
    let DevLayout::Apex { tkl } = v.desc.layout else { return };
    let n = v.desc.leds.len();
    // Le même clavier, mais avec la zone en couleur.
    let shown = DevView { frame: (0..n).map(|i| if list.is_empty() || list.contains(&i) { Rgb::new(0x8A, 0x5C, 0xFF) } else { Rgb::BLACK }).collect(), ..v.clone() };
    let w = ui.available_width().min(760.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, w / draw::aspect(v)), Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Touches de la zone"));
    let keys = draw::keyboard(ui.painter(), r, &shown, tkl, iso);
    let id = resp.id.with("ajoute");
    if let Some((led, kr)) = resp.hover_pos().and_then(|p| keys.iter().find(|k| k.1.contains(p)).copied()) {
        ui.painter().rect_stroke(kr, 5, Stroke::new(2.0, TEXT), StrokeKind::Outside);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if ui.input(|i| i.pointer.primary_pressed()) {
            // Le premier clic sur un clavier entier commence une nouvelle sélection.
            ui.data_mut(|d| d.insert_temp(id, !list.contains(&led)));
        }
        if ui.input(|i| i.pointer.primary_down()) {
            let add = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
            if add && !list.contains(&led) {
                list.push(led);
            } else if !add && list.len() > 1 {
                list.retain(|l| *l != led);
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        let all = ss::keys(tkl, iso);
        for (name, f) in groups(tkl) {
            if ui.button(name).clicked() {
                *list = all.iter().filter(|k| f(k.led)).map(|k| k.led).collect();
            }
        }
        if ui.button("Toutes les touches").clicked() {
            list.clear();
        }
    });
    dim(ui, "Clique ou glisse sur les touches. Un nouveau clic les retire.");
}

type Group = (&'static str, fn(usize) -> bool);

fn groups(tkl: bool) -> Vec<Group> {
    let mut v: Vec<Group> = vec![
        ("WASD", |l| [22, 0, 18, 3].contains(&l)),
        ("Flèches", |l| (74..=77).contains(&l)),
        ("F1 à F12", |l| (53..=64).contains(&l)),
        ("Chiffres", |l| (26..=35).contains(&l)),
        ("Lettres", |l| l < 26),
    ];
    if !tkl {
        v.push(("Pavé numérique", |l| (94..=110).contains(&l)));
    }
    v
}

impl App {
    /// Ligne des calques. `self.layer` : 0 pour le fond, puis chaque calque.
    pub(super) fn layer_row(&mut self, ui: &mut Ui, l: &mut Lighting) {
        self.layer = self.layer.min(l.layers.len());
        ui.horizontal_wrapped(|ui| {
            ui.label(icon(icons::LAYERS, 16.0).color(DIM));
            if pill(ui, self.layer == 0, format!("Fond : {}", l.effect.meta().name)).clicked() {
                self.layer = 0;
            }
            for (i, y) in l.layers.iter().enumerate() {
                let t = RichText::new(format!("{} : {}", i + 1, y.light.effect.meta().name));
                if pill(ui, self.layer == i + 1, if y.on { t } else { t.color(DIM).strikethrough() }).clicked() {
                    self.layer = i + 1;
                }
            }
            if l.layers.len() < MAX_LAYERS && icon_button(ui, icons::PLUS, "Calque").on_hover_text("Poser un effet par-dessus, sur tout le bureau ou sur quelques touches").clicked() {
                l.layers.push(Layer::default());
                self.layer = l.layers.len();
            }
        });
    }

    /// Réglages propres au calque choisi.
    pub(super) fn layer_options(&mut self, ui: &mut Ui, l: &mut Lighting, devs: &[DevView], iso: bool) {
        let Some(i) = self.layer.checked_sub(1).filter(|i| *i < l.layers.len()) else { return };
        let count = l.layers.len();
        let (mut remove, mut swap) = (false, None);
        card(ui, |ui| {
            let y = &mut l.layers[i];
            ui.horizontal(|ui| {
                title(ui, &format!("Calque {}", i + 1));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    remove = icon_button(ui, icons::TRASH_2, "").on_hover_text("Supprimer ce calque").clicked();
                    if i + 1 < count && icon_button(ui, icons::CHEVRON_UP, "").on_hover_text("Passer au-dessus").clicked() {
                        swap = Some(i + 1);
                    }
                    if i > 0 && icon_button(ui, icons::CHEVRON_DOWN, "").on_hover_text("Passer au-dessous").clicked() {
                        swap = Some(i - 1);
                    }
                    if icon_button(ui, if y.on { icons::EYE } else { icons::EYE_OFF }, "").on_hover_text(if y.on { "Cacher" } else { "Afficher" }).clicked() {
                        y.on = !y.on;
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                for (b, name, help) in Blend::ALL {
                    if pill(ui, y.blend == b, name).on_hover_text(help).clicked() {
                        y.blend = b;
                    }
                }
            });
            dim(ui, Blend::ALL.iter().find(|b| b.0 == y.blend).map_or("", |b| b.2));
            ui.add_space(4.0);
            CollapsingHeader::new(format!("Où : {}", zone_text(&y.zone))).id_salt(("zone", i)).show(ui, |ui| zone_editor(ui, devs, &mut y.zone, iso));
        });
        if let Some(j) = swap {
            l.layers.swap(i, j);
            self.layer = j + 1;
        }
        if remove {
            l.layers.remove(i);
            self.layer = i;
        }
    }

    /// Effets gardés. Un clic remplace l'effet en cours, calques compris.
    pub(super) fn saved_effects(&mut self, ui: &mut Ui, saved: &mut Vec<SavedEffect>, l: &mut Lighting) {
        card(ui, |ui| {
            title(ui, "Mes effets");
            if saved.is_empty() {
                dim(ui, "Garde un effet et ses calques pour le reprendre dans un autre profil ou l'envoyer à un ami. Pour en ajouter un, dépose son fichier dans la fenêtre.");
            }
            let (mut remove, mut share) = (None, None);
            for (i, e) in saved.iter().enumerate() {
                ui.horizontal(|ui| {
                    if pill(ui, e.lighting == *l, &e.effect_name).clicked() {
                        *l = e.lighting.clone();
                        self.layer = 0;
                    }
                    if icon_button(ui, icons::UPLOAD, "").on_hover_text("Créer un fichier à partager").clicked() {
                        share = Some(i);
                    }
                    if icon_button(ui, icons::TRASH_2, "").on_hover_text("Supprimer").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(e) = share.and_then(|i| saved.get(i)) {
                match e.export() {
                    Ok(f) => {
                        self.say("Fichier créé");
                        if let Some(d) = f.parent() {
                            platform::open_path(d);
                        }
                    }
                    Err(m) => self.say(m),
                }
            }
            if let Some(i) = remove {
                saved.remove(i);
            }
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut self.new_effect).hint_text("Nom de l'effet").char_limit(28).desired_width(220.0).margin(Margin::symmetric(12, 9)));
                if ui.add_enabled_ui(!self.new_effect.trim().is_empty(), |ui| icon_button(ui, icons::SAVE, "Garder l'effet affiché")).inner.clicked() {
                    let name = std::mem::take(&mut self.new_effect).trim().to_string();
                    saved.retain(|e| e.effect_name != name);
                    saved.push(SavedEffect { effect_name: name.clone(), lighting: l.clone() });
                    self.say(format!("« {name} » gardé"));
                }
            });
        });
    }
}
