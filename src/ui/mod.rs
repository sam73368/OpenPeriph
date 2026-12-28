//! L'interface : navigation, pages, et lien avec le moteur.

mod casque;
mod draw;
mod extra;
#[allow(dead_code)]
mod icons;
mod alertes;
mod atelier;
mod maj;
mod pages;
mod reseau;
mod touches;
mod widgets;

use crate::color::Rgb;
use crate::device::DeviceKind;
use crate::media::{Cmd, MediaHandle};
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
    Camera,
    Audio,
    Pc,
    Profiles,
    Keys,
    Net,
    Alerts,
    Settings,
    Help,
}

const NAV: &[(Page, &str, &str)] = &[
    (Page::Home, icons::HOUSE, "Accueil"),
    (Page::Lights, icons::LIGHTBULB, "Éclairage"),
    (Page::Keyboard, icons::KEYBOARD, "Clavier"),
    (Page::Oled, icons::MONITOR, "Écran"),
    (Page::Mouse, icons::MOUSE, "Souris"),
    (Page::Headset, icons::HEADPHONES, "Casque"),
    (Page::Net, icons::NETWORK, "Maison"),
    (Page::Camera, icons::CAMERA, "Webcam"),
    (Page::Audio, icons::VOLUME_2, "Audio"),
    (Page::Pc, icons::ACTIVITY, "Mon PC"),
    (Page::Profiles, icons::LAYERS, "Profils"),
    (Page::Alerts, icons::BELL, "Alertes"),
    (Page::Keys, icons::COMMAND, "Touches"),
    (Page::Settings, icons::SETTINGS, "Réglages"),
    (Page::Help, icons::CIRCLE_HELP, "Diagnostic"),
];

pub struct App {
    pub shared: Shared,
    pub media: MediaHandle,
    pub quit: Box<dyn Fn()>,
    ctx: egui::Context,
    page: Page,
    /// Appareil choisi dans la page Éclairage.
    selected: String,
    brush: Rgb,
    eraser: bool,
    new_app: String,
    new_ip: String,
    new_effect: String,
    /// Nom du profil avant sa modification.
    old_name: String,
    /// Calque choisi dans la page Éclairage (0 = fond).
    layer: usize,
    open_alert: Option<usize>,
    open_macro: Option<usize>,
    cap: Option<touches::Cap>,
    record_timing: bool,
    confirm_delete: bool,
    toast: Option<(String, Instant)>,
    logo: TextureHandle,
    /// Volume en cours de réglage : ignore les relectures pendant le geste.
    volume_hold: Option<(String, f32, Instant)>,
    #[cfg(windows)]
    pub tray: Option<crate::tray::Tray>,
    dismissed_conflict: bool,
    draft: Option<extra::Draft>,
    backups: Option<(Instant, Vec<std::path::PathBuf>)>,
    hot_capture: Option<crate::config::HotAction>,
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
        let page = std::env::var("OPENPERIPH_PAGE").ok().and_then(|p| NAV.iter().find(|n| format!("{:?}", n.0) == p)).map_or(Page::Home, |n| n.0);
        Self {
            shared,
            media,
            quit,
            ctx: cc.egui_ctx.clone(),
            page,
            selected: String::new(),
            brush: Rgb::new(0xFF, 0x3D, 0x7F),
            eraser: false,
            new_app: String::new(),
            new_ip: String::new(),
            new_effect: String::new(),
            old_name: String::new(),
            layer: 0,
            open_alert: None,
            open_macro: None,
            cap: None,
            record_timing: false,
            confirm_delete: false,
            toast: None,
            logo: cc.egui_ctx.load_texture("logo", img, TextureOptions::LINEAR),
            volume_hold: None,
            #[cfg(windows)]
            tray: None,
            dismissed_conflict: false,
            draft: None,
            backups: None,
            hot_capture: None,
            picture: None,
            #[cfg(windows)]
            hide_after: None,
        }
    }

    fn say(&mut self, t: impl Into<String>) {
        self.toast = Some((t.into(), Instant::now()));
    }

    fn sidebar(&mut self, ui: &mut Ui, s: &mut State) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.add(Image::new(&self.logo).fit_to_exact_size(Vec2::splat(34.0)));
            ui.label(RichText::new("OpenPeriph").font(semi(21.0)));
        });
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        let before = self.page;
        for (p, i, name) in NAV {
            if matches!(p, Page::Settings) {
                ui.add_space(8.0);
            }
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if ui.ctx().content_rect().height() < 700.0 { 31.0 } else { 36.0 }), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, self.page == *p, *name));
            let on = ui.ctx().animate_bool_responsive(resp.id, self.page == *p);
            let hov = ui.ctx().animate_bool_responsive(resp.id.with("h"), resp.hovered() || resp.has_focus());
            let pt = ui.painter();
            pt.rect_filled(r, 10, blend(SIDE, RAISED, (on + hov * 0.55).min(1.0)));
            let col = blend(DIM, TEXT, on.max(hov * 0.7));
            pt.text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, i, icon_font(18.0), blend(col, blend(ACCENT, TEXT, 0.35), on));
            pt.text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, name, if self.page == *p { semi(14.5) } else { FontId::proportional(14.5) }, col);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.page = *p;
            }
        }
        if self.page != before {
            self.media.send(Cmd::WatchAudio(matches!(self.page, Page::Audio | Page::Headset)));
            self.confirm_delete = false;
            self.hot_capture = None;
            self.stop_capture(s);
        }
        ui.with_layout(egui::Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(4.0);
            Frame::new().fill(CARD).corner_radius(12).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label("Lumières");
                        let t = if !s.lights_on {
                            "Éteintes"
                        } else if s.idle {
                            "En veille"
                        } else {
                            "Allumées"
                        };
                        ui.label(RichText::new(t).color(DIM).size(12.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| toggle(ui, &mut s.lights_on, "Lumières"));
                });
            });
            if s.demo {
                ui.add_space(4.0);
                ui.label(RichText::new("Mode démo").color(WARN).size(12.5));
            }
        });
    }

    fn banners(&mut self, ui: &mut Ui, s: &mut State) {
        self.update_banner(ui, s);
        if !s.conflicts.is_empty() && s.cfg.settings.warn_conflicts && !self.dismissed_conflict {
            let names = s.conflicts.join(", ");
            banner(ui, WARN, icons::TRIANGLE_ALERT, |ui| {
                let w = ui.available_width() - 110.0;
                ui.allocate_ui(vec2(w, 0.0), |ui| {
                    ui.add(Label::new(format!("{names} est ouvert et peut se battre avec OpenPeriph pour les lumières. Ferme-le pour éviter les clignotements.")).wrap())
                });
                if ui.button("Compris").clicked() {
                    self.dismissed_conflict = true;
                }
            });
            ui.add_space(6.0);
        }
        if let Some(i) = s.auto_profile {
            if self.page != Page::Settings && self.page != Page::Help {
                let n = s.cfg.profiles[i].name.clone();
                banner(ui, ACCENT, icons::GAMEPAD_2, |ui| {
                    ui.label(format!("Le profil « {n} » est actif à cause de {}.", s.foreground.as_deref().unwrap_or("l'application ouverte")));
                });
                ui.add_space(6.0);
            }
        }
    }
}

impl eframe::App for App {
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
        let shared = self.shared.clone();
        let mut guard = shared.lock();
        let s = &mut *guard;
        // Fenêtre cachée : on ne demande plus d'image, l'interface dort complètement.
        let shown = crate::platform::window_shown() && !ui.input(|i| i.viewport().minimized.unwrap_or(false));
        s.visible = shown;
        draw::remember_oled(ui.ctx(), s.oled_frame.as_ref());
        let before = s.cfg.clone();

        Panel::left("nav").resizable(false).exact_size(212.0).frame(Frame::new().fill(SIDE).inner_margin(Margin::same(12))).show_separator_line(false).show(ui, |ui| {
            self.sidebar(ui, s);
        });
        CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin { left: 26, right: 12, top: 22, bottom: 10 })).show(ui, |ui| {
            ScrollArea::vertical().id_salt(self.page as u8).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 14.0).min(1180.0));
                self.banners(ui, s);
                match self.page {
                    Page::Home => self.home(ui, s),
                    Page::Lights => self.lights(ui, s),
                    Page::Keyboard => self.keyboard(ui, s),
                    Page::Oled => self.oled(ui, s),
                    Page::Mouse => self.mouse(ui, s),
                    Page::Headset => self.headset(ui, s),
                    Page::Camera => self.camera(ui, s),
                    Page::Audio => self.audio(ui, s),
                    Page::Pc => self.pc(ui, s),
                    Page::Profiles => self.profiles(ui, s),
                    Page::Keys => self.hotkeys(ui, s),
                    Page::Net => self.net(ui, s),
                    Page::Alerts => self.alerts(ui, s),
                    Page::Settings => self.settings(ui, s),
                    Page::Help => self.help(ui, s),
                }
                ui.add_space(20.0);
            });
        });

        self.dropped(&ui.ctx().clone(), s);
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
        if s.cfg != before {
            s.touch();
        }
        let ctx = ui.ctx().clone();
        if let Some((t, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(3) {
                Area::new(Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, [0.0, -24.0]).order(Order::Tooltip).show(&ctx, |ui| {
                    Frame::new().fill(RAISED).stroke(Stroke::new(1.0, LINE)).corner_radius(12).inner_margin(Margin::symmetric(18, 11)).show(ui, |ui| ui.label(t));
                });
            } else {
                self.toast = None;
            }
        }
        if shown {
            let live = matches!(self.page, Page::Home | Page::Lights | Page::Keyboard | Page::Mouse | Page::Headset) || self.media.preview.load(Relaxed);
            let ms = if live {
                33
            } else if matches!(self.page, Page::Audio | Page::Oled) {
                90
            } else {
                400
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
    }
}
