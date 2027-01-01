//! Page Casque (égaliseur, retour de voix, son 3D) et essai guidé des appareils.

use super::*;
use crate::drivers::arctis_eq as eq;
use crate::drivers::Pending;
use super::pages::percent;
use crate::platform::{self, TOUR};
use crate::drivers::{base, Trust};
use crate::conflits;
use crate::state::{Trial, Tried, TRIAL_COLORS};
use std::sync::atomic::Ordering::Relaxed;

const PRESETS: [(&str, [f32; 5]); 7] = [
    ("Neutre", [0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Basses", [5.0, 1.5, -1.0, 0.0, 0.0]),
    ("Pas et détails", [-4.0, -2.0, 0.0, 4.0, 2.0]),
    ("Voix", [-4.0, 0.0, 2.5, 2.0, -1.0]),
    ("Musique", [3.0, 0.0, -1.0, 1.0, 2.5]),
    ("Film", [3.5, -1.0, 1.0, 1.5, 1.0]),
    ("Doux", [1.0, 0.5, 0.0, -2.5, -3.0]),
];

impl App {
    // ------------------------------------------------------------- Essai guidé
    /// Cartes des appareils reconnus mais pas encore essayés, et question de fin d'essai.
    pub(super) fn trials(&mut self, ui: &mut Ui, s: &mut State) {
        if let Some(t) = s.trial.clone() {
            self.trial_card(ui, s, t);
            return;
        }
        if s.pending.is_empty() {
            return;
        }
        card(ui, |ui| {
            title(ui, if s.pending.len() == 1 { "Un appareil à essayer" } else { "Appareils à essayer, un à la fois" });
            dim(ui, "OpenPeriph les a reconnus, mais ne leur a encore rien envoyé. L'essai dure 6 secondes : l'appareil devient rouge, puis vert, puis bleu. Ensuite, OpenPeriph le relâche et te demande ce que tu as vu.");
            ui.add_space(4.0);
            let w = ui.available_width() - 190.0;
            for Pending { key, name, check, trust } in s.pending.clone() {
                let blockers = conflits::blocking(&s.conflicts, &key);
                let old = s.tried.get(&key).cloned();
                let mut go = false;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.label(RichText::new(&name).font(semi(15.0)));
                        let (c, t) = match &check {
                            Ok(_) if trust == Trust::Card => (GOOD, "Modèle reconnu. Sa puce d'éclairage est vérifiée avant la première couleur".to_string()),
                            Ok(_) => (GOOD, "Il déclare accepter les messages qu'OpenPeriph utilise".to_string()),
                            Err(e) => (WARN, format!("Essai impossible : {e}")),
                        };
                        ui.label(RichText::new(t).color(c).size(13.0));
                        let extra = match &trust {
                            Trust::Compared => None,
                            Trust::Card => Some((DIM, "Seule la couleur change : ni les ventilateurs, ni les fréquences, ni la mémoire de la carte".to_string())),
                            Trust::Standard(n) => Some((DIM, format!("Modèle reconnu par {n}, pas vérifié un par un"))),
                            Trust::File(f) => Some((WARN, format!("Pilote du fichier {f}, que personne n'a vérifié"))),
                        };
                        let last = old.as_ref().map(|o| {
                            let how = match (&o.error, o.refused, o.sent) {
                                (Some(e), ..) => format!("il a refusé : {e}"),
                                (_, 0, 0) => "rien n'a pu être envoyé".into(),
                                (_, _, n) => format!("il a accepté {n} messages sans erreur"),
                            };
                            (WARN, format!("Dernier essai : « {} », pourtant {how}.", o.answer).replace(", pourtant il a refusé", " ; il a refusé").replace(", pourtant rien", " ; rien"))
                        });
                        for (c, t) in extra.into_iter().chain(last) {
                            ui.add(Label::new(RichText::new(t).color(c).size(13.0)).wrap());
                        }
                    });
                    if check.is_ok() && self.trial_ask.as_ref() != Some(&key) && primary(ui, if old.is_some() { "Réessayer" } else { "Essayer 6 secondes" }).clicked() {
                        if blockers.is_empty() { go = true } else { self.trial_ask = Some(key.clone()) }
                    }
                });
                if self.trial_ask.as_ref() == Some(&key) {
                    if blockers.is_empty() {
                        // Le logiciel gênant vient d'être fermé.
                        self.trial_ask = None;
                        go = true;
                    } else {
                        ui.add(Label::new(RichText::new(format!("{} commande aussi cet appareil et peut effacer aussitôt les couleurs d'OpenPeriph. Ferme-le d'abord, sinon l'essai ne prouve rien.", conflits::names(&blockers))).color(WARN)).wrap());
                        ui.horizontal(|ui| {
                            if primary(ui, "Le fermer d'abord…").clicked() {
                                self.dismissed_conflict = false;
                                s.closing = None;
                                self.to_close = Some(blockers.clone());
                            }
                            if ui.button("Essayer quand même").clicked() {
                                self.trial_ask = None;
                                go = true;
                            }
                            if ui.button("Annuler").clicked() {
                                self.trial_ask = None;
                            }
                        });
                    }
                }
                if let Some(o) = old.filter(|o| o.sent > 0 && o.refused == 0) {
                    ui.horizontal(|ui| {
                        if ui.button("Le gérer quand même").on_hover_text("OpenPeriph lui enverra tes couleurs en continu. À utiliser si le logiciel du fabricant est maintenant fermé.").clicked() {
                            s.cfg.approved.push(key.clone());
                            s.tried.remove(&key);
                            s.note(format!("{name} : accepté malgré l'essai ({})", o.answer));
                            s.want_rescan = true;
                        }
                    });
                }
                if go {
                    self.seen = None;
                    s.trial = Some(Trial { key: key.clone(), name: name.clone(), until: Some(Instant::now() + Duration::from_secs(30)), ..Default::default() });
                    s.note(format!("Essai : {name}{}", if blockers.is_empty() { String::new() } else { format!(" (avec {} ouvert)", conflits::names(&blockers)) }));
                    s.want_rescan = true;
                }
                ui.add_space(2.0);
            }
            CollapsingHeader::new("Pourquoi le risque est très faible").id_salt("sûreté").show(ui, |ui| {
                for t in [
                    "Pendant l'essai, seule la couleur du moment change. Rien n'est enregistré : débrancher puis rebrancher l'appareil remet tout comme avant.",
                    "Un garde-fou bloque toute commande hors d'une liste courte. Celles qui écrivent dans une mémoire permanente n'y sont pas.",
                    "Pour les modèles de la liste, les octets envoyés ont été comparés à ceux d'OpenRGB, un logiciel libre très utilisé : ils sont identiques.",
                    "Un seul appareil est touché à la fois. Les autres ne reçoivent rien.",
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(icon(icons::CHECK, 14.0).color(GOOD));
                        ui.add(Label::new(RichText::new(t).color(DIM).size(13.5)).wrap());
                    });
                }
            });
        });
        ui.add_space(6.0);
    }

    fn trial_card(&mut self, ui: &mut Ui, s: &mut State, t: Trial) {
        let (mut end, mut again) = (false, false);
        card(ui, |ui| {
            if let Some(u) = t.until {
                title(ui, &format!("Regarde : {}", t.name));
                let left = u.saturating_duration_since(Instant::now()).as_secs_f32();
                let (color, name) = TRIAL_COLORS[t.step()];
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                    let open = s.devices.iter().any(|d| base(&d.desc.key) == t.key);
                    ui.painter().circle_filled(r.center(), 11.0, if open && !t.dark { c32(color) } else { RAISED });
                    ui.label(match (open, t.dark) {
                        (false, _) => "Ouverture de l'appareil…".into(),
                        (_, true) => "Cet appareil n'a pas de lumière : OpenPeriph lit seulement ses réglages.".into(),
                        _ => format!("Il devrait être {name}. Encore {:.0} s…", left.ceil()),
                    });
                });
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                if ui.button("Arrêter tout de suite").clicked() {
                    if let Some(x) = &mut s.trial {
                        x.until = Some(Instant::now());
                    }
                }
                return;
            }
            title(ui, &if t.dark { format!("{} : fonctionne-t-il toujours normalement ?", t.name) } else { format!("{} : qu'as-tu vu ?", t.name) });
            match &t.error {
                Some(e) => {
                    ui.add(Label::new(RichText::new(format!("L'appareil a refusé {} : {e}", many(t.refused.max(1) as usize, "message", "messages"))).color(WARN)).wrap());
                }
                None if !t.dark => {
                    dim(ui, format!("{} messages envoyés, aucun refus.", t.sent));
                }
                None => {}
            }
            let mut accept = None;
            if let Some(seen) = &mut self.seen {
                ui.label("Dis ce que tu as vu : OpenPeriph remettra les couleurs dans le bon ordre.");
                for (i, n) in ["D'abord", "Puis"].into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([64.0, 20.0], Label::new(n));
                        for (c, (rgb, name)) in TRIAL_COLORS.iter().enumerate() {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 6.0, c32(*rgb));
                            if pill(ui, seen[i] == Some(c as u8), *name).clicked() {
                                seen[i] = Some(c as u8);
                            }
                        }
                    });
                }
                let order = match *seen {
                    [Some(a), Some(b)] if a != b => Some([a, b, 3 - a - b]),
                    _ => None,
                };
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(order.is_some(), |ui| primary(ui, "Corriger et accepter")).inner.clicked() {
                        accept = order;
                    }
                    if ui.button("Je ne sais plus : recommencer").clicked() {
                        accept = None;
                        again = true;
                    }
                });
                if order.is_none() {
                    dim(ui, "Une autre couleur, comme du blanc ou de l'orange ? Un autre logiciel s'en mêle sûrement : recommence après l'avoir fermé.");
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, if t.dark { "Oui, normalement" } else { "Rouge, vert, bleu" }).clicked() {
                        accept = Some([0, 1, 2]);
                    }
                    if !t.dark && ui.button("D'autres couleurs").clicked() {
                        s.note(format!("{} : d'autres couleurs", t.name));
                        self.seen = Some([None; 2]);
                    }
                    for a in ["Rien n'a changé", "Autre problème"] {
                        if !(t.dark && a.starts_with("Rien")) && ui.button(a).clicked() {
                            s.note(format!("{} : essai non concluant ({a})", t.name));
                            s.tried.insert(t.key.clone(), Tried { answer: a.into(), sent: t.sent, refused: t.refused, error: t.error.clone() });
                            self.say("Noté. OpenPeriph ne lui envoie plus rien.");
                            end = true;
                        }
                    }
                });
            }
            if let Some(o) = accept {
                s.cfg.approved.push(t.key.clone());
                s.tried.remove(&t.key);
                if o == [0, 1, 2] {
                    s.cfg.color_order.remove(&t.key);
                    s.note(format!("{} : essai réussi, accepté", t.name));
                } else {
                    s.cfg.color_order.insert(t.key.clone(), o);
                    s.note(format!("{} : accepté, couleurs remises en ordre {o:?}", t.name));
                }
                self.say(format!("{} est maintenant géré par OpenPeriph", t.name));
                end = true;
            }
            dim(ui, "OpenPeriph a déjà relâché l'appareil. S'il garde une couleur, débranche-le et rebranche-le : il reviendra comme avant.");
        });
        ui.add_space(6.0);
        if again {
            self.seen = None;
            s.trial = Some(Trial { key: t.key, name: t.name, until: Some(Instant::now() + Duration::from_secs(30)), ..Default::default() });
            s.want_rescan = true;
        } else if end {
            self.seen = None;
            s.trial = None;
            s.want_rescan = true;
        }
    }

    // ------------------------------------------------------------------ Casque
    pub(super) fn headset(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let Some(v) = s.devices.iter().find(|d| d.desc.key == self.selected && d.desc.kind == DeviceKind::Headset).or(s.devices.iter().find(|d| d.desc.kind == DeviceKind::Headset)) else {
            self.trials(ui, s);
            return self.no_device(ui, s, icons::HEADPHONES, "casque");
        };
        if let Some(e) = &v.error {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.add(Label::new(e).wrap());
            });
        }
        let (w, sound) = (ui.available_width(), v.desc.sound);
        let view = self.media.view.clone();
        let m = view.lock().unwrap();
        // La liste des sorties sert à baisser le volume au premier essai : on l'attend.
        let ready = !m.endpoints.is_empty();
        if !ready {
            self.media.send(Cmd::WatchAudio(true));
        }
        if let Some(e) = &m.error {
            ui.add(Label::new(RichText::new(e).color(WARN)).wrap());
        }
        let mut start = None;
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(330.0, 372.0), Sense::hover());
            draw::table(ui.painter(), r);
            draw::device(ui, r.shrink(if m.tour.is_some() { 62.0 } else { 14.0 }), v, false);
            if let Some(i) = m.tour {
                for (k, (_, _, a)) in TOUR.iter().enumerate() {
                    let q = r.center() + Vec2::angled((a - 90.0).to_radians()) * 143.0;
                    ui.painter().circle_filled(q, if k == i { 13.0 } else { 7.0 }, if k == i { accent() } else { RAISED });
                }
                ui.painter().text(r.center_bottom() - vec2(0.0, 2.0), Align2::CENTER_BOTTOM, TOUR[i].1, semi(15.0), TEXT);
            }
            ui.allocate_ui_with_layout(vec2(w - 340.0, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                card(ui, |ui| {
                    let p = &mut s.cfg.profiles[cur].sound;
                    let was = p.on;
                    ui.add_enabled_ui(ready || p.on, |ui| {
                        switch(ui, &mut p.on, "Égaliseur du casque", "Calculé par la puce du casque : aucun retard, aucun effort pour le PC. Propre à chaque profil.")
                    });
                    if !sound {
                        ui.label(RichText::new("Le canal audio du casque n'a pas été trouvé : l'égaliseur restera sans effet. Envoie le rapport de la page Diagnostic à Claude.").color(WARN).size(13.5));
                    }
                    if p.on && !was && !s.cfg.sound_tried {
                        // Première fois : volume bas, au cas où la puce réagirait mal.
                        s.cfg.sound_tried = true;
                        for e in m.endpoints.iter().filter(|e| !e.input && e.name.to_lowercase().contains("arctis")) {
                            self.media.send(Cmd::Volume(e.id.clone(), e.volume.min(0.10)));
                        }
                        self.say("Premier essai : volume du casque baissé à 10 %. Remonte-le doucement.");
                    }
                    let p = &mut s.cfg.profiles[cur].sound;
                    ui.add_enabled_ui(p.on, |ui| {
                        curve(ui, &p.bands);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (name, b) in PRESETS {
                                if pill(ui, p.bands == b, name).clicked() {
                                    p.bands = b;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.columns(5, |c| {
                            for (i, ui) in c.iter_mut().enumerate() {
                                ui.vertical_centered(|ui| {
                                    ui.label(RichText::new(format!("{:+.1} dB", p.bands[i]).replace('.', ",")).size(13.0));
                                    ui.spacing_mut().slider_width = 92.0;
                                    let r = ui
                                        .horizontal(|ui| {
                                            ui.add_space((ui.available_width() - 26.0).max(0.0) / 2.0);
                                            ui.add(Slider::new(&mut p.bands[i], -eq::LIMIT..=eq::LIMIT).step_by(0.5).vertical().show_value(false))
                                        })
                                        .inner;
                                    r.widget_info(|| WidgetInfo::slider(true, p.bands[i] as f64, eq::NAMES[i]));
                                    if r.double_clicked() {
                                        p.bands[i] = 0.0;
                                    }
                                    dim(ui, eq::NAMES[i]);
                                });
                            }
                        });
                    });
                });
            });
        });
        ui.add_space(4.0);
        card(ui, |ui| {
            let p = &mut s.cfg.profiles[cur].sound;
            ui.add_enabled_ui(p.on, |ui| {
                let mut on = p.sidetone.is_some();
                let help = if p.on { "Retour du micro dans le casque, pour ne pas parler trop fort." } else { "Active d'abord l'égaliseur : la puce du casque s'occupe des deux." };
                switch(ui, &mut on, "Entendre sa propre voix", help);
                if on != p.sidetone.is_some() {
                    p.sidetone = on.then_some(0.3);
                }
                if let Some(v) = &mut p.sidetone {
                    percent(ui, v, "Retour de voix");
                }
            });
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, "Son 3D (surround 7.1)");
                match m.spatial {
                    Some(true) => ui.label(RichText::new("activé").color(GOOD).size(13.0)),
                    Some(false) => ui.label(RichText::new("désactivé").color(WARN).size(13.0)),
                    None => ui.label(""),
                };
            });
            dim(ui, "Le surround de l'Arctis 5 n'est pas dans le casque : c'était un logiciel sous licence DTS. Windows en contient un gratuit, Windows Sonic, qui place lui aussi les sons des jeux et des films 7.1 autour de toi.");
            if m.spatial != Some(true) {
                dim(ui, "Clique sur le bouton, choisis ton casque, puis « Windows Sonic pour casque » sous « Son spatial ». Un seul réglage, une seule fois.");
            }
            let id = m.endpoints.iter().find(|e| !e.input && e.default).map(|e| e.id.clone());
            ui.horizontal_wrapped(|ui| {
                if icon_button(ui, icons::SETTINGS, "Ouvrir le réglage de Windows").clicked() {
                    platform::open_path(std::path::Path::new("ms-settings:sound-defaultoutputproperties"));
                }
                let on = self.media.tour.load(Relaxed);
                if on {
                    if icon_button(ui, icons::SQUARE, "Arrêter").clicked() {
                        self.media.tour.store(false, Relaxed);
                    }
                } else if icon_button(ui, icons::PLAY, "Faire le tour de ma tête").clicked() {
                    start = id;
                }
            });
            dim(ui, "Le test joue de petits bruits dans sept directions. Sans son 3D activé, tu n'entendras que gauche et droite.");
        });
        drop(m);
        if let Some(id) = start {
            self.media.start_tour(id);
        }
    }
}

/// Courbe réelle de l'égaliseur, de 20 Hz à 20 kHz.
fn curve(ui: &mut Ui, bands: &[f32; 5]) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 8, BG);
    let y = |db: f32| r.center().y - db / 13.0 * r.height() * 0.5;
    for db in [-6.0, 0.0, 6.0] {
        p.hline(r.x_range(), y(db), Stroke::new(1.0, if db == 0.0 { LINE } else { RAISED }));
    }
    for (f, t) in [(100.0f32, "100 Hz"), (1000.0, "1 kHz"), (10000.0, "10 kHz")] {
        let x = r.left() + r.width() * (f / 20.0).log10() / 3.0;
        p.vline(x, r.y_range(), Stroke::new(1.0, RAISED));
        p.text(pos2(x + 4.0, r.bottom() - 3.0), Align2::LEFT_BOTTOM, t, FontId::proportional(10.5), DIM);
    }
    let on = ui.is_enabled();
    let pts: Vec<Pos2> = (0..=120).map(|i| {
        let k = i as f32 / 120.0;
        pos2(r.left() + r.width() * k, y(eq::response(bands, 20.0 * 1000f32.powf(k))))
    }).collect();
    let mut m = Mesh::default();
    for (i, q) in pts.iter().enumerate() {
        m.colored_vertex(*q, accent().gamma_multiply(0.28));
        m.colored_vertex(pos2(q.x, y(0.0)), Color32::TRANSPARENT);
        if i > 0 {
            let k = i as u32 * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(m);
    p.add(Shape::line(pts, Stroke::new(2.0, if on { blend(accent(), TEXT, 0.3) } else { DIM })));
}
