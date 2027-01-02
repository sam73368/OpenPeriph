//! Thème et petits composants communs.

use super::icons;
use crate::color::Rgb;
use eframe::egui::{self, *};

pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x10);
pub const CARD: Color32 = Color32::from_rgb(0x15, 0x17, 0x1D);
/// Fond des cartes, à demi transparent.
pub const GLASS: Color32 = Color32::from_rgba_premultiplied(0x12, 0x13, 0x1A, 0xBE);
pub const RAISED: Color32 = Color32::from_rgb(0x23, 0x26, 0x2F);
pub const LINE: Color32 = Color32::from_rgb(0x2E, 0x32, 0x3D);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF6);
pub const DIM: Color32 = Color32::from_rgb(0xA3, 0xA8, 0xB6);
pub const GOOD: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x84);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x3A);
pub const BAD: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x6C);

/// Couleur des boutons quand les lumières n'en imposent aucune.
const VIOLET: Color32 = Color32::from_rgb(0x7E, 0x5C, 0xFF);

thread_local!(static LIVE: std::cell::Cell<Color32> = const { std::cell::Cell::new(VIOLET) });

/// Couleur des boutons et des sélections : celle de l'éclairage en cours.
pub fn accent() -> Color32 {
    LIVE.get()
}

/// Texte lisible posé sur la couleur vive : clair ou foncé selon elle.
pub fn on_accent() -> Color32 {
    if luminance(accent()) > 0.36 { Color32::from_rgb(0x10, 0x10, 0x14) } else { Color32::WHITE }
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| (v as f32 / 255.0).powf(2.2);
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// Glisse doucement vers la couleur de l'éclairage, assez claire pour se voir sur le noir.
pub fn follow(ctx: &egui::Context, tint: Option<Rgb>) {
    let mut goal = tint.map_or(VIOLET, c32);
    for _ in 0..12 {
        if luminance(goal) >= 0.15 {
            break;
        }
        goal = blend(goal, Color32::WHITE, 0.1);
    }
    let now = accent();
    let far = [(now.r(), goal.r()), (now.g(), goal.g()), (now.b(), goal.b())].iter().map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    if far == 0 {
        return;
    }
    LIVE.set(if far < 6 { goal } else { blend(now, goal, 0.18) });
    ctx.all_styles_mut(|s| {
        s.visuals.selection.bg_fill = accent();
        s.visuals.widgets.active.bg_stroke.color = accent();
        s.visuals.widgets.open.bg_stroke.color = accent();
    });
    ctx.request_repaint();
}

pub fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    c32(Rgb::new(a.r(), a.g(), a.b()).mix(Rgb::new(b.r(), b.g(), b.b()), t))
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}
/// Police des grands titres.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("titre".into()))
}
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub fn icon(i: &str, size: f32) -> RichText {
    RichText::new(i).font(icon_font(size))
}

pub fn setup(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    for (n, d) in [
        ("inter", &include_bytes!("../../assets/Inter-Regular.otf")[..]),
        ("inter-semi", &include_bytes!("../../assets/Inter-SemiBold.otf")[..]),
        ("titre", &include_bytes!("../../assets/Bricolage-Bold.ttf")[..]),
        ("mono", &include_bytes!("../../assets/JetBrainsMono-Regular.ttf")[..]),
        ("lucide", &include_bytes!("../../assets/lucide.ttf")[..]),
    ] {
        f.font_data.insert(n.into(), std::sync::Arc::new(FontData::from_static(d)));
    }
    f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "inter".into());
    f.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "mono".into());
    let fallback = f.families[&FontFamily::Proportional].clone();
    let mut semi = vec!["inter-semi".to_string()];
    semi.extend(fallback);
    f.families.insert(FontFamily::Name("semi".into()), semi);
    let mut titre = vec!["titre".to_string()];
    titre.extend(f.families[&FontFamily::Proportional].clone());
    f.families.insert(FontFamily::Name("titre".into()), titre);
    f.families.insert(FontFamily::Name("icons".into()), vec!["lucide".into()]);
    ctx.set_fonts(f);

    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        use TextStyle::*;
        s.text_styles = [
            (Heading, display(26.0)),
            (Body, FontId::proportional(14.5)),
            (Button, FontId::proportional(14.5)),
            (Small, FontId::proportional(12.5)),
            (Monospace, FontId::monospace(12.5)),
        ]
        .into();
        s.spacing.item_spacing = vec2(10.0, 8.0);
        s.spacing.button_padding = vec2(14.0, 8.0);
        s.spacing.interact_size = vec2(40.0, 32.0);
        s.spacing.slider_width = 220.0;
        s.spacing.slider_rail_height = 5.0;
        s.spacing.scroll = style::ScrollStyle::floating();
        s.interaction.selectable_labels = false;
        s.visuals = Visuals::dark();
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = 14.into();
        v.menu_corner_radius = 12.into();
        v.extreme_bg_color = BG;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = accent();
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.slider_trailing_fill = true;
        v.handle_shape = style::HandleShape::Circle;
        for (w, bg, line) in [
            (&mut v.widgets.inactive, RAISED, Color32::TRANSPARENT),
            (&mut v.widgets.hovered, blend(RAISED, TEXT, 0.10), LINE),
            (&mut v.widgets.active, blend(RAISED, TEXT, 0.18), accent()),
            (&mut v.widgets.open, RAISED, accent()),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.5, TEXT);
            w.corner_radius = 9.into();
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    });
}

pub fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    // Verre fumé : la lumière de la pièce passe un peu à travers.
    let f = Frame::new().fill(GLASS).corner_radius(18).inner_margin(Margin::symmetric(20, 18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.with_layout(Layout::top_down(Align::Min), body).inner
    });
    edge(ui.painter(), f.response.rect, 18.0);
    f.inner
}

/// Reflet sur la tranche du verre : clair en haut, presque rien en bas.
pub fn edge(p: &Painter, r: Rect, round: f32) {
    p.rect_stroke(r, round, Stroke::new(1.0, Color32::from_white_alpha(12)), StrokeKind::Inside);
    let q = r.shrink(0.5);
    let mut m = Mesh::default();
    for (x, a) in [(q.left() + round, 0u8), (q.left() + q.width() * 0.3, 46), (q.right() - round, 0)] {
        m.colored_vertex(pos2(x, q.top()), Color32::from_white_alpha(a));
        m.colored_vertex(pos2(x, q.top() + 1.2), Color32::from_white_alpha(a));
    }
    for k in [0u32, 2] {
        m.add_triangle(k, k + 1, k + 2);
        m.add_triangle(k + 1, k + 2, k + 3);
    }
    p.add(m);
}

thread_local!(static SOUGHT: std::cell::RefCell<Option<(String, f64, u8)>> = const { std::cell::RefCell::new(None) });

/// La recherche mène à un réglage précis : la page défile jusqu'à lui et il s'éclaire un instant.
pub fn seek(ctx: &egui::Context, name: &str) {
    SOUGHT.set(Some((name.into(), ctx.input(|i| i.time), 0)));
}

fn sought(ui: &Ui, name: &str, r: Rect) {
    SOUGHT.with_borrow_mut(|s| {
        let Some((n, at, seen)) = s else { return };
        let age = (ui.input(|i| i.time) - *at) as f32;
        if age > 3.0 {
            *s = None;
        } else if n == name {
            // Les cartes du dessus prennent leur hauteur pendant les premières images.
            if *seen < 4 {
                *seen += 1;
                ui.scroll_to_rect(r, Some(Align::Center));
            }
            let k = (1.0 - (age - 1.4) / 1.6).clamp(0.0, 1.0);
            let r = Rect::from_x_y_ranges(ui.max_rect().x_range(), r.y_range()).expand2(vec2(9.0, 5.0));
            ui.painter().rect(r, 11, accent().gamma_multiply(0.14 * k), Stroke::new(1.5, accent().gamma_multiply(k)), StrokeKind::Inside);
            ui.ctx().request_repaint();
        }
    });
}

pub fn title(ui: &mut Ui, text: &str) {
    let Some(i) = glyph(text) else {
        let r = ui.label(RichText::new(text).font(semi(16.0)));
        sought(ui, text, r.rect);
        return;
    };
    let line = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        ui.painter().rect_filled(r, 9, accent().gamma_multiply(0.20));
        ui.painter().text(r.center(), Align2::CENTER_CENTER, i, icon_font(16.0), blend(accent(), TEXT, 0.35));
        ui.label(RichText::new(text).font(semi(16.0)));
    });
    sought(ui, text, line.response.rect);
    ui.add_space(2.0);
}

/// Icône des grandes sections. Les petites restent sans.
fn glyph(t: &str) -> Option<&'static str> {
    Some(match t {
        "Sorties" => icons::VOLUME_2,
        "Micros" | "Entendre sa propre voix" => icons::MIC,
        "Applications" => icons::LAYERS,
        "Processeur" => icons::CPU,
        "Mémoire vive" => icons::ACTIVITY,
        "Carte graphique" => icons::MONITOR,
        "Modèles exacts" => icons::CPU,
        "Réseau" | "Ajouter une lumière" => icons::HOUSE_WIFI,
        "Disques" | "État des disques" => icons::HARD_DRIVE,
        "Logiciels qu'OpenPeriph remplace" => icons::BRUSH,
        "Où part la place" => icons::HARD_DRIVE,
        "Copier du texte à l'écran" => icons::SCAN_TEXT,
        "Logiciels qui plantent" => icons::APP_WINDOW,
        "Ce que le matériel a signalé" => icons::CPU,
        "Derniers branchements" => icons::CLOCK,
        "Pinceau" => icons::SPARKLES,
        "Peindre un groupe" | "Raccourcis d'OpenPeriph" => icons::COMMAND,
        "Sensibilité (DPI)" | "Pavé tactile en souris" => icons::MOUSE,
        "Barre lumineuse" | "Petits voyants" => icons::LIGHTBULB,
        "Haut-parleur de la manette" => icons::VOLUME_2,
        "Micro et réserve" => icons::MIC,
        "Sticks" => icons::JOYSTICK,
        "Tes effets" | "Prendre l'effet d'un jeu" => icons::BOOKMARK,
        "Régler les vibrations du son" => icons::SLIDERS_HORIZONTAL,
        "La DualSense par câble, mais en Bluetooth" => icons::GAMEPAD_2,
        "Mods de jeux (DSX)" => icons::LAYERS,
        "Vibrations" => icons::VIBRATE,
        "Manette virtuelle" => icons::ACTIVITY,
        "Vibrer avec le son" => icons::AUDIO_LINES,
        "Boutons de la manette" | "Tes jeux et leur manette" | "Ce que les jeux voient" | "Ce que le jeu peut faire" => icons::GAMEPAD_2,
        "Cacher la vraie manette" => icons::EYE_OFF,
        "Il manque un pilote gratuit" => icons::DOWNLOAD,
        "Viser au gyroscope" => icons::ROTATE_3D,
        "Bouton de DPI" => icons::REFRESH_CW,
        "Lumières du côté" => icons::LIGHTBULB,
        "Fréquence d'interrogation" => icons::ZAP,
        "Minuteur" => icons::TIMER,
        "Nouvelles versions" => icons::DOWNLOAD,
        "Au démarrage de Windows" => icons::ROCKET,
        "Ajouter une routine" => icons::WAND_SPARKLES,
        "Écran" => icons::MONITOR,
        "Souris" => icons::MOUSE,
        "Autres tests" => icons::ACTIVITY,
        "Tes jeux" => icons::GAMEPAD_2,
        "Sauvegarde complète" => icons::SAVE,
        "Photos des appareils" => icons::CAMERA,
        "Mises à jour" => icons::DOWNLOAD,
        "Revenir à un ancien pilote" => icons::UNDO_2,
        "Quand le PC ne sert pas" | "Nuit" => icons::MOON,
        "Ajouter une alerte" => icons::PLUS,
        "Démarrage et fenêtre" => icons::POWER,
        "Lumières" | "Ses lumières" => icons::SUN,
        "Logiciels en conflit" => icons::TRIANGLE_ALERT,
        "Ta photo" => icons::CAMERA,
        "Fiche" => icons::LINK,
        "Tester une touche" => icons::KEYBOARD,
        "À propos" => icons::LIGHTBULB,
        "Son 3D (surround 7.1)" | "Réglage du casque" => icons::HEADPHONES,
        _ => return None,
    })
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) -> Response {
    let text = text.into();
    // Au milieu d'une rangée, un texte de plusieurs lignes passerait sous les boutons : il va à la ligne.
    if ui.layout().is_horizontal() && ui.layout().main_wrap() {
        let wide = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(13.5), DIM).size().x;
        if wide > ui.available_size_before_wrap().x {
            ui.end_row();
        }
    }
    ui.add(Label::new(RichText::new(text).color(DIM).size(13.5)).wrap())
}

/// Une phrase sous l'onglet : le titre, lui, est déjà dans l'onglet.
pub fn page_header(ui: &mut Ui, sub: &str) {
    if !sub.is_empty() {
        dim(ui, sub);
        ui.add_space(6.0);
    }
}

/// Interrupteur animé.
pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, name));
    let t = ui.ctx().animate_bool_responsive(r.id, *on);
    let p = ui.painter();
    p.rect_filled(rect, 12, blend(blend(RAISED, TEXT, 0.12), accent(), t));
    p.circle_filled(pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t), rect.center().y), 8.5, blend(TEXT, on_accent(), t));
    if r.has_focus() {
        p.rect_stroke(rect.expand(3.0), 15, Stroke::new(2.0, TEXT), StrokeKind::Outside);
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Ligne de réglage : texte à gauche, commande à droite.
pub fn setting(ui: &mut Ui, name: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    let full = ui.available_width();
    let w = (full - 190.0).max(200.0);
    let lay = |t: &str, size: f32, c: Color32| ui.painter().layout(t.into(), FontId::proportional(size), c, w);
    let (a, b) = (lay(name, 14.5, TEXT), lay(help, 13.5, DIM));
    let gap = if help.is_empty() { 0.0 } else { 3.0 + b.size().y };
    let h = (a.size().y + gap).max(32.0);
    let (rect, _) = ui.allocate_exact_size(vec2(full, h + 10.0), Sense::hover());
    sought(ui, name, rect);
    let top = rect.center().y - (a.size().y + gap) / 2.0;
    let next = pos2(rect.left(), top + a.size().y + 3.0);
    ui.painter().galley(pos2(rect.left(), top), a, TEXT);
    if !help.is_empty() {
        ui.painter().galley(next, b, DIM);
    }
    let right = Rect::from_min_max(pos2(rect.right() - 185.0, rect.top()), rect.max);
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), add);
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str, help: &str) {
    setting(ui, name, help, |ui| {
        toggle(ui, on, name);
    });
}

/// Choix exclusif sous forme de pastille.
pub fn pill(ui: &mut Ui, selected: bool, text: impl Into<WidgetText>) -> Response {
    let text = if selected { text.into().color(on_accent()) } else { text.into() };
    let b = Button::new(text).corner_radius(16).min_size(vec2(0.0, 32.0));
    let b = if selected { b.fill(accent()) } else { b };
    ui.add(b).on_hover_cursor(CursorIcon::PointingHand)
}

/// Une ligne de liste qu'un clic n'importe où ouvre ou referme, comme son bouton.
pub fn open_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> Response {
    let r = ui.scope_builder(UiBuilder::new().sense(Sense::click()), |ui| ui.horizontal(add)).response;
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    ui.add(Button::new(RichText::new(text).font(semi(14.5)).color(on_accent())).fill(accent())).on_hover_cursor(CursorIcon::PointingHand)
}

/// Bouton « icône + texte ».
pub fn icon_button(ui: &mut Ui, i: &str, text: &str) -> Response {
    let mut j = text::LayoutJob::default();
    j.append(i, 0.0, TextFormat { font_id: icon_font(15.0), color: TEXT, valign: Align::Center, ..Default::default() });
    if !text.is_empty() {
        j.append(text, 8.0, TextFormat { font_id: FontId::proportional(14.5), color: TEXT, valign: Align::Center, ..Default::default() });
    }
    ui.button(j).on_hover_cursor(CursorIcon::PointingHand)
}

/// Pastille de couleur (ouvre le sélecteur) et champ hexadécimal.
pub fn color_edit(ui: &mut Ui, c: &mut Rgb, id: impl std::hash::Hash + std::fmt::Debug) {
    let mut a = [c.r, c.g, c.b];
    ui.scope(|ui| {
        ui.spacing_mut().interact_size = vec2(46.0, 32.0);
        ui.spacing_mut().slider_width = 220.0;
        if ui.color_edit_button_srgb(&mut a).changed() {
            *c = Rgb::new(a[0], a[1], a[2]);
        }
    });
    let id = ui.scope_id().with(id);
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = if focused { ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| c.hex()) } else { c.hex() };
    let r = ui.add(TextEdit::singleline(&mut text).id(id).desired_width(66.0).char_limit(7).font(TextStyle::Monospace).margin(Margin::symmetric(8, 8)));
    if r.changed() {
        if let Some(v) = Rgb::parse(&text) {
            *c = v;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, text));
}

pub fn banner(ui: &mut Ui, color: Color32, i: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(blend(BG, color, 0.16))
        .stroke(Stroke::new(1.0, blend(BG, color, 0.5)))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(icon(i, 18.0).color(color));
                add(ui);
            });
        });
}

/// Texte sur une ligne, coupé par « … » s'il dépasse.
pub fn fitted(p: &Painter, text: &str, font: FontId, color: Color32, max: f32) -> std::sync::Arc<Galley> {
    let mut j = text::LayoutJob::simple_singleline(text.into(), font, color);
    j.wrap = text::TextWrapping::truncate_at_width(max);
    p.layout_job(j)
}

pub fn empty(ui: &mut Ui, i: &str, title: &str, help: &str) {
    card(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.label(icon(i, 40.0).color(DIM));
            ui.add_space(6.0);
            ui.label(RichText::new(title).font(semi(17.0)));
            ui.set_max_width(460.0);
            dim(ui, help);
            ui.add_space(40.0);
        });
    });
}

/// Courbe des 90 dernières secondes.
pub fn graph(ui: &mut Ui, h: &std::collections::VecDeque<f32>, max: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8, BG);
    if h.len() < 2 {
        return;
    }
    let pt = |i: usize, v: f32| {
        pos2(
            rect.right() - (h.len() - 1 - i) as f32 * rect.width() / 89.0,
            egui::lerp(rect.bottom() - 4.0..=rect.top() + 4.0, (v / max).clamp(0.0, 1.0)),
        )
    };
    let pts: Vec<Pos2> = h.iter().enumerate().map(|(i, v)| pt(i, *v)).collect();
    let mut m = Mesh::default();
    for q in &pts {
        let n = m.vertices.len() as u32;
        m.colored_vertex(*q, color.gamma_multiply(0.35));
        m.colored_vertex(pos2(q.x, rect.bottom()), color.gamma_multiply(0.02));
        if n > 0 {
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n, n + 1);
        }
    }
    p.add(m);
    p.add(Shape::line(pts, Stroke::new(2.0, color)));
}

pub fn bytes(n: u64) -> String {
    let g = n as f64 / 1024f64.powi(3);
    let one = |v: f64, unit: &str| format!("{} {unit}", format!("{v:.1}").trim_end_matches(".0").replace('.', ","));
    if g >= 1000.0 {
        one(g / 1024.0, "To")
    } else if g >= 1.0 {
        one(g, "Go")
    } else {
        format!("{:.0} Mo", n as f64 / 1024f64.powi(2))
    }
}

pub fn kind_icon(k: crate::device::DeviceKind) -> &'static str {
    use crate::device::DeviceKind::*;
    match k {
        Mouse => icons::MOUSE,
        Keyboard => icons::KEYBOARD,
        Headset => icons::HEADPHONES,
        Mousepad => icons::RECTANGLE_HORIZONTAL,
        Motherboard => icons::CPU,
        Gpu => icons::FAN,
        Gamepad => icons::GAMEPAD_2,
        Speaker => icons::VOLUME_2,
        Microphone => icons::MIC,
        Lamp | Other => icons::LIGHTBULB,
    }
}
