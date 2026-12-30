//! Les photos que l'utilisateur prend de ses propres appareils, pour les voir à la place du
//! dessin. Elles restent sur son PC : rien n'est envoyé nulle part.

use crate::config::Config;
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Plus grand côté gardé, en pixels.
const SIDE: u32 = 1100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Photo {
    /// Change à chaque nouvelle image : l'interface recharge la texture.
    pub rev: u64,
    pub ratio: f32,
    /// Place des lumières dans la photo : x0, y0, x1, y1, de 0 à 1.
    pub area: [f32; 4],
    /// Lumières placées une à une : numéro, x, y.
    pub spots: Vec<(usize, f32, f32)>,
    /// Taille de la lueur, en part de la largeur.
    pub glow: f32,
    /// Fond effacé : 0 = photo entière.
    pub cut: f32,
    /// Quarts de tour.
    pub turn: u8,
    /// Partie gardée de la photo tournée, une fois le fond effacé.
    pub crop: [f32; 4],
}

impl Default for Photo {
    fn default() -> Self {
        Self { rev: 0, ratio: 1.0, area: [0.05, 0.1, 0.95, 0.9], spots: vec![], glow: 0.16, cut: 0.0, turn: 0, crop: [0.0, 0.0, 1.0, 1.0] }
    }
}

impl Photo {
    pub fn fix(&mut self) {
        let ok = |v: f32, d: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { d };
        self.ratio = if self.ratio.is_finite() { self.ratio.clamp(0.1, 10.0) } else { 1.0 };
        let [a, b, c, d] = self.area.map(|v| ok(v, 0.5));
        self.area = [a.min(c), b.min(d), a.max(c), b.max(d)];
        self.spots.iter_mut().for_each(|s| (s.1, s.2) = (ok(s.1, 0.5), ok(s.2, 0.5)));
        self.glow = ok(self.glow, 0.16).clamp(0.02, 0.8);
        self.cut = ok(self.cut, 0.0);
        self.turn %= 4;
        if !(self.crop.iter().all(|v| (0.0..=1.0).contains(v)) && self.crop[0] < self.crop[2] && self.crop[1] < self.crop[3]) {
            self.crop = [0.0, 0.0, 1.0, 1.0];
        }
    }

    /// Un quart de tour de plus : les lumières tournent avec la photo.
    pub fn rotate(&mut self) {
        let r = |x: f32, y: f32| (1.0 - y, x);
        self.turn = (self.turn + 1) % 4;
        self.spots.iter_mut().for_each(|s| (s.1, s.2) = r(s.1, s.2));
        for q in [&mut self.area, &mut self.crop] {
            let ((a, b), (c, d)) = (r(q[0], q[3]), r(q[2], q[1]));
            *q = [a, b, c, d];
        }
    }

    /// Un autre cadrage : chaque lumière reste au même endroit de l'objet.
    fn frame(&mut self, new: [f32; 4]) {
        let old = self.crop;
        let go = |x: f32, y: f32| {
            let (u, v) = (old[0] + x * (old[2] - old[0]), old[1] + y * (old[3] - old[1]));
            (((u - new[0]) / (new[2] - new[0])).clamp(0.0, 1.0), ((v - new[1]) / (new[3] - new[1])).clamp(0.0, 1.0))
        };
        self.spots.iter_mut().for_each(|s| (s.1, s.2) = go(s.1, s.2));
        self.crop = new;
    }

    /// Place de la lumière `i`, que son appareil situe en `x`, `y`.
    pub fn place(&self, i: usize, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d] = self.area;
        self.spots.iter().find(|s| s.0 == i).map_or((a + (c - a) * x, b + (d - b) * y), |s| (s.1, s.2))
    }
}

fn file(key: &str, original: bool) -> PathBuf {
    let k: String = key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    Config::dir().join("photos").join(format!("{k}{}.png", if original { "-origine" } else { "" }))
}

pub fn path(key: &str) -> PathBuf {
    file(key, false)
}

fn open(p: &Path) -> Result<DynamicImage, String> {
    let bad = |_| "Cette image ne s'ouvre pas. Utilise un fichier JPG, PNG ou WebP.".to_string();
    let mut d = ImageReader::open(p).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(bad)?;
    // Un téléphone note l'orientation à part, sans tourner l'image.
    let o = d.orientation().ok();
    let mut i = DynamicImage::from_decoder(d).map_err(bad)?;
    if let Some(o) = o {
        i.apply_orientation(o);
    }
    Ok(i)
}

/// Copie l'image choisie dans le dossier d'OpenPeriph. L'originale n'est pas touchée.
pub fn import(key: &str, from: &Path) -> Result<Photo, String> {
    let i = open(from)?;
    let i = if i.width().max(i.height()) > SIDE { i.resize(SIDE, SIDE, FilterType::Lanczos3) } else { i };
    let to = file(key, true);
    std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
    i.to_rgba8().save(&to).map_err(|e| e.to_string())?;
    // Fond uni : autant l'effacer tout de suite.
    let mut p = Photo { cut: if plain_edge(&i.to_rgb8()) { 0.3 } else { 0.0 }, ..Default::default() };
    develop(key, &mut p)?;
    Ok(p)
}

/// Refait l'image affichée d'après la copie d'origine : rotation, puis fond effacé.
pub fn develop(key: &str, p: &mut Photo) -> Result<(), String> {
    let mut i = open(&file(key, true))?;
    i = match p.turn {
        1 => i.rotate90(),
        2 => i.rotate180(),
        3 => i.rotate270(),
        _ => i,
    };
    let mut i = i.to_rgba8();
    let mut kept = [0.0, 0.0, 1.0, 1.0];
    if p.cut > 0.0 {
        cut_out(&mut i, p.cut);
        if let Some([x0, y0, x1, y1]) = bounds(&i) {
            let (w, h) = (i.width() as f32, i.height() as f32);
            kept = [x0 as f32 / w, y0 as f32 / h, x1 as f32 / w, y1 as f32 / h];
            i = image::imageops::crop_imm(&i, x0, y0, x1 - x0, y1 - y0).to_image();
        }
    }
    p.frame(kept);
    i.save(path(key)).map_err(|e| e.to_string())?;
    p.ratio = i.width() as f32 / i.height() as f32;
    p.rev = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
    Ok(())
}

pub fn remove(key: &str) {
    let _ = std::fs::remove_file(path(key));
    let _ = std::fs::remove_file(file(key, true));
}

/// Le tour de l'image est-il à peu près d'une seule couleur ?
fn plain_edge(i: &image::RgbImage) -> bool {
    let (w, h) = i.dimensions();
    let px: Vec<[u8; 3]> = (0..w).step_by(7).flat_map(|x| [(x, 2.min(h - 1)), (x, h.saturating_sub(3))]).chain((0..h).step_by(7).flat_map(|y| [(2.min(w - 1), y), (w.saturating_sub(3), y)])).map(|(x, y)| i.get_pixel(x, y).0).collect();
    let mean: [f32; 3] = std::array::from_fn(|c| px.iter().map(|p| p[c] as f32).sum::<f32>() / px.len() as f32);
    let near = px.iter().filter(|p| (0..3).all(|c| (p[c] as f32 - mean[c]).abs() < 34.0)).count();
    near * 20 > px.len() * 19
}

/// Plus petit cadre qui contient l'objet, avec une marge. `None` s'il ne reste presque rien.
fn bounds(i: &RgbaImage) -> Option<[u32; 4]> {
    let (w, h) = i.dimensions();
    let (mut cols, mut rows) = (vec![0u32; w as usize], vec![0u32; h as usize]);
    for (x, y, p) in i.enumerate_pixels() {
        if p.0[3] > 128 {
            cols[x as usize] += 1;
            rows[y as usize] += 1;
        }
    }
    // Quelques poussières isolées ne comptent pas.
    let ends = |v: &[u32], least: u32| Some((v.iter().position(|n| *n > least)? as u32, v.iter().rposition(|n| *n > least)? as u32 + 1));
    let ((x0, x1), (y0, y1)) = (ends(&cols, h / 100 + 1)?, ends(&rows, w / 100 + 1)?);
    if (x1 - x0) * 12 < w || (y1 - y0) * 12 < h {
        return None;
    }
    let m = w.max(h) / 60;
    Some([x0.saturating_sub(m), y0.saturating_sub(m), (x1 + m).min(w), (y1 + m).min(h)])
}

/// Efface le fond en partant des bords : tout ce qui ressemble de proche en proche à son
/// voisin et au bord devient transparent.
fn cut_out(i: &mut RgbaImage, force: f32) {
    let (w, h) = (i.width() as usize, i.height() as usize);
    let px = |i: &RgbaImage, k: usize| i.get_pixel((k % w) as u32, (k / w) as u32).0;
    let far = |a: [u8; 4], b: [u8; 4]| (0..3).map(|c| (a[c] as f32 - b[c] as f32).powi(2)).sum::<f32>().sqrt();
    let (step, total) = (4.0 + force * 26.0, 18.0 + force * 190.0);
    let mut out = vec![false; w * h];
    let mut todo: Vec<(usize, [u8; 4])> = vec![];
    for k in (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1])) {
        if !out[k] {
            out[k] = true;
            todo.push((k, px(i, k)));
        }
    }
    while let Some((k, edge)) = todo.pop() {
        let (x, y, me) = (k % w, k / w, px(i, k));
        let near = [(x > 0).then(|| k - 1), (x + 1 < w).then(|| k + 1), (y > 0).then(|| k - w), (y + 1 < h).then(|| k + w)];
        for n in near.into_iter().flatten() {
            if !out[n] && far(me, px(i, n)) < step && far(edge, px(i, n)) < total {
                out[n] = true;
                todo.push((n, edge));
            }
        }
    }
    // Bord adouci : un pixel est d'autant plus transparent que ses voisins le sont.
    for y in 0..h {
        for x in 0..w {
            let mut n = 0;
            for dy in 0..3 {
                for dx in 0..3 {
                    let (a, b) = ((x + dx).saturating_sub(1).min(w - 1), (y + dy).saturating_sub(1).min(h - 1));
                    n += out[b * w + a] as u32;
                }
            }
            let a = if out[y * w + x] { 0 } else { 255 - n * 255 / 9 };
            let p = i.get_pixel_mut(x as u32, y as u32);
            p.0[3] = (p.0[3] as u32 * a / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn importe_tourne_et_detoure() {
        // Un rectangle foncé sur un fond clair un peu inégal.
        let i = RgbaImage::from_fn(300, 200, |x, y| if (80..220).contains(&x) && (50..150).contains(&y) { Rgba([20, 22, 28, 255]) } else { Rgba([225 + (x / 20) as u8, 228, 230, 255]) });
        let src = std::env::temp_dir().join("openperiph-photo-test.png");
        i.save(&src).unwrap();
        let mut p = import("1234:test-photo", &src).unwrap();
        // Fond uni : effacé et recadré tout seul autour du rectangle de 140 x 100, avec 5 points de marge.
        assert_eq!((p.cut, p.ratio), (0.3, 150.0 / 110.0));
        p.spots = vec![(0, 0.0, 0.0)];
        p.rotate();
        develop("1234:test-photo", &mut p).unwrap();
        assert!((p.ratio - 110.0 / 150.0).abs() < 1e-3 && p.place(0, 0.5, 0.5).0 > 0.99);
        let o = image::open(path("1234:test-photo")).unwrap().to_rgba8();
        assert_eq!((o.get_pixel(1, 1).0[3], o.get_pixel(55, 75).0[3]), (0, 255));
        // Photo entière de nouveau : le coin repéré n'a pas bougé sur l'objet.
        p.cut = 0.0;
        develop("1234:test-photo", &mut p).unwrap();
        let (x, y) = p.place(0, 0.5, 0.5);
        assert!((x - 155.0 / 200.0).abs() < 0.01 && (y - 75.0 / 300.0).abs() < 0.01, "{x} {y}");
        assert!(import("1234:test-photo", Path::new("Cargo.toml")).is_err());
        remove("1234:test-photo");
        assert!(!path("1234:test-photo").exists());
    }

    #[test]
    fn place_des_lumieres() {
        let mut p = Photo { area: [0.8, 0.2, 0.2, f32::NAN], spots: vec![(1, 2.0, 0.3)], ..Default::default() };
        p.fix();
        assert_eq!(p.area, [0.2, 0.2, 0.8, 0.5]);
        assert_eq!((p.place(1, 0.0, 0.0), p.place(0, 0.5, 0.0)), ((1.0, 0.3), (0.5, 0.2)));
    }
}
