//! OpenPeriph : contrôle unifié des périphériques PC, 100 % Rust.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod alerts;
mod ambiances;
mod bilan;
mod clavier;
mod color;
mod config;
mod conflits;
mod copie;
mod device;
mod drivers;
mod ecran;
mod effects;
mod engine;
mod formes;
mod guard;
mod http;
mod jeux;
mod keymap;
mod lire;
mod logiciels;
mod macros;
mod manette;
mod media;
mod modeles;
mod menage;
mod oled;
mod pilotes;
mod palette;
mod photos;
mod platform;
mod routines;
mod sante;
mod sonde;
mod sources;
mod state;
mod telecommande;
mod transport;
#[cfg(windows)]
mod tray;
mod ui;
mod update;
mod usb;
mod webcam;

use std::sync::{Arc, Mutex};

fn main() {
    let arg = |a: &str| std::env::args().any(|x| x == a);
    // Relancé en administrateur pour fermer un service : rien d'autre ne s'ouvre.
    if arg("--fermer") {
        let list = std::env::args().skip_while(|a| a != "--fermer").nth(1).unwrap_or_default();
        conflits::admin_main(&list);
        return;
    }
    // Relancé en administrateur pour installer des pilotes choisis dans la fenêtre.
    if arg("--pilotes") {
        let list = std::env::args().skip_while(|a| a != "--pilotes").nth(1).unwrap_or_default();
        std::process::exit(platform::driver_install(&pilotes::parse(&list)) as i32);
    }
    // Relancé en administrateur pour changer un programme au démarrage de tout le PC.
    if arg("--au-demarrage") {
        let what = std::env::args().skip_while(|a| a != "--au-demarrage").nth(1).unwrap_or_default();
        let ok = logiciels::Startup::parse(&what).is_some_and(|(p, on, n)| platform::set_startup(p, &n, on).is_ok());
        std::process::exit(!ok as i32);
    }
    // Relancé en administrateur pour lire les rapports de plantage et les disques.
    if arg("--sante") {
        std::process::exit(!platform::health_save() as i32);
    }
    // Relancé en administrateur pour remettre un ancien pilote.
    if arg("--retour") {
        let what = std::env::args().skip_while(|a| a != "--retour").nth(1).unwrap_or_default();
        std::process::exit(pilotes::Back::parse(&what).map_or(pilotes::NOT_FOUND, |b| platform::driver_back(&b)) as i32);
    }
    // Relancé en administrateur pour la manette virtuelle : brancher, cacher ou montrer la vraie.
    for (a, f) in [("--brancher", platform::usbip_admin as fn(&str) -> bool), ("--autoriser", platform::allow_pad_admin), ("--cacher", |p| platform::hide_pad_admin(p, true)), ("--montrer", |p| platform::hide_pad_admin(p, false))] {
        if arg(a) {
            let what = std::env::args().skip_while(|x| x != a).nth(1).unwrap_or_default();
            std::process::exit(!f(&what) as i32);
        }
    }
    // Après une mise à jour, l'ancien OpenPeriph est encore en train de se fermer.
    if !platform::single_instance(arg("--apres-maj")) {
        return;
    }
    update::clean();
    platform::note_version(update::VERSION);
    std::panic::set_hook(Box::new(|p| {
        let file = config::Config::dir().join("plantage.txt");
        let _ = std::fs::create_dir_all(config::Config::dir());
        let _ = std::fs::write(&file, format!("OpenPeriph {}\n{p}\n", env!("CARGO_PKG_VERSION")));
        platform::fatal(&format!("OpenPeriph a rencontré un problème et doit fermer.\n\nLe détail est dans {}", file.display()));
    }));
    let adopted = config::Config::adopt_old();
    platform::adopt_autostart();
    let (mut cfg, warning) = config::Config::load();
    // Windows fait foi : l'entrée a pu être retirée dans le Gestionnaire des tâches.
    if let Some(on) = platform::autostart_enabled() {
        cfg.settings.autostart = on;
    }
    let hidden = arg("--demarrage") && cfg.settings.start_hidden && cfg!(windows);

    let shared = state::Shared::new(cfg);
    {
        let mut s = shared.lock();
        s.demo = arg("--demo");
        s.visible = !hidden;
        for w in adopted.into_iter().chain(warning) {
            s.note(w);
        }
    }
    let engine = Arc::new(Mutex::new(engine::Engine::start(shared.clone())));
    let media = {
        let cfg = shared.lock().cfg.clone();
        media::MediaHandle::start(&cfg, shared.clone())
    };

    // La fenêtre revient comme elle était.
    let (wide, high, full) = shared.lock().cfg.settings.window.unwrap_or((1200.0, 800.0, false));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_maximized(full)
            .with_title("OpenPeriph")
            .with_app_id("openperiph")
            .with_inner_size([wide.max(960.0), high.max(620.0)])
            .with_min_inner_size([960.0, 620.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/openperiph-256.png")).expect("icône intégrée")),
        centered: true,
        ..Default::default()
    };
    let (e, sh) = (engine.clone(), shared.clone());
    let r = eframe::run_native(
        "OpenPeriph",
        options,
        Box::new(move |cc| {
            let e2 = e.clone();
            #[cfg(windows)]
            let quit: Box<dyn Fn()> = Box::new(move || tray::quit(&e2));
            #[cfg(not(windows))]
            let quit: Box<dyn Fn()> = Box::new(move || {
                e2.lock().unwrap().stop();
                std::process::exit(0)
            });
            #[allow(unused_mut)]
            let mut app = ui::App::new(cc, sh.clone(), media, quit);
            #[cfg(windows)]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
                    platform::remember_window(h.hwnd.get());
                }
                match tray::Tray::new(sh.clone(), e.clone(), cc.egui_ctx.clone()) {
                    Ok(t) => {
                        app.tray = Some(t);
                        if hidden {
                            platform::cloak(true);
                            app.hide_after = Some(2);
                        }
                    }
                    Err(m) => {
                        sh.lock().note(format!("Icône près de l'horloge indisponible : {m}"));
                    }
                }
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(x) = r {
        platform::fatal(&format!("OpenPeriph n'a pas pu ouvrir sa fenêtre.\n\nMets à jour le pilote de ta carte graphique, puis réessaie.\n\nDétail : {x}"));
    }
    engine.lock().unwrap_or_else(|p| p.into_inner()).stop();
}
