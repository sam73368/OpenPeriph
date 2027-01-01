//! Le paquet de photos des modèles : un seul fichier, avec chaque appareil photographié éteint,
//! la carte de sa lumière et la place de ses zones. Il est lu sur ce PC, jamais envoyé.

use crate::config::Config;
use crate::device::{DeviceDesc, Layout};
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const EXT: &str = "opphotos";
const MAGIC: &[u8; 8] = b"OPPHOTO1";
/// Plus grand côté accepté pour une photo, en pixels.
const SIDE: u32 = 2400;

#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    /// Modèles que la photo montre, tels qu'OpenPeriph les nomme.
    pub names: Vec<String>,
    pub w: u32,
    pub h: u32,
    /// Les quatre coins du clavier dans la photo, de 0 à 1 : haut gauche, haut droit, bas droit, bas gauche.
    #[serde(default)]
    pub quad: Option<[[f32; 2]; 4]>,
    /// Clavier compact : largeur du plan, puis largeur de la photo, point par point, de 0 à 1.
    #[serde(default)]
    pub bend: Vec<(f32, f32)>,
    /// Ailleurs : numéro de la lumière, puis sa place.
    #[serde(default)]
    pub spots: Vec<(usize, f32, f32)>,
    /// Là où la lumière déborde derrière l'appareil : des points du contour.
    #[serde(default)]
    pub halo: Vec<(f32, f32)>,
    /// Place du petit écran : gauche, haut, droite, bas.
    #[serde(default)]
    pub screen: Option<[f32; 4]>,
    /// Ce que montre vraiment la photo, quand ce n'est pas ce modèle exact.
    #[serde(default)]
    pub note: String,
    /// Auteur et licence, montrés sur la fiche.
    #[serde(default)]
    pub credit: String,
    base: [u64; 2],
    light: [u64; 2],
}

#[derive(Deserialize)]
struct Index {
    version: u32,
    photos: Vec<Entry>,
}

/// Le paquet livré avec OpenPeriph.
pub static BUILT_IN: &[u8] = include_bytes!("../assets/photos/modeles.opphotos");

#[derive(Debug)]
enum From {
    File(PathBuf),
    Inside(&'static [u8]),
}

#[derive(Debug)]
pub struct Pack {
    from: From,
    /// Le paquet livré avec OpenPeriph, et non un fichier ajouté.
    pub built_in: bool,
    start: u64,
    pub photos: Vec<Entry>,
    names: HashMap<String, usize>,
}

pub fn path() -> PathBuf {
    // Pour les essais : un paquet ailleurs que dans le dossier d'OpenPeriph.
    std::env::var_os("OPENPERIPH_PHOTOS").map_or_else(|| Config::dir().join(format!("photos.{EXT}")), PathBuf::from)
}

impl Entry {
    /// Peut-on viser une touche sur cette photo ? Prise trop de côté, ses touches sont écrasées.
    pub fn clear(&self, units: (f32, f32)) -> bool {
        let Some(at) = self.spot() else { return false };
        let (w, h) = (self.w as f32, self.h as f32);
        let go = |x: f32, y: f32| at(0.5 + x / units.0, 0.5 + y / units.1);
        let ((ax, ay), (bx, by), (_, cy)) = (go(-0.5, 0.0), go(0.5, 0.0), go(0.0, 1.0));
        let (across, down) = (((bx - ax) * w).hypot((by - ay) * h), (cy - at(0.5, 0.5).1) * h);
        // Hauteur d'une touche à l'écran, face à sa largeur, et finesse de la photo.
        down > across * 0.5 && ((by - ay) * h).abs() < across * 0.2 && across > 18.0
    }

    /// D'un point du plan des touches, de 0 à 1, à la photo.
    pub fn spot(&self) -> Option<impl Fn(f32, f32) -> (f32, f32) + '_> {
        let at = project(self.quad?);
        Some(move |x: f32, y: f32| {
            let n = self.bend.windows(2).find(|w| x <= w[1].0).or(self.bend.windows(2).last());
            at(n.map_or(x, |w| w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / (w[1].0 - w[0].0)), y)
        })
    }

    fn sound(&self, len: u64) -> bool {
        let held = |[at, n]: [u64; 2]| n > 0 && at.checked_add(n).is_some_and(|e| e <= len);
        let size = |v: u32| (8..=SIDE).contains(&v);
        let near = |v: f32| (-1.0..=2.0).contains(&v);
        size(self.w) && size(self.h) && held(self.base) && held(self.light) && self.spots.len() <= 4096 && self.spots.iter().all(|s| near(s.1) && near(s.2)) && self.halo.len() <= 4096 && self.bend.len() <= 64 && self.bend.iter().all(|b| near(b.0) && near(b.1)) && self.bend.windows(2).all(|w| w[0].0 < w[1].0) && self.halo.iter().all(|h| near(h.0) && near(h.1)) && self.screen.is_none_or(|s| s.iter().all(|v| near(*v))) && self.quad.is_none_or(|q| q.iter().flatten().all(|v| near(*v)))
    }

    /// Chaque lumière de l'appareil et sa place dans la photo. Une touche large en a plusieurs.
    pub fn lamps(&self, desc: &DeviceDesc, iso: bool) -> Vec<(usize, f32, f32)> {
        let (Some(at), Layout::Keys(b)) = (self.spot(), desc.layout) else {
            return self.spots.clone();
        };
        let mut out = vec![];
        for k in b.keys(iso) {
            let (nx, ny) = (((k.w * 1.5).round() as usize).max(1), (k.h.round() as usize).max(1));
            for i in 0..nx * ny {
                let (x, y) = (k.x + k.w * ((i % nx) as f32 + 0.5) / nx as f32, k.y + k.h * ((i / nx) as f32 + 0.5) / ny as f32);
                let (x, y) = at(x / b.w, y / b.h);
                out.push((k.led, x, y));
            }
        }
        out.extend(b.glow.iter().zip(self.rim(desc)).map(|(g, (x, y))| (g.0, x, y)));
        out
    }

    /// Points du contour éclairé.
    pub fn rim(&self, desc: &DeviceDesc) -> Vec<(f32, f32)> {
        let (Some(at), Layout::Keys(b)) = (self.spot(), desc.layout) else { return self.halo.clone() };
        b.glow.iter().map(|(_, x, y)| at(x / b.w, y / b.h)).map(|(x, y)| (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))).collect()
    }
}

/// Du rectangle du clavier, vu de dessus, à la photo prise en perspective.
pub fn project([a, b, c, d]: [[f32; 2]; 4]) -> impl Fn(f32, f32) -> (f32, f32) {
    let (d1, d2, d3) = ([b[0] - c[0], b[1] - c[1]], [d[0] - c[0], d[1] - c[1]], [a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]]);
    let det = d1[0] * d2[1] - d2[0] * d1[1];
    let (g, h) = if det.abs() < 1e-6 { (0.0, 0.0) } else { ((d3[0] * d2[1] - d2[0] * d3[1]) / det, (d1[0] * d3[1] - d3[0] * d1[1]) / det) };
    move |u, v| {
        let w = g * u + h * v + 1.0;
        let go = |i: usize| ((b[i] - a[i] + g * b[i]) * u + (d[i] - a[i] + h * d[i]) * v + a[i]) / if w.abs() < 1e-6 { 1.0 } else { w };
        (go(0), go(1))
    }
}

impl Pack {
    pub fn open(file: &Path) -> Result<Pack, String> {
        let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
        let total = f.metadata().map_err(|e| e.to_string())?.len();
        Self::parse(&mut f, total, From::File(file.into()))
    }

    /// Le paquet ajouté par l'utilisateur, sinon celui livré avec OpenPeriph.
    pub fn best() -> Option<Pack> {
        Self::open(&path()).ok().or_else(|| Self::parse(&mut Cursor::new(BUILT_IN), BUILT_IN.len() as u64, From::Inside(BUILT_IN)).ok())
    }

    fn parse(f: &mut (impl Read + Seek), total: u64, from: From) -> Result<Pack, String> {
        let bad = || "Ce fichier n'est pas un paquet de photos OpenPeriph, ou il est abîmé.".to_string();
        let mut head = [0u8; 12];
        f.read_exact(&mut head).map_err(|_| bad())?;
        let n = u32::from_le_bytes(head[8..].try_into().unwrap()) as u64;
        if &head[..8] != MAGIC || n > 16 << 20 || 12 + n > total {
            return Err(bad());
        }
        let mut j = vec![0; n as usize];
        f.read_exact(&mut j).map_err(|_| bad())?;
        let i: Index = serde_json::from_slice(&j).map_err(|_| bad())?;
        if i.version != 1 {
            return Err("Ce paquet de photos demande une version plus récente d'OpenPeriph.".into());
        }
        let start = 12 + n;
        if i.photos.is_empty() || !i.photos.iter().all(|p| p.sound(total - start)) {
            return Err(bad());
        }
        let names = i.photos.iter().enumerate().flat_map(|(k, p)| p.names.iter().map(move |n| (n.clone(), k))).collect();
        let built_in = matches!(from, From::Inside(_));
        Ok(Pack { from, built_in, start, photos: i.photos, names })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    pub fn models(&self) -> usize {
        self.names.len()
    }

    /// L'appareil éteint, et sa lumière en niveaux de gris.
    pub fn read(&self, i: usize) -> Result<(RgbaImage, RgbaImage), String> {
        let e = &self.photos[i];
        let mut f: Box<dyn ReadSeek> = match &self.from {
            From::File(p) => Box::new(std::fs::File::open(p).map_err(|e| e.to_string())?),
            From::Inside(b) => Box::new(Cursor::new(*b)),
        };
        let mut part = |[at, n]: [u64; 2]| -> Result<RgbaImage, String> {
            f.seek(SeekFrom::Start(self.start + at)).map_err(|e| e.to_string())?;
            let mut b = vec![];
            (&mut f).take(n).read_to_end(&mut b).map_err(|e| e.to_string())?;
            let mut r = ImageReader::with_format(Cursor::new(b), ImageFormat::WebP);
            let mut l = Limits::default();
            (l.max_image_width, l.max_image_height) = (Some(SIDE), Some(SIDE));
            r.limits(l);
            r.decode().map(|i| i.to_rgba8()).map_err(|e| e.to_string())
        };
        Ok((part(e.base)?, part(e.light)?))
    }
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// Copie le paquet dans le dossier d'OpenPeriph, une fois vérifié.
pub fn install(from: &Path) -> Result<Pack, String> {
    let p = Pack::open(from)?;
    // Une photo lue jusqu'au bout : le contenu est bien là aussi.
    p.read(p.photos.len() - 1)?;
    let to = path();
    if from.canonicalize().ok() == to.canonicalize().ok() {
        return Ok(p);
    }
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    let tmp = to.with_extension("tmp");
    let done = std::fs::copy(from, &tmp).and_then(|_| std::fs::rename(&tmp, &to)).map_err(|e| e.to_string());
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done?;
    Pack::open(&to)
}

pub fn remove() {
    let _ = std::fs::remove_file(path());
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Un petit paquet valable, pour les essais.
    pub fn sample(file: &Path, names: &[(&str, &str)]) {
        let webp = |p: [u8; 4]| {
            let mut b = Cursor::new(vec![]);
            RgbaImage::from_pixel(40, 20, image::Rgba(p)).write_to(&mut b, ImageFormat::WebP).unwrap();
            b.into_inner()
        };
        let (a, b) = (webp([40, 40, 40, 255]), webp([200, 200, 200, 255]));
        let list: Vec<String> = names.iter().map(|(n, more)| format!(r#"{{"names":["{n}"],"w":40,"h":20,{more}"base":[0,{}],"light":[{},{}]}}"#, a.len(), a.len(), b.len())).collect();
        let j = format!(r#"{{"version":1,"photos":[{}]}}"#, list.join(","));
        let mut out = MAGIC.to_vec();
        out.extend((j.len() as u32).to_le_bytes());
        out.extend(j.as_bytes());
        out.extend(a);
        out.extend(b);
        std::fs::write(file, out).unwrap();
    }

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("opp-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_pack_opens_and_gives_its_photos() {
        let f = dir("lit").join("p.opphotos");
        sample(&f, &[("Souris A", r#""spots":[[0,0.5,0.2],[1,0.5,0.8]],"halo":[[0.5,0.9]],"#), ("Clavier B", r#""quad":[[0.1,0.1],[0.9,0.1],[0.9,0.8],[0.1,0.8]],"#)]);
        let p = Pack::open(&f).unwrap();
        assert_eq!((p.models(), p.find("Souris A"), p.find("Clavier B"), p.find("Autre")), (2, Some(0), Some(1), None));
        assert!(p.photos[1].quad.is_some());
        let (a, b) = p.read(1).unwrap();
        assert_eq!((a.dimensions(), b.get_pixel(3, 3).0[0]), ((40, 20), 200));
    }

    #[test]
    fn the_built_in_pack_is_sound() {
        let p = Pack::parse(&mut Cursor::new(BUILT_IN), BUILT_IN.len() as u64, From::Inside(BUILT_IN)).unwrap();
        assert!(p.built_in && p.models() > 400);
        // Chaque nom désigne un modèle connu, et chaque photo se lit.
        let all: std::collections::HashSet<String> = crate::drivers::showcase().into_iter().map(|d| d.name).collect();
        assert!(p.photos.iter().flat_map(|e| &e.names).all(|n| all.contains(n)));
        for i in (0..p.photos.len()).step_by(37) {
            let (a, b) = p.read(i).unwrap();
            assert_eq!((a.width(), a.height()), (p.photos[i].w, p.photos[i].h));
            assert_eq!(a.dimensions(), b.dimensions());
        }
    }

    #[test]
    fn a_damaged_pack_is_refused() {
        let d = dir("abime");
        let f = d.join("p.opphotos");
        sample(&f, &[("A", "")]);
        let whole = std::fs::read(&f).unwrap();
        for cut in [0, 5, 11, 12, 40, whole.len() - 1] {
            std::fs::write(&f, &whole[..cut]).unwrap();
            assert!(Pack::open(&f).is_err(), "coupé à {cut}");
        }
        for more in [r#""spots":[[0,9.0,0.2]],"#, r#""halo":[[0.5,9.0]],"#, r#""bend":[[0.5,0.1],[0.5,0.3]],"#, r#""quad":[[0.1,0.1],[0.9,7.0],[0.9,0.8],[0.1,0.8]],"#] {
            sample(&f, &[("A", more)]);
            assert!(Pack::open(&f).is_err(), "{more}");
        }
        std::fs::write(&f, b"OPPHOTO1\xff\xff\xff\xff").unwrap();
        assert!(Pack::open(&f).is_err());
    }

    #[test]
    fn lamps_follow_the_keys() {
        let all = crate::drivers::showcase();
        let d = all.iter().find(|d| matches!(d.layout, Layout::Keys(b) if b.each && b.glow.is_empty())).unwrap();
        let Layout::Keys(b) = d.layout else { unreachable!() };
        let f = dir("touches").join("p.opphotos");
        sample(&f, &[(&d.name, r#""quad":[[0.1,0.1],[0.9,0.1],[0.9,0.8],[0.1,0.8]],"#)]);
        let p = Pack::open(&f).unwrap();
        let lamps = p.photos[p.find(&d.name).unwrap()].lamps(d, false);
        for k in b.keys(false) {
            let inside = |x: f32, y: f32| (0.1 + 0.8 * k.x / b.w..=0.1 + 0.8 * (k.x + k.w) / b.w).contains(&x) && (0.1 + 0.7 * k.y / b.h..=0.1 + 0.7 * (k.y + k.h) / b.h).contains(&y);
            assert!(lamps.iter().any(|l| l.0 == k.led && inside(l.1, l.2)), "{}", k.label);
        }
    }

    #[test]
    fn a_compact_board_bends() {
        let f = dir("compact").join("p.opphotos");
        sample(&f, &[("A", r#""quad":[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]],"bend":[[0.0,0.1],[0.5,0.7],[1.0,0.9]],"#)]);
        let p = Pack::open(&f).unwrap();
        let at = p.photos[0].spot().unwrap();
        for (x, want) in [(0.0, 0.1), (0.25, 0.4), (0.5, 0.7), (1.0, 0.9)] {
            assert!((at(x, 0.5).0 - want).abs() < 1e-4, "{x}");
        }
    }

    #[test]
    fn perspective_keeps_the_corners() {
        let q = [[0.02, 0.12], [0.85, -0.1], [1.01, 0.62], [0.165, 0.98]];
        let at = project(q);
        for (u, v, c) in [(0.0, 0.0, q[0]), (1.0, 0.0, q[1]), (1.0, 1.0, q[2]), (0.0, 1.0, q[3])] {
            let p = at(u, v);
            assert!((p.0 - c[0]).abs() < 1e-3 && (p.1 - c[1]).abs() < 1e-3, "{p:?} {c:?}");
        }
    }
}
