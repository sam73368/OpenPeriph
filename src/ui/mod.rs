//! L'interface : navigation, pages, et lien avec le moteur.

mod casque;
mod draw;
mod extra;
#[allow(dead_code)]
mod icons;
mod loupe;
mod manette;
mod manette_pages;
mod alertes;
mod appareil;
mod atelier;
#[cfg(all(test, not(windows)))]
mod banc;
mod barre;
mod bureau;
mod carte_usb;
mod catalogue;
mod conflits;
mod maj;
mod menage;
mod outils;
mod pages;
mod pilotes;
mod recherche;
mod reseau;
mod sante;
mod souris;
mod touches;
mod widgets;

use crate::color::Rgb;
use crate::device::DeviceKind;
use crate::media::{Cmd, MediaHandle};
use crate::sante::many;
use crate::state::{Shared, State};
use eframe::egui::{self, *};
use std::time::{Duration, Instant};
use widgets::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Lights,
    Keyboard,
    Oled,
    Mouse,
    Headset,
    /// Manette : vue en direct, gâchettes, boutons.
    Pad,
    Triggers,
    PadKeys,
    /// Ce que les jeux voient : manette virtuelle.
    PadGame,
    PadHaptics,
    PadLight,
    PadGyro,
    PadTouch,
    PadSound,
    /// Réglages de manette de chaque jeu.
    PadGames,
    PadTest,
    Camera,
    Audio,
    Pc,
    Drivers,
    /// Mises à jour des logiciels et programmes au démarrage.
    Software,
    Tests,
    /// Plantages et disques.
    Health,
    Screens,
    Usb,
    Clean,
    Profiles,
    Routines,
    Games,
    Remote,
    Keys,
    /// Couleurs d'un appareil sans page à lui.
    Colors,
    /// Fiche et photo d'un appareil.
    Info,
    Net,
    Alerts,
    Settings,
    /// Modèles pris en charge.
    Catalog,
    Help,
}

const ALL_PAGES: [Page; 39] = [
    Page::PadHaptics, Page::PadLight, Page::PadGyro, Page::PadTouch, Page::PadSound, Page::PadGames, Page::PadTest,
    Page::Pad, Page::Triggers, Page::PadKeys, Page::PadGame,
    Page::Clean, Page::Health, Page::Screens, Page::Usb,
    Page::Software, Page::Tests, Page::Routines, Page::Games, Page::Remote,
    Page::Home, Page::Lights, Page::Keyboard, Page::Oled, Page::Mouse, Page::Headset, Page::Camera, Page::Audio,
    Page::Pc, Page::Drivers, Page::Profiles, Page::Keys, Page::Colors, Page::Info, Page::Net, Page::Alerts, Page::Settings, Page::Catalog, Page::Help,
];

pub struct App {
    pub shared: Shared,
    pub media: MediaHandle,
    pub quit: Box<dyn Fn()>,
    ctx: egui::Context,
    page: Page,
    /// Page de l'image précédente : un changement coupe ce qui n'a plus lieu d'être.
    last_page: Page,
    /// Page Lumières : atelier complet plutôt que la galerie.
    compose: bool,
    search: Option<recherche::Search>,
    /// Section ouverte du menu, et celles qui sont dépliées.
    fold: (usize, [bool; 7]),
    /// Pages visitées, avant et après celle-ci.
    past: Vec<barre::Spot>,
    next: Vec<barre::Spot>,
    here: barre::Spot,
    travelled: bool,
    /// Dernières pages ouvertes, pour la recherche.
    recent: Vec<Page>,
    undo: Vec<recherche::Snap>,
    redo: Vec<recherche::Snap>,
    changed: Instant,
    /// Le dernier changement vient d'« Annuler » : ne pas le retenir comme un geste.
    jumped: bool,
    /// Commandes à lancer une fois l'état libéré.
    todo: Vec<crate::config::HotAction>,
    #[allow(clippy::type_complexity)]
    later: Vec<Box<dyn FnOnce(Shared)>>,
    /// Fenêtre de Windows ouverte à côté, et sauvegarde à confirmer.
    aside: Option<std::sync::mpsc::Receiver<outils::Answer>>,
    /// Le paquet de photos a été cherché.
    pack_read: bool,
    restore: Option<crate::copie::Backup>,
    soft_read: bool,
    screens_read: bool,
    /// Dernière relecture des DPI, écriture des paliers à confirmer, et bouton attendu (appuis déjà entendus).
    looked: Instant,
    /// Ctrl + F : placer le curseur dans le filtre de la page.
    find_here: bool,
    /// Prises USB : la liste plutôt que la carte, et l'appareil choisi sur la carte.
    usb_list: bool,
    usb_pick: Option<String>,
    /// Taille de fenêtre vue, et depuis quand elle ne bouge plus.
    sized: ((f32, f32, bool), Instant),
    levels_ask: bool,
    pad: manette::Pad,
    step_wait: Option<u32>,
    clean_read: bool,
    /// Catégories dont l'interrupteur n'est pas à sa place habituelle.
    junk_flip: Vec<crate::menage::Kind>,
    clean_ask: bool,
    brand_ask: Option<usize>,
    /// Dossiers ouverts dans « Où part la place ».
    place_path: Vec<usize>,
    /// Entrée vidéo à confirmer : écran et numéro.
    input_ask: Option<(String, u8)>,
    soft_off: Vec<String>,
    soft_confirm: bool,
    open_routine: Option<usize>,
    screen_test: Option<usize>,
    mouse_test: Option<outils::MouseTest>,
    games_seen: Option<(Instant, [Option<bool>; 2])>,
    drv_back: Option<crate::pilotes::Back>,
    /// Dernière ambiance inventée, et son nom.
    surprise: Option<(String, crate::effects::Lighting)>,
    /// L'utilisateur a déjà découvert les vagues : l'astuce disparaît.
    waved: bool,
    /// Appareil choisi dans la page Éclairage.
    selected: String,
    /// La page commune (touches, casque) a été ouverte depuis l'appareil.
    hub: bool,
    /// Appareil dont on compose les couleurs à lui seul.
    alone: Option<String>,
    /// Poignée tenue sur une photo.
    held: Option<usize>,
    /// Choix d'une photo en cours.
    picked: Option<(String, std::sync::mpsc::Receiver<Option<std::path::PathBuf>>)>,
    /// Lumière de la pièce, à gauche, au centre et à droite.
    air: [Color32; 3],
    brush: Rgb,
    eraser: bool,
    new_app: String,
    new_ip: String,
    new_effect: String,
    /// Nom du profil avant sa modification.
    old_name: Option<(usize, String)>,
    /// Calque choisi dans la page Éclairage (0 = fond).
    layer: usize,
    open_alert: Option<usize>,
    open_macro: Option<usize>,
    cap: Option<touches::Cap>,
    record_timing: bool,
    confirm_delete: bool,
    toast: Option<(String, Instant)>,
    /// Message qui propose d'annuler, et si son geste est déjà dans l'historique.
    undo_toast: Option<(Instant, bool)>,
    /// Nom d'une ambiance gardée, pendant qu'on la renomme.
    mood_edit: String,
    /// Appareils à essayer dépliés au-dessus du bureau.
    show_pending: bool,
    logo: TextureHandle,
    /// Volume en cours de réglage : ignore les relectures pendant le geste.
    volume_hold: Option<(String, f32, Instant)>,
    #[cfg(windows)]
    pub tray: Option<crate::tray::Tray>,
    dismissed_conflict: bool,
    /// Logiciels cochés dans la confirmation de fermeture.
    to_close: Option<Vec<usize>>,
    /// Essai retenu parce qu'un logiciel commande le même appareil.
    trial_ask: Option<String>,
    /// Couleurs vues pendant l'essai, quand elles étaient mélangées.
    seen: Option<[Option<u8>; 2]>,
    draft: Option<extra::Draft>,
    backups: Option<(Instant, Vec<std::path::PathBuf>)>,
    /// Aide affichée quand une touche reste muette pendant le test.
    mute_help: bool,
    /// Pilotes décochés, licences acceptées, détail ouvert, filtre, confirmation.
    drv_off: Vec<String>,
    drv_license: Vec<String>,
    drv_open: Option<usize>,
    drv_find: String,
    cat_find: String,
    cat_kind: Option<DeviceKind>,
    drv_confirm: bool,
    testing: bool,
    /// Amener le rôle qui vient de s'ouvrir à l'écran.
    reveal: bool,
    /// Image de la webcam et son numéro.
    picture: Option<(u64, TextureHandle)>,
    /// Démarrage caché : la fenêtre se montre une fois malgré nous, puis on la cache.
    #[cfg(windows)]
    pub hide_after: Option<u8>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shared: Shared, media: MediaHandle, quit: Box<dyn Fn()>) -> Self {
        setup(&cc.egui_ctx);
        let png = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/openperiph-64.png")).expect("icône intégrée");
        let img = ColorImage::from_rgba_unmultiplied([png.width as usize, png.height as usize], &png.rgba);
        let page = std::env::var("OPENPERIPH_PAGE").ok().and_then(|p| ALL_PAGES.into_iter().find(|n| format!("{n:?}") == p)).unwrap_or(Page::Home);
        Self {
            shared,
            media,
            quit,
            ctx: cc.egui_ctx.clone(),
            page,
            last_page: page,
            compose: std::env::var_os("OPENPERIPH_COMPOSER").is_some(),
            search: None,
            fold: (usize::MAX, [false; 7]),
            past: vec![],
            next: vec![],
            here: barre::Spot::at(page),
            travelled: false,
            recent: vec![],
            undo: vec![],
            redo: vec![],
            changed: Instant::now() - Duration::from_secs(5),
            jumped: false,
            todo: vec![],
            later: vec![],
            aside: None,
            pack_read: false,
            restore: None,
            soft_read: false,
            screens_read: false,
            clean_read: false,
            looked: Instant::now(),
            find_here: false,
            usb_list: false,
            usb_pick: None,
            sized: ((0.0, 0.0, false), Instant::now()),
            levels_ask: false,
            pad: Default::default(),
            step_wait: None,
            junk_flip: vec![],
            clean_ask: false,
            brand_ask: None,
            place_path: vec![],
            input_ask: None,
            soft_off: vec![],
            soft_confirm: false,
            open_routine: None,
            screen_test: None,
            mouse_test: None,
            games_seen: None,
            drv_back: None,
            surprise: None,
            waved: false,
            selected: String::new(),
            hub: std::env::var_os("OPENPERIPH_APPAREIL").is_some(),
            alone: None,
            held: None,
            picked: None,
            air: [Color32::BLACK; 3],
            brush: Rgb::new(0xFF, 0x3D, 0x7F),
            eraser: false,
            new_app: String::new(),
            new_ip: String::new(),
            new_effect: String::new(),
            old_name: None,
            layer: 0,
            open_alert: None,
            open_macro: None,
            cap: None,
            record_timing: false,
            confirm_delete: false,
            toast: None,
            undo_toast: None,
            mood_edit: String::new(),
            show_pending: false,
            logo: cc.egui_ctx.load_texture("logo", img, TextureOptions::LINEAR),
            volume_hold: None,
            #[cfg(windows)]
            tray: None,
            dismissed_conflict: false,
            to_close: None,
            trial_ask: None,
            seen: None,
            draft: None,
            backups: None,
            mute_help: false,
            drv_off: vec![],
            drv_license: vec![],
            drv_open: None,
            drv_find: String::new(),
            cat_find: std::env::var("OPENPERIPH_CHERCHE").unwrap_or_default(),
            cat_kind: None,
            drv_confirm: false,
            testing: false,
            reveal: false,
            picture: None,
            #[cfg(windows)]
            hide_after: None,
        }
    }

    fn say(&mut self, t: impl Into<String>) {
        self.toast = Some((t.into(), Instant::now()));
    }

    /// Quelque chose vient d'être supprimé : le message permet de le reprendre.
    fn say_undo(&mut self, t: impl Into<String>) {
        let at = Instant::now();
        self.toast = Some((t.into(), at));
        self.undo_toast = Some((at, false));
        // Ce geste compte à part, même juste après un autre.
        self.changed = at - Duration::from_secs(5);
    }

    /// Message du haut, quelques secondes.
    fn show_toast(&mut self, ctx: &egui::Context, s: &mut State) {
        let Some((t, at)) = &self.toast else { return };
        let undo = self.undo_toast.is_some_and(|u| u.0 == *at && u.1);
        let long = if undo { 7.0 } else { 3.0 + t.chars().count() as f32 / 30.0 };
        if at.elapsed().as_secs_f32() > long {
            self.toast = None;
            return;
        }
        let max = (ctx.content_rect().width() - 160.0).min(640.0);
        let mut back = false;
        let area = Area::new(Id::unique("toast")).anchor(Align2::CENTER_TOP, [0.0, 74.0]).order(Order::Tooltip).show(ctx, |ui| {
            Frame::new().fill(RAISED).stroke(Stroke::new(1.0, LINE)).corner_radius(12).inner_margin(Margin::symmetric(18, 11)).show(ui, |ui| {
                let g = ui.painter().layout(t.clone(), FontId::proportional(14.5), TEXT, max);
                ui.horizontal(|ui| {
                    ui.add(Label::new(g).extend());
                    back = undo && ui.add(Button::new(RichText::new("Annuler").font(semi(14.5))).fill(Color32::from_white_alpha(30))).on_hover_cursor(CursorIcon::PointingHand).clicked();
                });
            });
        });
        if back {
            self.step_back(s, true);
        } else if ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| area.response.rect.contains(p))) {
            self.toast = None;
        }
    }

    /// Page haut, Page bas, Début, Fin et flèches, quand aucun champ ne les attend.
    fn scroll_keys(&self, ui: &mut Ui) {
        let ctx = ui.ctx();
        if self.page == Page::Keys || self.search.is_some() || ctx.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ctx) {
            return;
        }
        let view = ui.clip_rect().height();
        let by = ui.input(|i| {
            let on = |k| i.key_pressed(k) && i.modifiers.is_none();
            view * 0.88 * (on(Key::PageUp) as i8 - on(Key::PageDown) as i8) as f32 + 90.0 * (on(Key::ArrowUp) as i8 - on(Key::ArrowDown) as i8) as f32 + 1e5 * (on(Key::Home) as i8 - on(Key::End) as i8) as f32
        });
        if by != 0.0 {
            ui.scroll_with_delta(vec2(0.0, by));
        }
    }

    /// Retient la taille de la fenêtre, une fois le geste fini.
    fn keep_size(&mut self, ctx: &egui::Context, s: &mut State) {
        let Some(now) = ctx.input(|i| {
            let v = i.viewport();
            let r = v.inner_rect?.size().round();
            Some((r.x, r.y, v.maximized?))
        }) else {
            return;
        };
        if now != self.sized.0 {
            self.sized = (now, Instant::now());
            return;
        }
        let old = s.cfg.settings.window;
        // En plein écran, on garde la taille d'avant pour quand elle sera réduite.
        let keep = if now.2 { old.map_or((1200.0, 800.0, true), |o| (o.0, o.1, true)) } else { now };
        if old != Some(keep) && self.sized.1.elapsed() > Duration::from_millis(800) {
            s.cfg.settings.window = Some(keep);
            s.touch();
        }
    }

    /// Un changement de page arrête les relevés et les confirmations en attente.
    fn page_changed(&mut self, s: &mut State) {
        if self.page == self.last_page {
            return;
        }
        // Un filtre laissé là cacherait des appareils à la prochaine visite.
        if self.last_page == Page::Drivers {
            self.drv_find.clear();
        }
        self.last_page = self.page;
        self.commit_name(s);
        self.new_app.clear();
        if let Some(d) = &mut self.draft {
            d.capture = None;
        }
        (self.step_wait, self.levels_ask) = (None, false);
        self.pad = Default::default();
        // Les deux pages du clavier partagent la loupe.
        if !matches!(self.page, Page::Keyboard | Page::Keys) {
            loupe::reset(&self.ctx);
        }
        if self.page != Page::Lights {
            self.alone = None;
        }
        self.media.send(Cmd::WatchAudio(matches!(self.page, Page::Audio | Page::Headset | Page::Routines)));
        self.confirm_delete = false;
        self.stop_capture(s);
        s.tuning = None;
        // Rien de ce qui a été tapé ne survit à la page.
        self.tidy(s);
        s.keys_test = false;
        s.keys_down.clear();
        s.last_key = None;
        s.probe = Default::default();
        self.mute_help = false;
        self.drv_confirm = false;
        self.drv_back = None;
        self.soft_confirm = false;
        self.mouse_test = None;
        self.input_ask = None;
        (self.clean_ask, self.brand_ask) = (false, None);
        s.games_show = false;
    }

    /// Y a-t-il un message à montrer au-dessus du bureau ?
    fn has_banner(&self, s: &State) -> bool {
        use crate::update::Status;
        matches!(s.update, Status::Available(_) | Status::Ready(_)) || s.health.warn.is_some() || s.pad_souci.is_some() || s.closing.is_some() || (!s.conflicts.is_empty() && s.cfg.settings.warn_conflicts && !self.dismissed_conflict)
    }

    fn banners(&mut self, ui: &mut Ui, s: &mut State) {
        self.update_banner(ui, s);
        self.health_banner(ui, s);
        self.conflict_banner(ui, s);
        self.souci_banner(ui, s);
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Pendant un test ou un relevé, les touches ne doivent ni écrire, ni cliquer, ni changer de page.
        if self.testing && cfg!(windows) {
            raw.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)));
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            let hide = self.shared.lock().cfg.settings.close_to_tray;
            #[cfg(windows)]
            let hide = hide && self.tray.is_some();
            #[cfg(not(windows))]
            let hide = hide && false;
            if hide {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.shared.lock().visible = false;
                #[cfg(windows)]
                crate::platform::show_window(false);
            } else {
                (self.quit)();
            }
        }
        #[cfg(windows)]
        if let Some(n) = self.hide_after {
            ctx.request_repaint();
            if n > 0 {
                self.hide_after = Some(n - 1);
            } else {
                self.hide_after = None;
                crate::platform::show_window(false);
                crate::platform::cloak(false);
                self.shared.lock().visible = false;
            }
        }
        #[cfg(windows)]
        if let Some(t) = &mut self.tray {
            t.sync(&self.shared.lock());
        }
    }

    fn ui(&mut self, ui: &mut Ui, _f: &mut eframe::Frame) {
        if self.screen_test.is_some() {
            return self.screen_page(ui);
        }
        let shared = self.shared.clone();
        let mut guard = shared.lock();
        let s = &mut *guard;
        // Fenêtre cachée : on ne demande plus d'image, l'interface dort complètement.
        let shown = crate::platform::window_shown() && !ui.input(|i| i.viewport().minimized.unwrap_or(false));
        s.visible = shown;
        s.keys_watch = shown && self.page == Page::Keys;
        s.keys_test &= s.keys_watch;
        self.testing = s.keys_test || s.capture;
        draw::remember_oled(ui.ctx(), s.oled_frame.as_ref());
        let ctx = ui.ctx().clone();
        if shown {
            self.keep_size(&ctx, s);
        }
        let before = s.cfg.clone();

        self.shortcuts(&ctx, s);
        if std::mem::take(&mut s.pad_relance) {
            self.restart_on("Pad");
        }
        let cur = s.current();
        let look = if s.cfg.settings.live_accent && s.lights_on { crate::ambiances::tint(&s.cfg.profiles[cur].lighting) } else { None };
        follow(&ctx, look);

        draw::load_shots(&ctx, &s.cfg.photos);
        if !std::mem::replace(&mut self.pack_read, true) {
            draw::use_pack(&ctx, crate::modeles::Pack::best());
        }
        draw::turn_gallery(&ctx, s.cfg.settings.photos);
        self.choose_device(s);
        // La pièce glisse doucement vers la lumière des appareils.
        let goal = draw::air(&s.devices);
        let k = 1.0 - (-ui.input(|i| i.stable_dt).min(0.5) * 3.0).exp();
        for (a, g) in self.air.iter_mut().zip(goal) {
            *a = blend(*a, g, k.clamp(0.02, 1.0));
        }
        draw::backdrop(&ctx.layer_painter(LayerId::background()), ctx.content_rect(), &self.air);

        let rail = self.is_rail(&ctx, s);
        let (w, side) = if rail { (barre::RAIL, 10) } else { (barre::WIDE, 12) };
        let glass = Frame::new().fill(Color32::from_black_alpha(96)).inner_margin(Margin::symmetric(side, 0));
        let menu = Panel::left(if rail { "rail" } else { "menu" }).exact_size(w).resizable(false).frame(glass).show_separator_line(false).show(ui, |ui| self.side(ui, s, rail));
        ui.painter().vline(menu.response.rect.right(), menu.response.rect.y_range(), Stroke::new(1.0, Color32::from_white_alpha(14)));
        if self.page == Page::Home {
            CentralPanel::default().frame(Frame::new()).show(ui, |ui| self.home(ui, s, rail));
        } else {
            CentralPanel::default().frame(Frame::new().inner_margin(Margin { left: 26, right: 12, top: 6, bottom: 0 })).show(ui, |ui| {
                // On arrive en haut d'une page ; un retour la retrouve où on l'avait laissée.
                let device = if self.in_device() { self.selected.clone() } else { String::new() };
                let mut area = ScrollArea::vertical().id_salt((self.page as u8, self.compose, device)).auto_shrink([false, false]);
                if self.moved() && !self.travelled {
                    area = area.vertical_scroll_offset(0.0);
                }
                area.show(ui, |ui| {
                    self.scroll_keys(ui);
                    let full = ui.available_width() - 14.0;
                    let w = full.min(1120.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space((full - w) / 2.0);
                        ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.set_width(w);
                            self.banners(ui, s);
                            if self.in_device() { self.device_head(ui, s, rail) } else { self.head(ui, rail) }
                            match self.page {
                                Page::Home => {}
                                Page::Lights if self.compose => self.lights(ui, s),
                                Page::Lights => self.gallery(ui, s),
                                Page::Keyboard => self.keyboard(ui, s),
                                Page::Oled => self.oled(ui, s),
                                Page::Mouse => self.mouse(ui, s),
                                Page::Headset => self.headset(ui, s),
                                Page::Pad | Page::PadGame | Page::Triggers | Page::PadHaptics | Page::PadLight | Page::PadGyro | Page::PadTouch | Page::PadKeys | Page::PadSound | Page::PadGames | Page::PadTest => self.pad_page(ui, s),
                                Page::Camera => self.camera(ui, s),
                                Page::Audio => self.audio(ui, s),
                                Page::Pc => self.pc(ui, s),
                                Page::Drivers => self.drivers(ui, s),
                                Page::Software => self.software(ui, s),
                                Page::Tests => self.tests(ui, s),
                                Page::Health => self.health(ui, s),
                                Page::Screens => self.screens(ui, s),
                                Page::Usb => self.usb(ui, s),
                                Page::Clean => self.clean(ui, s),
                                Page::Routines => self.routines(ui, s),
                                Page::Games => self.games(ui, s),
                                Page::Remote => self.remote(ui, s),
                                Page::Profiles => self.profiles(ui, s),
                                Page::Keys => self.hotkeys(ui, s),
                                Page::Net => self.net(ui, s),
                                Page::Colors => self.colors(ui, s),
                                Page::Info => self.info(ui, s),
                                Page::Alerts => self.alerts(ui, s),
                                Page::Settings => self.settings(ui, s),
                                Page::Catalog => self.catalog(ui, s),
                                Page::Help => self.help(ui, s),
                            }
                            ui.add_space(24.0);
                        });
                    });
                });
            });
        }
        self.search_window(&ctx, s);
        self.choose_device(s);
        self.track();
        self.page_changed(s);

        self.dropped(&ui.ctx().clone(), s);
        self.take_aside(s);
        // La webcam et le micro ne restent jamais ouverts hors de leur page.
        use std::sync::atomic::Ordering::Relaxed;
        if self.page != Page::Camera || !shown {
            self.media.preview.store(false, Relaxed);
            self.picture = None;
        }
        if self.page != Page::Audio || !shown {
            self.media.mic_test.store(false, Relaxed);
        }
        if self.page != Page::Headset || !shown {
            self.media.tour.store(false, Relaxed);
        }
        self.show_toast(&ctx, s);
        if s.cfg != before {
            s.touch();
            self.remember(&before, &s.cfg);
        }
        self.jumped = false;
        if shown {
            let live = matches!(self.page, Page::Home | Page::Lights | Page::Keyboard | Page::Mouse | Page::Headset | Page::Colors | Page::Info | Page::Keys | Page::Tests) || manette::is_pad(self.page) || self.media.preview.load(Relaxed);
            let ms = if live {
                33
            } else if matches!(self.page, Page::Audio | Page::Oled) {
                90
            } else if ui.input(|i| i.focused) {
                // Assez pour que la lumière de la pièce glisse sans à-coups.
                120
            } else {
                400
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
        drop(guard);
        for a in std::mem::take(&mut self.todo) {
            crate::engine::act(&shared, a);
        }
        for f in std::mem::take(&mut self.later) {
            f(shared.clone());
        }
    }
}
