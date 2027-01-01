//! La carte des prises USB : le PC au centre, ses concentrateurs, et chaque appareil au bout de son fil.

use super::*;
use crate::state::DevView;
use crate::usb::{Hub, Speed, Usb};

const CARD_W: f32 = 196.0;
const CARD_H: f32 = 56.0;
const PC: f32 = 52.0;
const GAP: Vec2 = vec2(66.0, 14.0);
const SPEEDS: [Speed; 5] = [Speed::Lente, Speed::Pleine, Speed::Haute, Speed::Super, Speed::SuperPlus];

/// Un appareil ou un concentrateur sur la carte.
struct Node {
    /// Concentrateur et port : reste le même d'une lecture à l'autre.
    id: String,
    name: String,
    sub: String,
    speed: Option<Speed>,
    icon: &'static str,
    bad: bool,
    hub: bool,
    /// Identifiant USB, pour retrouver la photo d'un appareil connu.
    usb: String,
    kids: Vec<Node>,
}

impl Node {
    fn leaves(&self) -> usize {
        self.kids.iter().map(Node::leaves).sum::<usize>().max(1)
    }
    fn deep(&self) -> usize {
        1 + self.kids.iter().map(Node::deep).max().unwrap_or(0)
    }
    fn has(&self, id: &str) -> bool {
        self.id == id || self.kids.iter().any(|k| k.has(id))
    }
}

fn icon_of(class: &str) -> &'static str {
    match class {
        "Clavier" => icons::KEYBOARD,
        "Souris" => icons::MOUSE,
        "Audio" => icons::HEADPHONES,
        "Caméra" => icons::CAMERA,
        "Disque" => icons::HARD_DRIVE,
        "Réseau" | "Bluetooth" => icons::NETWORK,
        "Commande" => icons::GAMEPAD_2,
        "Concentrateur" => icons::USB,
        _ => icons::LINK,
    }
}

fn kids(u: &Usb, h: &Hub, seen: &mut Vec<String>) -> Vec<Node> {
    seen.push(h.key.clone());
    h.devices
        .iter()
        .map(|d| {
            let below = u.hubs.iter().find(|x| d.hub && !d.key.is_empty() && x.key == d.key && !seen.contains(&x.key));
            let sub = match below {
                Some(b) => format!("{}, {}/{} prises", d.speed.text(), b.devices.len(), b.ports),
                None => d.speed.text().to_string(),
            };
            Node {
                id: format!("{}/{}", h.key, d.port),
                name: if d.hub { "Concentrateur".into() } else { d.title() },
                sub,
                speed: Some(d.speed),
                icon: icon_of(&d.class),
                bad: d.problem != 0 || d.slow(),
                hub: d.hub,
                usb: d.id(),
                kids: below.map_or(vec![], |b| kids(u, b, seen)),
            }
        })
        .collect()
}

/// Ce qui part du PC. Avec plusieurs contrôleurs USB, chacun est une branche.
fn tree(u: &Usb) -> Vec<Node> {
    let inner = |h: &Hub| u.hubs.iter().any(|p| p.devices.iter().any(|d| d.hub && !d.key.is_empty() && d.key == h.key));
    let roots: Vec<&Hub> = u.hubs.iter().filter(|h| !h.devices.is_empty() && !inner(h)).collect();
    let mut seen = vec![];
    if let [one] = roots[..] {
        return kids(u, one, &mut seen);
    }
    let node = |(i, h): (usize, &&Hub)| Node {
        id: h.key.clone(),
        name: format!("Contrôleur {}", i + 1),
        sub: format!("{} sur {} prises", h.devices.len(), h.ports),
        speed: None,
        icon: icons::CPU,
        bad: false,
        hub: true,
        usb: String::new(),
        kids: kids(u, h, &mut seen),
    };
    roots.iter().enumerate().map(node).collect()
}

fn rank(s: Speed) -> usize {
    SPEEDS.iter().position(|x| *x == s).unwrap_or(0)
}

/// Du plus lent au plus rapide : plus clair, plus gros, plus vif.
fn color(s: Option<Speed>) -> Color32 {
    let c = [[0x7A, 0x84, 0x9C], [0x5B, 0x8D, 0xF5], [0x22, 0xB8, 0xE6], [0x2F, 0xD6, 0x9B], [0xC4, 0xF2, 0x4E]];
    let [r, g, b] = s.map_or([0x9A, 0xA0, 0xB4], |s| c[rank(s)]);
    Color32::from_rgb(r, g, b)
}

fn width(s: Option<Speed>) -> f32 {
    s.map_or(4.0, |s| [1.6, 2.4, 3.8, 5.6, 7.6][rank(s)])
}

/// Un fil : départ côté PC, arrivée côté appareil.
struct Wire {
    from: Pos2,
    to: Pos2,
    id: String,
    speed: Option<Speed>,
}

impl Wire {
    fn bend(&self) -> [Pos2; 4] {
        let x = (self.to.x - self.from.x) * 0.5;
        [self.from, self.from + vec2(x, 0.0), self.to - vec2(x, 0.0), self.to]
    }
    fn at(&self, t: f32) -> Pos2 {
        let ([a, b, c, d], u) = (self.bend(), 1.0 - t);
        (a.to_vec2() * u * u * u + b.to_vec2() * 3.0 * u * u * t + c.to_vec2() * 3.0 * u * t * t + d.to_vec2() * t * t * t).to_pos2()
    }
}

/// Place les cartes d'un côté du PC. `way` : 1 à droite, -1 à gauche.
fn place<'a>(list: &[&'a Node], x: f32, top: f32, way: f32, from: Pos2, out: &mut Vec<(&'a Node, Rect)>, wires: &mut Vec<Wire>) -> f32 {
    let mut y = top;
    for n in list {
        let high = n.leaves() as f32 * (CARD_H + GAP.y);
        let c = pos2(x + way * CARD_W / 2.0, y + high / 2.0);
        let r = Rect::from_center_size(c, vec2(CARD_W, CARD_H));
        wires.push(Wire { from, to: pos2(c.x - way * CARD_W / 2.0, c.y), id: n.id.clone(), speed: n.speed });
        place(&n.kids.iter().collect::<Vec<_>>(), x + way * (CARD_W + GAP.x), y, way, pos2(c.x + way * CARD_W / 2.0, c.y), out, wires);
        out.push((n, r));
        y += high;
    }
    y - top
}

/// Zoom et déplacement de la carte.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    k: f32,
    off: Vec2,
}

/// Dessine la carte. Rend l'appareil cliqué.
pub(super) fn show(ui: &mut Ui, u: &Usb, devs: &[DevView], iso: bool, picked: &Option<String>) -> Option<Option<String>> {
    let all = tree(u);
    if all.is_empty() {
        return None;
    }
    // Deux moitiés de hauteur semblable, dans l'ordre des prises.
    let total: usize = all.iter().map(Node::leaves).sum();
    let (mut right, mut left, mut n) = (vec![], vec![], 0);
    for k in &all {
        if n * 2 < total { right.push(k) } else { left.push(k) }
        n += k.leaves();
    }
    let tall = |l: &[&Node]| l.iter().map(|k| k.leaves()).sum::<usize>() as f32 * (CARD_H + GAP.y);
    let wide = |l: &[&Node]| l.iter().map(|k| k.deep()).max().unwrap_or(0) as f32 * (CARD_W + GAP.x);
    let (mut cards, mut wires) = (vec![], vec![]);
    for (l, way) in [(&right, 1.0), (&left, -1.0)] {
        place(l, way * (PC + GAP.x), -tall(l) / 2.0, way, pos2(way * PC, 0.0), &mut cards, &mut wires);
    }
    let (w0, w1, h) = (wide(&left) + PC + 8.0, wide(&right) + PC + 8.0, tall(&right).max(tall(&left)).max(PC * 2.0 + 20.0));
    let world = Rect::from_min_max(pos2(-w0, -h / 2.0), pos2(w1, h / 2.0));

    let w = ui.available_width();
    let fit = (w / world.width()).min(1.15);
    let id = Id::unique("carte usb");
    let mut l = ui.data(|d| d.get_temp::<Look>(id)).unwrap_or(Look { k: 1.0, off: Vec2::ZERO });
    let before = l;
    let high = (world.height() * fit).clamp(230.0, 560.0) * l.k.clamp(1.0, 1.25);
    let fit = fit.min(high / l.k.clamp(1.0, 1.25) / world.height());
    let (r, resp) = ui.allocate_exact_size(vec2(w, high), Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Carte des prises USB"));
    if resp.contains_pointer() {
        let (z, at) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        if (z - 1.0).abs() > 1e-4 {
            let k = (l.k * z).clamp(1.0, 4.0);
            let d = at.unwrap_or(r.center()) - r.center();
            l.off = d - (d - l.off) * (k / l.k);
            l.k = k;
        }
    }
    if resp.dragged() && l.k > 1.0 {
        l.off += resp.drag_delta();
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let s = fit * l.k;
    let room = ((world.size() * s - r.size()) / 2.0).max(Vec2::ZERO);
    l.off = l.off.clamp(-room, room);
    let mid = r.center() + l.off;
    let to = |p: Pos2| mid + (p - world.center()) * s;
    let clip = r.intersect(ui.clip_rect());
    let p = ui.painter().with_clip_rect(clip);

    let mut hot = None;
    let mut click = None;
    let hits: Vec<(&Node, Rect, Response)> = cards
        .iter()
        .map(|(n, c)| {
            let q = Rect::from_two_pos(to(c.min), to(c.max));
            let a = ui.interact(q.intersect(clip), id.with(&n.id), Sense::click());
            a.widget_info(|| WidgetInfo::selected(Role::Button, true, picked.as_ref() == Some(&n.id), format!("{}, {}", n.name, n.sub)));
            (*n, q, a.on_hover_cursor(CursorIcon::PointingHand))
        })
        .collect();
    for (n, _, a) in &hits {
        if a.hovered() || a.has_focus() {
            hot = Some(n.id.clone());
        }
        if a.clicked() {
            click = Some(if picked.as_ref() == Some(&n.id) { None } else { Some(n.id.clone()) });
        }
    }
    if resp.clicked() && picked.is_some() {
        click = Some(None);
    }

    // Le chemin d'un appareil jusqu'au PC reste vif, le reste s'efface.
    let focus = hot.as_ref().or(picked.as_ref()).filter(|f| all.iter().any(|n| n.has(f))).cloned();
    let on = |n: &str| focus.as_ref().is_none_or(|f| cards.iter().any(|(c, _)| c.id == n && (c.has(f) || &c.id == f)) || cards.iter().any(|(c, _)| &c.id == f && c.has(n)));
    let time = ui.input(|i| i.time) as f32;
    for wire in &wires {
        let bad = cards.iter().any(|(c, _)| c.id == wire.id && c.bad);
        let c = if bad { WARN } else { color(wire.speed) };
        let live = on(&wire.id);
        let c = c.gamma_multiply(if live { 1.0 } else { 0.22 });
        let pts = wire.bend().map(to);
        let th = (width(wire.speed) * s.clamp(0.7, 1.6)).max(1.2);
        p.add(epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(th * 2.6, c.gamma_multiply(0.14))));
        p.add(epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(th, c.gamma_multiply(0.62))));
        // Les points filent d'autant plus vite que la prise est rapide.
        if let Some(sp) = wire.speed.filter(|_| live) {
            let (n, lap) = ([1, 2, 3, 4, 5][rank(sp)], [5.0, 3.6, 2.2, 1.3, 0.8][rank(sp)]);
            for i in 0..n {
                let t = (time / lap + i as f32 / n as f32).fract();
                // La moitié remonte vers le PC, l'autre descend : un fil USB sert dans les deux sens.
                let q = to(wire.at(if i % 2 == 0 { 1.0 - t } else { t }));
                let fade = (t * 8.0).min((1.0 - t) * 8.0).min(1.0);
                p.circle_filled(q, th * 0.5 + 1.6 * s, blend(c, Color32::WHITE, 0.55).gamma_multiply(fade));
            }
        }
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));

    // Le PC
    let c = to(Pos2::ZERO);
    let rad = PC * s;
    p.circle_filled(c, rad * 1.35, accent().gamma_multiply(0.10));
    p.circle(c, rad, blend(CARD, accent(), 0.16), Stroke::new(1.5, accent().gamma_multiply(0.8)));
    p.text(c - vec2(0.0, rad * 0.20), Align2::CENTER_CENTER, icons::MONITOR, icon_font(26.0 * s), TEXT);
    p.text(c + vec2(0.0, rad * 0.42), Align2::CENTER_CENTER, "Ton PC", semi(13.5 * s), TEXT);

    for (n, q, a) in &hits {
        if !q.intersects(clip) {
            continue;
        }
        let live = on(&n.id);
        let dim_by = if live { 1.0 } else { 0.35 };
        let sel = picked.as_ref() == Some(&n.id);
        let tint = if n.bad { WARN } else { color(n.speed) };
        let fill = if a.hovered() || sel { RAISED } else { CARD };
        p.rect(*q, 13.0 * s, fill, Stroke::new(if sel { 2.0 } else { 1.0 }, if sel || n.bad { tint } else { blend(LINE, tint, 0.45) }.gamma_multiply(dim_by)), StrokeKind::Inside);
        let pic = Rect::from_center_size(pos2(q.left() + 29.0 * s, q.center().y), vec2(42.0, 38.0) * s);
        match devs.iter().find(|v| !n.usb.is_empty() && crate::drivers::base(&v.desc.key) == n.usb) {
            Some(v) => {
                let old = ui.clip_rect();
                ui.set_clip_rect(pic.expand(3.0).intersect(clip));
                draw::device(ui, draw::fit(pic, draw::aspect(v)), v, iso);
                ui.set_clip_rect(old);
            }
            _ => {
                p.text(pic.center(), Align2::CENTER_CENTER, if n.bad { icons::TRIANGLE_ALERT } else { n.icon }, icon_font(20.0 * s), tint.gamma_multiply(dim_by));
            }
        }
        let (x, max) = (q.left() + 56.0 * s, q.width() - 66.0 * s);
        // La marque est déjà dans la photo ou la fiche : le modèle d'abord.
        let name = devs.iter().find(|v| !n.usb.is_empty() && crate::drivers::base(&v.desc.key) == n.usb).map_or(n.name.as_str(), appareil::short);
        for (t, y, f, c) in [(name, -10.0, semi(13.5 * s), TEXT), (n.sub.as_str(), 10.0, FontId::proportional(12.0 * s), if n.bad { WARN } else { DIM })] {
            let g = fitted(&p, t, f, c, max);
            p.galley(pos2(x, q.center().y + y * s - g.size().y / 2.0), g, c);
        }
        if !live {
            p.rect_filled(*q, 13.0 * s, Color32::from_black_alpha(110));
        }
    }

    // Légende : seulement les vitesses présentes.
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for sp in SPEEDS.into_iter().filter(|s| cards.iter().any(|(c, _)| c.speed == Some(*s))) {
            let g = ui.painter().layout_no_wrap(sp.text().into(), FontId::proportional(13.0), DIM);
            let (q, _) = ui.allocate_exact_size(vec2(36.0 + g.size().x, 24.0), Sense::hover());
            ui.painter().hline(q.left()..=q.left() + 26.0, q.center().y, Stroke::new(width(Some(sp)), color(Some(sp))));
            ui.painter().galley(pos2(q.left() + 34.0, q.center().y - g.size().y / 2.0), g, DIM);
        }
        if l.k > 1.0 && ui.button("Tout voir").clicked() {
            l = Look { k: 1.0, off: Vec2::ZERO };
        }
    });
    dim(ui, "Plus le fil est gros et animé, plus la prise est rapide. C'est la vitesse de la liaison, pas ce qui y passe en ce moment. Ctrl + molette pour agrandir.");
    if l != before {
        ui.data_mut(|d| d.insert_temp(id, l));
    }
    click
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::Device;

    fn dev(port: u32, key: &str, hub: bool) -> Device {
        Device { port, vid: 1, pid: port as u16, key: key.into(), hub, name: format!("A{port}"), ..Default::default() }
    }

    #[test]
    fn arbre_des_prises() {
        let hub = |key: &str, devices| Hub { key: key.into(), ports: 4, devices, ..Default::default() };
        let mut u = Usb { hubs: vec![hub("a", vec![dev(1, "", false), dev(2, "b", true)]), hub("b", vec![dev(1, "", false), dev(2, "", false)]), hub("c", vec![])], ..Default::default() };
        // Un seul contrôleur occupé : ses appareils partent directement du PC.
        let t = tree(&u);
        assert_eq!((t.len(), t[1].kids.len(), t[1].leaves(), t[1].deep()), (2, 2, 2, 2));
        assert!(t[1].has("b/2") && !t[0].has("b/2"));
        u.hubs[2].devices = vec![dev(1, "", false)];
        assert_eq!(tree(&u).iter().map(|n| n.name.clone()).collect::<Vec<_>>(), ["Contrôleur 1", "Contrôleur 2"]);
        // Des clés qui se mordent la queue ne font pas tourner en rond.
        u.hubs = vec![hub("a", vec![dev(1, "b", true)]), hub("b", vec![dev(1, "a", true)]), hub("c", vec![dev(1, "a", true)])];
        assert_eq!(tree(&u)[0].leaves(), 1);
    }

    #[test]
    fn cartes_sans_chevauchement() {
        let hubs: Vec<Hub> = (0..6).map(|i| Hub { key: format!("h{i}"), ports: 8, devices: (1..=4).map(|p| dev(p, &if p == 1 && i < 5 { format!("h{}", i + 1) } else { String::new() }, p == 1 && i < 5)).collect(), ..Default::default() }).collect();
        let t = tree(&Usb { hubs, ..Default::default() });
        let (mut cards, mut wires) = (vec![], vec![]);
        place(&t.iter().collect::<Vec<_>>(), 0.0, 0.0, 1.0, Pos2::ZERO, &mut cards, &mut wires);
        assert_eq!((cards.len(), wires.len()), (24, 24));
        for (i, a) in cards.iter().enumerate() {
            assert!(cards[i + 1..].iter().all(|b| !a.1.intersects(b.1)));
        }
    }
}
