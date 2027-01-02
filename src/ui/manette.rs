//! Les pages d'une manette : vue en direct, gâchettes et vibrations, boutons et gyroscope.

use super::touches::{key_label, Cap};
use super::*;
use crate::config::HotAction;
use crate::manette::entree::{self, Bouton, Courant};
use crate::manette::gachettes::{Effet, Genre, PRETS};
use crate::manette::gyro::{Axe, Mode, Quand};
use crate::manette::lien::{courant_texte, Vue};
use crate::manette::touches::{Fait, Lien};
use crate::manette::vibrations::Source;
use crate::manette::virtuel::{self, installer, installer::{Etape, Outil}, Statut};
use crate::manette::{service, Barre, Joueurs, Recul, Reglages, Voyant};

/// Ce que la page garde d'une image à l'autre.
#[derive(Default)]
pub struct Pad {
    /// Ajout d'un bouton : ceux tenus depuis le début, et si l'un d'eux l'est encore.
    ajout: Option<(u64, bool)>,
    /// Ligne ouverte.
    pub ouvert: Option<usize>,
}

/// Les réglages en vigueur : ceux du profil s'il a les siens.
fn cfg(s: &mut State) -> &mut Reglages {
    let cur = s.current();
    if s.cfg.profiles[cur].pad.is_some() {
        return s.cfg.profiles[cur].pad.as_mut().unwrap();
    }
    &mut s.cfg.pad
}

pub(super) fn assign(s: &mut State, i: usize, mods: u32, vk: u16) {
    if let Some(l) = cfg(s).liens.get_mut(i) {
        l.fait = Fait::Touche { mods, vk };
    }
}

fn liste(b: &[Bouton]) -> String {
    if b.is_empty() { "Aucun bouton".into() } else { b.iter().map(|b| b.name()).collect::<Vec<_>>().join(" + ") }
}

fn resume(f: &Fait) -> String {
    match f {
        Fait::Touche { vk: 0, .. } => "touche à choisir".into(),
        Fait::Touche { mods, vk } => key_label(*mods, *vk),
        Fait::Souris { bouton } => SOURIS.iter().find(|x| x.0 == *bouton).map_or("clic", |x| x.1).to_lowercase(),
        Fait::Molette { haut: true } => "molette vers le haut".into(),
        Fait::Molette { haut: false } => "molette vers le bas".into(),
        Fait::Commande { action } => HotAction::ALL.iter().find(|x| x.0 == *action).map_or("", |x| x.1).to_lowercase(),
        Fait::PaveSouris => "pavé tactile en souris, oui ou non".into(),
        Fait::Eteindre => "éteindre la manette".into(),
        Fait::Bouton { bouton } => bouton.name().into(),
        Fait::Rien => "rien".into(),
    }
}

const SOURIS: [(u8, &str); 5] = [(1, "Clic gauche"), (2, "Clic droit"), (3, "Clic du milieu"), (4, "Précédent"), (5, "Suivant")];

/// D'un appui, garde les boutons utiles : le clic du pavé compte avec son endroit, un doigt posé non.
fn retenir(m: u64) -> Vec<Bouton> {
    use Bouton::*;
    let clic = [PaveClicGauche, PaveClicCentre, PaveClicDroite, DeuxDoigtsClic].iter().fold(0, |a, b| a | b.mask());
    let sticks = [StickGHaut, StickGBas, StickGGauche, StickGDroite, StickDHaut, StickDBas, StickDGauche, StickDDroite].iter().fold(0, |a, b| a | b.mask());
    let doigts = [PaveGauche, PaveCentre, PaveDroite].iter().fold(0, |a, b| a | b.mask());
    // Un stick penché pendant qu'on appuie ailleurs n'est pas voulu.
    let drop = doigts | if m & clic != 0 { Pave.mask() } else { 0 } | if m & !sticks & !doigts != 0 { sticks } else { 0 };
    entree::TOUS.iter().map(|b| b.0).filter(|b| m & !drop & b.mask() != 0).take(4).collect()
}

fn batterie_icone(ui: &Ui, r: Rect, v: &Vue) {
    let Some(s) = v.sante else { return };
    let c = if s.courant == Courant::Erreur { WARN } else if s.batterie <= 15 && s.courant == Courant::Batterie { BAD } else { GOOD };
    let b = Rect::from_center_size(r.center(), vec2(34.0, 16.0));
    ui.painter().rect_stroke(b, 5, Stroke::new(1.5, DIM), StrokeKind::Inside);
    ui.painter().rect_filled(Rect::from_min_size(pos2(b.right() + 1.5, b.center().y - 3.0), vec2(2.5, 6.0)), 1, DIM);
    let f = b.shrink(3.5);
    ui.painter().rect_filled(Rect::from_min_size(f.min, vec2((f.width() * s.batterie as f32 / 100.0).max(2.0), f.height())), 2, c);
    if s.courant == Courant::Charge {
        ui.painter().text(b.center(), Align2::CENTER_CENTER, icons::ZAP, icon_font(13.0), TEXT);
    }
}

impl App {
    /// Le dessin en direct, et la ligne d'état sous lui.
    fn pad_view(&mut self, ui: &mut Ui, s: &mut State, h: f32) -> Option<Vue> {
        if !s.devices.iter().any(|d| d.desc.kind == DeviceKind::Gamepad) {
            let wait = s.pending.iter().any(|p| p.key.starts_with("054c"));
            let (t, h) = if wait {
                ("Ta manette attend son essai", "Ouvre le Bureau, puis « Appareils à essayer ». L'essai dure 6 secondes et ne change que la lumière.")
            } else {
                ("Aucune manette PlayStation 5", "Branche-la par câble, ou jumelle-la dans le Bluetooth de Windows : tiens PS et Create ensemble jusqu'à ce que la barre clignote vite.")
            };
            empty(ui, icons::GAMEPAD_2, t, h);
            ui.vertical_centered(|ui| {
                if icon_button(ui, icons::REFRESH_CW, "Chercher à nouveau").clicked() {
                    s.want_rescan = true;
                }
            });
            return None;
        }
        let Some(v) = service::vue(&self.selected) else {
            card(ui, |ui| dim(ui, "La manette ne répond pas encore. Appuie sur son bouton PS pour la réveiller."));
            return None;
        };
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        draw::table(ui.painter(), r);
        let on = [cfg(s).gauche, cfg(s).droite];
        draw::pad_live(ui.painter(), draw::fit(r.shrink(10.0), draw::PAD_ASPECT), &v, &on);
        ui.add_space(6.0);
        Some(v)
    }

    /// Ces réglages valent-ils pour tous les profils ou seulement pour celui-ci ?
    fn pad_scope(&mut self, ui: &mut Ui, s: &mut State) {
        let cur = s.current();
        let name = s.cfg.profiles[cur].name.clone();
        let own = s.cfg.profiles[cur].pad.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label("Ces réglages valent pour");
            if pill(ui, !own, "tous les profils").clicked() && own {
                s.cfg.profiles[cur].pad = None;
            }
            if pill(ui, own, format!("« {name} » seulement")).on_hover_text("Ce profil aura ses propres réglages de manette. Associe-le à un jeu dans Profils pour qu'il s'active tout seul.").clicked() && !own {
                s.cfg.profiles[cur].pad = Some(s.cfg.pad.clone());
            }
        });
        if cfg(s).laisser {
            banner(ui, WARN, icons::GAMEPAD_2, |ui| {
                ui.add(Label::new("OpenPeriph laisse la manette au jeu : gâchettes, voyants, boutons et vibrations sont en pause.").wrap());
                if ui.button("Reprendre").clicked() {
                    cfg(s).laisser = false;
                }
            });
        }
        ui.add_space(8.0);
    }

    pub(super) fn pad(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(v) = self.pad_view(ui, s, 380.0) else { return };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if let Some(h) = v.sante {
                let (r, _) = ui.allocate_exact_size(vec2(42.0, 32.0), Sense::hover());
                batterie_icone(ui, r, &v);
                ui.label(RichText::new(format!("{} %", h.batterie)).font(semi(16.0)));
                dim(ui, courant_texte(&h));
            }
            dim(ui, if v.cable { "par câble USB" } else { "en Bluetooth" });
            dim(ui, format!("{} messages par seconde", v.debit)).on_hover_text("Le rythme auquel la manette envoie ses boutons à Windows");
            if v.sante.is_some_and(|h| h.casque) {
                dim(ui, "casque branché dans la manette");
            }
            if !v.cable && icon_button(ui, icons::POWER, "Éteindre").on_hover_text("Coupe le Bluetooth de la manette. Appuie sur PS pour la rallumer.").clicked() {
                let key = v.key.clone();
                self.later.push(Box::new(move |sh| {
                    if let Some(m) = service::trouver(&key) {
                        if let Err(e) = service::eteindre(&m) {
                            sh.lock().note(e);
                        }
                    }
                }));
                self.say("La manette s'éteint");
            }
        });
        ui.add_space(6.0);
        self.pad_scope(ui, s);
        card(ui, |ui| {
            title(ui, "Lumières de la manette");
            dim(ui, "La barre suit les couleurs de ton bureau, avec tous tes autres appareils. Pour lui donner les siennes, ouvre Couleurs.");
            ui.add_space(4.0);
            let c = cfg(s);
            ligne(ui, "Barre lumineuse", |ui| {
                for (b, t) in [(Barre::Bureau, "Comme le bureau"), (Barre::Batterie, "Niveau de batterie")] {
                    if pill(ui, c.barre == b, t).clicked() {
                        c.barre = b;
                    }
                }
            });
            ligne(ui, "Voyants de joueur", |ui| {
                for (b, t) in Joueurs::ALL {
                    if pill(ui, c.joueurs == b, t).clicked() {
                        c.joueurs = b;
                    }
                }
            });
            ligne(ui, "Voyant du micro", |ui| {
                for (b, t) in Voyant::ALL {
                    if pill(ui, c.voyant == b, t).clicked() {
                        c.voyant = b;
                    }
                }
            });
        });
        card(ui, |ui| {
            title(ui, "Mods de jeux (DSX)");
            switch(ui, &mut s.cfg.dsx, "Écouter les mods faits pour DSX", "Ces mods ajoutent les gâchettes adaptatives à des jeux qui ne les ont pas. Installe le mod, mais pas DSX. Rien ne sort de ton PC.");
            let d = service::dsx();
            if s.cfg.dsx {
                match (&d.erreur, d.vu) {
                    (Some(e), _) => {
                        ui.add(Label::new(RichText::new(e).color(WARN)).wrap());
                    }
                    (_, Some(t)) => {
                        ui.horizontal_wrapped(|ui| {
                            let n = t.elapsed().as_secs();
                            ui.label(RichText::new(if n < 10 { "Un mod commande la manette.".to_string() } else { format!("Dernier message d'un mod il y a {n} s.") }).color(GOOD));
                            if ui.button("Reprendre mes réglages").clicked() {
                                service::rendre_mods();
                            }
                        });
                    }
                    _ => {
                        dim(ui, if d.ouvert { "Prêt. Aucun mod ne s'est encore annoncé." } else { "Démarrage…" });
                    }
                }
            }
        });
        card(ui, |ui| {
            switch(ui, &mut cfg(s).laisser, "Laisser la manette au jeu", "Pour un jeu PC qui gère lui-même la DualSense. Seule la couleur continue, si le jeu n'y touche pas.");
        });
    }

    pub(super) fn triggers(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(v) = self.pad_view(ui, s, 250.0) else { return };
        self.pad_scope(ui, s);
        let w = (ui.available_width() - 10.0) / 2.0;
        ui.horizontal_top(|ui| {
            for side in 0..2 {
                ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    card(ui, |ui| self.trigger(ui, s, &v, side));
                });
            }
        });
        card(ui, |ui| {
            let c = cfg(s);
            setting(ui, "Adoucir les gâchettes", "Enlève de la force à tous les effets, même ceux d'un mod.", |ui| {
                ui.add(Slider::new(&mut c.adoucir, 0..=10).custom_formatter(|v, _| if v == 0.0 { "non".into() } else { format!("-{} %", v * 10.0) }));
            });
        });
        card(ui, |ui| {
            title(ui, "Vibrations");
            let c = cfg(s);
            setting(ui, "Force des vibrations", "Pour l'essai, et pour les vibrations tirées du son.", |ui| {
                ui.add(Slider::new(&mut c.force, 0..=200).step_by(5.0).suffix(" %"));
            });
            ui.horizontal(|ui| {
                for (t, h, l) in [("Vibration lourde", 230, 0), ("Vibration légère", 0, 230), ("Les deux", 220, 160)] {
                    if icon_button(ui, icons::ACTIVITY, t).clicked() {
                        if let Some(m) = service::trouver(&v.key) {
                            m.secouer(h, l);
                        }
                    }
                }
                jauge(ui, v.vibre);
            });
        });
        card(ui, |ui| {
            title(ui, "Vibrer avec le son");
            dim(ui, "Les basses et les chocs du jeu passent dans les poignées, même si le jeu ne fait rien vibrer. Le son n'est jamais enregistré.");
            ui.add_space(4.0);
            let c = &mut cfg(s).son;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (k, t) in [(Source::Non, "Non"), (Source::Jeu, "Le jeu en plein écran"), (Source::Tout, "Tout le son du PC")] {
                    if pill(ui, c.source == k, t).clicked() {
                        c.source = k;
                    }
                }
            });
            if c.source == Source::Non {
                return;
            }
            if let Some(e) = service::son_erreur() {
                ui.add(Label::new(RichText::new(e).color(WARN)).wrap());
            }
            setting(ui, "Force", "", |ui| {
                ui.add(Slider::new(&mut c.force, 0..=200).step_by(5.0).suffix(" %"));
            });
            setting(ui, "Ignorer les sons faibles", "Plus haut, seuls les sons forts font vibrer.", |ui| {
                ui.add(Slider::new(&mut c.seuil, 0..=30));
            });
            switch(ui, &mut c.complet, "Jouer le son lui-même", "Les poignées suivent tout le son jusqu'à 1 300 Hz. Bien pour la musique.");
            if !c.complet {
                setting(ui, "Sons gardés", "Plus bas, seulement les grosses basses.", |ui| {
                    ui.add(Slider::new(&mut c.grave, 30..=250).suffix(" Hz"));
                });
                setting(ui, "Retombée", "Courte : sec. Longue : doux.", |ui| {
                    ui.add(Slider::new(&mut c.douceur, 20..=400).suffix(" ms"));
                });
                switch(ui, &mut c.chocs, "Seulement les chocs", "Les tirs et les explosions, pas un moteur ou une musique.");
            }
        });
        if v.cable {
            dim(ui, "Par câble, les vibrations passent par la carte son de la manette : elle doit rester activée dans Windows.");
        }
    }

    fn trigger(&mut self, ui: &mut Ui, s: &mut State, v: &Vue, side: usize) {
        title(ui, ["Gâchette gauche (L2)", "Gâchette droite (R2)"][side]);
        if let Some(d) = v.gachettes_mod[side] {
            ui.label(RichText::new(format!("Un mod la commande : {d}")).color(GOOD));
        } else if v.au_jeu[1] && cfg(s).au_jeu {
            ui.label(RichText::new("Le jeu la commande en ce moment.").color(GOOD));
        }
        let pull = v.etat[4 + side] as f32 / 255.0;
        let other = *cfg(s).effet(1 - side);
        let f = cfg(s).effet(side);
        let before = *f;
        courbe(ui, f, pull);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (g, n, help) in Genre::ALL {
                if pill(ui, f.genre == g, n).on_hover_text(help).clicked() {
                    f.genre = g;
                }
            }
        });
        if f.genre != Genre::Libre {
            let (fin, force_fin, freq) = f.genre.uses();
            let cran = |v: f64, _: std::ops::RangeInclusive<usize>| format!("{} %", v * 10.0);
            reglette(ui, if fin { "Début" } else { "À partir de" }, Slider::new(&mut f.debut, 0..=if fin { 8 } else { 9 }).custom_formatter(cran));
            if fin {
                if f.fin <= f.debut {
                    f.fin = f.debut + 1;
                }
                reglette(ui, "Fin", Slider::new(&mut f.fin, f.debut + 1..=9).custom_formatter(cran));
            }
            reglette(ui, if force_fin && f.genre == Genre::Pente { "Force au début" } else { "Force" }, Slider::new(&mut f.force, 1..=8));
            if force_fin {
                reglette(ui, match f.genre { Genre::Arc => "Force du claquement", Genre::Mitraillette => "Deuxième force", _ => "Force à la fin" }, Slider::new(&mut f.force_fin, 1..=8));
            }
            if freq {
                let max = match f.genre { Genre::Galop => 16, Genre::Mitraillette => 40, _ => 120 };
                f.frequence = f.frequence.clamp(1, max);
                reglette(ui, "Rythme", Slider::new(&mut f.frequence, 1..=max).suffix(" Hz"));
            }
        }
        ui.add_space(4.0);
        let mut copy = false;
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt(("prets", side)).selected_text("Effets prêts").width(130.0).show_ui(ui, |ui| {
                for (n, e) in PRETS {
                    if ui.selectable_label(*f == e, n).on_hover_text(e.summary()).clicked() {
                        *f = e;
                    }
                }
            });
            copy = other != *f && ui.button(["Copier à droite", "Copier à gauche"][side]).clicked();
        });
        let now = *f;
        if copy {
            *cfg(s).effet(1 - side) = now;
        }
        dim(ui, if now.genre == Genre::Libre { "Choisis un effet, puis appuie sur la gâchette pour le sentir.".to_string() } else { format!("{}. Appuie sur la gâchette pour la sentir.", now.summary()) });
        // Un mod garde la main ; un changement se sent quand même tout de suite.
        if now != before && v.gachettes_mod[side].is_some() {
            if let Some(m) = service::trouver(&v.key) {
                m.essayer(side, &now);
            }
        }
    }

    pub(super) fn pad_keys(&mut self, ui: &mut Ui, s: &mut State) {
        self.take_capture(s);
        if s.capture && !ui.input(|i| i.focused) {
            self.stop_capture(s);
        }
        let Some(v) = self.pad_view(ui, s, 250.0) else { return };
        self.pad_scope(ui, s);
        let held = entree::lire(&v.etat);
        self.links(ui, s, held);
        card(ui, |ui| {
            title(ui, "Pavé tactile en souris");
            let c = &mut cfg(s).pave;
            switch(ui, &mut c.souris, "Bouger la souris avec le pavé", "Un doigt pour pointer, deux doigts pour faire défiler, un clic pour cliquer.");
            if c.souris || v.pave {
                setting(ui, "Vitesse du pointeur", "", |ui| {
                    ui.add(Slider::new(&mut c.vitesse, 1..=10));
                });
                switch(ui, &mut c.tape, "Toucher pour cliquer", "Un toucher bref clique ; à deux doigts, c'est un clic droit.");
                switch(ui, &mut c.droite, "Clic droit à droite", "Appuyer sur la moitié droite du pavé fait un clic droit.");
            }
        });
        card(ui, |ui| {
            title(ui, "Viser au gyroscope");
            dim(ui, "Bouge la manette pour viser finement, comme avec une souris. Utile dans les jeux de tir qui acceptent souris et manette ensemble.");
            ui.add_space(4.0);
            let virt = cfg(s).virtuelle != virtuel::Mode::Non;
            let c = &mut cfg(s).visee;
            let mut on = c.mode != Mode::Non;
            switch(ui, &mut on, "Viser en bougeant la manette", if virt { "" } else { "Bouge la souris. Avec une manette virtuelle, le stick droit est aussi possible." });
            c.mode = match (on, c.mode) {
                (false, _) => Mode::Non,
                (true, Mode::Non) => Mode::Souris,
                (_, m) => m,
            };
            if !on {
                return;
            }
            if virt {
                ligne(ui, "Bouge", |ui| {
                    for (k, t) in [(Mode::Souris, "La souris"), (Mode::Stick, "Le stick droit")] {
                        if pill(ui, c.mode == k, t).clicked() {
                            c.mode = k;
                        }
                    }
                });
            } else if c.mode == Mode::Stick {
                ui.label(RichText::new("Réglé sur le stick droit : il faut une manette virtuelle, dans « Dans les jeux ».").color(WARN));
            }
            ligne(ui, "Quand", |ui| {
                for (k, t) in [(Quand::Tenu, "Bouton tenu"), (Quand::SaufTenu, "Sauf bouton tenu"), (Quand::Bascule, "Un appui, puis un autre"), (Quand::Toujours, "Toujours")] {
                    if pill(ui, c.quand == k, t).clicked() {
                        c.quand = k;
                    }
                }
            });
            if c.quand != Quand::Toujours {
                setting(ui, "Bouton", "", |ui| choisir(ui, "visee", &mut c.bouton, v.edge));
            }
            ligne(ui, "Geste", |ui| {
                for (k, t) in [(Axe::Lacet, "Tourner"), (Axe::Roulis, "Pencher"), (Axe::Deux, "Les deux")] {
                    if pill(ui, c.axe == k, t).clicked() {
                        c.axe = k;
                    }
                }
            });
            setting(ui, "Vitesse de la visée", "", |ui| {
                ui.add(Slider::new(&mut c.vitesse, 1..=50));
            });
            switch(ui, &mut c.inverse, "Inverser haut et bas", "");
            dim(ui, if v.visee { "Visée active en ce moment." } else { "Visée en pause en ce moment." });
        });
        let seen = if cfg(s).virtuelle == virtuel::Mode::Non { "Le jeu voit encore le vrai bouton en même temps." } else { "Avec la manette virtuelle, le jeu ne voit plus le vrai bouton, sauf si tu le demandes." };
        dim(ui, format!("Ces touches marchent aussi dans les jeux. {seen} En ligne, certains anti-triche n'aiment pas les touches simulées : vérifie les règles de ton jeu."));
    }

    /// Boutons qui font autre chose.
    fn links(&mut self, ui: &mut Ui, s: &mut State, held: u64) {
        card(ui, |ui| {
            title(ui, "Boutons de la manette");
            if cfg(s).liens.is_empty() && self.pad.ajout.is_none() {
                dim(ui, "Donne une touche du clavier, un clic ou une commande à n'importe quel bouton, ou à plusieurs tenus ensemble.");
            }
            let (mut gone, mut open) = (None, self.pad.ouvert);
            let n = cfg(s).liens.len();
            for i in 0..n {
                let l = cfg(s).liens[i].clone();
                let live = l.mask() != 0 && held & l.mask() == l.mask();
                let r = open_row(ui, |ui| {
                    ui.set_min_height(38.0);
                    ui.label(RichText::new(liste(&l.boutons)).font(semi(14.5)).color(if live { accent() } else { TEXT }));
                    ui.label(icon(icons::ARROW_RIGHT, 14.0).color(DIM));
                    ui.label(resume(&l.fait));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icons::TRASH_2, "").on_hover_text("Enlever").clicked() {
                            gone = Some(i);
                        }
                        ui.label(icon(if open == Some(i) { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, 15.0).color(DIM));
                    });
                });
                if r.clicked() {
                    open = if open == Some(i) { None } else { Some(i) };
                }
                if open == Some(i) {
                    self.link_editor(ui, s, i);
                }
            }
            if let Some(i) = gone {
                cfg(s).liens.remove(i);
                open = None;
            }
            if open != self.pad.ouvert {
                self.stop_capture(s);
            }
            self.pad.ouvert = open;
            ui.add_space(4.0);
            match self.pad.ajout {
                None => {
                    if icon_button(ui, icons::PLUS, "Ajouter un bouton").clicked() {
                        self.pad.ajout = Some((0, held != 0));
                        self.pad.ouvert = None;
                    }
                }
                Some((seen, wait)) => {
                    // Rien ne doit se déclencher pendant qu'on choisit.
                    service::pause();
                    let clean = retenir(held).iter().fold(0, |m, b| m | b.mask());
                    self.pad.ajout = Some(if wait { (0, clean != 0) } else { (seen | clean, false) });
                    ui.horizontal_wrapped(|ui| {
                        let t = if seen == 0 { "Appuie sur un bouton de la manette, ou sur plusieurs ensemble…".to_string() } else { liste(&retenir(seen)) };
                        ui.label(RichText::new(t).color(WARN));
                        if ui.button("Annuler").clicked() {
                            self.pad.ajout = None;
                        }
                    });
                    if seen != 0 && clean == 0 {
                        let c = cfg(s);
                        c.liens.push(Lien { boutons: retenir(seen), fait: Fait::Touche { mods: 0, vk: 0 }, garde: false });
                        self.pad.ouvert = Some(c.liens.len() - 1);
                        self.pad.ajout = None;
                    }
                }
            }
        });
    }

    fn link_editor(&mut self, ui: &mut Ui, s: &mut State, i: usize) {
        let virt = cfg(s).virtuelle != virtuel::Mode::Non;
        let edge = self.selected.starts_with("054c:0df2");
        let kinds: [(&str, Fait); 8] = [
            ("Touche du clavier", Fait::Touche { mods: 0, vk: 0 }),
            ("Souris", Fait::Souris { bouton: 1 }),
            ("Molette", Fait::Molette { haut: true }),
            ("Commande", Fait::Commande { action: HotAction::Lumieres }),
            ("Pavé en souris", Fait::PaveSouris),
            ("Éteindre la manette", Fait::Eteindre),
            ("Autre bouton", Fait::Bouton { bouton: Bouton::Croix }),
            ("Rien", Fait::Rien),
        ];
        let same = |a: &Fait, b: &Fait| std::mem::discriminant(a) == std::mem::discriminant(b);
        Frame::new().fill(Color32::from_black_alpha(60)).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (n, f) in kinds {
                    let on = same(&cfg(s).liens[i].fait, &f);
                    // Seule une manette virtuelle peut changer ce que le jeu reçoit.
                    if matches!(f, Fait::Bouton { .. } | Fait::Rien) && !virt && !on {
                        continue;
                    }
                    if pill(ui, on, n).clicked() && !on {
                        self.stop_capture(s);
                        cfg(s).liens[i].fait = f;
                    }
                }
            });
            ui.add_space(6.0);
            let l = cfg(s).liens[i].clone();
            match l.fait {
                Fait::Touche { mods, mut vk } => {
                    let old = vk;
                    ui.horizontal_wrapped(|ui| {
                        self.key_button(ui, s, Cap::Pad(i), mods, vk);
                        Self::extra_menu(ui, ("manette", i), &mut vk);
                    });
                    if vk != old {
                        cfg(s).liens[i].fait = Fait::Touche { mods: 0, vk };
                    }
                }
                Fait::Souris { bouton } => {
                    ui.horizontal_wrapped(|ui| {
                        for (b, n) in SOURIS {
                            if pill(ui, bouton == b, n).clicked() {
                                cfg(s).liens[i].fait = Fait::Souris { bouton: b };
                            }
                        }
                    });
                }
                Fait::Molette { haut } => {
                    ui.horizontal(|ui| {
                        for (h, n) in [(true, "Vers le haut"), (false, "Vers le bas")] {
                            if pill(ui, haut == h, n).clicked() {
                                cfg(s).liens[i].fait = Fait::Molette { haut: h };
                            }
                        }
                    });
                }
                Fait::Commande { mut action } => {
                    ComboBox::from_id_salt(("commande", i)).selected_text(HotAction::ALL.iter().find(|x| x.0 == action).map_or("", |x| x.1)).width(300.0).show_ui(ui, |ui| {
                        for (a, n) in HotAction::ALL {
                            ui.selectable_value(&mut action, a, n);
                        }
                    });
                    cfg(s).liens[i].fait = Fait::Commande { action };
                }
                Fait::Bouton { mut bouton } => {
                    choisir(ui, &format!("autre{i}"), &mut bouton, edge);
                    cfg(s).liens[i].fait = Fait::Bouton { bouton };
                }
                _ => {}
            }
            match l.fait {
                Fait::Bouton { .. } | Fait::Rien if !virt => {
                    ui.label(RichText::new("En pause : il faut une manette virtuelle, dans « Dans les jeux ».").color(WARN));
                }
                Fait::Bouton { .. } | Fait::Rien => {}
                _ if virt => switch(ui, &mut cfg(s).liens[i].garde, "Le jeu reçoit aussi ce bouton", ""),
                _ => {}
            }
        });
        ui.add_space(4.0);
    }

    /// Ce que les jeux voient à la place de la vraie manette.
    pub(super) fn pad_game(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(v) = self.pad_view(ui, s, 250.0) else { return };
        self.pad_scope(ui, s);
        let mode = cfg(s).virtuelle;
        card(ui, |ui| {
            title(ui, "Ce que les jeux voient");
            dim(ui, "OpenPeriph peut brancher une manette virtuelle que ta manette commande. Les jeux croient alors voir un modèle qu'ils connaissent, branché par câble.");
            ui.add_space(4.0);
            for (m, n, help) in virtuel::Mode::ALL {
                let r = ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    let r = ui.radio(mode == m, RichText::new(n).font(semi(14.5)));
                    r.clicked()
                });
                if r.inner {
                    cfg(s).virtuelle = m;
                }
                ui.horizontal_top(|ui| {
                    ui.add_space(18.0);
                    dim(ui, help);
                });
                ui.add_space(4.0);
            }
            if v.cable && mode == virtuel::Mode::DualSense {
                dim(ui, "Ta manette est déjà branchée par câble : ce mode ne sert alors qu'à changer ses boutons.");
            }
        });
        if mode == virtuel::Mode::Non {
            return;
        }
        if virtuel::present(Outil::Usbip) != Some(true) {
            self.pad_driver(ui);
            return;
        }
        card(ui, |ui| {
            let (c, t) = match virtuel::statut() {
                Statut::Branchee(m) => (GOOD, format!("{} : branchée. Windows et les jeux la voient.", m.name())),
                Statut::Branchement | Statut::Arret => (DIM, "Branchement…".into()),
                Statut::SansPilote => (WARN, "Le pilote usbip-win2 manque.".into()),
                Statut::Accord => (WARN, "Windows demande ton accord pour brancher la manette virtuelle.".into()),
                Statut::Erreur(e) => (WARN, e),
            };
            title(ui, "Manette virtuelle");
            ui.add(Label::new(RichText::new(t).color(c)).wrap());
            ui.horizontal_wrapped(|ui| {
                match virtuel::statut() {
                    Statut::Accord => {
                        if ui.button("Donner l'accord").clicked() {
                            virtuel::reessayer();
                        }
                    }
                    Statut::Erreur(_) => {
                        if ui.button("Réessayer").clicked() {
                            virtuel::reessayer();
                        }
                    }
                    Statut::Branchee(_) => {
                        if ui.button("Vérifier dans Windows").on_hover_text("Ouvre le petit panneau de Windows qui liste et teste les manettes").clicked() {
                            if let Err(e) = crate::platform::launch("joy.cpl") {
                                s.note(e);
                            }
                        }
                    }
                    _ => {}
                }
            });
        });
        self.pad_hide(ui, s, &v);
        card(ui, |ui| {
            title(ui, "Ce que le jeu peut faire");
            let c = cfg(s);
            if mode != virtuel::Mode::Xbox360 {
                switch(ui, &mut c.au_jeu, "Le jeu choisit la lumière et les gâchettes", "Dès qu'il les utilise, il passe avant tes réglages. Ils reviennent quand tu fermes le jeu.");
            }
            let now: Vec<&str> = ["la lumière", "les gâchettes", "les vibrations"].into_iter().zip(v.au_jeu).filter(|x| x.1).map(|x| x.0).collect();
            if !now.is_empty() {
                ui.label(RichText::new(format!("En ce moment, le jeu commande {}.", now.join(" et "))).color(GOOD));
            }
            if mode != virtuel::Mode::DualSense {
                ligne(ui, "Gâchettes qui tremblent avec les vibrations", |ui| {
                    for (r, t) in [(Recul::Non, "Non"), (Recul::Deux, "Les deux"), (Recul::Droite, "Seulement la droite")] {
                        if pill(ui, c.recul == r, t).clicked() {
                            c.recul = r;
                        }
                    }
                });
            }
        });
        dim(ui, "Ferme le jeu avant de changer de modèle. Certains anti-triche refusent les manettes virtuelles en ligne.");
    }

    /// Le pilote n'est pas là : dire ce que c'est, et l'installer si l'utilisateur le veut.
    fn pad_driver(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            title(ui, "Il manque un pilote gratuit");
            if virtuel::present(Outil::Usbip).is_none() {
                dim(ui, "Recherche du pilote…");
                return;
            }
            ui.add(Label::new("La manette virtuelle se branche grâce à usbip-win2, un pilote libre et signé. OpenPeriph ne contient aucun pilote : il télécharge l'installateur officiel sur GitHub, le vérifie, puis l'ouvre.").wrap());
            ui.add_space(4.0);
            for t in [
                "Pendant l'installation, tout l'USB se coupe quelques secondes : clavier, souris et clés comprises. Termine d'abord tes copies de fichiers.",
                "Windows demande ensuite un redémarrage.",
                "Son auteur conseille de créer un point de restauration avant. C'est un pilote : un défaut peut faire planter Windows.",
                "Pour l'enlever : Paramètres de Windows, Applications, USBip.",
            ] {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("•").color(DIM));
                    dim(ui, t);
                });
            }
            ui.add_space(6.0);
            outil(ui, Outil::Usbip);
        });
    }

    /// Cacher la vraie manette aux jeux, avec HidHide.
    fn pad_hide(&mut self, ui: &mut Ui, s: &mut State, v: &Vue) {
        card(ui, |ui| {
            title(ui, "Cacher la vraie manette");
            dim(ui, "Sans ça, un jeu peut voir deux manettes : la vraie et la virtuelle, et chaque bouton compte alors double.");
            ui.add_space(4.0);
            if virtuel::present(Outil::HidHide) != Some(true) {
                dim(ui, "HidHide, un autre pilote libre et signé, s'en charge. Il demande un redémarrage après l'installation.");
                ui.add_space(4.0);
                outil(ui, Outil::HidHide);
                return;
            }
            let hidden = !s.cfg.pad_cachee.is_empty();
            if hidden {
                ui.label(RichText::new("Cachée : seul OpenPeriph la voit.").color(GOOD));
                dim(ui, "Si OpenPeriph est fermé, les jeux ne voient plus aucune manette. Remontre-la avant de le désinstaller.");
            }
            ui.add_space(4.0);
            if icon_button(ui, if hidden { icons::EYE } else { icons::EYE_OFF }, if hidden { "Remontrer la manette" } else { "Cacher aux jeux" }).on_hover_text("Windows va demander ton accord").clicked() {
                let (key, old) = (v.key.clone(), s.cfg.pad_cachee.clone());
                self.later.push(Box::new(move |sh| {
                    let id = if hidden { Some(old) } else { service::trouver(&key).and_then(|m| crate::platform::instance(&m.chemin)) };
                    let r = id.ok_or("Windows ne donne pas le nom de la manette".to_string()).and_then(|i| crate::platform::hide_pad(&i, !hidden).map(|_| i));
                    let mut s = sh.lock();
                    match r {
                        Ok(i) => s.cfg.pad_cachee = if hidden { String::new() } else { i },
                        Err(e) => {
                            s.note(e);
                        }
                    }
                }));
            }
        });
    }
}

/// Bouton d'installation, et où elle en est.
fn outil(ui: &mut Ui, o: Outil) {
    match installer::etape() {
        Etape::Telecharge(x, p) if x == o => {
            ui.add(ProgressBar::new(p).desired_width(280.0).text(format!("Téléchargement de {}…", o.name())));
            return;
        }
        Etape::Ouvert(x) if x == o => {
            ui.label(RichText::new("L'installateur est ouvert. Suis ses étapes, puis redémarre Windows s'il le demande.").color(GOOD));
        }
        Etape::Erreur(x, e) if x == o => {
            ui.add(Label::new(RichText::new(format!("Ça n'a pas marché : {e}")).color(WARN)).wrap());
        }
        _ => {}
    }
    ui.horizontal_wrapped(|ui| {
        if icon_button(ui, icons::DOWNLOAD, &format!("Télécharger et installer {}", o.name())).clicked() {
            installer::lancer(o);
        }
        ui.hyperlink_to("Page officielle", format!("https://github.com/{}", o.depot()));
    });
}

fn choisir(ui: &mut Ui, id: &str, b: &mut Bouton, edge: bool) {
    ComboBox::from_id_salt(id).selected_text(b.name()).width(180.0).show_ui(ui, |ui| {
        for (x, n) in entree::TOUS.iter().filter(|x| edge || !x.0.edge()) {
            ui.selectable_value(b, *x, *n);
        }
    });
}

/// Un nom, puis ses choix en dessous.
fn ligne(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    ui.label(name);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        add(ui);
    });
    ui.add_space(4.0);
}

fn reglette(ui: &mut Ui, name: &str, s: Slider<'_>) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(140.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(140.0);
            dim(ui, name);
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 80.0).max(60.0);
        ui.add(s);
    });
}

fn jauge(ui: &mut Ui, v: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(160.0), 32.0), Sense::hover());
    let b = Rect::from_center_size(r.center(), vec2(r.width(), 6.0));
    ui.painter().rect_filled(b, 3, RAISED);
    ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * v.clamp(0.0, 1.0), 6.0)), 3, accent());
}

/// Force à chaque cran, et l'enfoncement du moment.
fn courbe(ui: &mut Ui, f: &Effet, pull: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 12, Color32::from_black_alpha(70));
    let a = r.shrink2(vec2(12.0, 12.0));
    let c = f.curve();
    let w = a.width() / 10.0;
    for (i, v) in c.iter().enumerate() {
        let x = a.left() + i as f32 * w;
        let h = (a.height() * *v as f32 / 8.0).max(3.0);
        let passed = pull * 10.0 > i as f32 + 0.5;
        let col = if *v == 0 { RAISED } else if passed { accent() } else { accent().gamma_multiply(0.45) };
        p.rect_filled(Rect::from_min_max(pos2(x + 2.0, a.bottom() - h), pos2(x + w - 2.0, a.bottom())), 3, col);
    }
    if pull > 0.01 {
        p.vline(a.left() + pull * a.width(), a.y_range(), Stroke::new(2.0, TEXT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_clic_du_pave_garde_son_endroit() {
        use Bouton::*;
        let m = |l: &[Bouton]| l.iter().fold(0, |a, b| a | b.mask());
        assert_eq!(retenir(m(&[Pave, PaveGauche, PaveClicGauche, Croix])), [Croix, PaveClicGauche]);
        assert_eq!(retenir(m(&[StickGHaut, L1])), [L1]);
        assert_eq!(retenir(m(&[StickGHaut])), [StickGHaut]);
        assert!(retenir(m(&[PaveCentre])).is_empty(), "un doigt posé n'est pas un choix");
        assert_eq!(liste(&[L1, R1]), "L1 + R1");
    }
}
