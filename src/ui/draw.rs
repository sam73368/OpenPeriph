//! Dessins des appareils, éclairés en direct avec les vraies couleurs envoyées.

use super::widgets::*;
use crate::color::Rgb;
use crate::clavier::{Board, Key};
use crate::device::{DeviceKind, Layout};
use crate::formes;
use crate::modeles::{Entry, Pack};
use crate::state::DevView;
use eframe::egui::*;

fn at(v: &DevView, i: usize) -> Rgb {
    v.frame.get(i).copied().unwrap_or(Rgb::BLACK)
}

/// Halo doux autour d'une forme rectangulaire.
#[allow(dead_code)]
fn glow(p: &Painter, r: Rect, radius: f32, c: Rgb, size: f32) {
    if c.r.max(c.g).max(c.b) < 6 {
        return;
    }
    let s = epaint::Shadow { offset: [0, 0], blur: size as u8, spread: (size * 0.12) as u8, color: c32(c).gamma_multiply(0.55) };
    p.add(s.as_shape(r, radius as u8));
}

/// Les rendus 3D (voir assets/rendu) : l'appareil éteint, et ce que chaque zone éclaire.
struct Sprite {
    base: TextureHandle,
    lights: Vec<TextureHandle>,
}

struct Art {
    anneau: Sprite,
    ailee: Sprite,
    bureau: TextureHandle,
    carte: Sprite,
    graphique: Sprite,
    manette: Sprite,
    ergo: Sprite,
    symetrique: Sprite,
    pave: Sprite,
    ajouree: Sprite,
    arceau: Sprite,
    chat: Sprite,
    micro: Sprite,
    enceintes: Sprite,
    barre: Sprite,
    chassis: Sprite,
    chassis_tkl: Sprite,
    touche: Sprite,
    /// Tache douce, pour les lueurs.
    blob: TextureHandle,
    tissu: TextureHandle,
}

fn art(ctx: &Context) -> std::sync::Arc<Art> {
    let id = Id::unique("rendus");
    if let Some(a) = ctx.data(|d| d.get_temp::<std::sync::Arc<Art>>(id)) {
        return a;
    }
    let opt = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
    let read = |b: &[u8]| image::load_from_memory(b).expect("image intégrée").to_rgba8();
    let sprite = |name: &str, base: &[u8], lums: &[&[u8]], zones: usize| {
        let i = read(base);
        let size = [i.width() as usize, i.height() as usize];
        let base = ctx.load_texture(name, ColorImage::from_rgba_unmultiplied(size, &i), opt);
        // Trois zones par image : une dans chaque canal. Alpha nul = lumière qui s'ajoute.
        let lights = (0..zones)
            .map(|z| {
                let l = read(lums[z / 3]);
                let px = l.pixels().map(|p| Color32::from_rgba_premultiplied(p[z % 3], p[z % 3], p[z % 3], 0)).collect();
                ctx.load_texture(format!("{name}{z}"), ColorImage::new([l.width() as usize, l.height() as usize], px), opt)
            })
            .collect();
        Sprite { base, lights }
    };
    macro_rules! img {
        ($n:literal) => {
            include_bytes!(concat!("../../assets/rendu/", $n, ".webp")) as &[u8]
        };
    }
    let soft: Vec<Color32> = (0..64 * 64)
        .map(|i| {
            let (x, y) = ((i % 64) as f32 / 31.5 - 1.0, (i / 64) as f32 / 31.5 - 1.0);
            let v = (1.0 - x * x - y * y).max(0.0).powi(2) * 255.0;
            Color32::from_rgba_premultiplied(v as u8, v as u8, v as u8, 0)
        })
        .collect();
    let mut seed = 7u32;
    let cloth: Vec<Color32> = (0..128 * 128)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (x, y) = (i % 128, i / 128);
            let weave = if (x / 2 + y / 2) % 2 == 0 { 7 } else { 0 };
            Color32::from_white_alpha(3 + weave + (seed >> 29) as u8)
        })
        .collect();
    let a = std::sync::Arc::new(Art {
        anneau: sprite("anneau", img!("anneau"), &[img!("anneau_lum0")], 2),
        ailee: sprite("ailee", img!("ailee"), &[img!("ailee_lum0")], 2),
        bureau: sprite("bureau", img!("bureau"), &[], 0).base,
        carte: sprite("carte", img!("carte"), &[img!("carte_lum0"), img!("carte_lum1")], 6),
        manette: sprite("manette", img!("manette"), &[img!("manette_lum0")], 1),
        graphique: sprite("graphique", img!("graphique"), &[img!("graphique_lum0"), img!("graphique_lum1")], 5),
        ergo: sprite("ergo", img!("ergo"), &[img!("ergo_lum0")], 2),
        symetrique: sprite("symetrique", img!("symetrique"), &[img!("symetrique_lum0")], 2),
        pave: sprite("pave", img!("pave"), &[img!("pave_lum0")], 3),
        ajouree: sprite("ajouree", img!("ajouree"), &[img!("ajouree_lum0")], 2),
        arceau: sprite("arceau", img!("arceau"), &[img!("arceau_lum0")], 2),
        chat: sprite("chat", img!("chat"), &[img!("chat_lum0"), img!("chat_lum1")], 4),
        micro: sprite("micro", img!("micro"), &[img!("micro_lum0")], 3),
        enceintes: sprite("enceintes", img!("enceintes"), &[img!("enceintes_lum0"), img!("enceintes_lum1")], 4),
        barre: sprite("barre", img!("barre"), &[], 0),
        chassis: sprite("chassis", img!("chassis"), &[], 0),
        chassis_tkl: sprite("chassis_tkl", img!("chassis_tkl"), &[], 0),
        touche: sprite("touche", img!("touche"), &[], 0),
        blob: ctx.load_texture("lueur", ColorImage::new([64, 64], soft), TextureOptions::LINEAR),
        tissu: ctx.load_texture("tissu", ColorImage::new([128, 128], cloth), TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..opt }),
    });
    ctx.data_mut(|d| d.insert_temp(id, a.clone()));
    a
}

const FULL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// Garde l'image du petit écran, pour la montrer sur le clavier dessiné.
pub fn remember_oled(ctx: &Context, bits: Option<&crate::device::ScreenBits>) {
    let (id, last) = (Id::unique("oled"), Id::unique("oled-octets"));
    let old = ctx.data(|d| d.get_temp::<Option<crate::device::ScreenBits>>(last)).flatten();
    if old.as_ref() == bits {
        return;
    }
    let px = bits.map(|b| (0..128 * 40).map(|i| if b[i / 8] & (0x80 >> (i % 8)) != 0 { Color32::from_rgb(0xE8, 0xF1, 0xFF) } else { Color32::TRANSPARENT }).collect());
    let bits = bits.copied();
    let t = px.map(|px| ctx.load_texture("oled", ColorImage::new([128, 40], px), TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR }));
    ctx.data_mut(|d| {
        d.insert_temp(last, bits);
        match t {
            Some(t) => {
                d.insert_temp(id, t);
            }
            None => d.remove::<TextureHandle>(id),
        }
    });
}

fn sprite(p: &Painter, r: Rect, s: &Sprite, colors: &[Rgb]) {
    sprite_uv(p, r, s, colors, FULL);
}

fn sprite_uv(p: &Painter, r: Rect, s: &Sprite, colors: &[Rgb], uv: Rect) {
    p.image(s.base.id(), r, uv, Color32::WHITE);
    for (t, c) in s.lights.iter().zip(colors) {
        if *c != Rgb::BLACK {
            p.image(t.id(), r, uv, c32(*c));
        }
    }
}

/// Lumière qui s'ajoute au décor au lieu de le recouvrir.
fn add(c: Rgb, k: f32) -> Color32 {
    let c = c.scale(k);
    Color32::from_rgba_premultiplied(c.r, c.g, c.b, 0)
}

/// Une lumière éteinte reste visible en gris.
fn lit(c: Rgb) -> Color32 {
    blend(Color32::from_rgb(0x2A, 0x2F, 0x3E), c32(c), (c.r.max(c.g).max(c.b) as f32 / 90.0).min(1.0))
}

/// Une photo prise par l'utilisateur, prête à dessiner.
pub struct Shot {
    pub tex: TextureHandle,
    pub cfg: crate::photos::Photo,
}

thread_local!(static SHOTS: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<Shot>>> = Default::default());

/// Recharge les photos dont la version a changé.
pub fn load_shots(ctx: &Context, all: &std::collections::BTreeMap<String, crate::photos::Photo>) {
    SHOTS.with_borrow_mut(|m| {
        m.retain(|k, _| all.contains_key(k));
        for (k, cfg) in all {
            let old = m.get(k);
            if old.is_some_and(|o| o.cfg == *cfg) {
                continue;
            }
            let tex = match old.filter(|o| o.cfg.rev == cfg.rev) {
                Some(o) => o.tex.clone(),
                None => {
                    let img = image::open(crate::photos::path(k)).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(2, 2));
                    let img = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
                    ctx.load_texture(format!("photo-{k}"), img, TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR })
                }
            };
            m.insert(k.clone(), std::rc::Rc::new(Shot { tex, cfg: cfg.clone() }));
        }
    });
}

pub fn shot(v: &DevView) -> Option<std::rc::Rc<Shot>> {
    SHOTS.with_borrow(|m| m.get(&v.desc.key).cloned())
}

/// La photo, un peu assombrie, avec chaque lumière à la place choisie.
fn photo(p: &Painter, rect: Rect, v: &DevView, s: &Shot) {
    let r = fit(rect, s.cfg.ratio);
    let lit_up = v.frame.iter().any(|c| *c != Rgb::BLACK);
    let tint = if lit_up { Color32::from_gray(172) } else { Color32::from_gray(225) };
    let round = if s.cfg.cut > 0.0 { 0.0 } else { (r.height() * 0.05).min(14.0) };
    if s.cfg.cut > 0.0 {
        // Une ombre au sol, pour que l'objet détouré repose sur le bureau.
        let shade = epaint::Shadow { offset: [4, 8], blur: (r.height() * 0.10).min(40.0) as u8, spread: 0, color: Color32::from_black_alpha(120) };
        p.add(shade.as_shape(r.shrink2(r.size() * 0.10), (r.width().min(r.height()) * 0.3).min(120.0) as u8));
    }
    p.add(epaint::RectShape::filled(r, round, tint).with_texture(s.tex.id(), FULL));
    let blob = art(p.ctx()).blob.id();
    let size = s.cfg.glow * (r.width() * r.height()).sqrt();
    let clip = p.with_clip_rect(r.expand(if s.cfg.cut > 0.0 { size } else { 0.0 }).intersect(p.clip_rect()));
    for (i, l) in v.desc.leds.iter().enumerate() {
        let c = at(v, i);
        if c != Rgb::BLACK {
            let (x, y) = s.cfg.place(i, l.x, l.y);
            let q = r.lerp_inside(vec2(x, y));
            clip.image(blob, Rect::from_center_size(q, Vec2::splat(size * 2.0)), FULL, add(c, 0.55));
            clip.image(blob, Rect::from_center_size(q, Vec2::splat(size * 0.8)), FULL, add(c, 0.75));
        }
    }
}

/// Une photo du paquet, prête à dessiner.
struct Model {
    base: TextureHandle,
    light: TextureHandle,
    /// Dernière image où elle a servi : les plus anciennes sont libérées.
    used: u64,
}

/// Quelles lumières colorent chaque point de la photo, et pour combien.
struct Net {
    cols: usize,
    rows: usize,
    mix: Vec<[(u16, f32); BLEND]>,
    halo: Vec<(f32, f32, [(u16, f32); BLEND])>,
    /// Largeur d'un halo, en part de la hauteur : assez pour toucher ses voisins.
    bloom: f32,
    /// Force de chaque halo, selon leur nombre.
    force: f32,
}

const BLEND: usize = 5;
/// Photos gardées en mémoire graphique.
const KEPT: usize = 40;

enum Slot {
    Waiting,
    Ready(Model),
    Broken,
}

type Images = (usize, Result<(ColorImage, ColorImage), String>);

#[derive(Default)]
struct Gallery {
    pack: Option<std::sync::Arc<Pack>>,
    on: bool,
    frame: u64,
    slots: std::collections::HashMap<usize, Slot>,
    nets: std::collections::HashMap<(String, bool), std::rc::Rc<Net>>,
    ask: Option<std::sync::mpsc::Sender<usize>>,
    got: Option<std::sync::mpsc::Receiver<Images>>,
}

thread_local!(static GALLERY: std::cell::RefCell<Gallery> = Default::default());

/// Met en service le paquet de photos, ou le retire. Les images se lisent à part, à la demande.
pub fn use_pack(ctx: &Context, pack: Option<Pack>) {
    GALLERY.with_borrow_mut(|g| {
        let on = g.on;
        *g = Gallery { on, ..Default::default() };
        let Some(pack) = pack else { return };
        let pack = std::sync::Arc::new(pack);
        let ((ask, todo), (done, got)) = (std::sync::mpsc::channel::<usize>(), std::sync::mpsc::channel());
        let (from, ctx) = (pack.clone(), ctx.clone());
        std::thread::spawn(move || {
            for i in todo {
                let r = from.read(i).map(|(base, light)| {
                    let size = |i: &image::RgbaImage| [i.width() as usize, i.height() as usize];
                    // Alpha nul : la lumière s'ajoute à la photo.
                    let px = light.pixels().map(|p| Color32::from_rgba_premultiplied(p[0], p[0], p[0], 0)).collect();
                    (ColorImage::from_rgba_unmultiplied(size(&base), &base), ColorImage::new(size(&light), px))
                });
                if done.send((i, r)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        (g.pack, g.ask, g.got) = (Some(pack), Some(ask), Some(got));
    });
}

/// Nombre de photos et de modèles du paquet en service.
pub fn pack_size() -> Option<(usize, usize, bool)> {
    GALLERY.with_borrow(|g| g.pack.as_ref().map(|p| (p.photos.len(), p.models(), p.built_in)))
}

/// Une fois par image affichée : range les photos lues et libère les plus anciennes.
pub fn turn_gallery(ctx: &Context, on: bool) {
    GALLERY.with_borrow_mut(|g| {
        (g.on, g.frame) = (on, g.frame + 1);
        let opt = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
        let new: Vec<Images> = g.got.iter().flat_map(|r| r.try_iter()).collect();
        for (i, r) in new {
            let used = g.frame;
            g.slots.insert(i, r.map_or(Slot::Broken, |(a, b)| Slot::Ready(Model { base: ctx.load_texture(format!("modele-{i}"), a, opt), light: ctx.load_texture(format!("modele-{i}-lumiere"), b, opt), used })));
        }
        let mut ages: Vec<(u64, usize)> = g.slots.iter().filter_map(|(i, s)| if let Slot::Ready(m) = s { Some((m.used, *i)) } else { None }).collect();
        ages.sort_unstable();
        let extra = ages.len().saturating_sub(KEPT);
        for (used, i) in &ages[..extra] {
            if *used + 2 < g.frame {
                g.slots.remove(i);
            }
        }
    });
}

/// La photo du paquet qui montre cet appareil.
fn model_of(v: &DevView) -> Option<(std::sync::Arc<Pack>, usize)> {
    GALLERY.with_borrow(|g| {
        let p = g.pack.as_ref().filter(|_| g.on)?;
        let i = p.find(&v.desc.name)?;
        (!matches!(g.slots.get(&i), Some(Slot::Broken))).then(|| (p.clone(), i))
    })
}

/// L'appareil se montre-t-il en photo, la sienne ou celle du paquet ?
pub fn pictured(v: &DevView) -> bool {
    shot(v).is_some() || model_of(v).is_some()
}

/// Ce que montre la photo du paquet et son auteur, s'il y a quelque chose à en dire.
pub fn credit(v: &DevView) -> Option<String> {
    let (p, i) = model_of(v).filter(|_| shot(v).is_none())?;
    let e = &p.photos[i];
    let said: Vec<&str> = [e.note.as_str(), e.credit.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    (!said.is_empty()).then(|| said.join(", "))
}

fn weave(e: &Entry, v: &DevView, iso: bool) -> Net {
    let lamps = e.lamps(&v.desc, iso);
    let ratio = e.w as f32 / e.h as f32;
    let (cols, rows) = if e.quad.is_some() { (110, 44) } else if ratio > 1.0 { (56, 36) } else { (36, 56) };
    let blend = |x: f32, y: f32| {
        let mut best = [(0u16, 0.0f32); BLEND];
        for (led, a, b) in &lamps {
            let d = ((a - x) * ratio).powi(2) + (b - y).powi(2);
            let k = 1.0 / (d * d + 1e-7);
            if let Some(n) = (0..BLEND).find(|n| best[*n].1 < k) {
                best[n..].rotate_right(1);
                best[n] = (*led as u16, k);
            }
        }
        let sum: f32 = best.iter().map(|b| b.1).sum();
        best.iter_mut().for_each(|b| b.1 /= sum.max(1e-9));
        best
    };
    let mix = (0..=rows).flat_map(|j| (0..=cols).map(move |i| (i as f32 / cols as f32, j as f32 / rows as f32))).map(|(x, y)| blend(x, y)).collect();
    let mut rim = e.rim(&v.desc);
    // Une ou deux lumières isolées sont un logo, pas un contour.
    if rim.len() < 4 {
        rim.clear();
    }
    // Écart moyen entre un point du contour et son voisin : les halos se touchent sans faire de perles.
    let near = |a: &(f32, f32)| rim.iter().map(|b| ((a.0 - b.0) * ratio).hypot(a.1 - b.1)).filter(|d| *d > 0.005).fold(f32::MAX, f32::min).min(0.5);
    let gap = rim.iter().map(near).sum::<f32>() / rim.len().max(1) as f32;
    let bloom = (gap * 3.6).clamp(0.24, 0.9);
    Net { cols, rows, mix, halo: rim.iter().map(|(x, y)| (*x, *y, blend(*x, *y))).collect(), bloom, force: (1.1 * gap / bloom).min(0.34) }
}

/// La couleur d'un point : ses lumières les plus proches, mêlées.
fn mixed(v: &DevView, mix: &[(u16, f32)]) -> Rgb {
    let mut c = [0.0f32; 3];
    for (led, k) in mix {
        let l = at(v, *led as usize);
        for (a, b) in c.iter_mut().zip([l.r, l.g, l.b]) {
            *a += b as f32 * k;
        }
    }
    let [r, g, b] = c.map(|x| x.round() as u8);
    Rgb::new(r, g, b)
}

/// La photo du modèle, éclairée par ses vraies couleurs. Rend la place qu'elle occupe.
fn model(p: &Painter, rect: Rect, v: &DevView, pack: &Pack, i: usize, iso: bool) -> Rect {
    let e = &pack.photos[i];
    let r = fit(rect, e.w as f32 / e.h as f32);
    let ready = GALLERY.with_borrow_mut(|g| {
        let now = g.frame;
        if !g.slots.contains_key(&i) {
            g.slots.insert(i, Slot::Waiting);
            if let Some(a) = &g.ask {
                let _ = a.send(i);
            }
        }
        match g.slots.get_mut(&i) {
            Some(Slot::Ready(m)) => {
                m.used = now;
                let pair = (m.base.id(), m.light.id());
                let net = g.nets.entry((v.desc.name.clone(), iso)).or_insert_with(|| std::rc::Rc::new(weave(e, v, iso))).clone();
                Some((pair, net))
            }
            _ => None,
        }
    });
    let Some(((base, light), net)) = ready else { return r };
    let blob = art(p.ctx()).blob.id();
    let short = r.width().min(r.height());
    // L'ombre suit la silhouette de l'objet, étalée par quelques copies décalées.
    let d = (short * 0.018).clamp(1.0, 5.0);
    for (x, y) in [(0.4, 0.8), (1.0, 1.6), (-0.2, 1.8), (0.6, 2.6), (1.4, 2.8)] {
        p.image(base, r.translate(vec2(x, y) * d), FULL, Color32::from_black_alpha(46));
    }
    // Les lumières de contour débordent sur le bureau, derrière l'appareil.
    let size = r.height() * net.bloom;
    for (x, y, mix) in &net.halo {
        let c = mixed(v, mix);
        if c != Rgb::BLACK {
            p.image(blob, Rect::from_center_size(r.lerp_inside(vec2(*x, *y)), Vec2::splat(size)), FULL, add(c, net.force));
        }
    }
    let lit_up = v.frame.iter().any(|c| *c != Rgb::BLACK);
    p.image(base, r, FULL, Color32::from_gray(if lit_up { 212 } else { 235 }));
    if let Some([x0, y0, x1, y1]) = e.screen.filter(|_| v.desc.screen) {
        if let Some(t) = p.ctx().data(|d| d.get_temp::<TextureHandle>(Id::unique("oled"))) {
            let room = Rect::from_min_max(r.lerp_inside(vec2(x0, y0)), r.lerp_inside(vec2(x1, y1)));
            p.image(t.id(), fit(room, 128.0 / 40.0).scale_from_center(0.94), FULL, Color32::WHITE);
        }
    }
    if !lit_up {
        return r;
    }
    let mut m = Mesh::with_texture(light);
    let wide = net.cols + 1;
    for (n, mix) in net.mix.iter().enumerate() {
        let uv = pos2((n % wide) as f32 / net.cols as f32, (n / wide) as f32 / net.rows as f32);
        m.vertices.push(epaint::Vertex { pos: r.lerp_inside(uv.to_vec2()), uv, color: c32(mixed(v, mix)) });
    }
    for j in 0..net.rows {
        for i in 0..net.cols {
            let a = (j * wide + i) as u32;
            let b = a + wide as u32;
            m.add_triangle(a, a + 1, b);
            m.add_triangle(a + 1, b, b + 1);
        }
    }
    p.add(m);
    r
}

/// L'image d'un clavier : ses proportions, et la partie qui contient les touches.
pub struct Plan {
    pub aspect: f32,
    pub frame: Rect,
}

pub fn plan(v: Option<&DevView>, b: &'static Board, iso: bool) -> Plan {
    let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let Some((pack, i)) = v.and_then(model_of) {
        let e = &pack.photos[i];
        if let Some(spot) = e.spot().filter(|_| e.clear((b.w, b.h))) {
            // Sans le repose-poignets ni l'écran d'un portable, les touches sont plus grandes.
            let mut r = Rect::NOTHING;
            for k in b.keys(iso) {
                for (x, y) in [(k.x, k.y), (k.x + k.w, k.y), (k.x, k.y + k.h), (k.x + k.w, k.y + k.h)] {
                    r.extend_with(Pos2::from(spot(x / b.w, y / b.h)));
                }
            }
            let m = r.width() * 0.6 / b.w;
            let aspect = e.w as f32 / e.h as f32;
            return Plan { aspect, frame: r.expand2(vec2(m, m * aspect)).intersect(all) };
        }
    }
    Plan { aspect: board_aspect(b), frame: all }
}

type Where = Box<dyn Fn(f32, f32) -> Pos2>;

/// Dessine le clavier entier dans `r` : sa photo, sinon le dessin, sinon un clavier neutre.
/// Rend la place de chaque touche, et de quoi situer un point du plan.
pub fn board_in(p: &Painter, r: Rect, v: Option<&DevView>, b: &'static Board, iso: bool) -> (Vec<super::loupe::Placed>, Where) {
    let photo = v.and_then(|v| Some((v, model_of(v)?))).filter(|(_, (pack, i))| pack.photos[*i].clear((b.w, b.h)));
    let (at, gap): (Where, f32) = match (photo, v) {
        (Some((v, (pack, i))), _) => {
            let r = model(p, r, v, &pack, i, iso);
            let (w, h) = (b.w, b.h);
            (Box::new(move |x, y| pack.photos[i].spot().map_or(r.center(), |s| r.lerp_inside(Vec2::from(s(x / w, y / h))))), 0.03)
        }
        (None, v) => {
            match v {
                Some(v) => {
                    keyboard(p, r, v, b, iso);
                }
                None => {
                    p.rect(r, 16, CARD, Stroke::new(1.0, LINE), StrokeKind::Inside);
                }
            }
            let (r, u) = (fit(r, board_aspect(b)), fit(r, board_aspect(b)).width() / (b.w + 0.7));
            (Box::new(move |x, y| r.min + vec2(x + 0.35, y + 0.35) * u), 0.035)
        }
    };
    let place = |k: &'static Key| {
        let (x0, y0, x1, y1) = (k.x + gap, k.y + gap, k.x + k.w - gap, k.y + k.h - gap);
        super::loupe::Placed { key: k, quad: [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)] }
    };
    (b.keys(iso).iter().map(place).collect(), at)
}

pub fn device(ui: &Ui, rect: Rect, v: &DevView, iso: bool) {
    let p = ui.painter();
    if let Some(s) = shot(v) {
        return photo(p, rect, v, &s);
    }
    if let Some((pack, i)) = model_of(v) {
        model(p, rect, v, &pack, i, iso);
        return;
    }
    drawn(p, rect, v, iso);
}

/// Le dessin d'OpenPeriph, même si une photo existe.
fn drawn(p: &Painter, rect: Rect, v: &DevView, iso: bool) {
    match (v.desc.layout, v.desc.kind) {
        (Layout::Keys(b), _) => {
            keyboard(p, rect, v, b, iso);
        }
        (Layout::Points { .. }, _) => points(p, rect, v),
        (_, DeviceKind::Mouse) => mouse(p, rect, v),
        (_, DeviceKind::Headset) => headset(p, rect, v),
        (_, DeviceKind::Mousepad) => mat(p, rect, v),
        (_, DeviceKind::Motherboard) => board(p, rect, v),
        (_, DeviceKind::Gpu) => gpu(p, rect, v),
        (_, DeviceKind::Gamepad) => pad(p, rect, v),
        (_, DeviceKind::Speaker) => speaker(p, rect, v, None),
        (_, DeviceKind::Microphone) => micro(p, rect, v),
        (Layout::Grid { rows, cols }, _) => grid(p, rect, v, rows, cols),
        _ => grid(p, rect, v, 1, v.desc.leds.len().max(1)),
    }
}

/// Rapport largeur / hauteur naturel.
pub fn aspect(v: &DevView) -> f32 {
    if let Some(s) = shot(v) {
        return s.cfg.ratio;
    }
    if let Some((p, i)) = model_of(v) {
        return p.photos[i].w as f32 / p.photos[i].h as f32;
    }
    match (v.desc.layout, v.desc.kind) {
        (Layout::Keys(b), _) => (b.w + 0.7) / (b.h + 0.7),
        (Layout::Points { ratio }, _) => ratio,
        (_, DeviceKind::Mouse) => MOUSE_ASPECT,
        (_, DeviceKind::Headset) => HEADSET_ASPECT,
        (_, DeviceKind::Mousepad) => formes::mat(&v.desc.name),
        (_, DeviceKind::Motherboard) => BOARD_ASPECT,
        (_, DeviceKind::Gpu) => GPU_ASPECT,
        (_, DeviceKind::Gamepad) => PAD_ASPECT,
        (_, DeviceKind::Speaker) if formes::soundbar(&v.desc.name) => BAR_ASPECT,
        (_, DeviceKind::Speaker) => PAIR_ASPECT,
        (_, DeviceKind::Microphone) => MIC_ASPECT,
        _ => 2.0,
    }
}

pub fn fit(rect: Rect, aspect: f32) -> Rect {
    let w = rect.width().min(rect.height() * aspect);
    Rect::from_center_size(rect.center(), vec2(w, w / aspect))
}

/// Proportions du clavier dessiné, sans tenir compte d'une photo.
pub fn board_aspect(b: &Board) -> f32 {
    (b.w + 0.7) / (b.h + 0.7)
}

/// Dessine le clavier et retourne chaque touche avec sa place.
pub fn keyboard(p: &Painter, rect: Rect, v: &DevView, b: &'static Board, iso: bool) -> Vec<(&'static Key, Rect)> {
    let rect = fit(rect, board_aspect(b));
    let u = rect.width() / (b.w + 0.7);
    let o = rect.min + vec2(0.35 * u, 0.35 * u);
    let art = art(p.ctx());
    // Les lumières de contour brillent sous le châssis.
    // Plus elles sont nombreuses, plus elles se fondent en un seul filet.
    let bead = (2.0 * (b.w + b.h) / b.glow.len().max(1) as f32 * 1.9).clamp(1.3, 5.0);
    for (i, x, y) in &b.glow {
        let c = at(v, *i);
        if c != Rgb::BLACK {
            let q = o + vec2(*x, *y) * u;
            p.image(art.blob.id(), Rect::from_center_size(q, Vec2::splat(u * 3.0)), FULL, add(c, 0.75));
        }
    }
    if v.desc.screen && b.numpad() {
        // Le rendu avec écran et molette a une marge pour son ombre : 8,15 unités de haut.
        let size = art.chassis.base.resolution_vec2() * (8.15 * u / art.chassis.base.resolution_vec2().y);
        p.image(art.chassis.base.id(), Rect::from_center_size(rect.center(), size), FULL, Color32::WHITE);
        if let Some(t) = p.ctx().data(|d| d.get_temp::<TextureHandle>(Id::unique("oled"))) {
            let r = Rect::from_center_size(rect.min + vec2(20.15 * u, 0.85 * u), vec2(2.14, 0.67) * u);
            p.image(t.id(), r, FULL, Color32::WHITE);
        }
    } else {
        // Châssis nu, étiré aux dimensions du modèle sans déformer ses coins.
        let size = art.chassis_tkl.base.resolution_vec2();
        let k = 8.15 / size.y;
        let over = vec2((size.x * k - 18.95) / 2.0, 0.6);
        let mut m = Mesh::with_texture(art.chassis_tkl.base.id());
        let (mx, my) = (over.x + 1.4, over.y + 1.4);
        slice(&mut m, rect.expand2(over * u), vec2(mx, my) * u, vec2(mx / (size.x * k), my / 8.15));
        p.add(m);
    }
    for (i, x, y) in &b.glow {
        let c = at(v, *i);
        if c != Rgb::BLACK {
            // Un trait de lumière sur la tranche.
            let q = rect.min + vec2(*x / b.w * rect.width(), *y / b.h * rect.height());
            p.image(art.blob.id(), Rect::from_center_size(q, Vec2::splat(u * bead)), FULL, add(c, 0.55));
        }
    }
    let keys = b.keys(iso);
    let place = |k: &Key| Rect::from_min_size(o + vec2(k.x * u, k.y * u), vec2(k.w * u, k.h * u)).shrink(u * 0.035);
    // Lumière qui se répand sur le plateau, sous les touches
    for k in keys {
        let (r, c) = (place(k), at(v, k.led));
        if c != Rgb::BLACK {
            p.image(art.blob.id(), r.expand(u * 0.62), FULL, add(c, 0.60));
            p.rect_filled(r.expand(u * 0.02), u * 0.12, add(c, 0.55));
        }
    }
    let mut caps = Mesh::with_texture(art.touche.base.id());
    let mut tint = Mesh::with_texture(art.touche.base.id());
    for k in keys {
        let edge = u * 0.33f32.min(k.h * 0.4);
        nine(&mut caps, place(k), edge, Color32::WHITE);
        let c = at(v, k.led);
        if c != Rgb::BLACK {
            nine(&mut tint, place(k), edge, add(c, 0.42));
        }
    }
    p.add(caps);
    p.add(tint);
    keys.iter()
        .map(|k| {
            let r = place(k);
            let long = k.label.chars().count() > 2;
            if u > 17.0 && !(long && u < 25.0) {
                let col = lit(at(v, k.led));
                let top = Rect::from_min_max(r.min + vec2(u * 0.10, u * 0.06), r.max - vec2(u * 0.10, u * 0.16 * k.h.min(1.0)));
                let size = u * if long { 0.215 } else if k.h < 0.7 { 0.24 } else { 0.36 };
                p.text(top.center(), Align2::CENTER_CENTER, k.label, semi(size), blend(col, Color32::WHITE, 0.55));
            }
            (k, r)
        })
        .collect()
}

/// Étire une image en gardant ses coins intacts. `edge` : coin à l'écran, `uv` : coin dans l'image.
fn slice(m: &mut Mesh, r: Rect, edge: Vec2, uv: Vec2) {
    let xs = [(r.left(), 0.0), (r.left() + edge.x, uv.x), (r.right() - edge.x, 1.0 - uv.x), (r.right(), 1.0)];
    let ys = [(r.top(), 0.0), (r.top() + edge.y, uv.y), (r.bottom() - edge.y, 1.0 - uv.y), (r.bottom(), 1.0)];
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            m.add_rect_with_uv(Rect::from_min_max(pos2(x[0].0, y[0].0), pos2(x[1].0, y[1].0)), Rect::from_min_max(pos2(x[0].1, y[0].1), pos2(x[1].1, y[1].1)), Color32::WHITE);
        }
    }
}

/// Étire le rendu d'une touche sans déformer ses bords.
fn nine(m: &mut Mesh, r: Rect, edge: f32, tint: Color32) {
    let (a, b, k) = (0.05f32, 0.95f32, 0.33f32);
    let xs = [(r.left(), a), (r.left() + edge, a + (b - a) * k), (r.right() - edge, b - (b - a) * k), (r.right(), b)];
    let ys = [(r.top(), a), (r.top() + edge, a + (b - a) * k), (r.bottom() - edge, b - (b - a) * k), (r.bottom(), b)];
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            m.add_rect_with_uv(Rect::from_min_max(pos2(x[0].0, y[0].0), pos2(x[1].0, y[1].0)), Rect::from_min_max(pos2(x[0].1, y[0].1), pos2(x[1].1, y[1].1)), tint);
        }
    }
}

fn grid(p: &Painter, rect: Rect, v: &DevView, rows: usize, cols: usize) {
    let s = (rect.width() / cols as f32).min(rect.height() / rows as f32).min(46.0);
    let size = vec2(s * cols as f32, s * rows as f32);
    let r0 = Rect::from_center_size(rect.center(), size);
    p.rect_filled(r0.expand(8.0), 10, Color32::from_rgb(0x1E, 0x21, 0x2C));
    for i in 0..rows * cols {
        let r = Rect::from_min_size(r0.min + vec2((i % cols) as f32 * s, (i / cols) as f32 * s), Vec2::splat(s)).shrink(s * 0.08);
        p.rect_filled(r, s * 0.18, lit(at(v, i)));
    }
}

/// Appareil qui décrit lui-même la place de ses lumières.
fn points(p: &Painter, rect: Rect, v: &DevView) {
    let r = fit(rect.shrink(10.0), aspect(v));
    let art = art(p.ctx());
    p.rect_filled(r.expand(8.0), 16, Color32::from_rgb(0x1E, 0x21, 0x2C));
    let d = (r.area() / v.desc.leds.len().max(1) as f32).sqrt().clamp(5.0, 34.0) * 0.36;
    let inner = r.shrink(d);
    for halo in [true, false] {
        for (i, l) in v.desc.leds.iter().enumerate() {
            let c = inner.min + vec2(l.x * inner.width(), l.y * inner.height());
            if halo {
                p.image(art.blob.id(), Rect::from_center_size(c, Vec2::splat(d * 5.0)), FULL, add(at(v, i), 0.35));
            } else {
                p.circle_filled(c, d, lit(at(v, i)));
            }
        }
    }
}

fn mouse(p: &Painter, rect: Rect, v: &DevView) {
    use formes::{Mouse, Part};
    let a = art(p.ctx());
    let (shape, size) = formes::mouse(&v.desc.name);
    let rect = fit(rect, MOUSE_ASPECT);
    let rect = Rect::from_center_size(rect.center(), rect.size() * size.min(1.0));
    // Couleur de chaque partie : sa lumière, ou la plus proche si le modèle n'en a pas là.
    let mut part = [None::<Rgb>; 3];
    let mut rim = vec![];
    for (i, l) in v.desc.leds.iter().enumerate() {
        let c = at(v, i);
        match formes::part(&l.name) {
            Part::Wheel => part[0] = part[0].or(Some(c)),
            Part::Logo => part[1] = part[1].or(Some(c)),
            Part::Grid => part[2] = part[2].or(Some(c)),
            Part::Rim => rim.push((l.x, l.y, c)),
        }
    }
    // Les bandes latérales débordent sur la table, sous la souris.
    for (x, y, c) in rim {
        if c != Rgb::BLACK {
            let q = rect.lerp_inside(vec2(0.5 + (x - 0.5) * 0.78, y * 0.86 + 0.06));
            p.image(a.blob.id(), Rect::from_center_size(q, Vec2::splat(rect.width() * 0.52)), FULL, add(c, 0.80));
        }
    }
    let colors = part.map(Option::unwrap_or_default);
    let s = match shape {
        Mouse::Winged => &a.ailee,
        Mouse::Even => &a.symetrique,
        Mouse::Holes => &a.ajouree,
        Mouse::Grid | Mouse::GridLeft => &a.pave,
        Mouse::Ergo => &a.ergo,
    };
    // L'image est plus large que la souris : elle porte aussi son ombre et son fil.
    let w = s.base.resolution_vec2();
    let r = Rect::from_center_size(rect.center(), vec2(rect.height() * w.x / w.y, rect.height()) * 1.06);
    let uv = if shape == Mouse::GridLeft { Rect::from_min_max(pos2(1.0, 0.0), pos2(0.0, 1.0)) } else { FULL };
    sprite_uv(p, r, s, &colors[..s.lights.len().min(3)], uv);
}

fn headset(p: &Painter, rect: Rect, v: &DevView) {
    use formes::Headset;
    let a = art(p.ctx());
    let r = fit(rect, HEADSET_ASPECT);
    let last = v.desc.leds.len().saturating_sub(1);
    let (s, colors) = match formes::headset(&v.desc.name) {
        Headset::Ring => (&a.anneau, vec![at(v, 0), at(v, last)]),
        Headset::Arch => (&a.arceau, vec![at(v, 0), at(v, last)]),
        // Neuf lumières autour des oreillettes, puis les oreilles.
        Headset::Cat if last > 3 => (&a.chat, vec![at(v, 0), at(v, last - 1), at(v, last), at(v, last)]),
        Headset::Cat => (&a.chat, (0..4).map(|i| at(v, i.min(last))).collect()),
    };
    let w = s.base.resolution_vec2();
    sprite(p, Rect::from_center_size(r.center(), vec2(r.height() * w.x / w.y, r.height()) * 1.04), s, &colors);
}

/// Couleur d'un point de l'appareil : ses lumières les plus proches, mêlées.
fn near(v: &DevView, x: f32, y: f32, keep: impl Fn(&crate::device::Led) -> bool) -> Rgb {
    let mut acc = [0.0f32; 4];
    for (i, l) in v.desc.leds.iter().enumerate().filter(|(_, l)| keep(l)) {
        let d = (l.x - x).powi(2) + (l.y - y).powi(2);
        let (k, c) = (1.0 / (d * d + 1e-3), at(v, i));
        for (a, b) in acc.iter_mut().zip([c.r as f32, c.g as f32, c.b as f32, 1.0]) {
            *a += b * k;
        }
    }
    let n = acc[3].max(1e-6);
    Rgb::new((acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8)
}

fn micro(p: &Painter, rect: Rect, v: &DevView) {
    let colors = [0.12, 0.5, 0.88].map(|y| near(v, 0.5, y, |_| true));
    sprite(p, fit(rect, MIC_ASPECT), &art(p.ctx()).micro, &colors);
}

/// Deux enceintes ou une barre. `half` : seulement celle de gauche (faux) ou de droite (vrai).
fn speaker(p: &Painter, rect: Rect, v: &DevView, half: Option<bool>) {
    let a = art(p.ctx());
    if formes::soundbar(&v.desc.name) {
        let r = fit(rect, BAR_ASPECT);
        let n = v.desc.leds.len().max(1);
        // La lumière sort par-dessous et s'étale sur la table.
        for (i, l) in v.desc.leds.iter().enumerate() {
            let c = at(v, i);
            if c != Rgb::BLACK {
                let q = r.lerp_inside(vec2(0.10 + 0.80 * l.x, 0.74));
                let w = (r.width() * 1.9 / n as f32).max(r.height() * 0.5);
                p.image(a.blob.id(), Rect::from_center_size(q, vec2(w, r.height() * 0.85)), FULL, add(c, 0.75));
            }
        }
        return sprite(p, r, &a.barre, &[]);
    }
    let zone = |right: bool, foot: bool| near(v, if right { 0.85 } else { 0.15 }, if foot { 0.95 } else { 0.35 }, |l| (l.x > 0.5) == right && (l.y > 0.6) == foot);
    let colors = [zone(false, true), zone(false, false), zone(true, true), zone(true, false)];
    match half {
        None => sprite(p, fit(rect, PAIR_ASPECT), &a.enceintes, &colors),
        Some(right) => {
            let x = if right { 0.5 } else { 0.0 };
            sprite_uv(p, fit(rect, PAIR_ASPECT / 2.0), &a.enceintes, &colors, Rect::from_min_max(pos2(x, 0.0), pos2(x + 0.5, 1.0)));
        }
    }
}

/// Carte mère : chaque zone lumineuse à peu près à sa place, dans l'ordre du pilote.
fn board(p: &Painter, rect: Rect, v: &DevView) {
    // Le dessin montre six endroits ; chacun prend la lumière la plus proche, s'il y en a une.
    const SPOTS: [(f32, f32); 6] = [(0.1, 0.2), (0.45, 0.3), (0.5, 0.65), (0.9, 0.5), (0.7, 0.05), (0.7, 0.95)];
    let colors = SPOTS.map(|(x, y)| {
        let far = |l: &crate::device::Led| (l.x - x).hypot(l.y - y);
        let near = v.desc.leds.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1)));
        near.filter(|(_, l)| far(l) < 0.25).map_or(Rgb::BLACK, |(i, _)| at(v, i))
    });
    sprite(p, fit(rect, BOARD_ASPECT), &art(p.ctx()).carte, &colors);
}

/// Couleur vraiment montrée par la barre : un mod ou la batterie peut la changer.
fn pad(p: &Painter, rect: Rect, v: &DevView) {
    let (r, live) = (fit(rect, PAD_ASPECT), crate::manette::service::vue(&v.desc.key));
    let dark = at(v, 0) == Rgb::BLACK;
    let c = live.as_ref().filter(|_| !dark).map_or(at(v, 0), |l| l.couleur);
    pad_body(p, r, c, live.map_or(0, |l| l.voyants));
}

fn pad_body(p: &Painter, r: Rect, c: Rgb, players: u8) {
    let a = art(p.ctx());
    let k = r.width() / 1120.0;
    // La barre éclaire aussi la table, de chaque côté du pavé.
    p.image(a.blob.id(), Rect::from_center_size(r.min + vec2(560.0, 190.0) * k, vec2(760.0, 420.0) * k), FULL, add(c, 0.16));
    sprite(p, r, &a.manette, &[c]);
    for i in (0..5).filter(|i| players >> i & 1 != 0) {
        let o = r.min + vec2(523.5 + i as f32 * 18.2, 314.0) * k;
        p.image(a.blob.id(), Rect::from_center_size(o, Vec2::splat(44.0 * k)), FULL, Color32::from_white_alpha(70));
        p.circle_filled(o, 4.2 * k, Color32::WHITE);
    }
}

/// La manette en direct : boutons enfoncés, sticks, doigts et gâchettes.
pub fn pad_live(p: &Painter, r: Rect, v: &crate::manette::lien::Vue, effets: &[crate::manette::gachettes::Effet; 2]) {
    use crate::manette::entree::{self, Bouton::*};
    pad_body(p, r, v.couleur, v.voyants);
    let k = r.width() / 1120.0;
    let o = |x: f32, y: f32| r.min + vec2(x, y) * k;
    let held = entree::lire(&v.etat);
    let on = |b: entree::Bouton| held & b.mask() != 0;
    let hot = accent();
    // Symboles des quatre boutons, puis leur lueur.
    for (b, x, y) in [(Triangle, 865.5, 183.0), (Rond, 926.0, 242.0), (Croix, 865.5, 302.0), (Carre, 806.0, 242.0)] {
        let c = o(x, y);
        if on(b) {
            p.circle_filled(c, 27.0 * k, hot);
        }
        let s = Stroke::new((2.6 * k).max(1.0), if on(b) { on_accent() } else { Color32::from_gray(150) });
        let q = 10.5 * k;
        match b {
            Croix => {
                p.line_segment([c + vec2(-q, -q) * 0.85, c + vec2(q, q) * 0.85], s);
                p.line_segment([c + vec2(-q, q) * 0.85, c + vec2(q, -q) * 0.85], s);
            }
            Rond => {
                p.circle_stroke(c, q, s);
            }
            Carre => {
                p.rect_stroke(Rect::from_center_size(c, Vec2::splat(q * 1.8)), 1, s, StrokeKind::Middle);
            }
            _ => {
                p.add(Shape::closed_line(vec![c + vec2(0.0, -q * 1.05), c + vec2(q, q * 0.72), c + vec2(-q, q * 0.72)], s));
            }
        }
    }
    for (b, x, y, w, h) in [
        (Haut, 253.5, 204.0, 32.0, 32.0), (Bas, 253.5, 281.0, 32.0, 32.0), (Gauche, 215.0, 243.0, 32.0, 32.0), (Droite, 292.0, 243.0, 32.0, 32.0),
        (Create, 367.5, 156.0, 14.0, 28.0), (Options, 752.5, 156.0, 14.0, 28.0), (Ps, 560.0, 407.0, 34.0, 34.0), (Micro, 560.0, 442.0, 32.0, 10.0),
        (L1, 270.0, 112.0, 150.0, 34.0), (R1, 850.0, 112.0, 150.0, 34.0),
    ] {
        if on(b) {
            p.rect_filled(Rect::from_center_size(o(x, y), vec2(w, h) * k), (w.min(h) * 0.45 * k) as u8, hot);
        }
    }
    // Sticks : le rond suit le pouce.
    for (i, x, b) in [(0usize, 403.5, L3), (2, 716.5, R3)] {
        let c = o(x, 386.0);
        let d = vec2(v.etat[i] as f32 - 128.0, v.etat[i + 1] as f32 - 128.0) / 128.0;
        let moved = d.length() > 0.08;
        if moved || on(b) {
            p.circle_stroke(c, 62.0 * k, Stroke::new(2.0, hot.gamma_multiply(0.5)));
        }
        p.circle_filled(c + d * 34.0 * k, 13.0 * k, if on(b) { Color32::WHITE } else if moved { hot } else { Color32::from_gray(90) });
    }
    // Pavé : chaque doigt.
    let t = Rect::from_min_max(o(408.0, 130.0), o(722.0, 292.0));
    if held & (PaveClicGauche.mask() | PaveClicCentre.mask() | PaveClicDroite.mask() | DeuxDoigtsClic.mask()) != 0 {
        p.rect_stroke(t, 6, Stroke::new(2.0, hot), StrokeKind::Inside);
    }
    for (_, x, y) in (0..2).filter_map(|i| entree::doigt(&v.etat, i)) {
        let c = t.min + vec2(x as f32 / entree::TOUCH_W as f32, y as f32 / entree::TOUCH_H as f32).clamp(Vec2::ZERO, Vec2::splat(1.0)) * t.size();
        p.circle_filled(c, 16.0 * k, hot.gamma_multiply(0.35));
        p.circle_filled(c, 7.0 * k, hot);
    }
    // Gâchettes : une barre de chaque côté, avec la zone dure en clair.
    for (i, x) in [(0usize, 40.0), (1, 1080.0)] {
        let b = Rect::from_center_size(o(x, 250.0), vec2(16.0, 300.0) * k);
        p.rect_filled(b, 6, Color32::from_black_alpha(120));
        for (n, f) in effets[i].curve().iter().enumerate().filter(|f| *f.1 > 0) {
            let y = b.top() + b.height() * n as f32 / 10.0;
            p.rect_filled(Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), b.height() / 10.0 - 1.0)), 2, hot.gamma_multiply(0.10 + *f as f32 * 0.04));
        }
        let pull = v.etat[4 + i] as f32 / 255.0;
        if pull > 0.0 {
            p.rect_filled(Rect::from_min_size(b.min, vec2(b.width(), b.height() * pull)), 6, hot);
        }
        p.text(pos2(b.center().x, b.bottom() + 16.0 * k), Align2::CENTER_CENTER, ["L2", "R2"][i], semi((18.0 * k).max(11.0)), DIM);
    }
}

/// Carte graphique : trois segments sur la tranche et deux traits. Une seule lumière les allume tous.
fn gpu(p: &Painter, rect: Rect, v: &DevView) {
    let n = v.desc.leds.len().max(1);
    sprite(p, fit(rect, GPU_ASPECT), &art(p.ctx()).graphique, &std::array::from_fn::<Rgb, 5, _>(|i| at(v, i % n)));
}

const MOUSE_ASPECT: f32 = 0.72;
const HEADSET_ASPECT: f32 = 0.98;
const BOARD_ASPECT: f32 = 400.0 / 474.0;
const GPU_ASPECT: f32 = 1160.0 / 540.0;
pub const PAD_ASPECT: f32 = 1120.0 / 777.0;
const MIC_ASPECT: f32 = 560.0 / 860.0;
const PAIR_ASPECT: f32 = 1080.0 / 782.0;
const BAR_ASPECT: f32 = 1200.0 / 280.0;

fn mat(p: &Painter, rect: Rect, v: &DevView) {
    let rad = (rect.height() * 0.07).max(5.0);
    let shadow = epaint::Shadow { offset: [3, 7], blur: 18, spread: 1, color: Color32::from_black_alpha(150) };
    p.add(shadow.as_shape(rect, rad as u8));
    p.rect_filled(rect, rad, Color32::from_rgb(0x13, 0x15, 0x1D));
    // Tissu, puis lumière du studio en haut à gauche
    let a = art(p.ctx());
    let cloth = rect.shrink(4.0);
    let uv = Rect::from_min_size(Pos2::ZERO, cloth.size() / 128.0);
    p.add(epaint::RectShape::filled(cloth, rad - 3.0, Color32::WHITE).with_texture(a.tissu.id(), uv));
    p.with_clip_rect(rect.intersect(p.clip_rect())).image(a.blob.id(), Rect::from_center_size(rect.lerp_inside(vec2(0.3, 0.2)), rect.size() * 1.7), FULL, Color32::from_rgba_premultiplied(15, 17, 24, 0));
    let n = v.desc.leds.len();
    // Contour échantillonné : chaque point prend la couleur de la lumière la plus proche.
    let color = |x: f32, y: f32| -> Color32 {
        if n == 1 {
            return lit(at(v, 0));
        }
        let mut acc = [0.0f32; 4];
        for (i, l) in v.desc.leds.iter().enumerate() {
            let d = (l.x - x).powi(2) + (l.y - y).powi(2);
            let k = 1.0 / (d * d + 1e-4);
            let c = at(v, i);
            for (a, b) in acc.iter_mut().zip([c.r as f32, c.g as f32, c.b as f32, 1.0]) {
                *a += b * k;
            }
        }
        lit(Rgb::new((acc[0] / acc[3]) as u8, (acc[1] / acc[3]) as u8, (acc[2] / acc[3]) as u8))
    };
    let inner = rect.shrink(1.5);
    let mut pts: Vec<Pos2> = vec![];
    for (cx, cy, a0) in [
        (inner.right() - rad, inner.top() + rad, -90.0f32),
        (inner.right() - rad, inner.bottom() - rad, 0.0),
        (inner.left() + rad, inner.bottom() - rad, 90.0),
        (inner.left() + rad, inner.top() + rad, 180.0),
    ] {
        for i in 0..=5 {
            pts.push(pos2(cx, cy) + Vec2::angled((a0 + i as f32 * 18.0).to_radians()) * rad);
        }
    }
    pts.push(pts[0]);
    // Un seul maillage par couche : aucun raccord visible entre les segments.
    let mut path: Vec<Pos2> = vec![];
    for s in pts.windows(2) {
        let steps = ((s[1] - s[0]).length() / 12.0).ceil().max(1.0) as usize;
        path.extend((0..steps).map(|i| s[0].lerp(s[1], i as f32 / steps as f32)));
    }
    path.dedup_by(|a, b| a.distance(*b) < 0.05);
    let len = path.len();
    let ring: Vec<(Pos2, Vec2, Color32)> = (0..len)
        .map(|i| {
            let d = (path[(i + 1) % len] - path[(i + len - 1) % len]).normalized();
            let q = path[i];
            (q, d.rot90(), color((q.x - rect.left()) / rect.width(), (q.y - rect.top()) / rect.height()))
        })
        .collect();
    // Les lueurs s'ajoutent au tissu ; le trait central le recouvre.
    let soft = |c: Color32, k: f32| if k >= 1.0 { c } else { let g = c.gamma_multiply(k); Color32::from_rgba_premultiplied(g.r(), g.g(), g.b(), 0) };
    let band = |inner: f32, outer: f32, ca: f32, cb: f32| {
        let mut m = Mesh::default();
        for i in 0..=len {
            let (q, nrm, c) = ring[i % len];
            m.colored_vertex(q + nrm * inner, soft(c, ca));
            m.colored_vertex(q + nrm * outer, soft(c, cb));
            if i > 0 {
                let k = (i * 2) as u32;
                m.add_triangle(k - 2, k - 1, k);
                m.add_triangle(k - 1, k, k + 1);
            }
        }
        p.add(m);
    };
    band(-1.0, -(rad * 0.95), 0.32, 0.0);
    band(-1.0, -9.0, 0.45, 0.0);
    band(1.0, 20.0, 0.30, 0.0);
    band(1.0, 8.0, 0.40, 0.0);
    band(-1.7, 1.7, 1.0, 1.0);
}

/// Le plateau de noyer, cadré pour remplir `rect`.
pub fn wood(p: &Painter, rect: Rect, round: f32) {
    let t = &art(p.ctx()).bureau;
    let (w, k) = (t.resolution_vec2(), rect.width() / rect.height());
    let (iw, ih) = if k > w.x / w.y { (1.0, w.x / w.y / k) } else { (k * w.y / w.x, 1.0) };
    let uv = Rect::from_min_size(pos2(0.0, (1.0 - ih) * 0.25), vec2(iw, ih));
    p.add(epaint::RectShape::filled(rect, round, Color32::WHITE).with_texture(t.id(), uv));
}

/// Petit coin de bureau, pour montrer un appareil seul.
pub fn table(p: &Painter, rect: Rect) {
    wood(p, rect, 16.0);
    p.rect_stroke(rect, 16, Stroke::new(1.0, Color32::from_white_alpha(16)), StrokeKind::Inside);
}

fn soft(c: Color32, k: f32) -> Color32 {
    let g = c.gamma_multiply(k);
    Color32::from_rgba_premultiplied(g.r(), g.g(), g.b(), 0)
}

/// L'air de la pièce : la fenêtre entière prend la lumière des appareils.
pub fn backdrop(p: &Painter, r: Rect, air: &[Color32; 3]) {
    let mut m = Mesh::default();
    for (y, c) in [(r.top(), Color32::from_rgb(0x13, 0x15, 0x20)), (r.bottom(), Color32::from_rgb(0x08, 0x09, 0x0E))] {
        m.colored_vertex(pos2(r.left(), y), c);
        m.colored_vertex(pos2(r.right(), y), c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    p.add(m);
    let blob = art(p.ctx()).blob.id();
    for (i, c) in air.iter().enumerate() {
        let x = [0.06, 0.52, 0.98][i];
        p.image(blob, Rect::from_center_size(r.lerp_inside(vec2(x, -0.04)), vec2(r.width() * 0.95, r.height() * 1.25)), FULL, soft(*c, 0.26));
        p.image(blob, Rect::from_center_size(r.lerp_inside(vec2(1.0 - x, 1.08)), vec2(r.width() * 0.8, r.height() * 0.75)), FULL, soft(*c, 0.13));
    }
}

/// Couleur moyenne à gauche, au centre et à droite du bureau.
pub fn air(devs: &[DevView]) -> [Color32; 3] {
    let mut sum = [[0.0f32; 4]; 3];
    for v in devs.iter().filter(|d| d.desc.kind != DeviceKind::Lamp && !d.desc.leds.is_empty()) {
        let [x, _, w, _] = crate::engine::desk(v.desc.kind);
        let part = 1.0 / v.desc.leds.len() as f32;
        for (i, l) in v.desc.leds.iter().enumerate() {
            let c = at(v, i);
            let s = &mut sum[(((x + l.x * w) * 3.0) as usize).min(2)];
            for (a, b) in s.iter_mut().zip([c.r as f32, c.g as f32, c.b as f32, 1.0]) {
                *a += b * part;
            }
        }
    }
    let whole = sum.iter().fold([0.0; 4], |a: [f32; 4], s| std::array::from_fn(|i| a[i] + s[i]));
    sum.map(|s| {
        let s = if s[3] > 0.0 { s } else { whole };
        let n = s[3].max(1e-3);
        Color32::from_rgb((s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8)
    })
}

/// Le bureau en grand, bord à bord, baigné par la lumière en cours. Retourne la place de
/// chaque appareil dessiné, du dessus vers le dessous.
pub fn scene(ui: &Ui, rect: Rect, devs: &[DevView], iso: bool, air: &[Color32; 3]) -> Vec<(usize, Rect)> {
    let p = &ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    wood(p, rect, 0.0);
    let blob = art(p.ctx()).blob.id();
    for (i, c) in air.iter().enumerate() {
        let x = [0.12, 0.5, 0.9][i];
        p.image(blob, Rect::from_center_size(rect.lerp_inside(vec2(x, 0.62)), vec2(rect.width() * 0.8, rect.height() * 1.5)), FULL, soft(*c, 0.20));
    }
    // Le plateau s'assombrit vers les bords, où se posent les textes.
    for (y0, y1, a0, a1) in [(rect.top(), rect.top() + 60.0, 130, 0), (rect.bottom() - 90.0, rect.bottom(), 0, 190)] {
        let mut m = Mesh::default();
        for (y, a) in [(y0, a0), (y1, a1)] {
            m.colored_vertex(pos2(rect.left(), y), Color32::from_black_alpha(a));
            m.colored_vertex(pos2(rect.right(), y), Color32::from_black_alpha(a));
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(m);
    }
    place(ui, p, fit(Rect::from_min_max(rect.min + vec2(44.0, 30.0), rect.max - vec2(44.0, 46.0)), 2.12), devs, iso)
}

/// Le bureau complet : chaque appareil à sa place.
pub fn desk(ui: &Ui, rect: Rect, devs: &[DevView], iso: bool) {
    let p = &ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    table(p, rect);
    place(ui, p, fit(rect.shrink2(vec2(26.0, 16.0)), 2.12), devs, iso);
}

fn place(ui: &Ui, p: &Painter, area: Rect, devs: &[DevView], iso: bool) -> Vec<(usize, Rect)> {
    let mut out = vec![];
    let rect = area.expand2(vec2(26.0, 22.0));
    // Lueur d'ambiance derrière chaque appareil
    let find = |k: DeviceKind| devs.iter().find(|d| d.desc.kind == k);
    let index = |v: &DevView| devs.iter().position(|d| d.desc.key == v.desc.key).unwrap_or(0);
    let (w, h) = (area.width(), area.height());
    let sub = |x: f32, y: f32, sw: f32, sh: f32| Rect::from_min_size(area.min + vec2(x * w, y * h), vec2(sw * w, sh * h));
    let avg = |v: &DevView| {
        let n = v.frame.len().max(1) as u32;
        let s = v.frame.iter().fold([0u32; 3], |a, c| [a[0] + c.r as u32, a[1] + c.g as u32, a[2] + c.b as u32]);
        Rgb::new((s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8)
    };
    let (kb, ms, hs, mt) = (find(DeviceKind::Keyboard), find(DeviceKind::Mouse), find(DeviceKind::Headset), find(DeviceKind::Mousepad));
    // Lumières de la maison : une ligne de lumière au fond de la scène.
    for (k, v) in devs.iter().filter(|d| d.desc.kind == DeviceKind::Lamp && !d.frame.is_empty()).take(3).enumerate() {
        let n = v.frame.len().min(48);
        let y = rect.top() + 7.0 + k as f32 * 9.0;
        let step = w / n as f32;
        for i in 0..n {
            let c = at(v, i * v.frame.len() / n);
            let r = Rect::from_min_size(pos2(area.left() + i as f32 * step, y), vec2(step, 3.0));
            p.image(art(p.ctx()).blob.id(), r.expand2(vec2(step.min(60.0), 34.0)), FULL, add(c, 0.22));
            p.rect_filled(r.shrink2(vec2(if n < 12 { step * 0.3 } else { 0.0 }, 0.0)), 1, lit(c));
        }
    }
    // Seulement des appareils sans dessin à eux : on montre le premier.
    let (sp, mic) = (find(DeviceKind::Speaker), find(DeviceKind::Microphone));
    let (card, pad) = (find(DeviceKind::Gpu), find(DeviceKind::Gamepad));
    let lone = pad.filter(|_| devs.iter().all(|d| matches!(d.desc.kind, DeviceKind::Gamepad | DeviceKind::Lamp | DeviceKind::Other)));
    if let Some(v) = lone {
        let r = fit(rect.shrink(36.0), aspect(v));
        device(ui, r, v, iso);
        out.push((index(v), r));
    } else if [kb, ms, hs, mt, sp, mic, card, pad, find(DeviceKind::Motherboard)].iter().all(Option::is_none) {
        if let Some(v) = find(DeviceKind::Other) {
            let r = fit(rect.shrink(36.0), aspect(v));
            device(ui, r, v, iso);
            out.push((index(v), r));
        }
    }
    if let Some(v) = mt {
        let r = sub(0.70, 0.05, 0.30, 0.95);
        mat(p, r, v);
        out.push((index(v), r));
    }
    let tall = kb.is_some_and(|v| aspect(v) < 2.6);
    let up = if tall { -0.07 } else { 0.0 };
    // La manette se pose entre le clavier et le tapis, si la place suffit.
    let mut front = false;
    if let Some(v) = kb {
        // Un clavier avec son repose-poignets est plus haut : il laisse leur place aux autres.
        let area = if tall { sub(0.0, 0.55, 0.67, 0.47) } else { sub(0.0, 0.48, 0.67, 0.52) };
        let r = fit(area, aspect(v));
        let r = r.translate(vec2(area.left() - r.left(), area.bottom() - r.bottom()));
        p.image(art(p.ctx()).blob.id(), r.expand2(vec2(r.width() * 0.16, r.height() * 0.45)), FULL, add(avg(v), 0.30));
        device(ui, r, v, iso);
        out.push((index(v), r));
        let free = Rect::from_x_y_ranges(r.right() + 10.0..=sub(0.70, 0.0, 0.0, 0.0).left() - 10.0, r.y_range());
        if let Some(v) = pad.filter(|_| mt.is_some() && free.width() > 130.0) {
            let r = fit(free, aspect(v));
            device(ui, r, v, iso);
            out.push((index(v), r));
            front = true;
        }
    }
    // Avec des enceintes ou un micro, le fond du bureau se partage entre tous.
    let pad = pad.filter(|_| lone.is_none() && !front);
    let back = sp.is_some() || mic.is_some() || card.is_some() || pad.is_some();
    if back {
        let split = sp.filter(|v| !pictured(v) && !formes::soundbar(&v.desc.name));
        let mut row: Vec<(&DevView, Option<bool>, f32)> = vec![];
        row.extend(split.map(|v| (v, Some(false), PAIR_ASPECT / 2.0 * 0.86)));
        row.extend(sp.filter(|_| split.is_none()).map(|v| (v, None, aspect(v).min(2.4) * 0.8)));
        row.extend(hs.map(|v| (v, None, aspect(v) * 0.95)));
        row.extend(find(DeviceKind::Motherboard).map(|v| (v, None, aspect(v) * 0.86)));
        row.extend(card.map(|v| (v, None, aspect(v) * 0.6)));
        row.extend(pad.map(|v| (v, None, aspect(v) * 0.66)));
        row.extend(mic.map(|v| (v, None, aspect(v) * 0.92)));
        row.extend(split.map(|v| (v, Some(true), PAIR_ASPECT / 2.0 * 0.86)));
        // Les boutons en haut à gauche gardent leur place.
        let left = if split.is_some() { 0.05 * w } else { 0.0 };
        let (wide, tall) = (0.68 * w - left, (0.54 + up) * h);
        let sum: f32 = row.iter().map(|x| x.2).sum();
        let unit = (wide / sum).min(tall);
        let gap = (wide - unit * sum) / row.len() as f32;
        let mut x = area.left() + left + gap / 2.0;
        for (v, half, k) in row {
            // Chacun est posé sur la même ligne, juste derrière le clavier.
            let slot = Rect::from_min_max(pos2(x, area.top() + (0.50 + up) * h - unit), pos2(x + k * unit, area.top() + (0.50 + up) * h));
            let a = if half.is_some() { PAIR_ASPECT / 2.0 } else { aspect(v) };
            let r = Rect::from_center_size(slot.center(), vec2(slot.width() * 1.12, slot.height()));
            let r = fit(r, a);
            let r = r.translate(vec2(0.0, slot.bottom() - r.bottom()));
            if half.is_some() {
                speaker(p, r, v, half);
            } else {
                device(ui, r, v, iso);
            }
            out.push((index(v), r));
            x += k * unit + gap;
        }
    }
    if let Some(v) = hs.filter(|_| !back) {
        let r = fit(sub(0.08, -0.06, 0.32, 0.58 + up), aspect(v));
        device(ui, r, v, iso);
        out.push((index(v), r));
    }
    if let Some(v) = find(DeviceKind::Motherboard).filter(|_| !back) {
        let r = fit(sub(0.43, -0.03, 0.21, 0.52 + up), aspect(v));
        device(ui, r, v, iso);
        out.push((index(v), r));
    }
    if let Some(v) = ms {
        let r = fit(sub(0.74, 0.12, 0.22, 0.78), aspect(v));
        device(ui, r, v, iso);
        out.push((index(v), r));
    }
    out.reverse();
    out
}
