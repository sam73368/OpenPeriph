//! La manette : vue d'ensemble, ce que les jeux voient, et les outils communs à ses pages.

use super::touches::{key_label, Cap};
use super::*;
use crate::config::HotAction;
use crate::conflits::APPS;
use crate::manette::entree::{self, Bouton, Courant};
use crate::manette::gachettes::Effet;
use crate::manette::gyro;
use crate::manette::lien::{courant_texte, Vue};
use crate::manette::touches::{Fait, Lien};
use crate::manette::vibrations::Source;
use crate::manette::virtuel::{self, installer, installer::{Etape, Outil}, Statut};
use crate::manette::{service, Barre, Reglages, Sortie, Souci};

/// Ce que les pages gardent d'une image à l'autre.
#[derive(Default)]
pub struct Pad {
    /// Ajout d'un bouton : ceux tenus depuis le début, et si l'un d'eux l'est encore.
    ajout: Option<(u64, bool)>,
    /// Ligne ouverte.
    pub ouvert: Option<usize>,
    /// Effet de chaque gâchette avant de l'éteindre.
    pub avant: [Option<Effet>; 2],
    /// Plus grande course de chaque stick dans 36 directions.
    pub tour: [Tour; 2],
    pub vus: u64,
    pub exe: String,
    pub jeu: Option<usize>,
}

/// Plus grande course d'un stick dans 36 directions.
pub struct Tour(pub [f32; 36]);
impl Default for Tour {
    fn default() -> Self {
        Self([0.0; 36])
    }
}

/// Les pages de la manette, dans l'ordre du menu.
pub const PAGES: [(Page, &str); 11] = [
    (Page::Pad, "Vue d'ensemble"),
    (Page::PadGame, "Ce que les jeux voient"),
    (Page::Triggers, "Gâchettes"),
    (Page::PadHaptics, "Vibrations"),
    (Page::PadLight, "Barre lumineuse"),
    (Page::PadGyro, "Gyroscope"),
    (Page::PadTouch, "Pavé tactile"),
    (Page::PadKeys, "Boutons"),
    (Page::PadSound, "Haut-parleur et micro"),
    (Page::PadGames, "Réglages par jeu"),
    (Page::PadTest, "Tester la manette"),
];

pub(super) fn is_pad(p: Page) -> bool {
    PAGES.iter().any(|x| x.0 == p)
}

fn page_icon(p: Page) -> &'static str {
    match p {
        Page::PadGame => icons::GAMEPAD_2,
        Page::Triggers => icons::SLIDERS_HORIZONTAL,
        Page::PadHaptics => icons::VIBRATE,
        Page::PadLight => icons::LIGHTBULB,
        Page::PadGyro => icons::ROTATE_3D,
        Page::PadTouch => icons::POINTER,
        Page::PadKeys => icons::GAMEPAD_DIRECTIONAL,
        Page::PadSound => icons::VOLUME_2,
        Page::PadGames => icons::LAYERS,
        _ => icons::JOYSTICK,
    }
}

/// Les réglages montrés : ceux du jeu choisi, ou ceux de tous les jeux.
pub(super) fn cfg(s: &mut State) -> &mut Reglages {
    if let Some(i) = s.pad_portee.as_ref().and_then(|e| s.cfg.pad_jeux.iter().position(|j| j.exe == *e)) {
        if s.cfg.pad_jeux[i].reglages.is_some() {
            return s.cfg.pad_jeux[i].reglages.as_mut().unwrap();
        }
    }
    &mut s.cfg.pad
}

/// Nom du jeu dont on montre les réglages.
fn jeu_choisi(s: &State) -> Option<String> {
    let e = s.pad_portee.as_ref()?;
    s.cfg.pad_jeux.iter().find(|j| j.exe == *e).map(|j| j.nom.clone())
}

pub(super) fn assign(s: &mut State, i: usize, mods: u32, vk: u16) {
    if let Some(l) = cfg(s).liens.get_mut(i) {
        l.fait = Fait::Touche { mods, vk };
    }
}

/// Deux colonnes, ou une seule quand la place manque. `part` : largeur de la première.
pub(super) fn deux(ui: &mut Ui, part: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let w = ui.available_width();
    if w < 720.0 {
        add(ui, 0);
        add(ui, 1);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let gap = 14.0;
        let a = (w - gap) * part;
        for i in 0..2 {
            let w = if i == 0 { a } else { w - gap - a };
            ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.set_width(w);
                add(ui, i);
            });
            if i == 0 {
                ui.add_space(gap);
            }
        }
    });
}

pub(super) fn liste(b: &[Bouton]) -> String {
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
    /// La manette montrée : celle qu'on a choisie, ou la première.
    pub(super) fn pad_vue(&self, s: &State) -> Option<Vue> {
        let pads = || s.devices.iter().filter(|d| d.desc.kind == DeviceKind::Gamepad).map(|d| &d.desc.key);
        let k = pads().find(|k| **k == self.selected).or(pads().next())?;
        service::vue(k)
    }

    /// Toutes les pages de la manette passent ici : le premier changement fait dans un jeu lui
    /// donne ses propres réglages, et redevenir pareil aux autres les lui retire.
    pub(super) fn pad_page(&mut self, ui: &mut Ui, s: &mut State) {
        if s.pad_portee.as_ref().is_some_and(|e| !s.cfg.pad_jeux.iter().any(|j| j.exe == *e)) {
            s.pad_portee = None;
        }
        let jeu = s.pad_portee.clone();
        let common = s.cfg.pad.clone();
        let find = |s: &State| jeu.as_ref().and_then(|e| s.cfg.pad_jeux.iter().position(|j| j.exe == *e));
        if let Some(i) = find(s) {
            s.cfg.pad_jeux[i].reglages.get_or_insert_with(|| common.clone());
        }
        match self.page {
            Page::Pad => self.pad(ui, s),
            Page::PadGame => self.pad_game(ui, s),
            Page::Triggers => self.triggers(ui, s),
            Page::PadHaptics => self.pad_haptics(ui, s),
            Page::PadLight => self.pad_light(ui, s),
            Page::PadGyro => self.pad_gyro(ui, s),
            Page::PadTouch => self.pad_touch(ui, s),
            Page::PadKeys => self.pad_keys(ui, s),
            Page::PadSound => self.pad_sound(ui, s),
            Page::PadGames => self.pad_games(ui, s),
            _ => self.pad_test(ui, s),
        }
        if let Some(i) = find(s) {
            if s.cfg.pad_jeux[i].reglages.as_ref() == Some(&common) {
                s.cfg.pad_jeux[i].reglages = None;
            }
        }
    }

    /// Pour qui valent les réglages de la page.
    pub(super) fn portee(&mut self, ui: &mut Ui, s: &mut State) {
        let mut l: Vec<(String, String, u64)> = s.cfg.pad_jeux.iter().map(|j| (j.exe.clone(), j.nom.clone(), j.vu)).collect();
        l.sort_by_key(|x| std::cmp::Reverse(x.2));
        // En pastille : le jeu ouvert et celui qu'on regarde. Les autres sont dans la liste.
        let show = |e: &str| s.pad_jeu.as_deref() == Some(e) || s.pad_portee.as_deref() == Some(e);
        let (near, far): (Vec<_>, Vec<_>) = l.into_iter().partition(|x| show(&x.0));
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if pill(ui, s.pad_portee.is_none(), "Tous les jeux").clicked() {
                pick = Some(None);
            }
            for (e, n, _) in &near {
                if pill(ui, s.pad_portee.as_deref() == Some(e), n).on_hover_text("Ses propres réglages, dès que tu changes quelque chose ici").clicked() {
                    pick = Some(Some(e.clone()));
                }
            }
            if !far.is_empty() {
                ComboBox::from_id_salt("portée").selected_text("Un jeu précis").width(130.0).height(360.0).show_ui(ui, |ui| {
                    for (e, n, _) in &far {
                        if ui.selectable_label(false, n).clicked() {
                            pick = Some(Some(e.clone()));
                        }
                    }
                });
            }
        });
        if let Some(p) = pick {
            s.pad_portee = p;
        }
        ui.add_space(4.0);
    }

    /// En haut de chaque page : revenir à la vue d'ensemble, et pour qui valent les réglages.
    pub(super) fn sous_page(&mut self, ui: &mut Ui, s: &mut State) {
        ui.horizontal_top(|ui| {
            if icon_button(ui, icons::CHEVRON_LEFT, "Manette").clicked() {
                self.go(Page::Pad);
            }
            ui.add_space(4.0);
            ui.vertical(|ui| self.portee(ui, s));
        });
        if cfg(s).laisser {
            banner(ui, WARN, icons::GAMEPAD_2, |ui| {
                ui.add(Label::new("OpenPeriph laisse la manette au jeu : gâchettes, voyants, boutons et vibrations sont en pause.").wrap());
                if ui.button("Reprendre").clicked() {
                    cfg(s).laisser = false;
                }
            });
            ui.add_space(6.0);
        }
    }

    /// La manette dessinée en direct, dans une hauteur donnée.
    pub(super) fn pad_dessin(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>, h: f32) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let on = [cfg(s).gauche, cfg(s).droite];
        let a = draw::fit(r.shrink(8.0), draw::PAD_ASPECT);
        match v {
            Some(v) => draw::pad_live(ui.painter(), a, v, &on),
            None => {
                let mut p = ui.painter().clone();
                p.multiply_opacity(0.30);
                draw::pad_live(&p, a, &Vue::absente(), &on);
            }
        }
        ui.add_space(4.0);
    }

    /// Une manette est là, mais un autre logiciel la garde : le dire partout, avec le remède.
    pub(super) fn souci_banner(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(k) = s.pad_souci else { return };
        let autre = s.conflicts.iter().filter_map(|i| APPS.get(*i)).find(|a| a.pad()).map(|a| a.name);
        banner(ui, WARN, icons::GAMEPAD_2, |ui| {
            ui.vertical(|ui| {
                let t = match (k, autre) {
                    (Souci::Cachee, Some(n)) => format!("Ta manette est branchée, mais {n} la cache aux autres programmes avec HidHide. OpenPeriph peut demander à HidHide de la voir aussi. Ferme ensuite {n} : deux logiciels ne peuvent pas la commander ensemble."),
                    (Souci::Cachee, None) => "Ta manette est branchée, mais HidHide la cache à OpenPeriph. Un autre logiciel de manette, comme ZerkSense5 ou DS4Windows, l'a réglé ainsi.".into(),
                    (Souci::Prise, Some(n)) => format!("Ta manette est branchée, mais {n} la garde pour lui. Ferme-le pour la régler ici."),
                    (Souci::Prise, None) => "Ta manette est branchée, mais un autre programme la garde pour lui. Ferme les autres logiciels de manette, puis cherche à nouveau.".into(),
                };
                ui.add(Label::new(t).wrap());
                ui.horizontal_wrapped(|ui| {
                    if k == Souci::Cachee {
                        if primary(ui, "Autoriser OpenPeriph").on_hover_text("Windows va demander ton accord, puis OpenPeriph se relance. Rien d'autre ne change dans HidHide.").clicked() {
                            self.later.push(Box::new(|sh| {
                                std::thread::spawn(move || {
                                    let r = crate::platform::allow_pad();
                                    let again = r.is_ok() && encore_cachee();
                                    let mut s = sh.lock();
                                    if let Err(e) = r {
                                        s.note(e);
                                    }
                                    (s.want_rescan, s.pad_relance) = (true, again);
                                });
                            }));
                            self.say("Windows te demande ton accord");
                        }
                    }
                    if icon_button(ui, icons::REFRESH_CW, "Chercher à nouveau").clicked() {
                        s.want_rescan = true;
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    // -------------------------------------------------------- Vue d'ensemble
    fn pad(&mut self, ui: &mut Ui, s: &mut State) {
        let v = self.pad_vue(s);
        deux(ui, 0.56, |ui, i| if i == 0 { self.pad_scene(ui, s, v.as_ref()) } else { self.pad_menu(ui, s) });
        ui.add_space(4.0);
        self.pad_prepare(ui, s, v.as_ref());
        deux(ui, 0.5, |ui, i| {
            card(ui, |ui| if i == 0 { self.pad_mods(ui, s) } else {
                switch(ui, &mut cfg(s).laisser, "Laisser la manette au jeu", "Pour un jeu PC qui gère lui-même la DualSense. OpenPeriph ne touche plus à ses gâchettes, à ses voyants ni à ses boutons.");
                let key = s.devices.iter().find(|d| d.desc.kind == DeviceKind::Gamepad).map(|d| d.desc.clone());
                if let Some(d) = key {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Fiche et photo").clicked() {
                            self.open_device(&d, Some(Page::Info));
                        }
                    });
                }
            });
        });
    }

    fn pad_scene(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>) {
        let w = ui.available_width();
        let top = ui.cursor().min;
        self.pad_dessin(ui, s, v, (w / draw::PAD_ASPECT + 8.0).min(430.0));
        let Some(v) = v else {
            let (t, h) = if s.pad_souci.is_some() {
                ("Manette cachée", "Le message en haut de la page explique comment la montrer à OpenPeriph.")
            } else {
                ("Aucune manette PS5", "Branche-la par câble, ou jumelle-la dans le Bluetooth de Windows : tiens PS et Create ensemble jusqu'à ce que la barre clignote vite.")
            };
            let p = ui.painter();
            let c = pos2(top.x + w / 2.0, top.y + (w / draw::PAD_ASPECT + 8.0).min(430.0) * 0.42);
            p.text(c, Align2::CENTER_CENTER, t, display(24.0), TEXT);
            card(ui, |ui| {
                ui.add(Label::new(h).wrap());
                ui.horizontal_wrapped(|ui| {
                    if icon_button(ui, icons::REFRESH_CW, "Chercher à nouveau").clicked() {
                        s.want_rescan = true;
                    }
                    if ui.button("Bluetooth de Windows").clicked() {
                        if let Err(e) = crate::platform::launch("ms-settings:bluetooth") {
                            s.note(e);
                        }
                    }
                });
                dim(ui, "Tu peux déjà tout régler à droite : ce sera prêt quand elle arrivera.");
            });
            return;
        };
        // L'état, en une ligne sous le dessin.
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(44.0, 40.0), Sense::hover());
                batterie_icone(ui, r, v);
                let right = 118.0;
                ui.allocate_ui_with_layout(vec2((ui.available_width() - right).max(120.0), 40.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let t = v.sante.map_or("Connectée".to_string(), |h| format!("{} %, {}", h.batterie, courant_texte(&h)));
                    ui.label(RichText::new(t).font(semi(15.0)));
                    dim(ui, vu_par_les_jeux(s, v));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(if v.cable { "Par câble" } else { "Bluetooth" }).font(semi(14.0)));
                        dim(ui, format!("{} Hz", v.debit)).on_hover_text("Le rythme auquel la manette envoie ses boutons à Windows");
                    });
                });
            });
            if v.sante.is_some_and(|h| h.casque) {
                dim(ui, "Un casque est branché dans la manette.");
            }
            if !v.cable && icon_button(ui, icons::POWER, "Éteindre la manette").on_hover_text("Coupe son Bluetooth. Appuie sur PS pour la rallumer.").clicked() {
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
    }

    /// Chaque réglage et sa valeur du moment ; un clic ouvre sa page.
    fn pad_menu(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            self.portee(ui, s);
            match jeu_choisi(s) {
                Some(n) => {
                    ui.label(RichText::new(n).font(semi(17.0)));
                    dim(ui, "Ce que tu changes ici ne vaut que pour ce jeu. Les réglages marqués d'un point sont les siens.");
                }
                None => {
                    ui.label(RichText::new("Réglages de base").font(semi(17.0)));
                    dim(ui, "Ils valent pour tous les jeux qui n'ont pas les leurs.");
                }
            }
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut go = None;
            for (p, name) in &PAGES[1..] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                let v = valeur(s, *p);
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}, {v}")));
                let hot = resp.hovered() || resp.has_focus();
                let q = ui.painter();
                q.rect_filled(r.expand2(vec2(6.0, 0.0)), 9, Color32::from_white_alpha(if hot { 16 } else { 0 }));
                q.text(pos2(r.left() + 12.0, r.center().y), Align2::CENTER_CENTER, page_icon(*p), icon_font(17.0), if hot { TEXT } else { blend(DIM, TEXT, 0.4) });
                let n = q.text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(14.5), TEXT);
                if s.pad_portee.is_some() && *p != Page::PadGames && change(&cfg(s).clone(), &s.cfg.pad, *p) {
                    q.circle_filled(pos2(n.right() + 9.0, r.center().y), 3.0, accent());
                }
                q.text(pos2(r.right() - 4.0, r.center().y), Align2::CENTER_CENTER, icons::CHEVRON_RIGHT, icon_font(14.0), DIM);
                let g = fitted(q, &v, FontId::proportional(13.5), DIM, (r.right() - 18.0 - n.right() - 20.0).max(20.0));
                q.galley(pos2(r.right() - 18.0 - g.size().x, r.center().y - g.size().y / 2.0), g, DIM);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    go = Some(*p);
                }
            }
            if let Some(p) = go {
                self.go(p);
            }
        });
    }

    /// Ce qu'il faut pour que les jeux croient la manette branchée par câble, et un seul bouton.
    fn pad_prepare(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>) {
        let (usbip, hidhide) = (virtuel::present(Outil::Usbip) == Some(true), virtuel::present(Outil::HidHide) == Some(true));
        let mode = s.cfg.pad.virtuelle != virtuel::Mode::Non;
        let hidden = !s.cfg.pad_cachee.is_empty();
        if mode && usbip && hidden || v.is_some_and(|v| v.cable) && !mode || virtuel::present(Outil::Usbip).is_none() {
            return;
        }
        card(ui, |ui| {
            title(ui, "La DualSense par câble, mais en Bluetooth");
            dim(ui, "Presque tous les jeux PC réservent les gâchettes et les vibrations fines à une manette branchée par câble. OpenPeriph peut leur en montrer une, que ta manette commande sans fil.");
            ui.add_space(4.0);
            for (ok, t) in [
                (usbip, "Le pilote usbip-win2, qui branche la manette virtuelle"),
                (hidhide, "HidHide, qui cache la vraie manette aux jeux pour éviter les doublons"),
                (mode, "La manette virtuelle activée, en mode automatique"),
                (hidden, "La vraie manette cachée aux jeux"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(icon(if ok { icons::CHECK } else { icons::CIRCLE }, 15.0).color(if ok { GOOD } else { DIM }));
                    ui.label(RichText::new(t).color(if ok { TEXT } else { DIM }));
                });
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !(usbip && hidhide) {
                    if primary(ui, "Voir ce qu'il manque").clicked() {
                        self.go(Page::PadGame);
                    }
                    return;
                }
                let r = ui.add_enabled_ui(v.is_some(), |ui| primary(ui, "Tout activer")).inner;
                if r.on_hover_text("Windows va demander ton accord pour HidHide").on_disabled_hover_text("Connecte d'abord ta manette").clicked() {
                    s.cfg.pad.virtuelle = virtuel::Mode::Auto;
                    if let Some(v) = v.filter(|_| !hidden) {
                        self.cacher(v.key.clone(), None);
                    }
                }
            });
        });
    }

    /// Cache la vraie manette aux jeux, ou remontre celle qui porte ce nom.
    fn cacher(&mut self, key: String, montrer: Option<String>) {
        self.later.push(Box::new(move |sh| {
            std::thread::spawn(move || {
                let hide = montrer.is_none();
                let id = montrer.or_else(|| service::trouver(&key).and_then(|m| m.instance.clone()));
                let r = id.ok_or("Windows ne donne pas le nom de la manette".to_string()).and_then(|i| crate::platform::hide_pad(&i, hide).map(|_| i));
                let again = hide && r.is_ok() && encore_cachee();
                let mut s = sh.lock();
                s.pad_relance = again;
                match r {
                    Ok(i) => s.cfg.pad_cachee = if hide { i } else { String::new() },
                    Err(e) => {
                        s.note(e);
                    }
                }
            });
        }));
    }

    fn pad_mods(&mut self, ui: &mut Ui, s: &mut State) {
        title(ui, "Mods de jeux (DSX)");
        switch(ui, &mut s.cfg.dsx, "Écouter les mods faits pour DSX", "Ces mods ajoutent les gâchettes adaptatives à des jeux qui ne les ont pas. Installe le mod, mais pas DSX. Rien ne sort de ton PC.");
        if !s.cfg.dsx {
            return;
        }
        let d = service::dsx();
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
                dim(ui, if d.ouvert { "Prêt. Aucun mod ne s'est encore annoncé." } else { "Prêt dès qu'une manette est là." });
            }
        }
    }

    // ------------------------------------------------ Ce que les jeux voient
    fn pad_game(&mut self, ui: &mut Ui, s: &mut State) {
        self.sous_page(ui, s);
        let v = self.pad_vue(s);
        let mode = cfg(s).virtuelle;
        card(ui, |ui| {
            title(ui, "Ce que les jeux voient");
            dim(ui, "OpenPeriph peut brancher une manette virtuelle que ta manette commande. Les jeux croient alors voir un modèle qu'ils connaissent, branché par câble.");
            ui.add_space(4.0);
            for (m, n, help) in virtuel::Mode::ALL {
                let r = ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    ui.radio(mode == m, RichText::new(n).font(semi(14.5))).clicked()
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
            if mode == virtuel::Mode::Auto {
                dim(ui, "Pour choisir, OpenPeriph demande une fois par mois à pcgamingwiki.com ce que ce jeu sait faire. Seul le nom ou le numéro Steam du jeu est envoyé.");
            }
            if v.as_ref().is_some_and(|v| v.cable) && mode == virtuel::Mode::DualSense {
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
                _ if v.is_none() => (DIM, "Elle se branchera dès que ta manette sera là.".into()),
                Statut::Branchee(m) => (GOOD, format!("{} : branchée. Windows et les jeux la voient.", m.name())),
                Statut::Arret if v.as_ref().is_some_and(|v| v.cable) => (GOOD, "Par câble, les jeux voient déjà la vraie DualSense. Rien à ajouter pour l'instant.".into()),
                Statut::Branchement | Statut::Arret => (DIM, "Branchement…".into()),
                Statut::SansPilote => (WARN, "Le pilote usbip-win2 manque.".into()),
                Statut::Accord => (WARN, "Windows demande ton accord pour brancher la manette virtuelle.".into()),
                Statut::Erreur(e) => (WARN, e),
            };
            title(ui, "Manette virtuelle");
            ui.add(Label::new(RichText::new(t).color(c)).wrap());
            ui.horizontal_wrapped(|ui| match virtuel::statut() {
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
            });
        });
        self.pad_hide(ui, s, v.as_ref());
        card(ui, |ui| {
            title(ui, "Ce que le jeu peut faire");
            let c = cfg(s);
            if mode != virtuel::Mode::Xbox360 {
                switch(ui, &mut c.au_jeu, "Le jeu choisit la lumière et les gâchettes", "Dès qu'il les utilise, il passe avant tes réglages. Ils reviennent quand tu fermes le jeu.");
            }
            let now: Vec<&str> = ["la lumière", "les gâchettes", "les vibrations"].into_iter().zip(v.as_ref().map_or([false; 3], |v| v.au_jeu)).filter(|x| x.1).map(|x| x.0).collect();
            ui.label(RichText::new(if now.is_empty() { "En ce moment, aucun jeu ne commande la manette.".into() } else { format!("En ce moment, le jeu commande {}.", now.join(" et ")) }).color(if now.is_empty() { DIM } else { GOOD }));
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
    fn pad_hide(&mut self, ui: &mut Ui, s: &mut State, v: Option<&Vue>) {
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
            let r = ui.add_enabled_ui(hidden || v.is_some(), |ui| icon_button(ui, if hidden { icons::EYE } else { icons::EYE_OFF }, if hidden { "Remontrer la manette" } else { "Cacher aux jeux" })).inner;
            if r.on_hover_text("Windows va demander ton accord").on_disabled_hover_text("Connecte d'abord ta manette").clicked() {
                let old = Some(s.cfg.pad_cachee.clone()).filter(|_| hidden);
                self.cacher(v.map(|v| v.key.clone()).unwrap_or_default(), old);
            }
        });
    }
}

/// HidHide décide une seule fois pour chaque programme ouvert. S'il ne connaissait pas encore
/// OpenPeriph, la manette reste cachée jusqu'à ce qu'il se relance.
fn encore_cachee() -> bool {
    std::thread::sleep(Duration::from_millis(300));
    crate::platform::pad_souci() == Some(Souci::Cachee)
}

/// Ce que les jeux voient en ce moment, en une phrase.
fn vu_par_les_jeux(s: &State, v: &Vue) -> String {
    match virtuel::statut() {
        Statut::Branchee(virtuel::Mode::DualSense) => "Les jeux voient une DualSense par câble : gâchettes, vibrations fines, haut-parleur et micro.".into(),
        Statut::Branchee(m) => format!("Les jeux voient une {}.", m.name()),
        Statut::Erreur(_) | Statut::Accord => "La manette virtuelle ne s'est pas branchée.".into(),
        _ if v.cable => "Les jeux voient la vraie DualSense, par câble.".into(),
        _ if s.cfg.pad.virtuelle == virtuel::Mode::Non => "Les jeux la voient en Bluetooth : peu d'entre eux gèrent alors ses gâchettes.".into(),
        _ => "Les jeux la voient en Bluetooth.".into(),
    }
}

/// La valeur d'un réglage, pour la vue d'ensemble.
fn valeur(s: &mut State, p: Page) -> String {
    let n = s.cfg.pad_jeux.iter().filter(|j| j.reglages.is_some()).count();
    let total = s.cfg.pad_jeux.len();
    let c = cfg(s);
    let cote = |f: &Effet| f.genre.name().to_lowercase();
    match p {
        Page::PadGame => match (c.virtuelle, virtuel::statut()) {
            (virtuel::Mode::Non, _) => "La vraie manette".into(),
            _ if virtuel::present(Outil::Usbip) == Some(false) => "Pilote à installer".into(),
            (virtuel::Mode::Auto, Statut::Branchee(m)) => format!("Automatique, {}", m.name()),
            (m, _) => m.name().into(),
        },
        Page::Triggers => format!("L2 {}, R2 {}", cote(&c.gauche), cote(&c.droite)),
        Page::PadHaptics => format!("{} %, {}", c.force, match c.son.source {
            Source::Non => "sans le son",
            Source::Jeu | Source::Toujours => "avec le son du jeu",
            Source::Tout => "avec le son du PC",
        }),
        Page::PadLight => Barre::ALL.iter().find(|b| b.0 == c.barre).map_or("", |b| b.1).into(),
        Page::PadGyro => match c.visee.mode {
            gyro::Mode::Non => "Non".into(),
            m => format!("{}, {}", if m == gyro::Mode::Souris { "Souris" } else { "Stick droit" }, match c.visee.quand {
                gyro::Quand::Toujours => "toujours".into(),
                _ => c.visee.bouton.name().to_string(),
            }),
        },
        Page::PadTouch => if c.pave.souris { "Bouge la souris" } else { "Pour le jeu" }.into(),
        Page::PadKeys => if c.liens.is_empty() { "Aucun changé".into() } else { many(c.liens.len(), "changé", "changés") },
        Page::PadSound => match c.audio.sortie {
            Sortie::Auto => "Sortie automatique",
            Sortie::HautParleur => "Haut-parleur",
            Sortie::Casque => "Casque",
        }.into(),
        Page::PadGames => match (n, total) {
            (0, 0) => "Aucun jeu encore".into(),
            (0, t) => many(t, "jeu", "jeux"),
            (n, t) => format!("{n} sur {t}"),
        },
        _ => "Boutons, sticks, mouvement".into(),
    }
}

/// Ce jeu a-t-il changé ce que règle cette page ?
fn change(a: &Reglages, b: &Reglages, p: Page) -> bool {
    match p {
        Page::PadGame => (a.virtuelle, a.au_jeu) != (b.virtuelle, b.au_jeu),
        Page::Triggers => (a.gauche, a.droite, a.adoucir, a.recul) != (b.gauche, b.droite, b.adoucir, b.recul),
        Page::PadHaptics => (a.force, a.style, a.son) != (b.force, b.style, b.son),
        Page::PadLight => (a.barre, a.couleur, a.allure, a.joueurs, a.voyant) != (b.barre, b.couleur, b.allure, b.joueurs, b.voyant),
        Page::PadGyro => a.visee != b.visee,
        Page::PadTouch => a.pave != b.pave,
        Page::PadKeys => a.liens != b.liens,
        Page::PadSound => a.audio != b.audio,
        _ => false,
    }
}

impl App {
    /// Boutons qui font autre chose.
    pub(super) fn links(&mut self, ui: &mut Ui, s: &mut State, held: u64) {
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

pub(super) fn choisir(ui: &mut Ui, id: &str, b: &mut Bouton, edge: bool) {
    ComboBox::from_id_salt(id).selected_text(b.name()).width(180.0).show_ui(ui, |ui| {
        for (x, n) in entree::TOUS.iter().filter(|x| edge || !x.0.edge()) {
            ui.selectable_value(b, *x, *n);
        }
    });
}

/// Un nom, puis ses choix en dessous.
pub(super) fn ligne(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    ui.label(name);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        add(ui);
    });
    ui.add_space(4.0);
}

pub(super) fn reglette(ui: &mut Ui, name: &str, s: Slider<'_>) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(140.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(140.0);
            dim(ui, name);
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 80.0).max(60.0);
        ui.add(s);
    });
}

pub(super) fn jauge(ui: &mut Ui, v: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(160.0), 32.0), Sense::hover());
    let b = Rect::from_center_size(r.center(), vec2(r.width(), 6.0));
    ui.painter().rect_filled(b, 3, RAISED);
    ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * v.clamp(0.0, 1.0), 6.0)), 3, accent());
}

/// Force à chaque cran, et l'enfoncement du moment.
pub(super) fn courbe(ui: &mut Ui, f: &Effet, pull: f32) {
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

    #[test]
    fn chaque_page_de_la_manette_a_sa_valeur() {
        let mut s = State::default();
        for (p, n) in &PAGES[1..] {
            assert!(!valeur(&mut s, *p).is_empty(), "{n}");
        }
        // Un point devant chaque réglage que le jeu a changé, et seulement ceux-là.
        let (a, mut b) = (Reglages::default(), Reglages::default());
        b.barre = Barre::Fixe;
        let on: Vec<_> = PAGES.iter().filter(|p| change(&a, &b, p.0)).map(|p| p.0).collect();
        assert_eq!(on, [Page::PadLight]);
    }
}
