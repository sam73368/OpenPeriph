//! Copier le texte à l'écran : ce qui ne dépend pas de Windows.

use crate::platform;
use crate::state::Shared;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

static BUSY: AtomicBool = AtomicBool::new(false);

/// Agrandit une petite image : le lecteur de Windows se trompe sur les textes minuscules.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn enlarge(px: &[u8], w: usize, h: usize, max: usize) -> (Vec<u8>, usize, usize) {
    let k = [3, 2, 1].into_iter().find(|k| w * k <= max && h * k <= max && (*k == 1 || h <= 900 / k)).unwrap_or(0);
    if k == 1 {
        return (px.to_vec(), w, h);
    }
    // Trop grande pour lui : réduite juste assez.
    let (nw, nh) = if k == 0 {
        let s = max as f32 / w.max(h) as f32;
        (((w as f32 * s) as usize).max(1), ((h as f32 * s) as usize).max(1))
    } else {
        (w * k, h * k)
    };
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        let fy = ((y as f32 + 0.5) * h as f32 / nh as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..nw {
            let fx = ((x as f32 + 0.5) * w as f32 / nw as f32 - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            for c in 0..4 {
                let p = |x: usize, y: usize| px[(y * w + x) * 4 + c] as f32;
                let a = p(x0, y0) * (1.0 - tx) + p(x1, y0) * tx;
                let b = p(x0, y1) * (1.0 - tx) + p(x1, y1) * tx;
                out.push(if c == 3 { 255 } else { (a * (1.0 - ty) + b * ty).round() as u8 });
            }
        }
    }
    (out, nw, nh)
}

/// Début du texte, sur une ligne.
pub fn short(t: &str) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 48 { one.chars().take(47).chain(['…']).collect() } else { one }
}

/// Lance la lecture à part. Une seule à la fois.
pub fn start(shared: &Shared) {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    let shared = shared.clone();
    std::thread::spawn(move || {
        // Le temps que la recherche ou le menu d'OpenPeriph disparaisse de l'écran.
        std::thread::sleep(std::time::Duration::from_millis(250));
        let r = platform::read_screen();
        BUSY.store(false, SeqCst);
        let mut s = shared.lock();
        match r {
            Ok(Some(t)) if !t.is_empty() => s.read_text = Some(Ok(t)),
            Ok(Some(_)) => s.read_text = Some(Err("Aucun texte lu dans ce cadre. Prends un cadre un peu plus grand.".into())),
            Ok(None) => {}
            Err(e) => s.read_text = Some(Err(e)),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrandit_sans_deborder() {
        let px: Vec<u8> = (0..20 * 10 * 4).map(|i| (i % 251) as u8).collect();
        let (b, w, h) = enlarge(&px, 20, 10, 2600);
        assert_eq!((w, h, b.len()), (60, 30, 60 * 30 * 4));
        assert_eq!(b[..3], px[..3], "le coin garde sa couleur");
        assert_eq!(enlarge(&px, 20, 10, 25).1, 20);
        let (b, w, h) = enlarge(&px, 20, 10, 10);
        assert_eq!((w, h, b.len()), (10, 5, 200));
        assert_eq!(short(" a\r\n b "), "a b");
        assert_eq!(short(&"x".repeat(90)).chars().count(), 48);
    }
}
