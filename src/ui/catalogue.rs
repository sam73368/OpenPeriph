//! Tous les modèles pris en charge, dessinés comme ils apparaîtront une fois branchés.

use super::appareil::kind_name;
use super::*;
use crate::state::DevView;
use std::sync::{Arc, OnceLock};

const KINDS: [(Option<DeviceKind>, &str); 11] = [
    (None, "Tous"), (Some(DeviceKind::Keyboard), "Claviers"), (Some(DeviceKind::Mouse), "Souris"), (Some(DeviceKind::Headset), "Casques"), (Some(DeviceKind::Mousepad), "Tapis"), (Some(DeviceKind::Gamepad), "Manettes"), (Some(DeviceKind::Speaker), "Enceintes"), (Some(DeviceKind::Microphone), "Micros"), (Some(DeviceKind::Motherboard), "Cartes mères"), (Some(DeviceKind::Gpu), "Cartes graphiques"), (Some(DeviceKind::Other), "Autres"),
];

/// Les fiches se préparent à part : la première visite n'arrête pas l'interface.
fn models(ctx: &egui::Context) -> Option<Arc<Vec<DevView>>> {
    static ALL: OnceLock<Arc<Vec<DevView>>> = OnceLock::new();
    static GO: std::sync::Once = std::sync::Once::new();
    let ctx = ctx.clone();
    GO.call_once(move || {
        std::thread::spawn(move || {
            let v = crate::drivers::showcase().into_iter().map(|desc| {
                // Un arc-en-ciel : on voit d'un coup d'œil quelles lumières sont séparées.
                let frame = desc.leds.iter().map(|l| crate::color::Rgb::hsv(l.x * 0.75 + l.y * 0.12, 0.85, 1.0)).collect();
                DevView { desc, frame, error: None, onboard: None, busy: false, write_ms: 0.0, health: None, trace: None, dark: false }
            });
            let _ = ALL.set(Arc::new(v.collect()));
            ctx.request_repaint();
        });
    });
    ALL.get().cloned()
}

impl App {
    pub(super) fn catalog(&mut self, ui: &mut Ui, s: &mut State) {
        let Some(all) = models(ui.ctx()) else {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| ui.spinner());
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let f = ui.add(TextEdit::singleline(&mut self.cat_find).hint_text("Chercher un modèle").desired_width(220.0).margin(Margin::symmetric(12, 8)));
            if std::mem::take(&mut self.find_here) {
                f.request_focus();
            }
            for (k, name) in KINDS {
                if pill(ui, self.cat_kind == k, name).clicked() {
                    self.cat_kind = k;
                }
            }
        });
        ui.add_space(4.0);
        let words: Vec<String> = self.cat_find.to_lowercase().split_whitespace().map(String::from).collect();
        let main = |k: DeviceKind| matches!(k, DeviceKind::Keyboard | DeviceKind::Mouse | DeviceKind::Headset | DeviceKind::Mousepad | DeviceKind::Speaker | DeviceKind::Microphone | DeviceKind::Motherboard | DeviceKind::Gpu | DeviceKind::Gamepad);
        let list: Vec<&DevView> = all
            .iter()
            .filter(|v| match self.cat_kind {
                None => true,
                Some(DeviceKind::Other) => !main(v.desc.kind),
                Some(k) => v.desc.kind == k,
            })
            .filter(|v| { let n = v.desc.name.to_lowercase(); words.iter().all(|w| n.contains(w)) })
            .collect();
        dim(ui, match list.len() {
            0 => "Aucun modèle de ce nom. Branche-le quand même : les claviers et souris qui suivent la norme LampArray de Windows, et la plupart des Logitech G, sont reconnus sans figurer ici.".to_string(),
            1 => "1 modèle".into(),
            n if draw::pack_size().is_some() && s.cfg.settings.photos => format!("{n} modèles. Ceux du paquet de photos se montrent en vrai, les autres en dessin."),
            n => format!("{n} modèles. Les formes sont des dessins d'OpenPeriph ; la disposition des touches est celle du modèle quand elle est connue."),
        });
        ui.add_space(8.0);
        let w = ui.available_width();
        let n = ((w + 12.0) / 270.0).floor().max(1.0) as usize;
        let size = vec2((w + 12.0) / n as f32 - 12.0, 176.0);
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        let iso = s.cfg.settings.iso_keyboard;
        for row in list.chunks(n) {
            ui.horizontal(|ui| {
                for v in row {
                    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let resp = resp.on_hover_text(&v.desc.name);
                    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &v.desc.name));
                    let top = Rect::from_min_max(r.min, r.max - vec2(0.0, 44.0));
                    ui.painter().rect_filled(r, 16, GLASS);
                    let mut inner = ui.new_child(UiBuilder::new().max_rect(top));
                    inner.set_clip_rect(top.intersect(ui.clip_rect()));
                    draw::device(&inner, draw::fit(top.shrink2(vec2(18.0, 12.0)), draw::aspect(v)), v, iso);
                    edge(ui.painter(), r, 16.0);
                    let p = ui.painter();
                    let mut j = text::LayoutJob::simple_singleline(v.desc.name.clone(), semi(13.5), TEXT);
                    j.wrap = text::TextWrapping::truncate_at_width(size.x - 28.0);
                    let name = p.layout_job(j);
                    p.galley(pos2(r.left() + 14.0, r.bottom() - 41.0), name, TEXT);
                    let what = match v.desc.leds.len() { 1 => "1 lumière".to_string(), n => format!("{n} lumières") };
                    p.text(pos2(r.left() + 14.0, r.bottom() - 13.0), Align2::LEFT_CENTER, format!("{}, {what}", kind_name(v.desc.kind)), FontId::proportional(12.0), DIM);
                }
            });
        }
    }
}
