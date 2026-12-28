//! Icône près de l'horloge.

use crate::engine::Engine;
use crate::platform;
use crate::state::{Shared, State};
use std::sync::{Arc, Mutex};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub struct Tray {
    icon: TrayIcon,
    names: Vec<String>,
    items: Vec<CheckMenuItem>,
    lights: CheckMenuItem,
}

fn open(shared: &Shared, ctx: &eframe::egui::Context) {
    platform::show_window(true);
    shared.lock().visible = true;
    ctx.request_repaint();
}

/// Arrête proprement, puis termine le programme.
pub fn quit(engine: &Arc<Mutex<Engine>>) {
    let e = engine.clone();
    platform::show_window(false);
    std::thread::spawn(move || {
        e.lock().unwrap_or_else(|p| p.into_inner()).stop();
        std::process::exit(0);
    });
}

impl Tray {
    pub fn new(shared: Shared, engine: Arc<Mutex<Engine>>, ctx: eframe::egui::Context) -> Result<Self, String> {
        let png = eframe::icon_data::from_png_bytes(include_bytes!("../assets/openperiph-32.png")).map_err(|e| e.to_string())?;
        let icon = Icon::from_rgba(png.rgba, png.width, png.height).map_err(|e| e.to_string())?;
        let (names, active, on) = {
            let s = shared.lock();
            (names(&s), s.current(), s.lights_on)
        };
        let (menu, items, lights) = build(&names, active, on);
        let icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("OpenPeriph")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;

        let (s, c) = (shared.clone(), ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                open(&s, &c);
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| match e.id.0.as_str() {
            "ouvrir" => open(&shared, &ctx),
            "quitter" => quit(&engine),
            "lumieres" => {
                let mut s = shared.lock();
                s.lights_on = !s.lights_on;
                drop(s);
                ctx.request_repaint();
            }
            id => {
                if let Some(i) = id.strip_prefix("p:").and_then(|i| i.parse::<usize>().ok()) {
                    let mut s = shared.lock();
                    if i < s.cfg.profiles.len() {
                        s.cfg.active = i;
                        s.auto_profile = None;
                        s.touch();
                    }
                    drop(s);
                    ctx.request_repaint();
                }
            }
        })));
        Ok(Self { icon, names, items, lights })
    }

    /// Garde le menu à jour : noms des profils, profil actif, lumières.
    pub fn sync(&mut self, s: &State) {
        let n = names(s);
        if n != self.names {
            let (menu, items, lights) = build(&n, s.current(), s.lights_on);
            self.icon.set_menu(Some(Box::new(menu)));
            (self.names, self.items, self.lights) = (n, items, lights);
        }
        for (i, m) in self.items.iter().enumerate() {
            m.set_checked(i == s.current());
        }
        self.lights.set_checked(s.lights_on);
    }
}

fn names(s: &State) -> Vec<String> {
    s.cfg.profiles.iter().map(|p| p.name.replace('&', "&&")).collect()
}

fn build(names: &[String], active: usize, on: bool) -> (Menu, Vec<CheckMenuItem>, CheckMenuItem) {
    let menu = Menu::new();
    let items: Vec<_> = names.iter().enumerate().map(|(i, n)| CheckMenuItem::with_id(format!("p:{i}"), n, true, i == active, None)).collect();
    let lights = CheckMenuItem::with_id("lumieres", "Lumières allumées", true, on, None);
    let sub = Submenu::new("Profil", true);
    for i in &items {
        let _ = sub.append(i);
    }
    let _ = menu.append(&MenuItem::with_id("ouvrir", "Ouvrir OpenPeriph", true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&sub);
    let _ = menu.append(&lights);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("quitter", "Quitter", true, None));
    (menu, items, lights)
}
