//! Images du petit écran de l'Apex 5 (128 × 40 pixels, noir et blanc).

use crate::config::OledPage;
use crate::device::{ScreenBits, SCREEN_H, SCREEN_W};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use embedded_graphics::mono_font::{iso_8859_1 as f, MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Baseline, Text};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// Tout ce que les pages peuvent afficher.
#[derive(Default)]
pub struct Data {
    pub now: crate::platform::Now,
    pub cpu: f32,
    pub ram: f32,
    pub gpu: Option<(f32, f32)>,
    pub playing: Option<NowPlaying>,
    pub spectrum: [f32; 16],
    pub profile: String,
    pub text: String,
    pub image: Option<ScreenBits>,
    /// Secondes, pour le défilement.
    pub t: f32,
}

pub struct Canvas {
    pub bits: ScreenBits,
}

impl Canvas {
    fn new() -> Self {
        Self { bits: [0; SCREEN_W * SCREEN_H / 8] }
    }
    fn set(&mut self, x: i32, y: i32, on: bool) {
        if (0..SCREEN_W as i32).contains(&x) && (0..SCREEN_H as i32).contains(&y) {
            let i = y as usize * SCREEN_W + x as usize;
            let m = 0x80 >> (i % 8);
            if on {
                self.bits[i / 8] |= m;
            } else {
                self.bits[i / 8] &= !m;
            }
        }
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        (y..y + h).for_each(|j| (x..x + w).for_each(|i| self.set(i, j, true)));
    }
    /// Barre avec contour, remplie à `v` (0..1).
    fn bar(&mut self, x: i32, y: i32, w: i32, h: i32, v: f32) {
        self.rect(x, y, w, 1);
        self.rect(x, y + h - 1, w, 1);
        self.rect(x, y, 1, h);
        self.rect(x + w - 1, y, 1, h);
        self.rect(x + 2, y + 2, ((w - 4) as f32 * v.clamp(0.0, 1.0)).round() as i32, h - 4);
    }
    fn small(&mut self, s: &str, x: i32, y: i32, font: &MonoFont) {
        let _ = Text::with_baseline(&latin1(s), Point::new(x, y), MonoTextStyle::new(font, BinaryColor::On), Baseline::Top).draw(self);
    }
    /// Texte centré s'il tient, sinon il défile.
    fn line(&mut self, s: &str, y: i32, font: &MonoFont, t: f32) {
        let w = s.chars().count() as i32 * font.character_size.width as i32;
        if w <= SCREEN_W as i32 {
            self.small(s, (SCREEN_W as i32 - w) / 2, y, font);
        } else {
            let loop_w = w + 30;
            let off = ((t - 1.5).max(0.0) * 28.0) as i32 % loop_w;
            self.small(s, -off, y, font);
            self.small(s, loop_w - off, y, font);
        }
    }
    /// Grand texte lissé puis ramené au noir et blanc, centré dans la largeur.
    fn big(&mut self, s: &str, y: i32, height: f32) {
        let font = FontRef::try_from_slice(include_bytes!("../assets/Inter-SemiBold.otf")).expect("police intégrée");
        let scaled = font.as_scaled(PxScale::from(height));
        let width: f32 = s.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum();
        let mut x = (SCREEN_W as f32 - width) / 2.0;
        for c in s.chars() {
            let id = font.glyph_id(c);
            let g = id.with_scale_and_position(PxScale::from(height), ab_glyph::point(x.round(), y as f32));
            if let Some(o) = font.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|i, j, v| {
                    if v > 0.45 {
                        self.set(b.min.x as i32 + i as i32, b.min.y as i32 + j as i32, true);
                    }
                });
            }
            x += scaled.h_advance(id);
        }
    }
}

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(SCREEN_W as u32, SCREEN_H as u32)
    }
}

impl DrawTarget for Canvas {
    type Color = BinaryColor;
    type Error = std::convert::Infallible;
    fn draw_iter<I: IntoIterator<Item = Pixel<BinaryColor>>>(&mut self, px: I) -> Result<(), Self::Error> {
        px.into_iter().for_each(|Pixel(p, c)| self.set(p.x, p.y, c.is_on()));
        Ok(())
    }
}

/// La petite police couvre le français ; les autres caractères deviennent « ? ».
fn latin1(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '’' | '‘' => '\'',
            '“' | '”' => '"',
            '–' | '—' => '-',
            'œ' => 'o',
            c if (c as u32) < 0x100 => c,
            _ => '?',
        })
        .collect()
}

const DAYS: [&str; 7] = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
const MONTHS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

pub fn render(page: OledPage, d: &Data) -> ScreenBits {
    let mut c = Canvas::new();
    let n = &d.now;
    match page {
        OledPage::Horloge => {
            c.big(&format!("{:02}:{:02}", n.hour, n.minute), 25, 34.0);
            let day = DAYS[n.weekday as usize % 7];
            let month = MONTHS[(n.month as usize).clamp(1, 12) - 1];
            c.line(&format!("{day} {} {month}", n.day), 30, &f::FONT_5X8, 0.0);
        }
        OledPage::Systeme => {
            let mut rows = vec![("CPU", d.cpu / 100.0, format!("{:.0}%", d.cpu)), ("RAM", d.ram, format!("{:.0}%", d.ram * 100.0))];
            if let Some((usage, temp)) = d.gpu {
                rows.push(("GPU", usage / 100.0, format!("{temp:.0}°C")));
            }
            let h = 40 / rows.len() as i32;
            for (i, (name, v, text)) in rows.iter().enumerate() {
                let y = i as i32 * h + (h - 10) / 2;
                c.small(name, 0, y, &f::FONT_6X10);
                c.bar(22, y + 1, 72, 8, *v);
                c.small(text, 99, y, &f::FONT_6X10);
            }
        }
        OledPage::Morceau => match &d.playing {
            Some(p) => {
                c.line(&p.title, 5, &f::FONT_7X13_BOLD, d.t);
                c.line(&p.artist, 23, &f::FONT_6X10, d.t);
                if !p.playing {
                    c.line("(en pause)", 32, &f::FONT_4X6, 0.0);
                }
            }
            None => c.line("Aucune musique", 14, &f::FONT_7X13, 0.0),
        },
        OledPage::Spectre => {
            for (i, v) in d.spectrum.iter().enumerate() {
                let h = (v.clamp(0.0, 1.0) * 38.0).round() as i32 + 1;
                c.rect(i as i32 * 8, 40 - h, 6, h);
            }
        }
        OledPage::Profil => {
            c.line("PROFIL", 3, &f::FONT_5X8, 0.0);
            c.line(&d.profile, 16, &f::FONT_9X15_BOLD, d.t);
        }
        OledPage::Texte => c.line(if d.text.is_empty() { "…" } else { &d.text }, 11, &f::FONT_9X18_BOLD, d.t),
        OledPage::Image => match d.image {
            Some(i) => c.bits = i,
            None => c.line("Aucune image", 14, &f::FONT_7X13, 0.0),
        },
    }
    c.bits
}

/// Temps restant et barre d'avancement.
pub fn timer(left: &str, done: f32) -> ScreenBits {
    let mut c = Canvas::new();
    c.big(left, 24, 30.0);
    c.bar(4, 31, 120, 7, done.clamp(0.0, 1.0));
    c.bits
}

/// Partie en cours : une à trois lignes, et une jauge s'il reste de la place.
pub fn game(lines: &[String], bar: Option<f32>, t: f32) -> ScreenBits {
    let mut c = Canvas::new();
    let n = lines.len().min(3);
    let room = if bar.is_some() { 31 } else { 40 };
    for (i, l) in lines.iter().take(3).enumerate() {
        let font = if n == 1 { &f::FONT_9X18_BOLD } else if i == 0 && n == 2 { &f::FONT_7X13_BOLD } else { &f::FONT_6X10 };
        let h = font.character_size.height as i32;
        let slot = room / n as i32;
        c.line(l, i as i32 * slot + (slot - h) / 2, font, t);
    }
    if let Some(v) = bar {
        c.bar(4, if n == 0 { 14 } else { 32 }, 120, if n == 0 { 12 } else { 7 }, v);
    }
    c.bits
}

/// Convertit une image : recadrage, puis tramage de Floyd-Steinberg.
pub fn from_image(path: &std::path::Path) -> Result<ScreenBits, String> {
    let img = image::open(path).map_err(|e| e.to_string())?;
    let g = img.resize_to_fill(SCREEN_W as u32, SCREEN_H as u32, image::imageops::FilterType::Triangle).to_luma8();
    let mut v: Vec<f32> = g.pixels().map(|p| p[0] as f32).collect();
    let mut c = Canvas::new();
    for y in 0..SCREEN_H {
        for x in 0..SCREEN_W {
            let old = v[y * SCREEN_W + x];
            let on = old > 127.0;
            c.set(x as i32, y as i32, on);
            let e = old - if on { 255.0 } else { 0.0 };
            for (dx, dy, k) in [(1i32, 0usize, 7.0), (-1, 1, 3.0), (0, 1, 5.0), (1, 1, 1.0)] {
                let (nx, ny) = (x as i32 + dx, y + dy);
                if (0..SCREEN_W as i32).contains(&nx) && ny < SCREEN_H {
                    v[ny * SCREEN_W + nx as usize] += e * k / 16.0;
                }
            }
        }
    }
    Ok(c.bits)
}

/// Décale l'image d'un pixel de temps en temps, pour ménager l'écran.
pub fn shift(bits: &ScreenBits, minute: u32) -> ScreenBits {
    let (dx, dy) = [(0, 0), (1, 0), (1, 1), (0, 1)][minute as usize % 4];
    let mut c = Canvas::new();
    for i in 0..SCREEN_W * SCREEN_H {
        if bits[i / 8] & (0x80 >> (i % 8)) != 0 {
            c.set((i % SCREEN_W) as i32 + dx, (i / SCREEN_W) as i32 + dy, true);
        }
    }
    c.bits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(b: &ScreenBits) -> u32 {
        b.iter().map(|x| x.count_ones()).sum()
    }

    #[test]
    fn toutes_les_pages() {
        let d = Data {
            now: crate::platform::Now { weekday: 1, day: 28, month: 12, hour: 6, minute: 48 },
            cpu: 250.0,
            ram: 0.4,
            gpu: Some((50.0, 61.0)),
            playing: Some(NowPlaying { title: "Un titre très très long qui doit défiler — 日本".into(), artist: "Œuvre".into(), playing: false }),
            spectrum: [2.0; 16],
            profile: "Jeu".into(),
            t: 1e4,
            ..Default::default()
        };
        for (p, name) in OledPage::ALL {
            assert!(count(&render(p, &d)) > 5, "{name} est vide");
            render(p, &Data::default());
        }
    }

    #[test]
    fn image_et_decalage() {
        let p = std::env::temp_dir().join("openperiph-test.png");
        image::GrayImage::from_fn(300, 50, |x, _| image::Luma([if x < 150 { 255 } else { 0 }])).save(&p).unwrap();
        let b = from_image(&p).unwrap();
        assert_eq!((b[0], b[15]), (0xFF, 0));
        assert_eq!(shift(&b, 0), b);
        assert_eq!(shift(&b, 1)[0], 0x7F);
        assert!(from_image(std::path::Path::new("/rien")).is_err());
    }
}
