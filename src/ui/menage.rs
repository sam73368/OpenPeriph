//! Page Ménage, carte du bilan, et lecture du texte à l'écran.

use super::sante::{color, state_line};
use super::*;
use crate::bilan::{self, Fix};
use crate::menage::{self, Kind, Node};
use crate::platform;
use crate::sante::{many, Level};
use std::sync::atomic::Ordering::Relaxed;

impl App {
    pub(super) fn clean(&mut self, ui: &mut Ui, s: &mut State) {
        if !self.clean_read {
            self.clean_read = true;
            self.later.push(Box::new(|sh| {
                menage::read_traces(sh.clone());
                menage::start(sh, None);
            }));
        }
        card(ui, |ui| self.junk(ui, s));
        card(ui, |ui| self.brands(ui, s));
        card(ui, |ui| self.place(ui, s));
    }

    fn junk(&mut self, ui: &mut Ui, s: &mut State) {
        let list = s.clean.junk.clone().unwrap_or_default();
        let on = |k: Kind, me: &Self| k.usual() != me.junk_flip.contains(&k);
        let total: u64 = list.iter().filter(|j| on(j.kind, self)).map(|j| j.size).sum();
        ui.label(RichText::new(match (&s.clean.busy, s.clean.freed) {
            (Some(b), _) => b.clone(),
            (_, Some(n)) => format!("{} libérés", bytes(n)),
            _ => format!("{} à récupérer", bytes(total)),
        }).font(display(22.0)));
        if s.clean.busy.is_some() {
            ui.spinner();
        }
        for j in &list {
            ui.separator();
            ui.horizontal(|ui| {
                let mut v = on(j.kind, self);
                ui.add_enabled_ui(j.files > 0 && s.clean.busy.is_none(), |ui| {
                    if toggle(ui, &mut v, j.kind.name()).changed() {
                        if self.junk_flip.contains(&j.kind) { self.junk_flip.retain(|k| *k != j.kind) } else { self.junk_flip.push(j.kind) }
                        self.clean_ask = false;
                    }
                });
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 110.0);
                    ui.label(RichText::new(j.kind.name()).font(semi(14.5)));
                    dim(ui, j.kind.help());
                    let top: Vec<String> = j.top.iter().take(4).map(|t| format!("{} ({})", t.0, bytes(t.1))).collect();
                    if !top.is_empty() {
                        ui.add(Label::new(RichText::new(top.join(", ")).color(DIM).size(12.5)).wrap());
                    }
                    if let Some(n) = &j.note {
                        ui.label(RichText::new(n).color(WARN).size(13.0));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(if j.files == 0 { "vide".into() } else { bytes(j.size) }).font(semi(14.5))));
            });
        }
        if list.is_empty() {
            return;
        }
        ui.separator();
        let kinds: Vec<Kind> = list.iter().filter(|j| j.files > 0 && on(j.kind, self)).map(|j| j.kind).collect();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(s.clean.busy.is_none(), |ui| {
                if self.clean_ask && !kinds.is_empty() {
                    let names: Vec<String> = kinds.iter().map(|k| k.name().to_lowercase()).collect();
                    ui.label(format!("Effacer pour de bon : {} ?", names.join(", ")));
                    if primary(ui, &format!("Effacer {}", bytes(total))).clicked() {
                        self.clean_ask = false;
                        self.later.push(Box::new(move |sh| menage::start(sh, Some(kinds))));
                    }
                    if ui.button("Annuler").clicked() {
                        self.clean_ask = false;
                    }
                    return;
                }
                ui.add_enabled_ui(!kinds.is_empty(), |ui| {
                    if primary(ui, "Faire le ménage").clicked() {
                        self.clean_ask = true;
                    }
                });
                if ui.button("Relire").clicked() {
                    self.later.push(Box::new(|sh| menage::start(sh, None)));
                }
                if ui.button("Nettoyage de Windows").on_hover_text("L'outil de Microsoft : anciennes mises à jour et ancienne version de Windows").clicked() {
                    let _ = platform::launch("ms-settings:storagesense");
                }
            });
        });
    }

    fn brands(&mut self, ui: &mut Ui, s: &mut State) {
        title(ui, "Logiciels qu'OpenPeriph remplace");
        let Some(list) = s.clean.traces.clone() else {
            dim(ui, "Lecture…");
            return;
        };
        if list.is_empty() {
            dim(ui, "Aucun sur ce PC, et aucun reste.");
        }
        for t in &list {
            ui.separator();
            let b = &menage::BRANDS[t.brand];
            for p in &t.programs {
                let line = p.uninstall.clone();
                setting(ui, &p.name, "Son propre désinstallateur s'ouvre. Garde-le si tu veux un jour mettre à jour le micrologiciel de tes appareils.", |ui| {
                    if ui.button("Désinstaller").clicked() {
                        let r = if s.demo { Ok(()) } else { platform::uninstall(&line) };
                        s.clean.message = r.err().map(|e| (false, format!("Le désinstallateur ne s'ouvre pas ({e}). Passe par « Applications installées » de Windows.")));
                    }
                });
            }
            if !t.left.is_empty() {
                let size: u64 = t.left.iter().map(|l| l.1).sum();
                if self.brand_ask == Some(t.brand) {
                    ui.label(format!("Mettre ces dossiers de {} à la corbeille ? Tes anciens réglages et profils de ce logiciel partent avec.", b.name));
                    ui.horizontal(|ui| {
                        if primary(ui, "Mettre à la corbeille").clicked() {
                            self.brand_ask = None;
                            let n = t.brand;
                            self.later.push(Box::new(move |sh| menage::drop_left(sh, n)));
                        }
                        if ui.button("Annuler").clicked() {
                            self.brand_ask = None;
                        }
                    });
                } else {
                    setting(ui, &format!("Restes de {}", b.name), &format!("{} dans {}, alors qu'il n'est plus installé", bytes(size), many(t.left.len(), "dossier", "dossiers")), |ui| {
                        if ui.button("Retirer").clicked() {
                            self.brand_ask = Some(t.brand);
                        }
                    });
                }
                for (d, n) in &t.left {
                    ui.label(RichText::new(format!("{}  ({})", d.display(), bytes(*n))).color(DIM).size(12.5));
                }
            }
        }
        if let Some((ok, m)) = &s.clean.message {
            ui.label(RichText::new(m).color(if *ok { GOOD } else { WARN }));
        }
        if !list.is_empty() && ui.button("Relire").clicked() {
            s.clean.message = None;
            self.later.push(Box::new(menage::read_traces));
        }
    }

    fn place(&mut self, ui: &mut Ui, s: &mut State) {
        title(ui, "Où part la place");
        ui.horizontal_wrapped(|ui| {
            for d in &s.stats.disks {
                let name = d.name.trim_end_matches('\\').to_string();
                let on = s.clean.place_root == name && (s.clean.scanning || s.clean.place.is_some());
                ui.add_enabled_ui(!s.clean.scanning, |ui| {
                    if pill(ui, on, format!("{name}  {} libres", bytes(d.total.saturating_sub(d.used)))).clicked() {
                        self.place_path.clear();
                        self.later.push(Box::new(move |sh| menage::scan(sh, name)));
                    }
                });
            }
        });
        if s.clean.scanning {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{} lus. Ça peut prendre une minute ou deux.", bytes(s.clean.seen.load(Relaxed))));
                if ui.button("Arrêter").clicked() {
                    s.clean.stop.store(true, Relaxed);
                }
            });
            return;
        }
        let Some(root) = &s.clean.place else {
            dim(ui, "Choisis un disque : OpenPeriph mesure ses dossiers et montre les plus gros. Il ne supprime rien ici.");
            return;
        };
        // Descend dans les dossiers choisis.
        let mut n: &Node = root;
        let mut path = format!("{}\\", s.clean.place_root);
        let mut depth = 0;
        for i in &self.place_path {
            let Some(k) = n.kids.get(*i) else { break };
            n = k;
            path += &k.name;
            path += "\\";
            depth += 1;
        }
        self.place_path.truncate(depth);
        ui.horizontal_wrapped(|ui| {
            if !self.place_path.is_empty() && icon_button(ui, icons::CHEVRON_LEFT, "Retour").clicked() {
                self.place_path.pop();
            }
            ui.label(RichText::new(path.trim_end_matches('\\')).font(semi(14.5)));
            dim(ui, bytes(n.size));
            if ui.button("Ouvrir dans l'Explorateur").clicked() {
                platform::open_path(std::path::Path::new(&path));
            }
        });
        if n.kids.is_empty() {
            dim(ui, "Beaucoup de petits fichiers, aucun gros morceau.");
        }
        let mut into = None;
        for (i, k) in n.kids.iter().enumerate().take(20) {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), if k.kids.is_empty() { Sense::hover() } else { Sense::click() });
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &k.name));
            let p = ui.painter();
            let part = k.size as f32 / n.size.max(1) as f32;
            p.rect_filled(r, 8, if resp.hovered() && !k.kids.is_empty() { RAISED } else { Color32::TRANSPARENT });
            let bar = Rect::from_min_size(r.min + vec2(0.0, 28.0), vec2(r.width() * part, 3.0));
            p.rect_filled(bar, 2, accent());
            p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 110.0, r.bottom()))).text(r.left_center() + vec2(8.0, -3.0), Align2::LEFT_CENTER, &k.name, FontId::proportional(14.5), TEXT);
            p.text(r.right_center() + vec2(-10.0, -3.0), Align2::RIGHT_CENTER, bytes(k.size), semi(14.0), DIM);
            if !k.kids.is_empty() && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                into = Some(i);
            }
        }
        if let Some(i) = into {
            self.place_path.push(i);
        }
        if s.clean.place_root.starts_with('C') && self.place_path.is_empty() {
            dim(ui, "Windows compte certains fichiers deux fois : son dossier est plus petit qu'affiché. Ne supprime rien dedans à la main.");
        }
    }

    // -------------------------------------------------------------------- Bilan
    pub(super) fn review_card(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            let Some(r) = s.review.last.clone().filter(|_| s.review.busy.is_none()) else {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 200.0);
                        ui.label(RichText::new("Bilan complet du PC").font(display(22.0)));
                        match &s.review.busy {
                            Some(b) => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(b);
                                });
                            }
                            None => {
                                dim(ui, "Plantages, disques, USB, écrans, pilotes et logiciels, tout d'un coup. Le rapport peut s'enregistrer ou s'envoyer.");
                            }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(s.review.busy.is_none(), |ui| {
                            if primary(ui, "Faire le bilan").clicked() {
                                self.later.push(Box::new(bilan::start));
                            }
                        });
                    });
                });
                return;
            };
            let (l, h) = bilan::head(&r);
            state_line(ui, l, &h, 22.0);
            dim(ui, format!("Bilan fait {}", crate::sante::when_text(r.at)));
            for p in &r.points {
                ui.separator();
                ui.horizontal(|ui| {
                    let (b, _) = ui.allocate_exact_size(vec2(14.0, 24.0), Sense::hover());
                    ui.painter().circle_filled(b.center(), 5.0, color(p.level));
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 90.0);
                        ui.add(Label::new(RichText::new(&p.title).font(semi(15.0))).wrap());
                        dim(ui, &p.text);
                    });
                    let page = match p.fix {
                        Some(Fix::Usb) => Page::Usb,
                        Some(Fix::Ecrans) => Page::Screens,
                        Some(Fix::Pilotes) => Page::Drivers,
                        Some(Fix::Logiciels) => Page::Software,
                        Some(Fix::Menage) => Page::Clean,
                        Some(Fix::Sante) => Page::Health,
                        None => return,
                    };
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(if p.fix == Some(Fix::Sante) { "Voir" } else { "Régler" }).clicked() {
                            self.page = page;
                        }
                    });
                });
            }
            if !r.good.is_empty() {
                ui.separator();
                state_line(ui, Level::Bon, "Ce qui va bien", 15.0);
                dim(ui, format!("{}.", r.good.join(". ")));
            }
            ui.separator();
            ui.horizontal(|ui| {
                if icon_button(ui, icons::SAVE, "Enregistrer le rapport").on_hover_text("Une page web à garder ou à envoyer. Ni ton nom, ni les numéros de série n'y figurent.").clicked() {
                    let h = bilan::html(&r);
                    self.aside(move || super::outils::Answer::Saved(match platform::save_as("Bilan du PC.html") {
                        Some(f) => std::fs::write(&f, h).map(|_| Some(f)).map_err(|e| e.to_string()),
                        None => Ok(None),
                    }));
                }
                if ui.button("Refaire").clicked() {
                    self.later.push(Box::new(bilan::start));
                }
            });
        });
    }

    // --------------------------------------------------------- Texte à l'écran
    pub(super) fn text_card(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            title(ui, "Copier du texte à l'écran");
            dim(ui, "Encadre un message d'erreur, une vidéo ou une image : le texte est copié, prêt à coller. Tout se passe sur ton PC. Échap annule.");
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Encadrer du texte").clicked() {
                    self.todo.push(crate::config::HotAction::LireEcran);
                }
                let key = s.cfg.hotkeys.iter().find(|h| h.action == crate::config::HotAction::LireEcran);
                dim(ui, match key {
                    Some(h) => format!("Raccourci : {}", super::touches::key_label(h.mods, h.vk as u16)),
                    None => "Donne-lui un raccourci plus bas : il marchera partout.".into(),
                });
            });
            match &s.read_text {
                Some(Ok(t)) => {
                    ui.separator();
                    let mut t = t.as_str();
                    ui.add(TextEdit::multiline(&mut t).desired_rows(3).desired_width(f32::INFINITY));
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(WARN));
                }
                None => {}
            }
        });
    }
}
