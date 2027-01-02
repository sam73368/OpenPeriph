//! Carte des mises à jour, et bandeau quand une version est prête.

use super::*;
use crate::update::{self, Status};

impl App {
    /// Demande à GitHub la dernière version, hors de l'interface.
    fn check_now(&self, s: &mut State, repo: String) {
        s.update = Status::Checking;
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let r = update::check(&repo);
            shared.lock().update = match r {
                Ok(Some(r)) => Status::Available(r),
                Ok(None) => Status::UpToDate,
                Err(e) => Status::Failed(e),
            };
        });
    }

    fn install(&self, s: &mut State, r: update::Release) {
        s.update = Status::Downloading(0.0);
        let (shared, ctx) = (self.shared.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let done = update::install(&r, &|p| {
                shared.lock().update = Status::Downloading(p);
                ctx.request_repaint();
            });
            shared.lock().update = match done {
                Ok(()) => Status::Ready(r.version),
                Err(e) => Status::Failed(e),
            };
            ctx.request_repaint();
        });
    }

    pub(super) fn update_banner(&mut self, ui: &mut Ui, s: &mut State) {
        let (text, button) = match &s.update {
            Status::Available(r) => (format!("OpenPeriph {} est disponible.", r.version), "Voir"),
            Status::Ready(v) => (format!("OpenPeriph {v} est installé."), "Redémarrer OpenPeriph"),
            _ => return,
        };
        if self.page == Page::Settings {
            return;
        }
        let ready = matches!(s.update, Status::Ready(_));
        banner(ui, accent(), icons::DOWNLOAD, |ui| {
            ui.label(text);
            if ui.button(button).clicked() {
                if ready { self.restart() } else { self.page = Page::Settings }
            }
        });
        ui.add_space(6.0);
    }

    fn restart(&mut self) {
        self.restart_on("");
    }

    /// Se relance et rouvre la même page.
    pub(super) fn restart_on(&mut self, page: &str) {
        match update::restart(page) {
            Ok(()) => (self.quit)(),
            Err(e) => self.say(format!("Redémarrage impossible : {e}. Ferme OpenPeriph puis rouvre-le.")),
        }
    }

    pub(super) fn updates(&mut self, ui: &mut Ui, s: &mut State) {
        card(ui, |ui| {
            title(ui, "Mises à jour");
            let repo = update::repo(&s.cfg.settings.repo);
            let mut act = None;
            match &s.update {
                Status::Idle => {
                    dim(ui, format!("Version installée : {}.", update::VERSION));
                }
                Status::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        dim(ui, "Recherche sur GitHub…");
                    });
                }
                Status::UpToDate => {
                    ui.label(RichText::new(format!("OpenPeriph {} est à jour.", update::VERSION)).color(GOOD));
                }
                Status::Available(r) => {
                    ui.label(RichText::new(format!("Version {} disponible (tu as la {}).", r.version, update::VERSION)).font(semi(15.0)));
                    if !r.notes.trim().is_empty() {
                        ScrollArea::vertical().id_salt("notes").max_height(140.0).show(ui, |ui| dim(ui, r.notes.trim()));
                    }
                    if primary(ui, "Télécharger et installer").clicked() {
                        act = Some(r.clone());
                    }
                }
                Status::Downloading(p) => {
                    dim(ui, "Téléchargement. OpenPeriph vérifie ensuite que le fichier est intact.");
                    ui.add(ProgressBar::new(*p).show_percentage());
                }
                Status::Ready(v) => {
                    ui.label(RichText::new(format!("OpenPeriph {v} est installé. Il sera utilisé au prochain démarrage.")).color(GOOD));
                    if primary(ui, "Redémarrer OpenPeriph").clicked() {
                        self.restart();
                    }
                }
                Status::Failed(e) => {
                    ui.add(Label::new(RichText::new(format!("Mise à jour impossible : {e}.")).color(WARN)).wrap());
                }
            }
            if let Some(r) = act {
                self.install(s, r);
            }
            match repo {
                Some(r) => {
                    let busy = matches!(s.update, Status::Checking | Status::Downloading(_) | Status::Ready(_));
                    if ui.add_enabled_ui(!busy, |ui| icon_button(ui, icons::REFRESH_CW, "Chercher maintenant")).inner.clicked() {
                        self.check_now(s, r.clone());
                    }
                    switch(ui, &mut s.cfg.settings.check_updates, "Vérifier une fois par jour", &format!("OpenPeriph demande à GitHub la dernière version de {r}. Rien n'est installé sans ton accord."));
                }
                None => {
                    dim(ui, "Cette copie d'OpenPeriph ne sait pas où chercher : le projet n'est pas encore publié sur GitHub. Quand il le sera, écris son nom ici.");
                }
            }
            // Utile seulement à une copie compilée à la main, ou qui suit un autre dépôt.
            if !s.cfg.settings.repo.is_empty() || update::repo("").is_none() {
                ui.add(TextEdit::singleline(&mut s.cfg.settings.repo).hint_text("ton-nom/openperiph").desired_width(260.0).margin(Margin::symmetric(12, 9)));
            }
        });
    }
}
