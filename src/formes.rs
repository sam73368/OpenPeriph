//! Forme de chaque souris, casque et tapis d'après son modèle, et place de ses lumières.
//! Des familles de formes dessinées pour OpenPeriph : aucune image de marque.

use crate::device::Led;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    /// Repose-pouce et boutons multiples (G502, Basilisk…).
    Winged,
    Ergo,
    Even,
    /// Douze boutons sous le pouce.
    Grid,
    /// La même, pour la main gauche.
    GridLeft,
    Holes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Headset {
    Ring,
    Arch,
    Cat,
}

fn any(n: &str, l: &[&str]) -> bool {
    l.iter().any(|t| n.contains(t))
}

/// Forme et taille (1 = souris ordinaire).
pub fn mouse(model: &str) -> (Mouse, f32) {
    let n = model.to_lowercase();
    let shape = if any(&n, &["left handed"]) {
        Mouse::GridLeft
    } else if any(&n, &["naga", "scimitar", "g600"]) {
        Mouse::Grid
    } else if any(&n, &["mm710", "mm711", "mm720", "haste", "burst pro air", "g pro x superlight 2 ajour"]) {
        Mouse::Holes
    } else if any(&n, &["g502", "basilisk", "dark core", "spatha", "g604", "nightsword", "g700", "x12", "x17"]) {
        Mouse::Winged
    } else if any(&n, &[
        "viper", "cobra", "lancehead", "diamondback", "abyssus", "g pro", "g900", "g903", "g305", "g304", "g203", "g102", "g303", "superlight", "katar", "m55", "m75", "harpoon", "rival 3 ", "rival 100", "rival 110", "sensei", "burst",
        "strix impact", "gm500", "surge", "dart", "m3 gen", "aorus m2", "w60", "w70", "np93", "n5312a", "chakram",
    ]) {
        Mouse::Even
    } else {
        Mouse::Ergo
    };
    let size = if any(&n, &["mini", "katar", "g303"]) { 0.86 } else if any(&n, &["ironclaw", "spatha", "naga"]) { 1.06 } else { 1.0 };
    (shape, size)
}

pub fn headset(model: &str) -> Headset {
    let n = model.to_lowercase();
    if any(&n, &["kitty", "quartz"]) {
        Headset::Cat
    } else if any(&n, &["arctis", "g733", "g535"]) {
        Headset::Ring
    } else {
        Headset::Arch
    }
}

/// Une barre sous l'écran, plutôt que deux enceintes.
pub fn soundbar(model: &str) -> bool {
    any(&model.to_lowercase(), &["leviathan", "katana", "pixelbar", "soundbar", "barre"])
}

/// Largeur / hauteur d'un tapis.
pub fn mat(model: &str) -> f32 {
    let n = model.to_lowercase();
    if any(&n, &["extended", " xl", "3xl", "5xl", "strider"]) { 2.3 } else { 1.25 }
}

/// Rôle d'une lumière de souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Wheel,
    Logo,
    Grid,
    Rim,
}

pub fn part(name: &str) -> Part {
    match name {
        n if n.starts_with("Molette") => Part::Wheel,
        n if n.starts_with("Logo") => Part::Logo,
        n if n.starts_with("Boutons") => Part::Grid,
        _ => Part::Rim,
    }
}

/// Nom français et place de chaque lumière d'une souris, d'après son nom chez OpenRGB.
pub fn mouse_leds(names: &[String]) -> Vec<Led> {
    let kind = |n: &str| {
        let l = n.to_lowercase();
        if any(&l, &["wheel", "molette", "dpi", "indicator"]) {
            0
        } else if l.contains("logo") {
            1
        } else if any(&l, &["numpad", "side buttons", "side led", "side zone"]) || l == "side" {
            2
        } else if l.contains("left") {
            3
        } else if l.contains("right") {
            4
        } else {
            5
        }
    };
    let kinds: Vec<usize> = names.iter().map(|n| kind(n)).collect();
    let mut count = [0usize; 6];
    kinds.iter().for_each(|k| count[*k] += 1);
    // Une seule lumière sans nom : c'est l'emblème.
    let lone = names.len() == 1 && count[5] == 1;
    let mut seen = [0usize; 6];
    kinds
        .iter()
        .map(|k| {
            let t = (seen[*k] as f32 + 0.5) / count[*k] as f32;
            seen[*k] += 1;
            let n = if count[*k] > 1 { format!(" {}", seen[*k]) } else { String::new() };
            let (x, y, name) = match k {
                0 => (0.5, 0.22 + 0.12 * (seen[0] - 1) as f32, "Molette"),
                _ if lone => (0.5, 0.74, "Logo"),
                1 => (0.5, 0.74 + 0.08 * (seen[1] - 1) as f32, "Logo"),
                2 => (0.18, 0.35 + 0.25 * t, "Boutons de côté"),
                3 => (0.10, 0.15 + 0.75 * t, "Côté gauche"),
                4 => (0.90, 0.15 + 0.75 * t, "Côté droit"),
                _ => {
                    // Une bande fait le tour par l'arrière : avant gauche, talon, avant droit.
                    let a = std::f32::consts::PI * (1.15 + t * -1.30) + std::f32::consts::PI * 0.0;
                    (0.5 + 0.42 * a.cos(), 0.55 + 0.42 * a.sin(), "Contour")
                }
            };
            Led { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0), name: format!("{name}{n}") }
        })
        .collect()
}

/// Enceintes : « Left Speaker 3 » va à gauche ; une barre s'étale sur sa largeur.
pub fn speaker_leds(names: &[String], cols: usize) -> Vec<Led> {
    let t = |i: usize, n: usize| if n < 2 { 0.5 } else { i as f32 / (n - 1) as f32 };
    names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let k = i % cols.max(1);
            match (n.starts_with("Left"), n.starts_with("Right")) {
                (true, _) => Led { x: 0.04 + 0.24 * t(k, cols), y: 0.95, name: format!("Gauche {}", k + 1) },
                (_, true) => Led { x: 0.72 + 0.24 * t(k, cols), y: 0.95, name: format!("Droite {}", k + 1) },
                _ => Led { x: t(i, names.len()), y: 0.9, name: format!("Lumière {}", i + 1) },
            }
        })
        .collect()
}

/// Casques : une ou deux lumières par oreille, puis le reste.
pub fn headset_leds(n: usize) -> Vec<Led> {
    if n > 4 {
        return (0..n).map(|i| Led { x: i as f32 / (n - 1) as f32, y: 0.7, name: format!("Lumière {}", i + 1) }).collect();
    }
    (0..n)
        .map(|i| {
            let left = i % 2 == 0;
            let (y, name) = if i < 2 { (0.7, "Oreillette") } else { (0.1, "Oreille") };
            match n {
                1 => Led { x: 0.5, y: 0.6, name: "Oreillettes".into() },
                _ => Led { x: if left { 0.1 } else { 0.9 }, y, name: format!("{name} {}", if left { "gauche" } else { "droite" }) },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn familles() {
        for (n, s) in [
            ("Logitech G502 HERO", Mouse::Winged), ("Razer Naga Trinity", Mouse::Grid), ("Razer Naga Left Handed", Mouse::GridLeft), ("Razer Viper Mini", Mouse::Even), ("Razer DeathAdder V2", Mouse::Ergo),
            ("HyperX Pulsefire Haste", Mouse::Holes), ("Corsair Scimitar Elite RGB", Mouse::Grid), ("SteelSeries Rival 600", Mouse::Ergo),
        ] {
            assert_eq!(mouse(n).0, s, "{n}");
        }
        assert_eq!((headset("Razer Kraken Kitty Edition"), headset("SteelSeries Arctis 5"), headset("Roccat Elo 7.1")), (Headset::Cat, Headset::Ring, Headset::Arch));
        assert!(mat("Razer Goliathus Extended") > mat("Razer Firefly"));
    }

    #[test]
    fn lumieres_nommees() {
        let l = mouse_leds(&["Scroll Wheel", "Logo", "Left LED Strip 1", "Left LED Strip 2", "LED Strip 1"].map(String::from));
        assert_eq!(l.iter().map(|x| part(&x.name)).collect::<Vec<_>>(), [Part::Wheel, Part::Logo, Part::Rim, Part::Rim, Part::Rim]);
        assert!(l[2].y < l[3].y && l[2].x < 0.5 && l[4].y > 0.9);
        assert_eq!(mouse_leds(&["Lumière 1".to_string()])[0].name, "Logo");
    }
}
