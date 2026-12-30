//! Bandeau des logiciels en conflit : prévenir, confirmer, fermer.

use super::*;
use crate::conflits::{names, start, Closing, APPS};
use crate::platform;

fn is_open(ids: &[usize]) -> &'static str {
    if ids.len() > 1 { "sont ouverts et peuvent" } else { "est ouvert et peut" }
}

impl App {
    pub(super) fn conflict_banner(&mut self, ui: &mut Ui, s: &mut State) {
        let text = |ui: &mut Ui, t: String| ui.add(Label::new(t).wrap());
        match s.closing.clone() {
            Some(Closing::Running(ids)) => {
                banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                    ui.spinner();
                    ui.label(format!("Fermeture de {}…", names(&ids)));
                });
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                ui.add_space(6.0);
                return;
            }
            Some(Closing::Done { closed, left, .. }) if left.is_empty() => {
                self.say(if closed.is_empty() { "Déjà fermé".into() } else { format!("Fermé : {}", names(&closed)) });
                s.closing = None;
            }
            Some(Closing::Done { left, denied, .. }) => {
                let mut act = 0;
                banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                    ui.vertical(|ui| {
                        if denied {
                            text(ui, format!("Windows protège encore {} : il faut l'accord d'un administrateur. Windows va te le demander au nom d'OpenPeriph, « éditeur inconnu ».", names(&left)));
                        } else {
                            text(ui, format!("Toujours ouvert ou relancé tout seul : {}. Quitte-le avec son icône près de l'horloge, ou empêche-le de démarrer avec Windows.", names(&left)));
                        }
                        ui.horizontal(|ui| {
                            if denied && primary(ui, "Continuer").clicked() {
                                act = 1;
                            }
                            if !denied && ui.button("Démarrage de Windows").clicked() {
                                act = 2;
                            }
                            if ui.button("Laisser ouvert").clicked() {
                                act = 3;
                            }
                        });
                    });
                });
                ui.add_space(6.0);
                match act {
                    1 => start(&self.shared, s, left, true),
                    2 => {
                        let _ = platform::launch("ms-settings:startupapps");
                    }
                    3 => {
                        s.closing = None;
                        self.dismissed_conflict = true;
                    }
                    _ => {}
                }
                return;
            }
            Some(Closing::Refused(ids, e)) => {
                let mut ok = false;
                banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                    ui.vertical(|ui| {
                        text(ui, format!("Pas fermé : {} ({e}).", names(&ids)));
                        ok = ui.button("Compris").clicked();
                    });
                });
                ui.add_space(6.0);
                if ok {
                    s.closing = None;
                    self.dismissed_conflict = true;
                }
                return;
            }
            None => {}
        }
        if s.conflicts.is_empty() || !s.cfg.settings.warn_conflicts || self.dismissed_conflict {
            self.to_close = None;
            return;
        }
        let ids = s.conflicts.clone();
        let mut go = None;
        banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
            ui.vertical(|ui| {
                let Some(chosen) = &mut self.to_close else {
                    text(ui, format!("{} {} se battre avec OpenPeriph pour tes appareils.", names(&ids), is_open(&ids)));
                    ui.horizontal(|ui| {
                        if primary(ui, if ids.len() > 1 { "Les fermer…" } else { "Le fermer…" }).clicked() {
                            self.to_close = Some(ids.clone());
                        }
                        if ui.button("Laisser ouvert").clicked() {
                            self.dismissed_conflict = true;
                        }
                    });
                    return;
                };
                chosen.retain(|i| ids.contains(i));
                ui.label(RichText::new("Fermer de force").font(semi(15.0)));
                ui.horizontal_wrapped(|ui| {
                    for i in &ids {
                        let on = chosen.contains(i);
                        if pill(ui, on, APPS[*i].name).clicked() {
                            if on { chosen.retain(|x| x != i) } else { chosen.push(*i) }
                        }
                    }
                });
                text(ui, "Attends si l'un d'eux met un appareil à jour (firmware) : l'interrompre peut l'abîmer. Un réglage non enregistré dans ces logiciels sera perdu.".into());
                if chosen.contains(&0) {
                    text(ui, "Si tu utilises Sonar, le son de SteelSeries GG, il s'arrête aussi : choisis ensuite ton casque dans Son, puis Volumes.".into());
                }
                dim(ui, "Rien n'est désinstallé. Ils reviendront quand tu les rouvriras, ou au prochain démarrage de Windows.");
                let mut done = false;
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(!chosen.is_empty(), |ui| primary(ui, "Fermer de force")).inner.clicked() {
                        go = Some(std::mem::take(chosen));
                        done = true;
                    }
                    done |= ui.button("Annuler").clicked();
                });
                if done {
                    self.to_close = None;
                }
            });
        });
        ui.add_space(6.0);
        if let Some(ids) = go {
            start(&self.shared, s, ids, false);
        }
    }
}
