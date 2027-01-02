//! Les pages de réglages de la manette : gâchettes, vibrations, lumière, gyroscope, pavé
//! tactile, boutons, son, jeux et test.

use super::manette::{cfg, choisir, courbe, deux, jauge, ligne, liste, reglette};
use super::*;
use crate::manette::entree::{self, Bouton};
use crate::manette::gachettes::{self, Effet, Genre, PRETS};
use crate::manette::gyro::{Axe, Mode, Quand};
use crate::manette::lien::Vue;
use crate::manette::vibrations::Source;
use crate::manette::{jeux, service, virtuel, Barre, Garde, Joueurs, Recul, Sortie, Style, Voyant};

impl App {
    // ------------------------------------------------------------ Gâchettes
    pub(super) fn triggers(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        deux(ui, 0.5, |ui, side| card(ui, |ui| self.trigger(ui, s, v.as_ref(), side)));
        card(ui, |ui| {
            let c = cfg(s);
            setting(ui, "Adoucir les gâchettes", "Enlève de la force à tous les effets, même ceux d'un jeu ou d'un mod.", |ui| {
                ui.add(Slider::new(&mut c.adoucir, 0..=10).custom_formatter(|v, _| if v == 0.0 { "non".into() } else { format!("-{} %", v * 10.0) }));
            });
            ligne(ui, "Vibrations du jeu dans les gâchettes", |ui| {
                for (r, t) in [(Recul::Non, "Non"), (Recul::Deux, "Les deux"), (Recul::Droite, "Seulement la droite")] {
                    if pill(ui, c.recul == r, t).clicked() {
                        c.recul = r;
                    }
                }
            });
            dim(ui, "Pour les jeux qui font seulement vibrer la manette, quand elle passe par une manette virtuelle.");
        });
        deux(ui, 0.44, |ui, i| card(ui, |ui| if i == 0 { self.capture_jeu(ui, s, v.as_ref()) } else { self.effets(ui, s, v.as_ref()) }));
    }

    fn trigger(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>, side: usize) {
        let mut on = cfg(s).effet(side).genre != Genre::Libre;
        let was = on;
        ui.horizontal(|ui| {
            ui.label(RichText::new(["L2, gâchette gauche", "R2, gâchette droite"][side]).font(semi(16.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| toggle(ui, &mut on, ["Effet sur L2", "Effet sur R2"][side]));
        });
        if on != was {
            let f = cfg(s).effet(side);
            if on {
                *f = self.pad.avant[side].unwrap_or(Effet { genre: Genre::Resistance, ..*f });
            } else {
                self.pad.avant[side] = Some(*f);
                f.genre = Genre::Libre;
                f.brut = None;
            }
        }
        let state = match v {
            Some(v) if v.gachettes_mod[side].is_some() => Some(format!("Un mod la commande : {}", v.gachettes_mod[side].unwrap_or(""))),
            Some(v) if v.au_jeu[1] && cfg(s).au_jeu => Some("Le jeu la commande en ce moment.".into()),
            _ => None,
        };
        match state {
            Some(t) => {
                ui.label(RichText::new(t).color(GOOD));
            }
            None => {
                let t = cfg(s).effet(side).summary();
                dim(ui, if on { t } else { "Aucune résistance, comme une gâchette ordinaire.".into() });
            }
        }
        let pull = v.map_or(0.0, |v| v.etat[4 + side] as f32 / 255.0);
        let other = *cfg(s).effet(1 - side);
        let f = cfg(s).effet(side);
        let before = *f;
        courbe(ui, f, pull);
        ui.horizontal(|ui| {
            dim(ui, "relâchée");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| dim(ui, "à fond"));
        });
        ui.add_space(4.0);
        ui.add_enabled_ui(on, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if f.genre == Genre::Jeu {
                    let _ = pill(ui, true, "Pris à un jeu");
                }
                for (g, n, help) in Genre::ALL.into_iter().skip(1) {
                    if pill(ui, f.genre == g, n).on_hover_text(help).clicked() {
                        (f.genre, f.brut) = (g, None);
                    }
                }
            });
        });
        if !matches!(f.genre, Genre::Libre | Genre::Jeu) {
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
        let now = *f;
        ui.add_space(4.0);
        let (mut copy, mut keep) = (false, false);
        ui.horizontal_wrapped(|ui| {
            let r = ui.add_enabled_ui(v.is_some(), |ui| ui.button("Sentir sur la manette")).inner;
            if r.on_hover_text("Pose l'effet pendant 3 secondes : appuie sur la gâchette").on_disabled_hover_text("Connecte d'abord ta manette").clicked() {
                self.sentir(v, side, &now);
            }
            if now.genre != Genre::Libre {
                keep = icon_button(ui, icons::BOOKMARK, "Garder").on_hover_text("L'ajouter à tes effets").clicked();
            }
            copy = other != now && ui.button(["Copier à droite", "Copier à gauche"][side]).clicked();
        });
        if copy {
            *cfg(s).effet(1 - side) = now;
        }
        if keep {
            self.garder(s, now);
        }
        // Un mod garde la main ; un changement se sent quand même tout de suite.
        if now != before && v.is_some_and(|v| v.gachettes_mod[side].is_some()) {
            self.sentir(v, side, &now);
        }
    }

    fn sentir(&self, v: Option<&Vue>, side: usize, f: &Effet) {
        if let Some(m) = v.and_then(|v| service::trouver(&v.key)) {
            m.essayer(side, f);
        }
    }

    fn garder(&mut self, s: &mut State, f: Effet) {
        if let Some(g) = s.cfg.pad_effets.iter().find(|g| g.effet == f) {
            return self.say(format!("Déjà gardé : {}", g.nom));
        }
        let base = match f.brut {
            Some(b) => { let d = gachettes::describe(&b); format!("{}{} d'un jeu", d[..1].to_uppercase(), &d[1..]) }
            None => f.genre.name().to_string(),
        };
        let mut nom = base.clone();
        let mut i = 2;
        while s.cfg.pad_effets.iter().any(|g| g.nom == nom) {
            nom = format!("{base} {i}");
            i += 1;
        }
        self.say(format!("« {nom} » gardé"));
        s.cfg.pad_effets.push(Garde { nom, effet: f });
    }

    /// Le dernier effet qu'un jeu a envoyé, à reprendre dans ceux qui n'en ont pas.
    fn capture_jeu(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>) {
        title(ui, "Prendre l'effet d'un jeu");
        dim(ui, "Le dernier effet qu'un jeu ou un mod a envoyé. Garde-le pour les jeux qui n'en ont pas.");
        ui.add_space(4.0);
        let mut keep = None;
        for side in 0..2 {
            let f = v.and_then(|v| v.captures[side]).and_then(Effet::capture);
            ui.horizontal(|ui| {
                ui.set_min_height(34.0);
                ui.label(RichText::new(["L2", "R2"][side]).font(semi(14.5)));
                match f {
                    None => {
                        dim(ui, "rien encore");
                    }
                    Some(f) => {
                        ui.label(f.brut.map_or("", |b| gachettes::describe(&b)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, icons::BOOKMARK, "Garder").clicked() {
                                keep = Some(f);
                            }
                        });
                    }
                }
            });
        }
        if let Some(f) = keep {
            self.garder(s, f);
        }
    }

    /// Effets gardés, puis effets prêts : chacun se pose d'un clic sur L2 ou R2.
    fn effets(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>) {
        title(ui, "Tes effets");
        let (mut pose, mut gone) = (None, None);
        let line = |ui: &mut Ui, name: &mut dyn FnMut(&mut Ui), f: &Effet, mine: bool| {
            let mut act = (None, false);
            ui.horizontal(|ui| {
                ui.set_min_height(38.0);
                ui.allocate_ui_with_layout(vec2((ui.available_width() - if mine { 150.0 } else { 108.0 }).max(90.0), 38.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    name(ui);
                    dim(ui, f.summary());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().button_padding.x = 10.0;
                    if mine && icon_button(ui, icons::TRASH_2, "").on_hover_text("Enlever").clicked() {
                        act.1 = true;
                    }
                    for (i, n) in [(1, "R2"), (0, "L2")] {
                        if ui.button(n).on_hover_text("Le mettre sur cette gâchette").clicked() {
                            act.0 = Some(i);
                        }
                    }
                });
            });
            act
        };
        for (i, g) in s.cfg.pad_effets.iter_mut().enumerate() {
            let f = g.effet;
            let (p, d) = line(ui, &mut |ui| {
                ui.add(TextEdit::singleline(&mut g.nom).id_salt(("effet", i)).char_limit(22).frame(Frame::NONE).font(semi(14.5)).desired_width(f32::INFINITY));
            }, &f, true);
            if let Some(side) = p {
                pose = Some((side, f));
            }
            if d {
                gone = Some(i);
            }
        }
        for (n, f) in PRETS {
            if let (Some(side), _) = line(ui, &mut |ui| {
                ui.label(RichText::new(n).font(semi(14.5)));
            }, &f, false) {
                pose = Some((side, f));
            }
        }
        if let Some(i) = gone {
            let g = s.cfg.pad_effets.remove(i);
            self.say_undo(format!("« {} » enlevé", g.nom));
        }
        if let Some((side, f)) = pose {
            *cfg(s).effet(side) = f;
            self.sentir(v, side, &f);
        }
    }

    // ------------------------------------------------------------ Vibrations
    pub(super) fn pad_haptics(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        let now = s.pad_jeu.clone();
        deux(ui, 0.58, |ui, i| {
            if i == 1 {
                let c = &mut cfg(s).son;
                card(ui, |ui| {
                    title(ui, "Régler les vibrations du son");
                    ui.add_enabled_ui(c.source != Source::Non, |ui| {
                        reglette(ui, "Force", Slider::new(&mut c.force, 0..=200).step_by(5.0).suffix(" %"));
                        ui.add_enabled_ui(!c.complet, |ui| reglette(ui, "Sons gardés", Slider::new(&mut c.grave, 30..=250).suffix(" Hz")));
                        reglette(ui, "Ignorer sous", Slider::new(&mut c.seuil, 0..=30).suffix(" %"));
                        ui.add_enabled_ui(!c.complet, |ui| reglette(ui, "Retombée", Slider::new(&mut c.douceur, 20..=400).suffix(" ms")));
                        ui.add_space(4.0);
                        switch(ui, &mut c.complet, "Jouer le son lui-même", "Jusqu'à 1 300 Hz. Bien pour la musique.");
                        ui.add_enabled_ui(!c.complet, |ui| switch(ui, &mut c.chocs, "Seulement les chocs", "Les tirs et les explosions, pas un moteur."));
                        if icon_button(ui, icons::REFRESH_CW, "Valeurs d'origine").clicked() {
                            *c = crate::manette::vibrations::Son { source: c.source, ..Default::default() };
                        }
                    });
                });
                return;
            }
            card(ui, |ui| {
                title(ui, "Vibrations");
                let c = cfg(s);
                reglette(ui, "Force", Slider::new(&mut c.force, 0..=200).step_by(5.0).suffix(" %"));
                dim(ui, "À 100 %, elles sont telles que le jeu les envoie.");
                ligne(ui, "Pour les jeux qui font seulement vibrer la manette", |ui| {
                    for (k, t, h) in [(Style::Fine, "Vibrations fines", "Les deux moteurs sont rejoués par les actionneurs précis de la DualSense"), (Style::Classique, "Vibreurs classiques", "La manette imite elle-même les deux moteurs d'une vieille manette")] {
                        if pill(ui, c.style == k, t).on_hover_text(h).clicked() {
                            c.style = k;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(v.is_some(), |ui| {
                        for (t, h, l) in [("Lourde", 230, 0), ("Légère", 0, 230), ("Les deux", 220, 160)] {
                            if icon_button(ui, icons::VIBRATE, t).on_hover_text("L'essayer sur la manette").clicked() {
                                if let Some(m) = v.as_ref().and_then(|v| service::trouver(&v.key)) {
                                    m.secouer(h, l);
                                }
                            }
                        }
                    });
                    jauge(ui, v.as_ref().map_or(0.0, |v| v.vibre));
                });
            });
            card(ui, |ui| {
                title(ui, "Vibrer avec le son");
                dim(ui, "Les basses et les chocs du jeu passent dans les poignées. Le son n'est jamais enregistré.");
                ui.add_space(4.0);
                let c = &mut cfg(s).son;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (k, t, h) in [
                        (Source::Non, "Non", ""),
                        (Source::Jeu, "Si le jeu n'en a pas", "Se tait dès que le jeu joue ses propres vibrations"),
                        (Source::Toujours, "Toujours dans un jeu", "S'ajoute aux vibrations du jeu"),
                        (Source::Tout, "Tout le son du PC", "Même la musique et les vidéos"),
                    ] {
                        if pill(ui, c.source == k, t).on_hover_text(h).clicked() {
                            c.source = k;
                        }
                    }
                });
                let t = match (c.source, now.is_some(), v.as_ref().is_some_and(|v| v.au_jeu[2])) {
                    (Source::Non, ..) => "",
                    (Source::Jeu, _, true) => "Le jeu joue ses propres vibrations : celles du son se taisent.",
                    (Source::Jeu | Source::Toujours, false, _) => "En attente d'un jeu en plein écran.",
                    _ => "À l'écoute.",
                };
                dim(ui, t);
                if let Some(e) = service::son_erreur().filter(|_| c.source != Source::Non) {
                    ui.add(Label::new(RichText::new(e).color(WARN)).wrap());
                }
            });
            if v.as_ref().is_some_and(|v| v.cable) {
                dim(ui, "Par câble, les vibrations fines passent par la carte son de la manette : elle doit rester activée dans Windows.");
            }
        });
    }

    // -------------------------------------------------------- Barre lumineuse
    pub(super) fn pad_light(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        deux(ui, 0.58, |ui, i| {
            if i == 1 {
                self.pad_dessin(ui, s, v.as_ref(), 230.0);
                let c = cfg(s);
                if c.barre.uses().0 {
                    card(ui, |ui| couleur(ui, &mut c.couleur));
                }
                return;
            }
            card(ui, |ui| {
                title(ui, "Barre lumineuse");
                let c = cfg(s);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (b, t, h) in Barre::ALL {
                        if pill(ui, c.barre == b, t).on_hover_text(h).clicked() {
                            c.barre = b;
                        }
                    }
                });
                dim(ui, Barre::ALL.iter().find(|b| b.0 == c.barre).map_or("", |b| b.2));
                if c.barre.uses().1 {
                    reglette(ui, "Vitesse", Slider::new(&mut c.allure, 1..=10));
                }
                if c.barre == Barre::Bureau {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Changer l'ambiance du bureau").clicked() {
                            self.go(Page::Lights);
                        }
                        let d = s.devices.iter().find(|d| d.desc.kind == DeviceKind::Gamepad).map(|d| d.desc.clone());
                        if let Some(d) = d {
                            if ui.button("Lui composer ses couleurs").clicked() {
                                self.open_device(&d, Some(Page::Colors));
                            }
                        }
                    });
                }
                if v.as_ref().is_some_and(|v| v.au_jeu[0]) && cfg(s).au_jeu {
                    ui.label(RichText::new("Le jeu choisit la couleur en ce moment.").color(GOOD));
                }
                if !s.lights_on {
                    ui.label(RichText::new("Les lumières d'OpenPeriph sont éteintes, celle de la manette aussi.").color(WARN));
                }
            });
            card(ui, |ui| {
                title(ui, "Petits voyants");
                let c = cfg(s);
                ligne(ui, "Voyants de joueur, sous le pavé tactile", |ui| {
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
        });
    }

    // ------------------------------------------------------------- Gyroscope
    pub(super) fn pad_gyro(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        let edge = v.as_ref().is_some_and(|v| v.edge);
        deux(ui, 0.62, |ui, i| {
            if i == 1 {
                card(ui, |ui| {
                    title(ui, "En direct");
                    mouvement(ui, v.as_ref());
                    dim(ui, match &v {
                        None => "Connecte ta manette pour voir ses mouvements.",
                        Some(v) if v.visee => "Visée active en ce moment.",
                        _ => "Visée en pause en ce moment.",
                    });
                });
                return;
            }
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
                    ui.label(RichText::new("Réglé sur le stick droit : il faut une manette virtuelle, dans « Ce que les jeux voient ».").color(WARN));
                }
                ligne(ui, "Quand", |ui| {
                    for (k, t) in [(Quand::Tenu, "Bouton tenu"), (Quand::SaufTenu, "Sauf bouton tenu"), (Quand::Bascule, "Un appui, puis un autre"), (Quand::Toujours, "Toujours")] {
                        if pill(ui, c.quand == k, t).clicked() {
                            c.quand = k;
                        }
                    }
                });
                if c.quand != Quand::Toujours {
                    setting(ui, "Bouton", "", |ui| choisir(ui, "visee", &mut c.bouton, edge));
                }
                ligne(ui, "Geste", |ui| {
                    for (k, t) in [(Axe::Lacet, "Tourner"), (Axe::Roulis, "Pencher"), (Axe::Deux, "Les deux")] {
                        if pill(ui, c.axe == k, t).clicked() {
                            c.axe = k;
                        }
                    }
                });
                reglette(ui, "Vitesse", Slider::new(&mut c.vitesse, 1..=50));
                switch(ui, &mut c.inverse, "Inverser haut et bas", "");
            });
        });
    }

    // ---------------------------------------------------------- Pavé tactile
    pub(super) fn pad_touch(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        deux(ui, 0.58, |ui, i| {
            if i == 1 {
                card(ui, |ui| {
                    title(ui, "En direct");
                    pave(ui, v.as_ref());
                });
                return;
            }
            card(ui, |ui| {
                title(ui, "Pavé tactile en souris");
                let c = &mut cfg(s).pave;
                switch(ui, &mut c.souris, "Bouger la souris avec le pavé", "Un doigt pour pointer, deux doigts pour faire défiler, un clic pour cliquer.");
                ui.add_enabled_ui(c.souris || v.as_ref().is_some_and(|v| v.pave), |ui| {
                    reglette(ui, "Vitesse", Slider::new(&mut c.vitesse, 1..=10));
                    switch(ui, &mut c.tape, "Toucher pour cliquer", "Un toucher bref clique ; à deux doigts, c'est un clic droit.");
                    switch(ui, &mut c.droite, "Clic droit à droite", "Appuyer sur la moitié droite du pavé fait un clic droit.");
                });
                dim(ui, "Un bouton peut l'allumer et l'éteindre : ajoute « Pavé en souris » dans la page Boutons. Le pavé a aussi trois zones et un toucher à deux doigts, utilisables comme des boutons.");
            });
        });
    }

    // --------------------------------------------------------------- Boutons
    pub(super) fn pad_keys(&mut self, ui: &mut Ui, s: &mut State) {
        self.take_capture(s);
        if s.capture && !ui.input(|i| i.focused) {
            self.stop_capture(s);
        }
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        deux(ui, 0.58, |ui, i| {
            if i == 1 {
                self.pad_dessin(ui, s, v.as_ref(), 260.0);
                let held = v.as_ref().map_or(0, |v| entree::lire(&v.etat));
                let l: Vec<Bouton> = entree::TOUS.iter().map(|b| b.0).filter(|b| held & b.mask() != 0).take(5).collect();
                dim(ui, if v.is_none() { "Connecte ta manette pour choisir ses boutons en appuyant dessus.".into() } else if l.is_empty() { "Appuie sur un bouton pour le voir ici.".into() } else { liste(&l) });
                return;
            }
            let held = v.as_ref().map_or(0, |v| entree::lire(&v.etat));
            self.links(ui, s, held);
            let seen = if cfg(s).virtuelle == virtuel::Mode::Non { "Le jeu voit encore le vrai bouton en même temps." } else { "Avec la manette virtuelle, le jeu ne voit plus le vrai bouton, sauf si tu le demandes." };
            dim(ui, format!("Ces touches marchent aussi dans les jeux. {seen} En ligne, certains anti-triche n'aiment pas les touches simulées : vérifie les règles de ton jeu."));
        });
    }

    // ------------------------------------------------- Haut-parleur et micro
    pub(super) fn pad_sound(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        let cable = v.as_ref().is_some_and(|v| v.cable);
        let passe = matches!(virtuel::statut(), virtuel::Statut::Branchee(virtuel::Mode::DualSense));
        banner(ui, if passe || cable { GOOD } else { ACCENT_DOUX }, icons::VOLUME_2, |ui| {
            ui.add(Label::new(if cable {
                "Par câble, le haut-parleur et le micro sont une carte son de Windows : choisis « Wireless Controller » dans la page Son. Les réglages d'ici servent en Bluetooth."
            } else if passe {
                "Le haut-parleur et le micro marchent : Windows les voit comme une carte son, et les jeux aussi."
            } else {
                "En Bluetooth, le haut-parleur et le micro passent par la DualSense virtuelle, dans « Ce que les jeux voient »."
            }).wrap());
        });
        ui.add_space(6.0);
        deux(ui, 0.5, |ui, i| {
            card(ui, |ui| {
                let c = &mut cfg(s).audio;
                if i == 0 {
                    title(ui, "Haut-parleur de la manette");
                    ligne(ui, "Le son sort par", |ui| {
                        for (k, t) in [(Sortie::Auto, "Automatique"), (Sortie::HautParleur, "Le haut-parleur"), (Sortie::Casque, "Le casque branché dessus")] {
                            if pill(ui, c.sortie == k, t).clicked() {
                                c.sortie = k;
                            }
                        }
                    });
                    reglette(ui, "Amplification", Slider::new(&mut c.gain, 0..=7).custom_formatter(|v, _| if v == 0.0 { "non".into() } else { format!("+{v}") }));
                    switch(ui, &mut c.fixe, "Garder le volume", "Ni Windows ni le jeu ne changent plus le volume dans la manette.");
                    let r = ui.add_enabled_ui(v.is_some() && !cable, |ui| icon_button(ui, icons::PLAY, "Jouer trois notes")).inner;
                    if r.on_disabled_hover_text("Seulement en Bluetooth, manette connectée").clicked() {
                        if let Some(m) = v.as_ref().and_then(|v| service::trouver(&v.key)) {
                            m.sonner();
                        }
                    }
                } else {
                    title(ui, "Micro et réserve");
                    ligne(ui, "Micro", |ui| {
                        for (k, t) in [(0, "Automatique"), (1, "Celui de la manette"), (2, "Celui du casque")] {
                            if pill(ui, c.micro == k, t).clicked() {
                                c.micro = k;
                            }
                        }
                    });
                    reglette(ui, "Réserve de son", Slider::new(&mut c.tampon, 16..=128));
                    dim(ui, "Plus haute : moins de coupures si le Bluetooth est encombré, mais un peu plus de retard. 48 convient presque toujours.");
                }
            });
        });
    }

    // -------------------------------------------------------- Réglages par jeu
    pub(super) fn pad_games(&mut self, ui: &mut Ui, s: &mut State) {
        if icon_button(ui, icons::CHEVRON_LEFT, "Manette").clicked() {
            self.go(Page::Pad);
        }
        ui.add_space(4.0);
        card(ui, |ui| {
            title(ui, "Tes jeux et leur manette");
            dim(ui, "Un jeu de Steam, Epic, GOG, Xbox, EA, Ubisoft ou Riot s'ajoute ici à sa première partie en plein écran, manette connectée. Tes réglages changent alors avec lui, et reviennent quand tu le fermes.");
            ui.add_space(6.0);
            let mut l: Vec<usize> = (0..s.cfg.pad_jeux.len()).collect();
            l.sort_by_key(|i| std::cmp::Reverse(s.cfg.pad_jeux[*i].vu));
            let (mut gone, mut edit, mut ask) = (None, None, None);
            for i in l {
                let j = s.cfg.pad_jeux[i].clone();
                let live = s.pad_jeu.as_deref() == Some(&j.exe);
                let open = self.pad.jeu == Some(i);
                let r = open_row(ui, |ui| {
                    ui.set_min_height(44.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(&j.nom).font(semi(15.0)).color(if live { accent() } else { TEXT }));
                        dim(ui, match (&j.fiche, j.reglages.is_some()) {
                            _ if live => "Ouvert en ce moment".into(),
                            (_, true) => "Ses propres réglages".to_string(),
                            (Some(f), _) => f.resume(),
                            _ => "Suit les réglages de tous les jeux".into(),
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(icon(if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, 15.0).color(DIM));
                        if ui.button("Régler").clicked() {
                            edit = Some(j.exe.clone());
                        }
                    });
                });
                if r.clicked() {
                    self.pad.jeu = if open { None } else { Some(i) };
                }
                if !open {
                    continue;
                }
                Frame::new().fill(Color32::from_black_alpha(60)).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match &j.fiche {
                        Some(f) => {
                            dim(ui, f.resume());
                            ui.label(format!("En mode automatique, il verra une {}.", f.conseil().name()));
                            if !f.page.is_empty() {
                                ui.hyperlink_to("Sa page sur PCGamingWiki", format!("https://www.pcgamingwiki.com/wiki/{}", crate::sources::encode(&f.page.replace(' ', "_"))));
                            }
                        }
                        None => {
                            dim(ui, "On ne sait pas encore ce qu'il fait d'une manette PS5.");
                        }
                    }
                    dim(ui, match j.steam { Some(n) => format!("{}, numéro Steam {n}", j.exe), None => j.exe.clone() });
                    ui.horizontal_wrapped(|ui| {
                        if icon_button(ui, icons::SEARCH, "Chercher sur PCGamingWiki").on_hover_text("Envoie seulement le nom ou le numéro Steam du jeu").clicked() {
                            ask = Some(j.clone());
                        }
                        if j.reglages.is_some() && icon_button(ui, icons::REFRESH_CW, "Reprendre les réglages communs").clicked() {
                            s.cfg.pad_jeux[i].reglages = None;
                        }
                        if icon_button(ui, icons::TRASH_2, "Oublier ce jeu").clicked() {
                            gone = Some(i);
                        }
                    });
                });
                ui.add_space(4.0);
            }
            if let Some(i) = gone {
                let j = s.cfg.pad_jeux.remove(i);
                self.pad.jeu = None;
                self.say(format!("« {} » oublié", j.nom));
            }
            if let Some(e) = edit {
                s.pad_portee = Some(e);
                self.go(Page::Pad);
            }
            if let Some(j) = ask {
                self.later.push(Box::new(move |sh| service::chercher(sh, j)));
                self.say("Recherche en cours");
            }
        });
        card(ui, |ui| {
            title(ui, "Ajouter un jeu à la main");
            dim(ui, "Le nom du programme, tel qu'il apparaît dans le Gestionnaire des tâches.");
            ui.horizontal_wrapped(|ui| {
                ui.add(TextEdit::singleline(&mut self.pad.exe).hint_text("jeu.exe").char_limit(80).desired_width(220.0).margin(Margin::symmetric(12, 9)));
                let t = self.pad.exe.trim().to_lowercase();
                let e = if t.is_empty() || t.ends_with(".exe") { t } else { format!("{t}.exe") };
                let free = |s: &State, e: &str| jeux::possible(e) && !e.contains(['\\', '/']) && !s.cfg.pad_jeux.iter().any(|j| j.exe == e);
                let mut add = None;
                if ui.add_enabled_ui(free(s, &e), |ui| icon_button(ui, icons::PLUS, "Ajouter")).inner.clicked() {
                    add = Some(e);
                }
                if let Some(f) = s.foreground.clone().filter(|f| free(s, f)) {
                    if ui.button(format!("Ajouter {f}")).on_hover_text("Le dernier programme que tu as utilisé").clicked() {
                        add = Some(f);
                    }
                }
                if let Some(e) = add {
                    s.cfg.pad_jeux.push(jeux::Jeu { nom: e.trim_end_matches(".exe").into(), exe: e, vu: crate::sante::now(), ..Default::default() });
                    self.pad.exe.clear();
                }
            });
        });
    }

    // ------------------------------------------------------------------ Test
    pub(super) fn pad_test(&mut self, ui: &mut Ui, s: &mut State) {
        if icon_button(ui, icons::CHEVRON_LEFT, "Manette").clicked() {
            self.go(Page::Pad);
        }
        ui.add_space(4.0);
        let Some(v) = self.pad_vue(s) else {
            empty(ui, icons::JOYSTICK, "Aucune manette à tester", "Connecte ta manette PS5, par câble ou en Bluetooth.");
            return;
        };
        let held = entree::lire(&v.etat);
        self.pad.vus |= held;
        for (i, t) in self.pad.tour.iter_mut().enumerate() {
            let (x, y) = (v.etat[i * 2] as f32 / 127.5 - 1.0, v.etat[i * 2 + 1] as f32 / 127.5 - 1.0);
            let k = ((y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0) * 36.0) as usize % 36;
            t.0[k] = t.0[k].max(x.hypot(y));
        }
        deux(ui, 0.56, |ui, i| {
            if i == 0 {
                self.pad_dessin(ui, s, Some(&v), 360.0);
                card(ui, |ui| {
                    title(ui, "Boutons");
                    dim(ui, "Chaque bouton s'allume pendant l'appui, et reste coché ensuite.");
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (b, n) in entree::TOUS.iter().filter(|b| (v.edge || !b.0.edge()) && !stick_ou_pave(b.0)) {
                            puce(ui, n, held & b.mask() != 0, self.pad.vus & b.mask() != 0);
                        }
                    });
                    ui.add_space(4.0);
                    if icon_button(ui, icons::REFRESH_CW, "Recommencer le test").clicked() {
                        (self.pad.vus, self.pad.tour) = (0, Default::default());
                    }
                });
                return;
            }
            card(ui, |ui| {
                title(ui, "Sticks");
                let w = (ui.available_width() - 14.0) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    for i in 0..2 {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            stick(ui, ["Gauche", "Droit"][i], [v.etat[i * 2], v.etat[i * 2 + 1]], &self.pad.tour[i].0);
                        });
                    }
                });
                dim(ui, "Lâche les sticks : le point doit rester au centre. Fais-les tourner au bord : le tracé doit être rond.");
            });
            card(ui, |ui| {
                title(ui, "Gâchettes, mouvement et pavé");
                for i in 0..2 {
                    barre(ui, ["L2", "R2"][i], v.etat[4 + i] as f32 / 255.0, &format!("{}", v.etat[4 + i]));
                }
                mouvement(ui, Some(&v));
                pave(ui, Some(&v));
            });
            card(ui, |ui| {
                title(ui, "Liaison");
                ui.label(format!("{}, {} messages par seconde", if v.cable { "Par câble" } else { "En Bluetooth" }, v.debit));
                dim(ui, "Par câble, environ 250. En Bluetooth, autour de 800 quand elle bouge. Bien moins : la liaison est gênée.");
                ui.horizontal_wrapped(|ui| {
                    for (t, h, l) in [("Vibration lourde", 230, 0), ("Vibration légère", 0, 230)] {
                        if icon_button(ui, icons::VIBRATE, t).clicked() {
                            if let Some(m) = service::trouver(&v.key) {
                                m.secouer(h, l);
                            }
                        }
                    }
                });
            });
        });
    }
}

/// Bandeau d'information, ni bon ni mauvais.
const ACCENT_DOUX: Color32 = Color32::from_rgb(0x6E, 0x8F, 0xD6);

fn stick_ou_pave(b: Bouton) -> bool {
    use Bouton::*;
    matches!(b, StickGHaut | StickGBas | StickGGauche | StickGDroite | StickDHaut | StickDBas | StickDGauche | StickDDroite | PaveGauche | PaveCentre | PaveDroite | PaveClicGauche | PaveClicCentre | PaveClicDroite | DeuxDoigts | DeuxDoigtsClic)
}

/// Grande couleur, pastilles prêtes, sélecteur et trois réglettes.
fn couleur(ui: &mut Ui, c: &mut Rgb) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
    ui.painter().rect_filled(r, 11, c32(*c));
    let clair = c.r as u32 * 3 + c.g as u32 * 6 + c.b as u32 > 1500;
    ui.painter().text(r.right_bottom() - vec2(12.0, 9.0), Align2::RIGHT_BOTTOM, format!("#{}", c.hex()), semi(12.5), if clair { Color32::BLACK } else { Color32::WHITE });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (k, n) in [(0xFFD700, "Jaune"), (0x0040FF, "Bleu"), (0x00E5FF, "Cyan"), (0x00FF66, "Vert"), (0xFF2A2A, "Rouge"), (0xFF00B4, "Rose"), (0x8A2BE2, "Violet"), (0xFFFFFF, "Blanc"), (0x000000, "Éteinte")] {
            let x = Rgb::new((k >> 16) as u8, (k >> 8) as u8, k as u8);
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, *c == x, n));
            ui.painter().circle(r.center(), 13.0, c32(x), Stroke::new(if *c == x { 2.5 } else { 1.0 }, if *c == x || resp.hovered() || resp.has_focus() { TEXT } else { LINE }));
            if resp.on_hover_text(n).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                *c = x;
            }
        }
    });
    ui.add_space(4.0);
    for (n, v) in [("Rouge", &mut c.r), ("Vert", &mut c.g), ("Bleu", &mut c.b)] {
        reglette(ui, n, Slider::new(v, 0..=255));
    }
    ui.horizontal(|ui| color_edit(ui, c, "barre de la manette"));
}

fn puce(ui: &mut Ui, n: &str, on: bool, vu: bool) {
    let g = ui.painter().layout_no_wrap(n.into(), FontId::proportional(13.5), TEXT);
    let (r, _) = ui.allocate_exact_size(g.size() + vec2(20.0, 11.0), Sense::hover());
    let p = ui.painter();
    p.rect(r, 9, if on { accent() } else { Color32::from_black_alpha(60) }, Stroke::new(1.0, if vu { GOOD } else { LINE }), StrokeKind::Inside);
    p.galley_with_override_text_color(r.center() - g.size() / 2.0, g, if on { on_accent() } else if vu { TEXT } else { DIM });
}

fn barre(ui: &mut Ui, n: &str, k: f32, t: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(64.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(64.0);
            dim(ui, n);
        });
        let (r, _) = ui.allocate_exact_size(vec2((ui.available_width() - 58.0).max(40.0), 24.0), Sense::hover());
        let b = Rect::from_center_size(r.center(), vec2(r.width(), 8.0));
        ui.painter().rect_filled(b, 4, RAISED);
        ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * k.clamp(0.0, 1.0), 8.0)), 4, accent());
        ui.label(RichText::new(t).color(DIM));
    });
}

/// Une valeur autour de zéro.
fn autour(ui: &mut Ui, n: &str, k: f32, t: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(64.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(64.0);
            dim(ui, n);
        });
        let (r, _) = ui.allocate_exact_size(vec2((ui.available_width() - 58.0).max(40.0), 24.0), Sense::hover());
        let b = Rect::from_center_size(r.center(), vec2(r.width(), 8.0));
        ui.painter().rect_filled(b, 4, RAISED);
        let x = b.center().x + k.clamp(-1.0, 1.0) * b.width() / 2.0;
        ui.painter().rect_filled(Rect::from_x_y_ranges(x.min(b.center().x)..=x.max(b.center().x), b.y_range()), 3, accent());
        ui.painter().vline(b.center().x, b.expand(3.0).y_range(), Stroke::new(1.0, DIM));
        ui.label(RichText::new(t).color(DIM));
    });
}

/// Vitesse de rotation, en degrés par seconde environ.
fn mouvement(ui: &mut Ui, v: Option<&Vue>) {
    let e = v.map_or(entree::repos(), |v| v.etat);
    let g = |i: usize| i16::from_le_bytes([e[15 + i * 2], e[16 + i * 2]]) as f32 / 16.4;
    for (i, n) in [(0, "Hocher"), (1, "Tourner"), (2, "Pencher")] {
        // Le tremblement au repos ne compte pas.
        let x = if g(i).abs() < 1.5 { 0.0 } else { g(i) };
        autour(ui, n, x / 360.0, &format!("{x:.0}°/s"));
    }
}

/// Le pavé tactile et les doigts posés.
fn pave(ui: &mut Ui, v: Option<&Vue>) {
    let w = ui.available_width().min(420.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.5), Sense::hover());
    let p = ui.painter();
    let clic = v.is_some_and(|v| v.etat[9] & 2 != 0);
    p.rect(r, 14, if clic { accent().gamma_multiply(0.30) } else { Color32::from_black_alpha(70) }, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let mut n = 0;
    for i in 0..2 {
        if let Some((_, x, y)) = v.and_then(|v| entree::doigt(&v.etat, i)) {
            let c = r.min + vec2(x as f32 / entree::TOUCH_W as f32 * r.width(), y as f32 / entree::TOUCH_H as f32 * r.height());
            p.circle_filled(c, 16.0, accent().gamma_multiply(0.35));
            p.circle_filled(c, 8.0, accent());
            n += 1;
        }
    }
    if n == 0 {
        p.text(r.center(), Align2::CENTER_CENTER, "Pose un doigt sur le pavé", FontId::proportional(13.5), DIM);
    }
}

fn stick(ui: &mut Ui, n: &str, e: [u8; 2], tour: &[f32; 36]) {
    ui.label(RichText::new(n).font(semi(14.0)));
    let w = ui.available_width().min(170.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), w), Sense::hover());
    let (p, c, k) = (ui.painter(), r.center(), w / 2.0 - 10.0);
    p.circle(c, k, Color32::from_black_alpha(70), Stroke::new(1.0, LINE));
    p.hline(c.x - k..=c.x + k, c.y, Stroke::new(1.0, Color32::from_white_alpha(12)));
    p.vline(c.x, c.y - k..=c.y + k, Stroke::new(1.0, Color32::from_white_alpha(12)));
    // Le tracé ne relie que les directions déjà visitées.
    let at = |i: usize| {
        let a = (i as f32 + 0.5) / 36.0 * std::f32::consts::TAU;
        c + vec2(a.cos(), a.sin()) * k * tour[i].min(1.15)
    };
    for i in 0..36 {
        let j = (i + 1) % 36;
        if tour[i] > 0.3 && tour[j] > 0.3 {
            p.line_segment([at(i), at(j)], Stroke::new(2.0, accent().gamma_multiply(0.7)));
        }
    }
    let v = e.map(|x| x as f32 / 127.5 - 1.0);
    p.circle_filled(c + vec2(v[0], v[1]) * k, 7.0, accent());
    let d = v[0].hypot(v[1]) * 100.0;
    dim(ui, match d {
        d if d < 2.0 => "centré".to_string(),
        // Près du centre : sans doute lâché, c'est la dérive.
        d if d < 14.0 => format!("décalé de {d:.0} %"),
        d => format!("{:.0} %", d.min(100.0)),
    });
}
