//! Pages Santé, Écrans et USB.

use super::*;
use crate::ecran::{self, Screen};
use crate::platform;
use crate::sante::{self, many, Crash, Drive, DriveKind, Kind, Level};
use crate::usb;

pub(super) fn color(l: Level) -> Color32 {
    match l {
        Level::Bon => GOOD,
        Level::Attention => WARN,
        Level::Danger => BAD,
        Level::Inconnu => DIM,
    }
}

/// Pastille de couleur et titre : l'état d'un coup d'œil.
pub(super) fn state_line(ui: &mut Ui, l: Level, text: &str, size: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (r, _) = ui.allocate_exact_size(vec2(14.0, size + 6.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 5.0, color(l));
        ui.label(RichText::new(text).font(if size > 18.0 { display(size) } else { semi(size) }));
    });
}

fn hours(h: u64) -> String {
    match h {
        0..=47 => format!("{h} h"),
        48..=8759 => format!("{} jours", h / 24),
        _ => format!("{:.1} ans", h as f32 / 8760.0).replace('.', ","),
    }
}

impl App {
    // -------------------------------------------------------------------- Santé
    pub(super) fn health(&mut self, ui: &mut Ui, s: &mut State) {
        if !s.health.ready && !s.health.busy {
            self.reread_health();
        }
        if s.health.ready {
            s.health.warn = None;
        }
        self.crash_card(ui, s);
        card(ui, |ui| {
            title(ui, "État des disques");
            if s.health.drives.is_empty() {
                dim(ui, if s.health.busy { "Lecture…" } else { "Aucun disque lu." });
            }
            for d in &s.health.drives {
                ui.separator();
                drive(ui, d);
            }
        });
        if !s.health.apps.is_empty() {
            card(ui, |ui| {
                title(ui, "Logiciels qui plantent");
                for a in s.health.apps.iter().take(8) {
                    ui.separator();
                    let n = if a.count == 1 { "1 fois".to_string() } else { format!("{} fois", a.count) };
                    let more = if a.module.is_empty() { "il ne répondait plus".to_string() } else { format!("erreur dans {}", a.module) };
                    ui.label(RichText::new(a.name.trim_end_matches(".exe")).font(semi(14.5)));
                    dim(ui, format!("{n} en 30 jours, la dernière {} ({more})", sante::when_text(a.last)));
                }
                ui.separator();
                if ui.button("Chercher des versions plus récentes").clicked() {
                    self.page = Page::Software;
                }
            });
        }
        if !s.health.hardware.is_empty() {
            card(ui, |ui| {
                title(ui, "Ce que le matériel a signalé");
                for t in &s.health.hardware {
                    ui.separator();
                    ui.add(Label::new(t).wrap());
                }
            });
        }
        card(ui, |ui| {
            switch(ui, &mut s.cfg.health.warn, "M'avertir d'un plantage ou d'un disque qui faiblit", "OpenPeriph regarde au démarrage, puis toutes les six heures. Le message s'affiche sur le bureau.");
        });
        dim(ui, "Tout vient des journaux de Windows et des relevés que les disques tiennent eux-mêmes, sur 30 jours. Un disque peut aussi tomber en panne sans prévenir : garde toujours une copie de tes fichiers.");
    }

    /// Mon PC s'ouvre : lire ce qui se lit sur place, sans réseau ni administrateur.
    pub(super) fn look_around(&mut self, s: &State) {
        if !s.health.ready && !s.health.busy {
            self.reread_health();
        }
        if !s.usb.read && !s.usb.busy {
            self.later.push(Box::new(|sh| usb::read(&sh)));
        }
    }

    fn reread_health(&mut self) {
        self.later.push(Box::new(|sh| {
            std::thread::spawn(move || sante::read(&sh));
        }));
    }

    fn crash_card(&mut self, ui: &mut Ui, s: &mut State) {
        let (level, head, text) = sante::verdict(&s.health.crashes, &s.health.drivers);
        let ready = s.health.ready;
        // Le pilote en cause, s'il y en a un, et de quoi revenir en arrière.
        let info = s.health.crashes.iter().filter_map(|c| c.blame.as_ref()).filter(|b| b.sure).find_map(|b| s.health.drivers.iter().find(|i| i.file == b.file)).cloned();
        let unsure = s.health.crashes.iter().any(|c| matches!(c.kind, Kind::Bleu { .. }) && c.blame.is_none());
        let memory = s.health.crashes.iter().any(|c| matches!(c.kind, Kind::Bleu { code, .. } if sante::explain(code).2 == sante::Suspect::Memoire));
        let locked = s.health.drives.iter().any(|d| d.needs_admin);
        card(ui, |ui| {
            if ready {
                state_line(ui, level, &head, 22.0);
                ui.add(Label::new(RichText::new(text).color(DIM)).wrap());
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Lecture des journaux de Windows et des disques…");
                });
            }
            if let Some(i) = &info {
                let mut l = vec![i.company.clone(), i.version.clone()];
                l.extend(i.since.map(|t| format!("installé {}", sante::when_text(t))));
                l.retain(|t| !t.is_empty());
                dim(ui, l.join("   "));
            }
            if let Some(e) = &s.health.error {
                ui.label(RichText::new(e).color(WARN));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!s.health.busy, |ui| {
                    if info.is_some() && primary(ui, "Chercher un pilote plus récent").clicked() {
                        self.page = Page::Drivers;
                    }
                    if (unsure && s.health.more) || locked {
                        let b = if info.is_some() { ui.button("Lecture complète") } else { primary(ui, "Lecture complète") };
                        if b.on_hover_text("Windows réserve les rapports d'écran bleu et certains relevés de disque aux administrateurs. Il te demandera ton accord ; OpenPeriph lit, puis referme.").clicked() {
                            self.later.push(Box::new(sante::read_all));
                        }
                    }
                    if memory && ui.button("Tester la mémoire").on_hover_text("Ouvre l'outil de Windows. Il teste les barrettes au prochain redémarrage.").clicked() {
                        let _ = platform::launch("mdsched.exe");
                    }
                    if ui.button("Relire").clicked() {
                        self.reread_health();
                    }
                });
            });
            if let Some(i) = info.filter(|i| !i.inst.is_empty()) {
                ui.separator();
                let b = s.hub.copies.iter().find_map(|c| c.list.iter().position(|r| r.inst == i.inst).map(|n| crate::pilotes::Back::Kept(c.stamp, n)));
                match b {
                    Some(b) => self.back_line(ui, s, i.name(), "OpenPeriph a gardé celui d'avant. Utile si les plantages ont commencé après la mise à jour.", b),
                    None => self.back_by_windows(ui, s, i.name(), &i.inst),
                }
                if let Some((ok, t)) = &s.hub.message {
                    ui.label(RichText::new(t).color(if *ok { GOOD } else { WARN }));
                }
                if let Some(b) = &s.hub.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(b);
                    });
                }
            }
            for c in s.health.crashes.iter().take(12) {
                ui.separator();
                crash(ui, c, &s.health.drivers);
            }
        });
    }

    /// Bandeau du bureau : une nouvelle à lire dans la page Santé.
    pub(super) fn health_banner(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(t) = s.health.warn.clone().filter(|_| self.page != Page::Health) else { return };
        banner(ui, WARN, icons::HEART_PULSE, |ui| {
            ui.label(t);
            if ui.button("Voir").clicked() {
                self.page = Page::Health;
            }
            if ui.button("Fermer").clicked() {
                s.health.warn = None;
            }
        });
        ui.add_space(6.0);
    }

    // ------------------------------------------------------------------- Écrans
    pub(super) fn screens(&mut self, ui: &mut Ui, s: &mut State) {
        if !self.screens_read {
            self.screens_read = true;
            ecran::post(ecran::Cmd::Read);
        }
        page_header(ui, "Les réglages de ton écran, sans chercher ses boutons. Ils passent par le câble vidéo.");
        self.rate_trial(ui, s);
        if !s.screens.read {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("L'écran répond lentement : quelques secondes…");
                });
            });
            return;
        }
        if s.screens.list.iter().filter(|x| x.light.is_some()).count() > 0 {
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Tous les écrans").font(semi(15.0)));
                    ui.add_space(8.0);
                    for (name, p) in [("Plein jour", 100), ("Travail", 70), ("Soirée", 35), ("Nuit", 8)] {
                        if ui.button(name).on_hover_text(format!("Luminosité à {p} %")).clicked() {
                            ecran::post(ecran::Cmd::Level(p));
                        }
                    }
                });
                dim(ui, "Une routine peut le faire à l'heure de ton choix, et une touche peut monter ou baisser l'écran.");
            });
        }
        for i in 0..s.screens.list.len() {
            let x = s.screens.list[i].clone();
            card(ui, |ui| self.screen(ui, s, i, &x));
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!s.screens.busy, |ui| {
                if icon_button(ui, icons::REFRESH_CW, "Relire les écrans").clicked() {
                    ecran::post(ecran::Cmd::Read);
                }
                if ui.button("Chercher des pixels morts").clicked() {
                    self.page = Page::Tests;
                }
            });
        });
    }

    fn screen(&mut self, ui: &mut Ui, s: &mut State, i: usize, x: &Screen) {
        ui.horizontal(|ui| {
            ui.label(icon(icons::MONITOR, 20.0).color(accent()));
            ui.label(RichText::new(&x.name).font(display(20.0)));
            dim(ui, format!("{} × {}{}", x.width, x.height, if x.primary && s.screens.list.len() > 1 { ", écran principal" } else { "" }));
        });
        // Fréquence : le gain le plus visible quand elle est mal réglée.
        if let Some(best) = x.better_rate() {
            banner(ui, WARN, icons::ZAP, |ui| {
                ui.label(format!("Il tourne à {} Hz et sait faire {best} Hz.", x.hz));
                if primary(ui, &format!("Passer à {best} Hz")).clicked() {
                    ecran::post(ecran::Cmd::Rate { id: x.id.clone(), hz: best });
                }
            });
        }
        if x.rates.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Fréquence").color(DIM));
                for r in &x.rates {
                    if pill(ui, *r == x.hz, format!("{r} Hz")).clicked() && *r != x.hz {
                        ecran::post(ecran::Cmd::Rate { id: x.id.clone(), hz: *r });
                    }
                }
            });
        }
        if !x.answers() {
            ui.separator();
            dim(ui, "Cet écran ne répond pas aux commandes. Cherche « DDC/CI » dans son menu et active-le, puis relis. Un écran d'ordinateur portable, un téléviseur ou un adaptateur ne les comprennent souvent pas.");
            return;
        }
        ui.separator();
        for (name, code, v) in [("Luminosité", ecran::LIGHT, x.light), ("Contraste", ecran::CONTRAST, x.contrast), ("Volume de l'écran", ecran::VOLUME, x.volume)] {
            let Some((now, max)) = v else { continue };
            let mut p = now as f32 / max as f32 * 100.0;
            setting(ui, name, "", |ui| {
                ui.spacing_mut().slider_width = 130.0;
                let r = ui.add(Slider::new(&mut p, 0.0..=100.0).step_by(1.0).show_value(false));
                r.widget_info(|| WidgetInfo::slider(true, p as f64, name));
                ui.label(RichText::new(format!("{p:.0}")).color(DIM));
                if r.changed() {
                    let value = (p / 100.0 * max as f32).round() as u32;
                    // La poignée suit la main ; l'écran rattrape.
                    let y = &mut s.screens.list[i];
                    let slot = match code {
                        ecran::LIGHT => &mut y.light,
                        ecran::CONTRAST => &mut y.contrast,
                        _ => &mut y.volume,
                    };
                    *slot = Some((value, max));
                    ecran::post(ecran::Cmd::Set { id: x.id.clone(), code, value });
                }
            });
        }
        if x.inputs.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Entrée").color(DIM));
                for c in &x.inputs {
                    let on = x.input == Some(*c);
                    if pill(ui, on, ecran::input_name(*c)).clicked() && !on {
                        self.input_ask = Some((x.id.clone(), *c));
                    }
                }
            });
            if let Some((id, c)) = self.input_ask.clone().filter(|a| a.0 == x.id) {
                ui.label(format!("Passer sur {} ? L'image du PC disparaît de cet écran. Pour revenir : les boutons de l'écran, ou une touche réglée sur « entrée vidéo suivante ».", ecran::input_name(c)));
                ui.horizontal(|ui| {
                    if primary(ui, "Changer d'entrée").clicked() {
                        ecran::post(ecran::Cmd::Set { id, code: ecran::INPUT, value: c as u32 });
                        self.input_ask = None;
                    }
                    if ui.button("Annuler").clicked() {
                        self.input_ask = None;
                    }
                });
            }
        }
    }

    /// Une fréquence à l'essai revient toute seule : un écran noir ne laisse personne coincé.
    fn rate_trial(&mut self, ui: &mut Ui, s: &mut State) {
        if let Some(m) = &s.screens.message {
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                ui.label(m);
            });
        }
        let Some((_, old, end)) = s.screens.trial.clone() else { return };
        let left = end.saturating_duration_since(Instant::now()).as_secs() + 1;
        banner(ui, accent(), icons::MONITOR, |ui| {
            ui.label(format!("L'image est bonne ? Retour à {old} Hz dans {left} s."));
            if primary(ui, "Garder").clicked() {
                ecran::post(ecran::Cmd::KeepRate);
            }
            if ui.button("Revenir").clicked() {
                ecran::post(ecran::Cmd::UndoRate);
            }
        });
        ui.add_space(6.0);
    }

    // ---------------------------------------------------------------------- USB
    /// Ce qu'on sait de l'appareil choisi sur la carte.
    fn usb_detail(&mut self, ui: &mut Ui, s: &State) {
        let Some((h, d)) = self.usb_pick.as_ref().and_then(|id| s.usb.hubs.iter().find_map(|h| h.devices.iter().find(|d| *id == format!("{}/{}", h.key, d.port)).map(|d| (h, d)))) else { return };
        let mut open = None;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(d.title()).font(semi(17.0)));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Fermer").clicked() {
                        self.usb_pick = None;
                    }
                    if let Some(v) = s.devices.iter().find(|v| crate::drivers::base(&v.desc.key) == d.id()) {
                        if ui.button("Ouvrir ses réglages").clicked() {
                            open = Some(v.desc.clone());
                        }
                    }
                });
            });
            ui.spacing_mut().item_spacing.y = 4.0;
            let mut line = |name: &str, t: String, bad: bool| {
                ui.horizontal(|ui| {
                    ui.set_height(24.0);
                    let (r, _) = ui.allocate_exact_size(vec2(140.0, 24.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(14.5), DIM);
                    ui.add(Label::new(RichText::new(t).color(if bad { WARN } else { TEXT })).wrap());
                });
            };
            if !d.class.is_empty() {
                line("Type", d.class.clone(), false);
            }
            line("Vitesse", if d.can > d.speed { format!("{}, mais il sait faire {}", d.speed.text(), d.can.text()) } else { d.speed.text().into() }, d.slow());
            line("Branché", format!("port {} de {}", d.port, if h.bus_powered { "ce concentrateur, alimenté par le PC" } else if s.usb.hubs.iter().any(|p| p.devices.iter().any(|x| x.hub && !x.key.is_empty() && x.key == h.key)) { "ce concentrateur, avec sa propre alimentation" } else { "ton PC" }), false);
            if d.ma > 0 {
                line("Courant demandé", format!("jusqu'à {} mA", d.ma), false);
            }
            if let Some(x) = usb::drops(&s.usb.history, sante::now().saturating_sub(7 * 86_400)).iter().find(|x| x.0 == d.id()) {
                line("Coupures", format!("{} en 7 jours, la dernière {}", x.2, sante::when_text(x.3)), x.2 > 1);
            }
            if d.problem != 0 {
                line("Problème", crate::pilotes::problem_text(d.problem).to_string(), true);
            }
            line("Identifiant", d.id(), false);
        });
        if let Some(d) = open {
            self.open_device(&d, None);
        }
    }

    pub(super) fn usb(&mut self, ui: &mut Ui, s: &mut State) {
        if !s.usb.read && !s.usb.busy {
            self.later.push(Box::new(|sh| usb::read(&sh)));
        }
        if !s.usb.hubs.is_empty() {
            ui.horizontal(|ui| {
                for (v, t) in [(false, "Carte"), (true, "Liste")] {
                    if pill(ui, self.usb_list == v, t).clicked() {
                        self.usb_list = v;
                    }
                }
            });
        }
        if !self.usb_list && !s.usb.hubs.is_empty() {
            card(ui, |ui| {
                if let Some(x) = carte_usb::show(ui, &s.usb, &s.devices, s.cfg.settings.iso_keyboard, &self.usb_pick) {
                    self.usb_pick = x;
                }
            });
            self.usb_detail(ui, s);
        }
        for h in s.usb.hubs.iter().filter(|h| self.usb_list && !h.devices.is_empty()) {
            card(ui, |ui| {
                // Un concentrateur porte le nom qu'il a dans la liste de son parent.
                let up = s.usb.hubs.iter().find_map(|p| p.devices.iter().find(|d| d.hub && !d.key.is_empty() && d.key == h.key).map(|d| (p, d)));
                ui.horizontal(|ui| {
                    ui.label(icon(icons::USB, 18.0).color(accent()));
                    ui.label(RichText::new(if up.is_some() { "Concentrateur" } else { "Prises du PC" }).font(semi(16.0)));
                    let free = h.ports.saturating_sub(h.devices.len() as u32);
                    dim(ui, match up {
                        Some((_, d)) if h.bus_powered => format!("sur le port {}, alimenté par le PC", d.port),
                        Some((_, d)) => format!("sur le port {}, avec sa propre alimentation", d.port),
                        None => format!("{} sur {}", many(free as usize, "libre", "libres"), h.ports),
                    });
                });
                for d in &h.devices {
                    ui.separator();
                    let bad = d.problem != 0 || d.slow();
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        ui.add_sized([34.0, 20.0], Label::new(RichText::new(d.port.to_string()).color(DIM)));
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - 190.0);
                            ui.label(RichText::new(d.title()).font(semi(14.5)));
                            let mut t = vec![d.class.clone(), d.id()];
                            if d.ma > 0 {
                                t.push(format!("jusqu'à {} mA", d.ma));
                            }
                            t.retain(|x| !x.is_empty());
                            dim(ui, t.join("   "));
                        });
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(d.speed.text()).color(if bad { WARN } else { DIM }));
                        });
                    });
                }
            });
        }
        let list = usb::findings(&s.usb, sante::now());
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 130.0);
                    if !s.usb.read {
                        ui.label("Lecture des prises USB…");
                    } else if s.usb.hubs.is_empty() {
                        state_line(ui, Level::Inconnu, "Aucune prise USB lue", 20.0);
                    } else if list.is_empty() {
                        state_line(ui, Level::Bon, "Rien à signaler", 22.0);
                        dim(ui, "Chaque appareil tourne à sa vitesse, et aucun ne s'est coupé tout seul depuis qu'OpenPeriph surveille.");
                    } else {
                        state_line(ui, list[0].level, &if list.len() == 1 { "1 point à regarder".to_string() } else { format!("{} points à regarder", list.len()) }, 22.0);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                    ui.add_enabled_ui(!s.usb.busy, |ui| {
                        if ui.button("Relire").clicked() {
                            self.later.push(Box::new(|sh| usb::read(&sh)));
                        }
                    });
                });
            });
            for f in &list {
                ui.separator();
                state_line(ui, f.level, &f.title, 15.0);
                dim(ui, &f.text);
            }
        });
        if let Some(on) = s.usb.eco {
            card(ui, |ui| {
                let mut v = on;
                switch(ui, &mut v, "Économie d'énergie USB", "Windows endort les prises peu utilisées. C'est utile sur batterie, mais ça peut couper un casque, une souris ou un disque.");
                if v != on {
                    let r = if s.demo { Ok(()) } else { platform::set_usb_eco(v) };
                    match r {
                        Ok(()) => s.usb.eco = Some(v),
                        Err(e) => self.say(format!("Windows a refusé : {e}")),
                    }
                }
            });
        }
        if !s.usb.history.is_empty() {
            card(ui, |ui| {
                title(ui, "Derniers branchements");
                for c in s.usb.history.iter().rev().take(14) {
                    ui.horizontal(|ui| {
                        ui.label(icon(if c.plugged { icons::PLUS } else { icons::X }, 14.0).color(if c.plugged { GOOD } else { WARN }));
                        ui.label(&c.name);
                        dim(ui, format!("{} {}", if c.plugged { "branché" } else { "débranché" }, sante::when_text(c.at)));
                    });
                }
                dim(ui, "OpenPeriph note les branchements tant qu'il est ouvert, même fenêtre fermée. Rien ne quitte ton PC.");
            });
        }
    }
}

fn crash(ui: &mut Ui, c: &Crash, infos: &[sante::DriverInfo]) {
    let (level, name, mut text) = match c.kind {
        Kind::Bleu { code, .. } => (Level::Danger, "Écran bleu", sante::explain(code).1.to_string()),
        Kind::Fige => (Level::Attention, "PC figé", "Il ne répondait plus : le bouton d'alimentation a été tenu.".into()),
        Kind::Coupure => (Level::Attention, "Arrêt brutal", "Windows n'a pas eu le temps de se fermer. Rien n'a été noté juste avant.".into()),
        Kind::Affichage => (Level::Attention, "Affichage figé un instant", "Le pilote de la carte graphique a cessé de répondre, puis il est reparti.".into()),
    };
    if let Some(b) = &c.blame {
        let who = infos.iter().find(|i| i.file == b.file).map_or(b.file.as_str(), |i| i.name());
        text += &if b.sure { format!(" En cause : {who}.") } else { format!(" Peut-être : {who}.") };
    }
    state_line(ui, level, &format!("{name}, {}", sante::when_text(c.at)), 14.5);
    dim(ui, text);
    if let Kind::Bleu { code, .. } = c.kind {
        let n = sante::explain(code).0;
        ui.label(RichText::new(if n.is_empty() { format!("Code 0x{code:X}") } else { format!("{n} (0x{code:X})") }).color(DIM).size(12.5));
    }
}

fn drive(ui: &mut Ui, d: &Drive) {
    let (l, text) = d.verdict();
    let on = if d.letters.is_empty() { String::new() } else { format!(" ({})", d.letters.join(", ")) };
    state_line(ui, l, &format!("{}{on}", d.name), 15.5);
    ui.add(Label::new(RichText::new(text).color(if l > Level::Bon { color(l) } else { TEXT })).wrap());
    let mut t = vec![d.kind.name().to_string(), bytes(d.size)];
    t.extend(d.temp.map(|x| format!("{x} °C")));
    t.extend(d.wear.map(|w| format!("{} % de vie restante", 100u32.saturating_sub(w))));
    t.extend(d.hours.map(|h| format!("{} en marche", hours(h))));
    t.extend(d.written.map(|w| format!("{} écrits", bytes(w))));
    if d.kind == DriveKind::Hdd && d.read {
        t.push(many(d.replaced as usize, "secteur remplacé", "secteurs remplacés"));
    }
    dim(ui, t.join("   "));
}
