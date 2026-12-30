//! Page des pilotes : appareils du PC, mises à jour officielles et sites des fabricants.

use super::*;
use crate::pilotes::{self as hub, Advice, Device, Group};

/// Le choix affiché diffère-t-il de celui qui est retenu ?
fn toggled(on: &bool, can: bool, off: &[String], id: &String) -> bool {
    can && *on == off.contains(id)
}

impl App {
    /// Lit les appareils hors de l'interface.
    fn list_drivers(&self, s: &mut State) {
        s.hub.listed = true;
        s.hub.busy = Some("Lecture des appareils…");
        let (shared, ctx, demo) = (self.shared.clone(), self.ctx.clone(), s.demo);
        std::thread::spawn(move || {
            let (found, board) = if demo { (hub::demo().0, ("Gigabyte Technology Co., Ltd.".to_string(), "B550 AORUS ELITE".to_string())) } else { (crate::platform::devices(), crate::platform::board()) };
            let v = hub::tidy(found);
            let mut s = shared.lock();
            (s.hub.devices, s.hub.board, s.hub.busy) = (v, board, None);
            ctx.request_repaint();
        });
    }

    fn search_drivers(&mut self, s: &mut State) {
        s.hub.busy = Some("Windows Update cherche les pilotes. Cela peut prendre une minute ou deux…");
        s.hub.message = None;
        self.drv_confirm = false;
        let (shared, ctx, demo) = (self.shared.clone(), self.ctx.clone(), s.demo);
        std::thread::spawn(move || {
            let r = if demo {
                std::thread::sleep(Duration::from_millis(900));
                Ok(hub::demo().1)
            } else {
                crate::platform::driver_search()
            };
            let mut s = shared.lock();
            s.hub.busy = None;
            match r {
                Ok(v) => s.hub.offers = Some(v),
                Err(e) => s.hub.message = Some((false, format!("Recherche impossible : {}.", e.trim_end_matches('.')))),
            }
            ctx.request_repaint();
        });
    }

    fn install_drivers(&mut self, s: &mut State, list: String) {
        s.hub.busy = Some("Windows télécharge et installe. N'éteins pas le PC ; l'écran ou le réseau peuvent couper quelques secondes…");
        s.hub.message = None;
        let (shared, ctx, demo) = (self.shared.clone(), self.ctx.clone(), s.demo);
        std::thread::spawn(move || {
            let r = if demo {
                std::thread::sleep(Duration::from_millis(1200));
                Ok(Some(hub::DONE))
            } else {
                crate::platform::run_as_admin_for(&format!("--pilotes {list}"), 45 * 60_000)
            };
            let fresh = (!demo).then(|| hub::tidy(crate::platform::devices()));
            let mut s = shared.lock();
            s.hub.busy = None;
            let (ok, again, text) = match r {
                Ok(Some(c)) => hub::outcome(c),
                Ok(None) => (false, false, "L'installation dure plus longtemps que prévu. Regarde Windows Update avant de recommencer.".into()),
                Err(e) => (false, false, format!("Rien n'a changé : {e}.")),
            };
            s.note(format!("Pilotes : {text}"));
            s.hub.message = Some((ok, text));
            s.hub.restart |= again;
            if ok {
                s.hub.offers = None;
            }
            if let Some(v) = fresh {
                s.hub.devices = v;
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn drivers(&mut self, ui: &mut Ui, s: &mut State) {
        if !s.hub.listed {
            self.list_drivers(s);
        }
        let bad = s.hub.devices.iter().filter(|d| d.problem != 0).count();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 260.0);
                    let n = s.hub.devices.len();
                    let t = match (n, bad) {
                        (0, _) => "Appareils du PC".to_string(),
                        (n, 0) => format!("{n} appareils, tous en ordre"),
                        (n, 1) => format!("{n} appareils, dont 1 avec un problème"),
                        (n, b) => format!("{n} appareils, dont {b} avec un problème"),
                    };
                    ui.label(RichText::new(t).font(display(22.0)));
                    dim(ui, "La recherche passe par Windows Update, où NVIDIA, AMD, Intel, Realtek, MediaTek et les autres publient leurs pilotes signés. Rien ne s'installe sans ton accord.");
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(s.hub.busy.is_none(), |ui| {
                        if primary(ui, "Chercher les mises à jour").clicked() {
                            self.drv_off.clear();
                            self.drv_license.clear();
                            self.search_drivers(s);
                        }
                    });
                });
            });
            if let Some(b) = s.hub.busy {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(b);
                });
            }
            if let Some((ok, m)) = &s.hub.message {
                ui.label(RichText::new(m).color(if *ok { GOOD } else { WARN }));
            }
        });
        self.offers(ui, s);
        self.device_list(ui, s);
        card(ui, |ui| {
            title(ui, "Micrologiciels des claviers, souris et casques");
            dim(ui, "Les marques ne publient ces fichiers que dans leur propre logiciel, et une écriture ratée peut rendre l'appareil inutilisable. OpenPeriph affiche donc la version installée et te mène au bon site, sans jamais l'écrire lui-même.");
            dim(ui, "Pour une mise à jour, installe le logiciel de la marque, mets à jour, puis désinstalle-le : l'appareil garde sa nouvelle version.");
        });
    }

    fn offers(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(list) = s.hub.offers.clone() else { return };
        card(ui, |ui| {
            if list.is_empty() {
                title(ui, "Aucune mise à jour proposée");
                dim(ui, "Windows Update n'a rien de mieux pour ce PC. Une carte graphique peut avoir plus récent sur le site de son fabricant, plus bas.");
                return;
            }
            title(ui, "Mises à jour proposées");
            let mut chosen = vec![];
            let mut blocked = false;
            for o in &list {
                ui.separator();
                let d = hub::target(o, &s.hub.devices);
                let adv = hub::advice(o, d);
                let can = matches!(adv, Advice::Repairs | Advice::Newer);
                let mut on = can && !self.drv_off.contains(&o.id);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(can && s.hub.busy.is_none(), |ui| {
                        if toggle(ui, &mut on, "Installer ce pilote").changed() || toggled(&on, can, &self.drv_off, &o.id) {
                            self.drv_off.retain(|x| *x != o.id);
                            if !on {
                                self.drv_off.push(o.id.clone());
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        ui.label(RichText::new(d.map_or(if o.model.is_empty() { &o.title } else { &o.model }, |d| &d.name)).font(semi(15.0)));
                        let size = if o.size > 0 { format!(", {}", bytes(o.size)) } else { String::new() };
                        dim(ui, format!("{}{}{size}", o.title, o.date.map_or(String::new(), |x| format!(", du {}", hub::date_text(x)))));
                        let (c, t) = match adv {
                            Advice::Repairs => (GOOD, "Répare un appareil sans pilote ou en erreur.".to_string()),
                            Advice::Newer => (GOOD, match d.and_then(|d| d.date.map(|x| (d, x))) {
                                Some((d, x)) if d.provider != "Microsoft" => format!("Plus récent que le tien ({}, du {}).", hub::nice_version(&d.version, d.vendor), hub::date_text(x)),
                                _ => "Pilote du fabricant, à la place de celui de Windows.".into(),
                            }),
                            Advice::Older => (WARN, "Plus ancien que le tien : garde ton pilote actuel.".into()),
                            Advice::Firmware => (WARN, "Micrologiciel ou BIOS : à installer depuis Windows Update, PC branché sur le secteur.".into()),
                        };
                        ui.label(RichText::new(t).color(c).size(13.5));
                        if let Some(l) = o.license.as_ref().filter(|_| on) {
                            ui.collapsing("Licence du fabricant", |ui| {
                                ScrollArea::vertical().id_salt(("licence", &o.id)).max_height(160.0).show(ui, |ui| ui.label(l));
                            });
                            let mut ok = self.drv_license.contains(&o.id);
                            if ui.checkbox(&mut ok, "J'accepte cette licence").changed() {
                                self.drv_license.retain(|x| *x != o.id);
                                if ok {
                                    self.drv_license.push(o.id.clone());
                                }
                            }
                            blocked |= !ok;
                        }
                    });
                });
                if on {
                    chosen.push(hub::command(o));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                let n = chosen.len();
                let what = if n == 1 { "1 pilote".to_string() } else { format!("{n} pilotes") };
                if self.drv_confirm && n > 0 {
                    ui.label(format!("Installer {what} ? Windows demandera l'accord d'un administrateur et un point de restauration sera créé si possible."));
                    if primary(ui, "Installer").clicked() {
                        self.drv_confirm = false;
                        self.install_drivers(s, chosen.join(","));
                    }
                    if ui.button("Annuler").clicked() {
                        self.drv_confirm = false;
                    }
                } else {
                    ui.add_enabled_ui(n > 0 && !blocked && s.hub.busy.is_none(), |ui| {
                        if primary(ui, &format!("Installer {what}")).clicked() {
                            self.drv_confirm = true;
                        }
                    });
                    if blocked {
                        dim(ui, "Accepte d'abord la licence.");
                    }
                }
            });
        });
    }

    fn device_list(&mut self, ui: &mut Ui, s: &mut State) {
        if s.hub.devices.is_empty() {
            return;
        }
        let mut open_url = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.drv_find).hint_text("Filtrer : réseau, Realtek, casque…").background_color(RAISED).desired_width(320.0).margin(Margin::symmetric(12, 9)));
            let (maker, model) = &s.hub.board;
            if let Some(v) = hub::vendor_named(maker) {
                if ui.button(format!("Carte mère : {} {model}", v.name)).on_hover_text("BIOS et pilotes adaptés à cette carte, sur le site officiel").clicked() {
                    open_url = Some(hub::site_search(v, model));
                }
            }
        });
        let q = self.drv_find.to_lowercase();
        let fits = |d: &Device| q.is_empty() || q.split_whitespace().all(|w| format!("{} {} {} {}", d.name, d.maker, d.vendor.map_or("", |v| v.name), d.group.name()).to_lowercase().contains(w));
        for g in [None, Some(Group::Graphics), Some(Group::Network), Some(Group::Sound), Some(Group::Peripheral), Some(Group::Storage), Some(Group::Board), Some(Group::Other)] {
            // Les appareils en erreur d'abord, dans leur propre carte.
            let list: Vec<(usize, &Device)> = s.hub.devices.iter().enumerate().filter(|(_, d)| fits(d) && if let Some(g) = g { d.problem == 0 && d.group == g } else { d.problem != 0 }).collect();
            if list.is_empty() {
                continue;
            }
            card(ui, |ui| {
                title(ui, g.map_or("À régler", Group::name));
                for (i, d) in list {
                    let open = self.drv_open == Some(i);
                    ui.horizontal(|ui| {
                        let name = Label::new(RichText::new(&d.name).font(semi(15.0))).truncate();
                        let w = ui.available_width() - 330.0;
                        if d.problem == 0 {
                            ui.allocate_ui_with_layout(vec2(w, 32.0), egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.set_width(w);
                                ui.add(name);
                            });
                        } else {
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                ui.add(name);
                                ui.label(RichText::new(hub::problem_text(d.problem)).color(WARN).size(13.5));
                            });
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(if open { "Fermer" } else { "Détails" }).clicked() {
                                self.drv_open = if open { None } else { Some(i) };
                            }
                            let t = match &d.firmware {
                                Some(f) if d.provider.is_empty() || d.provider == "Microsoft" => format!("micrologiciel {f}"),
                                _ if d.provider == "Microsoft" => "pilote de Windows".into(),
                                _ if d.version.is_empty() => String::new(),
                                _ => format!("{}{}", hub::nice_version(&d.version, d.vendor), d.date.map_or(String::new(), |x| format!(", {}", hub::date_text(x)))),
                            };
                            dim(ui, t);
                        });
                    });
                    if open {
                        ui.add_space(2.0);
                        let line = |a: &str, b: &str| if b.is_empty() { String::new() } else { format!("{a} : {b}\n") };
                        dim(ui, format!("{}{}{}{}{}", line("Fabricant", if d.maker.starts_with('(') { "" } else { &d.maker }), line("Pilote", &format!("{} {}", d.provider, d.version)), line("Micrologiciel", d.firmware.as_deref().unwrap_or("")), line("Identifiant", d.ids.first().map_or("", |x| x)), "").trim_end());
                        ui.horizontal_wrapped(|ui| {
                            if let Some(v) = d.vendor {
                                if ui.button(format!("Chercher ce modèle chez {}", v.name)).on_hover_text(format!("Recherche limitée à {}", v.site)).clicked() {
                                    open_url = d.search_url();
                                }
                                if !v.page.is_empty() && ui.button(format!("Page des pilotes {}", v.name)).clicked() {
                                    open_url = Some(v.page.into());
                                }
                            }
                            if ui.button("Catalogue Microsoft").on_hover_text("Tous les pilotes signés pour ce matériel").clicked() {
                                open_url = d.catalog_url();
                            }
                        });
                        ui.add_space(6.0);
                    }
                }
            });
        }
        if let Some(u) = open_url {
            if let Err(e) = crate::platform::launch(&u) {
                self.say(format!("Ouverture impossible : {e}"));
            }
        }
    }
}
