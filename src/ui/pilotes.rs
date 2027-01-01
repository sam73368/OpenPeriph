//! Page des pilotes : appareils du PC, mises à jour officielles et sites des fabricants.

use super::*;
use crate::pilotes::{self as hub, Advice, Device, Get, Group, Offer, Source};

/// Le choix affiché diffère-t-il de celui qui est retenu ?
fn toggled(on: &bool, can: bool, off: &[String], id: &String) -> bool {
    can && *on == off.contains(id)
}

impl App {
    /// Lit les appareils hors de l'interface.
    fn list_drivers(&self, s: &mut State) {
        s.hub.listed = true;
        s.hub.busy = Some("Lecture des appareils…".into());
        let (shared, ctx, demo) = (self.shared.clone(), self.ctx.clone(), s.demo);
        std::thread::spawn(move || {
            let copies = if demo { hub::demo_copies() } else { crate::platform::driver_copies() };
            let (found, board) = if demo { (hub::demo().0, ("Gigabyte Technology Co., Ltd.".to_string(), "B550 AORUS ELITE".to_string())) } else { (crate::platform::devices(), crate::platform::board()) };
            let v = hub::tidy(found);
            let mut s = shared.lock();
            (s.hub.devices, s.hub.board, s.hub.copies, s.hub.busy) = (v, board, copies, None);
            ctx.request_repaint();
        });
    }

    fn search_drivers(&mut self, s: &mut State) {
        use std::sync::atomic::Ordering::Relaxed;
        s.hub.busy = Some("Préparation…".into());
        s.hub.message = None;
        s.hub.offers = None;
        s.hub.checked.clear();
        s.hub.failed.clear();
        s.hub.stop.store(false, Relaxed);
        self.drv_confirm = false;
        let (shared, ctx, demo, stop) = (self.shared.clone(), self.ctx.clone(), s.demo, s.hub.stop.clone());
        std::thread::spawn(move || {
            let step = |t: String| {
                shared.lock().hub.busy = Some(t);
                ctx.request_repaint();
            };
            if demo {
                for t in ["NVIDIA…", "AMD, chipset B550…", "Catalogue Microsoft, 2 sur 5 : Realtek High Definition Audio"] {
                    step(t.into());
                    std::thread::sleep(Duration::from_millis(500));
                }
                let mut s = shared.lock();
                let list = hub::demo().1;
                let (wu, own): (Vec<_>, Vec<_>) = list.into_iter().partition(|o| o.source == Source::WindowsUpdate);
                s.hub.offers = Some(crate::sources::merge(wu, own, &s.hub.devices));
                s.hub.checked = vec![("MediaTek Wi-Fi 6E MT7922".into(), "Rien de plus récent pour cet appareil dans le catalogue Microsoft".into()), ("Realtek High Definition Audio".into(), "Rien de plus récent pour cet appareil dans le catalogue Microsoft".into())];
                s.hub.busy = None;
                ctx.request_repaint();
                return;
            }
            // Windows Update prend souvent une minute : il cherche pendant que les autres sources répondent.
            let update = std::thread::spawn(crate::platform::driver_search);
            let devs = hub::tidy(crate::platform::devices());
            let pc = crate::platform::pc();
            let mut web = crate::sources::Web::default();
            let mut r = crate::sources::search(&pc, &devs, &mut |m, u, b| web.fetch(m, u, b), &step, &stop);
            step("Windows Update termine sa recherche…".into());
            let wu = match update.join() {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => {
                    r.failed.push(format!("Windows Update : {}", e.trim_end_matches('.')));
                    vec![]
                }
                Err(_) => vec![],
            };
            let offers = crate::sources::merge(wu, r.offers, &devs);
            let mut s = shared.lock();
            s.note(format!("Pilotes : {}, {}{}", many(offers.len(), "proposition", "propositions"), many(r.checked.len(), "appareil comparé", "appareils comparés"), if r.failed.is_empty() { String::new() } else { format!(" ; sans réponse : {}", r.failed.join(" ; ")) }));
            (s.hub.devices, s.hub.offers, s.hub.checked, s.hub.failed, s.hub.busy) = (devs, Some(offers), r.checked, r.failed, None);
            ctx.request_repaint();
        });
    }

    /// Télécharge l'installateur du fabricant, vérifie qui l'a signé, puis l'ouvre.
    fn run_setup(&mut self, s: &mut State, o: &Offer) {
        use std::sync::atomic::Ordering::Relaxed;
        let Get::Setup { url, sha1, signer } = o.get.clone() else { return };
        let title = o.title.clone();
        s.hub.busy = Some(format!("Téléchargement de {title}…"));
        s.hub.message = None;
        s.hub.stop.store(false, Relaxed);
        let (shared, ctx, demo, stop) = (self.shared.clone(), self.ctx.clone(), s.demo, s.hub.stop.clone());
        std::thread::spawn(move || {
            let last = std::cell::Cell::new(Instant::now());
            let progress = |done: usize, total: usize| {
                if last.get().elapsed() > Duration::from_millis(250) {
                    last.set(Instant::now());
                    let t = if total > 0 { format!("{} %, {} sur {}", done as u64 * 100 / total as u64, bytes(done as u64), bytes(total as u64)) } else { bytes(done as u64) };
                    shared.lock().hub.busy = Some(format!("Téléchargement de {title} : {t}"));
                    ctx.request_repaint();
                }
            };
            let r = if demo {
                std::thread::sleep(Duration::from_millis(900));
                Err("démonstration".to_string())
            } else {
                crate::sources::setup(&url, sha1.as_deref(), &crate::config::Config::dir().join("pilotes-telecharges"), &progress, &stop).and_then(|f| {
                    shared.lock().hub.busy = Some("Vérification de la signature…".into());
                    if let Err(e) = crate::platform::signed_by(&f, signer) {
                        let _ = std::fs::remove_file(&f);
                        return Err(format!("{e}, donc le fichier a été effacé"));
                    }
                    crate::platform::launch(&f.to_string_lossy())
                })
            };
            let mut s = shared.lock();
            s.hub.busy = None;
            let m = match r {
                Ok(()) => (true, format!("{title} est ouvert, avec une signature valide. Suis son installateur, puis relance la recherche. En cas de souci : détails de l'appareil, « Remettre l'ancien ».")),
                Err(e) => (false, format!("{title} n'a pas été ouvert : {e}.")),
            };
            s.note(format!("Pilotes : {}", m.1));
            s.hub.message = Some(m);
            ctx.request_repaint();
        });
    }

    fn install_drivers(&mut self, s: &mut State, list: String) {
        s.hub.busy = Some("Windows télécharge et installe. N'éteins pas le PC ; l'écran ou le réseau peuvent couper quelques secondes…".into());
        s.hub.message = None;
        let (shared, ctx, demo) = (self.shared.clone(), self.ctx.clone(), s.demo);
        std::thread::spawn(move || {
            let r = if demo {
                std::thread::sleep(Duration::from_millis(1200));
                Ok(Some(hub::DONE))
            } else {
                crate::platform::run_as_admin_for(&format!("--pilotes {list}"), 45 * 60_000)
            };
            let fresh = (!demo).then(|| (hub::tidy(crate::platform::devices()), crate::platform::driver_copies()));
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
                (s.hub.devices, s.hub.copies) = v;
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
                    dim(ui, "OpenPeriph demande directement à NVIDIA, AMD et Intel, puis compare tes autres appareils au catalogue complet de Microsoft et à Windows Update. Rien ne s'installe sans ton accord.");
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
            if let Some(b) = s.hub.busy.clone() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&b);
                    let can = b.starts_with("Téléchargement") || b.starts_with("Catalogue");
                    if can && ui.button("Arrêter").clicked() {
                        s.hub.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
            for f in &s.hub.failed {
                ui.label(RichText::new(format!("Sans réponse. {f}.")).color(WARN).size(13.5));
            }
            if let Some((ok, m)) = &s.hub.message {
                ui.label(RichText::new(m).color(if *ok { GOOD } else { WARN }));
            }
        });
        self.offers(ui, s);
        self.old_drivers(ui, s);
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
            let seen = s.hub.checked.len();
            if list.is_empty() {
                title(ui, if seen > 0 { "Tout est à jour" } else { "Aucune mise à jour trouvée" });
                dim(ui, match seen {
                    0 => "Aucun appareil n'a pu être comparé.".to_string(),
                    1 => "1 appareil comparé. Ouvre ses détails, plus bas, pour voir la réponse reçue.".into(),
                    n => format!("{n} appareils comparés. Ouvre les détails d'un appareil, plus bas, pour voir la réponse reçue."),
                });
                return;
            }
            title(ui, "Mises à jour proposées");
            let mut chosen = vec![];
            let mut blocked = false;
            let mut act = None;
            for o in &list {
                ui.separator();
                let d = hub::target(o, &s.hub.devices);
                let adv = hub::advice(o, d);
                let by_windows = o.get == Get::Windows;
                let can = by_windows && matches!(adv, Advice::Repairs | Advice::Newer);
                // Un pilote prévu pour la puce, mais pas pour cette carte, attend un choix volontaire.
                let quiet = o.generic && adv == Advice::Newer;
                let mut on = can && (quiet == self.drv_off.contains(&o.id));
                ui.horizontal(|ui| {
                    if !by_windows {
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(s.hub.busy.is_none(), |ui| {
                                let t = match &o.get { Get::Page(_) => format!("Ouvrir la page {}", o.source.name()), _ => "Télécharger et ouvrir".into() };
                                if primary(ui, &t).clicked() {
                                    act = Some((o.clone(), false));
                                }
                            });
                            if o.notes.is_some() && matches!(o.get, Get::Setup { .. }) && ui.button("Nouveautés").clicked() {
                                act = Some((o.clone(), true));
                            }
                            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| offer_text(ui, o, d, adv));
                        });
                        return;
                    }
                    ui.add_enabled_ui(can && s.hub.busy.is_none(), |ui| {
                        if toggle(ui, &mut on, "Installer ce pilote").changed() || toggled(&on, can && !quiet, &self.drv_off, &o.id) {
                            self.drv_off.retain(|x| *x != o.id);
                            if on == quiet {
                                self.drv_off.push(o.id.clone());
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        offer_lines(ui, o, d, adv);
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
            if let Some((o, notes)) = act {
                match (&o.get, notes) {
                    (Get::Setup { .. }, false) => self.run_setup(s, &o),
                    (Get::Page(u), _) => self.open(u),
                    _ => self.open(o.notes.as_deref().unwrap_or("")),
                }
            }
            if !list.iter().any(|o| o.get == Get::Windows) {
                return;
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
            let f = ui.add(TextEdit::singleline(&mut self.drv_find).hint_text("Filtrer : réseau, Realtek, casque…").background_color(RAISED).desired_width(320.0).margin(Margin::symmetric(12, 9)));
            if std::mem::take(&mut self.find_here) {
                f.request_focus();
            }
            let (maker, model) = &s.hub.board;
            if let Some(v) = hub::vendor_named(maker) {
                if ui.button(format!("Carte mère : {} {model}", v.name)).on_hover_text("BIOS et pilotes adaptés à cette carte, sur le site officiel").clicked() {
                    open_url = Some(hub::site_search(v, model));
                }
            }
        });
        let q = self.drv_find.to_lowercase();
        let fits = |d: &Device| q.is_empty() || q.split_whitespace().all(|w| format!("{} {} {} {}", d.name, d.maker, d.vendor.map_or("", |v| v.name), d.group.name()).to_lowercase().contains(w));
        if !q.is_empty() && !s.hub.devices.iter().any(&fits) {
            card(ui, |ui| {
                ui.label(format!("Aucun appareil ne correspond à « {} ».", self.drv_find.trim()));
                if ui.button("Tout montrer").clicked() {
                    self.drv_find.clear();
                }
            });
        }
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
                    let row = open_row(ui, |ui| {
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
                    if row.clicked() {
                        self.drv_open = if open { None } else { Some(i) };
                    }
                    if open {
                        ui.add_space(2.0);
                        let line = |a: &str, b: &str| if b.is_empty() { String::new() } else { format!("{a} : {b}\n") };
                        if let Some((_, t)) = s.hub.checked.iter().find(|c| c.0 == d.name) {
                            ui.horizontal(|ui| {
                                let new = t.contains("disponible");
                                ui.label(icon(if new { icons::DOWNLOAD } else { icons::CHECK }, 14.0).color(if new { WARN } else { GOOD }));
                                ui.label(t);
                            });
                        }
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
            self.open(&u);
        }
        // Sous la liste, pour l'appareil ouvert : elle est empruntée pendant qu'on la dessine.
        let back = self.drv_open.and_then(|i| s.hub.devices.get(i)).and_then(|d| Some((d.name.clone(), d.parts.iter().find(|p| p.version == d.version && !p.inst.is_empty())?.inst.clone())));
        if let Some((name, inst)) = back {
            card(ui, |ui| self.back_by_windows(ui, s, &name, &inst));
        }
    }

    fn open(&mut self, url: &str) {
        if !url.starts_with("https://") {
            return;
        }
        if let Err(e) = crate::platform::launch(url) {
            self.say(format!("Ouverture impossible : {e}"));
        }
    }
}

fn offer_text(ui: &mut Ui, o: &Offer, d: Option<&Device>, adv: Advice) {
    ui.vertical(|ui| offer_lines(ui, o, d, adv));
}

/// Nom de l'appareil, pilote proposé, et pourquoi.
fn offer_lines(ui: &mut Ui, o: &Offer, d: Option<&Device>, adv: Advice) {
    ui.label(RichText::new(d.map_or(if o.model.is_empty() { &o.title } else { &o.model }, |d| &d.name)).font(semi(15.0)));
    let size = if o.size > 0 { format!(", {}", bytes(o.size)) } else { String::new() };
    dim(ui, format!("{}{}{size}, {}", o.title, o.date.map_or(String::new(), |x| format!(", du {}", hub::date_text(x))), o.source.name()));
    let (c, t) = match adv {
        Advice::Repairs => (GOOD, "Répare un appareil sans pilote ou en erreur.".to_string()),
        Advice::Newer if o.generic => (WARN, format!("Plus récent, mais prévu pour la puce en général, pas pour ta carte précise{}. À activer seulement si tu as un problème.", if o.have.is_empty() { String::new() } else { format!(" (tu as {})", o.have) })),
        Advice::Newer if !o.have.is_empty() => (GOOD, format!("Tu as la version {}.", o.have)),
        Advice::Newer => (GOOD, match d.and_then(|d| d.date.map(|x| (d, x))) {
            Some((d, x)) if d.provider != "Microsoft" => format!("Plus récent que le tien ({}, du {}).", hub::nice_version(&d.version, d.vendor), hub::date_text(x)),
            Some(_) => "Pilote du fabricant, à la place de celui de Windows.".into(),
            None => "Pas encore installé sur ce PC.".into(),
        }),
        Advice::Older => (WARN, "Plus ancien que le tien : garde ton pilote actuel.".into()),
        Advice::Firmware => (WARN, "Micrologiciel ou BIOS : à installer depuis Windows Update, PC branché sur le secteur.".into()),
    };
    ui.label(RichText::new(t).color(c).size(13.5));
}
