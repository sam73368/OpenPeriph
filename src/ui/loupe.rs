//! La loupe : un clavier en photo, qu'on agrandit et qu'on déplace pour viser une touche.
//! Ctrl + molette, pincement, clic droit glissé, boutons ou vue d'ensemble. Le même réglage
//! sert pour peindre les couleurs et pour changer le rôle des touches.

use super::*;
use crate::clavier::{Board, Key as Cap};
use crate::state::DevView;

const MAX: f32 = 5.0;
/// Une touche ne dépasse pas cette taille tant qu'on n'a pas zoomé.
const UNIT: f32 = 62.0;

#[derive(Clone, Copy, PartialEq)]
struct Look {
    of: Id,
    /// 1 : toutes les touches, bien cadrées.
    k: f32,
    /// Point de l'image au centre de la vue, de 0 à 1.
    c: Pos2,
    min: f32,
}

fn slot() -> Id {
    Id::unique("loupe")
}

fn kept(ctx: &Context) -> Option<Look> {
    ctx.data(|d| d.get_temp(slot()))
}

/// La vue est-elle agrandie ? Échap la remet d'abord à sa place.
pub fn zoomed(ctx: &Context) -> bool {
    kept(ctx).is_some_and(|l| l.k > 1.01)
}

pub fn reset(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Look>(slot()));
}

/// Une touche à l'écran. Sur une photo prise de biais, ce n'est pas un rectangle droit.
#[derive(Clone, Copy)]
pub struct Placed {
    pub key: &'static Cap,
    pub quad: [Pos2; 4],
}

impl Placed {
    pub fn rect(&self) -> Rect {
        Rect::from_points(&self.quad)
    }
    /// Plus grand rectangle droit qui tient dans la touche : pour écrire dessus.
    pub fn inner(&self) -> Rect {
        let [a, b, c, d] = self.quad;
        Rect::from_min_max(pos2(a.x.max(d.x), a.y.max(b.y)), pos2(b.x.min(c.x), c.y.min(d.y)))
    }
    pub fn holds(&self, p: Pos2) -> bool {
        (0..4).all(|i| {
            let (a, b) = (self.quad[i], self.quad[(i + 1) % 4]);
            (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) >= 0.0
        })
    }
    /// Taille d'une touche ordinaire, ici.
    pub fn unit(&self) -> f32 {
        self.inner().height() / self.key.h
    }
    pub fn outline(&self, p: &Painter, s: Stroke) {
        let g = self.grown(s.width / 2.0);
        p.add(Shape::closed_line(soft(g, self.unit() * 0.13), s));
    }
    pub fn fill(&self, p: &Painter, c: Color32) {
        p.add(Shape::convex_polygon(soft(self.grown(0.0), self.unit() * 0.13), c, Stroke::NONE));
    }
    pub fn grown(&self, by: f32) -> [Pos2; 4] {
        let m = self.rect().center();
        self.quad.map(|q| {
            let v = q - m;
            q + vec2(v.x.signum(), v.y.signum()) * by
        })
    }
}

/// Un quadrilatère aux coins arrondis.
fn soft(q: [Pos2; 4], r: f32) -> Vec<Pos2> {
    let mut v = Vec::with_capacity(16);
    for i in 0..4 {
        let (p, a, b) = (q[i], q[(i + 3) % 4], q[(i + 1) % 4]);
        let (da, db) = ((a - p), (b - p));
        let r = r.min(da.length() * 0.45).min(db.length() * 0.45);
        let (s, e) = (p + da.normalized() * r, p + db.normalized() * r);
        for t in [0.0f32, 0.33, 0.67, 1.0] {
            let (x, y) = (s.lerp(p, t), p.lerp(e, t));
            v.push(x.lerp(y, t));
        }
    }
    v
}

/// Ce que la page reçoit.
pub struct View {
    pub resp: Response,
    pub keys: Vec<Placed>,
    /// D'un point du plan des touches (en unités) à l'écran.
    at: Box<dyn Fn(f32, f32) -> Pos2>,
    /// La vue est en train d'être déplacée : rien ne doit se peindre.
    pub moving: bool,
    pub clip: Rect,
}

impl View {
    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        (self.at)(x, y)
    }
    pub fn hover(&self, ui: &Ui) -> Option<Placed> {
        let p = self.resp.hover_pos().or_else(|| ui.input(|i| i.pointer.interact_pos()).filter(|p| self.resp.is_pointer_button_down_on() && self.clip.contains(*p)))?;
        self.keys.iter().find(|k| k.holds(p)).or_else(|| self.keys.iter().find(|k| k.rect().contains(p))).copied()
    }
}

/// Montre le clavier. `grab` : le clic gauche glissé déplace la vue (sinon, il peint).
pub fn show(ui: &mut Ui, v: Option<&DevView>, b: &'static Board, iso: bool, grab: bool, tall: f32) -> View {
    let plan = draw::plan(v, b, iso);
    let (f, aspect) = (plan.frame, plan.aspect);
    let w = ui.available_width();
    let ctx = ui.ctx().clone();
    let of = Id::unique((v.map(|v| v.desc.key.clone()), v.map(|v| v.desc.name.clone()), iso));
    // La taille de base : toutes les touches, sur toute la largeur si la hauteur le permet.
    let most = tall.min(ctx.content_rect().height() * 0.56).max(180.0);
    let wide = ((w - 8.0) / f.width()).min((most - 8.0) * aspect / f.height()).min(UNIT * b.w * 1.06 / f.width());
    let least = ((w - 8.0) / wide).min((most - 8.0) * aspect / wide).min(1.0);
    let mut l = kept(&ctx).filter(|l| l.of == of).unwrap_or(Look { of, k: 1.0, c: f.center(), min: least });
    (l.min, l.k) = (least, l.k.clamp(least, MAX));
    let base = f.height() * wide / aspect + 8.0;
    let high = (base * l.k.clamp(1.0, 1.7)).min(most.max(ctx.content_rect().height() * 0.62)).max(base);
    let (r, resp) = ui.allocate_exact_size(vec2(w, high), Sense::click_and_drag());

    let (size, before) = (|k: f32| vec2(wide, wide / aspect) * k, l);
    let hold = |l: &mut Look| {
        let s = size(l.k);
        let side = |c: f32, view: f32, all: f32, mid: f32| {
            let h = view / 2.0 / all;
            if h >= 0.5 { 0.5 } else if l.k <= 1.001 && l.k >= 0.999 { mid.clamp(h, 1.0 - h) } else { c.clamp(h, 1.0 - h) }
        };
        l.c = pos2(side(l.c.x, r.width(), s.x, f.center().x), side(l.c.y, r.height(), s.y, f.center().y));
    };
    hold(&mut l);
    let zoom = |l: &mut Look, by: f32, at: Pos2| {
        let old = size(l.k);
        l.k = (l.k * by).clamp(least, MAX);
        if (l.k - 1.0).abs() < 0.03 {
            l.k = 1.0;
        }
        // Le point visé ne bouge pas à l'écran.
        let d = at - r.center();
        l.c += d / old - d / size(l.k);
    };
    if resp.contains_pointer() {
        let (z, at, side) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos(), i.smooth_scroll_delta().x));
        if (z - 1.0).abs() > 1e-4 {
            zoom(&mut l, z, at.unwrap_or(r.center()));
        }
        if side != 0.0 && l.k > 1.0 {
            l.c.x -= side / size(l.k).x;
        }
    }
    let by = |b| resp.dragged_by(b);
    let moving = by(PointerButton::Secondary) || by(PointerButton::Middle) || grab && by(PointerButton::Primary);
    if moving && l.k != 1.0 {
        l.c -= resp.drag_delta() / size(l.k);
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    }

    // Barre sous le clavier.
    ui.add_space(6.0);
    let shown = size(l.k);
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mid = r.center();
            if ui.add_enabled(l.k < MAX - 0.01, Button::new(icon(icons::PLUS, 15.0)).min_size(vec2(34.0, 32.0))).on_hover_text("Agrandir").clicked() {
                zoom(&mut l, 1.4, mid);
            }
            let (t, _) = ui.allocate_exact_size(vec2(48.0, 32.0), Sense::hover());
            ui.painter().text(t.center(), Align2::CENTER_CENTER, format!("{:.0} %", l.k * 100.0), FontId::proportional(13.5), DIM);
            let less = ui.add_enabled(l.k > least + 0.01, Button::new(icon(icons::PLUS, 15.0).color(Color32::TRANSPARENT)).min_size(vec2(34.0, 32.0))).on_hover_text("Réduire");
            less.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Réduire"));
            ui.painter().hline(less.rect.center().x - 5.0..=less.rect.center().x + 5.0, less.rect.center().y, Stroke::new(1.5, if less.enabled() { TEXT } else { DIM.gamma_multiply(0.6) }));
            if less.clicked() {
                zoom(&mut l, 1.0 / 1.4, mid);
            }
            if l.k != 1.0 && ui.button("Tout voir").on_hover_text("Ou la touche Échap").clicked() {
                (l.k, l.c) = (1.0, f.center());
            }
            if l.k > 1.01 {
                // Vue d'ensemble : où l'on est, et un clic pour aller ailleurs.
                let (m, mr) = ui.allocate_exact_size(vec2(34.0 * aspect.min(4.0), 34.0), Sense::click_and_drag());
                let m = draw::fit(m, aspect);
                let _ = draw::board_in(ui.painter(), m, v, b, iso);
                let view = Rect::from_center_size(m.lerp_inside(l.c.to_vec2()), r.size() / shown * m.size()).intersect(m);
                ui.painter().rect(view, 2, Color32::from_white_alpha(28), Stroke::new(1.5, TEXT), StrokeKind::Inside);
                mr.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Vue d'ensemble du clavier"));
                if let Some(p) = mr.interact_pointer_pos().filter(|_| mr.dragged() || mr.clicked()) {
                    l.c = pos2((p.x - m.left()) / m.width(), (p.y - m.top()) / m.height());
                }
                mr.on_hover_cursor(CursorIcon::Move);
            }
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                let t = match (l.k > 1.01, grab) {
                    (true, true) => "Glisse pour te déplacer. Échap : tout voir.",
                    (true, false) => "Clic droit glissé : se déplacer. Échap : tout voir.",
                    _ => "Ctrl + molette pour agrandir.",
                };
                let g = fitted(ui.painter(), t, FontId::proportional(13.5), DIM, ui.available_width() - 8.0);
                let (q, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(q.min, g, DIM);
            });
        });
    });

    hold(&mut l);
    if l != before || kept(&ctx).is_none() {
        ctx.data_mut(|d| d.insert_temp(slot(), l));
        if (l.k, l.c) != (before.k, before.c) {
            ctx.request_repaint();
        }
    }
    let s = size(l.k);
    let all = Rect::from_min_size(r.center() - l.c.to_vec2() * s, s);
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let (keys, at) = draw::board_in(&p, all, v, b, iso);
    View { resp, keys, at, moving, clip: r }
}
