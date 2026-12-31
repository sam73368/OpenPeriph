//! Page Maison (lumières connectées) et carte des pilotes par fichier.

use super::*;
use crate::config::Config;
use crate::drivers::fichier;
use crate::drivers::reseau::{self, NetKind, PORTS};
use crate::platform;

impl App {
    /// Lance un travail réseau hors de l'interface.
    fn net_job(&self, s: &mut State, f: impl FnOnce(&Shared) -> Option<(bool, String)> + Send + 'static) {
        s.net_busy = true;
        s.net_msg = None;
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let m = f(&shared);
            let mut s = shared.lock();
            s.net_busy = false;
            s.net_msg = m;
        });
    }

    pub(super) fn net(&mut self, ui: &mut Ui, s: &mut State) {
        page_header(ui, "Les lumières WLED, Philips Hue et Govee suivent les effets de ton bureau.");
        let mut go = None;
        card(ui, |ui| {
            title(ui, "Ajouter une lumière");
            dim(ui, "OpenPeriph ne cherche rien tout seul. Il parle seulement aux appareils de ton réseau local, sans compte ni serveur extérieur.");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!s.net_busy, |ui| {
                    if primary(ui, "Chercher sur mon réseau").clicked() {
                        s.net_found.clear();
                        self.net_job(s, |sh| {
                            reseau::search(&|c| sh.lock().net_found.push(c));
                            sh.lock().net_found.is_empty().then(|| (false, "Rien trouvé. Essaie avec l'adresse de l'appareil, visible dans son application ou dans ta box.".into()))
                        });
                    }
                    let e = ui.add(TextEdit::singleline(&mut self.new_ip).hint_text("ou son adresse : 192.168.1.20").desired_width(270.0).margin(Margin::symmetric(12, 9)));
                    let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if (ui.button("Vérifier").clicked() || enter) && !self.new_ip.trim().is_empty() {
                        let ip = self.new_ip.trim().to_string();
                        self.net_job(s, move |sh| match reseau::probe(&ip, PORTS) {
                            Ok(c) => {
                                let mut s = sh.lock();
                                s.net_found.retain(|f| f.device_key() != c.device_key());
                                s.net_found.push(c);
                                None
                            }
                            Err(e) => Some((false, e.to_string())),
                        });
                    }
                });
                if s.net_busy {
                    ui.spinner();
                }
            });
            if let Some((good, m)) = &s.net_msg {
                ui.add(Label::new(RichText::new(m).color(if *good { GOOD } else { WARN })).wrap());
            }
            for c in s.net_found.clone() {
                if s.cfg.connected.iter().any(|x| x.device_key() == c.device_key()) {
                    continue;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(icon(icons::LIGHTBULB, 20.0));
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 105.0);
                        ui.label(RichText::new(&c.name).font(semi(15.0)));
                        dim(ui, match c.kind {
                            NetKind::Hue => format!("Pont Philips Hue, {}. Appuie sur son bouton rond, puis sur Associer.", c.ip),
                            NetKind::Wled => format!("WLED, {}, {} lumières", c.ip, c.leds),
                            NetKind::Govee => format!("{}. OpenPeriph change sa couleur entière.", c.ip),
                        });
                    });
                    ui.add_enabled_ui(!s.net_busy, |ui| {
                        if primary(ui, if c.kind == NetKind::Hue { "Associer" } else { "Ajouter" }).clicked() {
                            go = Some(c.clone());
                        }
                    });
                });
            }
        });
        if let Some(c) = go {
            if c.kind == NetKind::Hue {
                self.net_job(s, move |sh| match reseau::hue_pair(&c, PORTS) {
                    Ok(Some(c)) => {
                        let n = c.bulbs.len();
                        let mut s = sh.lock();
                        s.cfg.connected.push(c);
                        s.cfg_rev += 1;
                        s.want_rescan = true;
                        Some((true, format!("Associé : {}", many(n, "ampoule de couleur", "ampoules de couleur"))))
                    }
                    Ok(None) => Some((false, "Le pont attend : appuie sur son bouton rond, puis sur Associer dans les 30 secondes.".into())),
                    Err(e) => Some((false, e.to_string())),
                });
            } else {
                self.say(format!("{} ajouté", c.name));
                s.cfg.connected.push(c);
                s.want_rescan = true;
            }
        }

        if !s.cfg.connected.is_empty() {
            card(ui, |ui| {
                title(ui, "Tes lumières");
                let mut remove = None;
                let (mut changed, errors) = (false, s.devices.iter().filter_map(|d| Some((d.desc.key.clone(), d.error.clone()?))).collect::<Vec<_>>());
                for (i, c) in s.cfg.connected.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        changed |= toggle(ui, &mut c.on, &c.name).changed();
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - 60.0);
                            ui.label(RichText::new(&c.name).font(semi(15.0)));
                            let n = if c.kind == NetKind::Hue { c.bulbs.len() } else { c.leds };
                            dim(ui, format!("{}, {}, {n} lumière{}", c.kind.label(), c.ip, if n > 1 { "s" } else { "" }));
                            if let Some((_, e)) = errors.iter().find(|e| e.0 == c.device_key()) {
                                ui.add(Label::new(RichText::new(e).color(WARN).size(13.0)).wrap());
                            }
                        });
                        if ui.add(Button::new(icon(icons::TRASH_2, 16.0)).frame(false)).on_hover_text("Retirer").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.add_space(2.0);
                }
                if let Some(i) = remove {
                    s.cfg.connected.remove(i);
                    changed = true;
                }
                if changed {
                    s.want_rescan = true;
                }
                dim(ui, "Elles suivent la page Lumières. Quand OpenPeriph se ferme, chaque lumière reprend son état d'avant.");
            });
        }
        card(ui, |ui| {
            title(ui, "Bon à savoir");
            for t in [
                "WLED suit les effets image par image.",
                "Philips Hue accepte environ dix changements par seconde pour toute la maison : préfère un effet lent.",
                "Govee : active d'abord « Contrôle LAN » dans les réglages de la lampe, dans l'application Govee. Tous les modèles ne l'ont pas.",
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(icon(icons::CHECK, 14.0).color(GOOD));
                    ui.add(Label::new(RichText::new(t).color(DIM).size(13.5)).wrap());
                });
            }
        });
    }

    /// Carte de la page Diagnostic.
    pub(super) fn files(&mut self, ui: &mut Ui, s: &mut State) {
        let dir = Config::dir().join("pilotes");
        card(ui, |ui| {
            title(ui, "Pilotes par fichier");
            dim(ui, "Un appareil simple qui manque ? Un petit fichier texte suffit à le décrire. Le garde-fou le limite aux messages du fichier, et l'essai de 6 secondes reste obligatoire.");
            for f in &s.files {
                let (c, t) = match &f.result {
                    Ok(n) => (GOOD, format!("{} : {}", f.name, n.join(", "))),
                    Err(e) => (WARN, format!("{} : {e}", f.name)),
                };
                ui.add(Label::new(RichText::new(t).color(c).size(13.5)).wrap());
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Ouvrir le dossier avec un exemple").clicked() {
                    let example = dir.join("exemple.txt");
                    let r = std::fs::create_dir_all(&dir).and_then(|_| if example.exists() { Ok(()) } else { std::fs::write(&example, fichier::EXAMPLE) });
                    match r {
                        Ok(()) => platform::open_path(&dir),
                        Err(e) => self.say(format!("Dossier impossible à créer : {e}")),
                    }
                }
                if ui.button("Relire les fichiers").clicked() {
                    s.want_rescan = true;
                }
            });
        });
    }
}
