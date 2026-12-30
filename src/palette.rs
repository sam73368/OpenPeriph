//! Les couleurs d'une image : pochette d'un disque, fond d'écran ou photo.

use crate::color::Rgb;
use crate::effects::{Effect, Lighting};
use image::RgbImage;
use serde::{Deserialize, Serialize};

/// D'où viennent les couleurs du bureau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum From {
    #[default]
    Ambiance,
    /// Pochette du morceau en cours.
    Chanson,
    FondEcran,
}

/// Lit une image reçue en mémoire.
pub fn read(b: &[u8]) -> Option<RgbImage> {
    Some(image::load_from_memory(b).ok()?.to_rgb8())
}

fn hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|x| x as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d < 1e-4 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if hi == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if hi > 0.0 { d / hi } else { 0.0 }, hi)
}

fn gap(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(1.0 - d)
}

/// Trois à cinq couleurs qui résument l'image, assez vives pour des lumières.
pub fn of(img: &RgbImage) -> Vec<Rgb> {
    const BINS: usize = 36;
    let small = image::imageops::thumbnail(img, 72, 72);
    // Poids, puis moyennes de la teinte (en vecteur), de la saturation et de la clarté.
    let mut bins = [[0f32; 5]; BINS];
    let (mut vivid, mut total, mut light) = (0.0, 0.0, 0.0);
    for p in small.pixels() {
        let (h, s, v) = hsv(p.0);
        // Un gris ou un noir n'a pas de teinte à donner.
        let w = (s * v).powf(1.4);
        let b = &mut bins[((h * BINS as f32) as usize).min(BINS - 1)];
        let a = h * std::f32::consts::TAU;
        [w, w * a.cos(), w * a.sin(), w * s, w * v].iter().zip(b.iter_mut()).for_each(|(x, b)| *b += x);
        vivid += w;
        total += 1.0;
        light += v;
    }
    if vivid / total < 0.012 {
        // Image grise : du blanc chaud au blanc froid, selon sa clarté.
        let k = (light / total).clamp(0.35, 1.0);
        return vec![Rgb::new(255, 214, 170).scale(k), Rgb::new(190, 215, 255).scale(k), Rgb::new(255, 240, 225).scale(k * 0.5)];
    }
    // Chaque teinte profite de ses voisines : deux tons proches ne comptent que pour un.
    let force = |i: usize| (0..3).map(|d| bins[(i + BINS + d - 1) % BINS][0]).sum::<f32>();
    let mut order: Vec<usize> = (0..BINS).collect();
    order.sort_by(|a, b| force(*b).total_cmp(&force(*a)));
    let mut out: Vec<(f32, Rgb)> = vec![];
    for i in order {
        let part = force(i) / vivid;
        if out.len() >= 5 || part < 0.03 {
            break;
        }
        let m = (0..3).fold([0f32; 5], |mut m, d| {
            bins[(i + BINS + d - 1) % BINS].iter().zip(m.iter_mut()).for_each(|(x, m)| *m += x);
            m
        });
        let h = (m[2].atan2(m[1]) / std::f32::consts::TAU).rem_euclid(1.0);
        if out.iter().any(|o| gap(o.0, h) < 0.07) {
            continue;
        }
        // Une lumière rend mal les tons ternes : on garde la teinte et on ravive le reste.
        let (s, v) = ((m[3] / m[0]).clamp(0.0, 1.0), (m[4] / m[0]).clamp(0.0, 1.0));
        out.push((h, Rgb::hsv(h, 0.55 + 0.45 * s, 0.6 + 0.4 * v)));
    }
    // Une seule teinte : ses nuances suffisent à faire du mouvement.
    if let [(h, c)] = out[..] {
        out = vec![(h, c), (h, Rgb::hsv(h + 0.035, 0.75, 1.0)), (h, Rgb::hsv(h - 0.035, 1.0, 0.45))];
    } else if let [(a, c), (b, d)] = out[..] {
        out = vec![(a, c), (b, d), (a, c.scale(0.5))];
    }
    out.into_iter().map(|o| o.1).collect()
}

/// Un éclairage fait de ces couleurs.
pub fn mood(colors: &[Rgb]) -> Lighting {
    let mut l = Lighting { effect: Effect::Plasma, colors: colors.to_vec(), speed: 0.26, ..Default::default() };
    l.fix();
    l
}

/// Le même mouvement, avec d'autres couleurs. Un effet sans couleurs à lui en prend un autre.
pub fn dress(l: &Lighting, colors: &[Rgb]) -> Lighting {
    let (_, max) = l.effect.meta().colors;
    if colors.is_empty() || l.effect == Effect::Eteint {
        return l.clone();
    }
    if max == 0 {
        return Lighting { layers: l.layers.clone(), ..mood(colors) };
    }
    let mut n = l.clone();
    n.colors = colors.iter().copied().take(max).collect();
    if l.effect.meta().colors == (2, 2) {
        // Un trait vif sur un fond sombre.
        n.colors[1] = n.colors[1].scale(0.4);
    }
    n.fix();
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb as P;

    fn near(c: Rgb, h: f32) -> bool {
        gap(hsv([c.r, c.g, c.b]).0, h) < 0.06
    }

    #[test]
    fn les_bonnes_couleurs() {
        // Grand ciel bleu, un peu d'orange, beaucoup de noir : le noir ne compte pas.
        let i = RgbImage::from_fn(300, 200, |x, y| if y > 100 { P([4, 4, 4]) } else if x > 230 { P([230, 120, 20]) } else { P([30, 90, 200]) });
        let c = of(&i);
        assert_eq!(c.len(), 3);
        assert!(near(c[0], 0.61) && near(c[1], 0.08), "{c:?}");
        assert!(c[0].b > 150, "assez vif : {c:?}");
        // Une seule teinte donne ses nuances ; une image grise donne des blancs.
        let c = of(&RgbImage::from_pixel(50, 50, P([90, 10, 10])));
        assert!(c.len() == 3 && c.iter().all(|c| gap(hsv([c.r, c.g, c.b]).0, 0.0) < 0.05), "{c:?}");
        let c = of(&RgbImage::from_pixel(50, 50, P([128, 128, 128])));
        assert!(c.iter().all(|c| hsv([c.r, c.g, c.b]).1 < 0.4), "{c:?}");
        // Arc-en-ciel : cinq couleurs bien distinctes.
        let i = RgbImage::from_fn(360, 20, |x, _| { let c = Rgb::hsv(x as f32 / 360.0, 1.0, 1.0); P([c.r, c.g, c.b]) });
        assert_eq!(of(&i).len(), 5);
        assert!(read(b"pas une image").is_none());
    }

    #[test]
    fn habiller_un_effet() {
        let p = [Rgb::new(255, 0, 0), Rgb::new(0, 255, 0), Rgb::new(0, 0, 255)];
        let l = |e| { let mut l = Lighting { effect: e, ..Default::default() }; l.fix(); l };
        assert_eq!(dress(&l(Effect::Vague), &p).colors, p);
        assert_eq!(dress(&l(Effect::Statique), &p).colors, p[..1]);
        assert_eq!(dress(&l(Effect::Comete), &p).colors[1], p[1].scale(0.4));
        assert_eq!(dress(&l(Effect::ArcEnCiel), &p).effect, Effect::Plasma);
        assert_eq!(dress(&l(Effect::Eteint), &p).effect, Effect::Eteint);
        assert_eq!(dress(&l(Effect::Vague), &[]), l(Effect::Vague));
    }
}
