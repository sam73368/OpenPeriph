//! Ambiances toutes prêtes, et le générateur « Surprends-moi ».

use crate::color::Rgb;
use crate::effects::{Blend, Direction, Effect, Layer, Lighting};

pub struct Ambiance {
    pub name: &'static str,
    /// Mots qui aident la recherche.
    pub words: &'static str,
    build: fn() -> Lighting,
}

impl Ambiance {
    pub fn lighting(&self) -> Lighting {
        let mut l = (self.build)();
        l.fix();
        l
    }
}

fn base(effect: Effect, colors: &[u32], speed: f32) -> Lighting {
    Lighting { effect, colors: colors.iter().map(|c| rgb(*c)).collect(), speed, ..Default::default() }
}

fn rgb(c: u32) -> Rgb {
    Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn toward(mut l: Lighting, d: Direction) -> Lighting {
    l.direction = d;
    l
}

fn with(mut l: Lighting, blend: Blend, opacity: f32, light: Lighting) -> Lighting {
    l.layers.push(Layer { blend, opacity, light, ..Default::default() });
    l
}

fn stars(l: Lighting, opacity: f32, color: u32) -> Lighting {
    with(l, Blend::Additionner, opacity, base(Effect::Etoiles, &[color, 0], 0.4))
}

const fn a(name: &'static str, words: &'static str, build: fn() -> Lighting) -> Ambiance {
    Ambiance { name, words, build }
}

pub const ALL: [Ambiance; 20] = [
    a("Coucher de soleil", "orange rose chaud soir été", || toward(base(Effect::Vague, &[0xFF7A00, 0xFF2E63, 0x7A1FA2, 0xFF9F1C], 0.16), Direction::Haut)),
    a("Aurore boréale", "vert nord nuit calme", || stars(base(Effect::Aurore, &[0x00FFA3, 0x00B3FF, 0x8A2BFF], 0.32), 0.35, 0xFFFFFF)),
    a("Néon", "rose bleu cyber ville tokyo", || base(Effect::Vague, &[0xFF1FB4, 0x3D1FFF, 0x00E5FF], 0.38)),
    a("Océan", "bleu mer vague eau", || with(base(Effect::Plasma, &[0x0033FF, 0x0088FF, 0x00E0FF], 0.28), Blend::Additionner, 0.35, base(Effect::Ondes, &[0x00FFE0, 0x000000], 0.25))),
    a("Feu de camp", "rouge orange chaud flamme", || base(Effect::Feu, &[], 0.42)),
    a("Galaxie", "violet espace étoiles nuit", || stars(base(Effect::Plasma, &[0x2A0A8F, 0x7A00FF, 0xE01FD0], 0.2), 0.7, 0xFFFFFF)),
    a("Lave", "rouge volcan chaud", || base(Effect::Plasma, &[0xFF1200, 0xFF6A00, 0x7A0010], 0.34)),
    a("Forêt", "vert nature calme", || base(Effect::Aurore, &[0x0F9D3A, 0x7BFF3D, 0x00C48C], 0.24)),
    a("Bonbon", "pastel rose doux", || base(Effect::Mosaique, &[0xFF6FC4, 0x6FD6FF, 0xFFE066, 0xB58CFF], 0.3)),
    a("Glacier", "bleu blanc froid hiver", || base(Effect::Vague, &[0xBFEFFF, 0x3DA5FF, 0x1F4BFF], 0.24)),
    a("Pluie d'été", "bleu goutte eau", || base(Effect::Pluie, &[0xB8F0FF, 0x0F45A8], 0.45)),
    a("Nuit d'hiver", "neige blanc bleu étoiles", || base(Effect::Etoiles, &[0xFFFFFF, 0x1B3FB8], 0.36)),
    a("Cerisiers", "rose printemps fleur", || stars(base(Effect::Aurore, &[0xFF5C9E, 0xFFA8C9, 0xC2185B], 0.26), 0.45, 0xFFE3EE)),
    a("Arc-en-ciel", "couleurs rgb gamer", || base(Effect::ArcEnCiel, &[0x7A3CFF, 0x00D1FF], 0.45)),
    a("Comète", "bleu espace vitesse", || base(Effect::Comete, &[0x7FF0FF, 0x3A1BB0], 0.5)),
    a("Lecture", "blanc chaud étude calme concentration fixe", || base(Effect::Statique, &[0xFFB46B], 0.4)),
    a("Cinéma", "sombre film série discret", || toward(base(Effect::Degrade, &[0x9A3A08, 0x4A1478], 0.3), Direction::Bas)),
    a("Ma musique", "son spectre égaliseur réactif", || base(Effect::Spectre, &[0x7A3CFF, 0xFF2E8A, 0xFFB020], 0.4)),
    a("Comme mon écran", "film jeu moniteur réactif", || base(Effect::Ecran, &[], 0.4)),
    a("Sous mes doigts", "frappe clavier onde touches réactif", || base(Effect::Frappe, &[0x6FFFE9, 0x3320A8], 0.5)),
];

/// Nombres pseudo-aléatoires : largement assez pour choisir des couleurs.
#[derive(Debug, Clone)]
pub struct Dice(pub u64);

impl Dice {
    pub fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u32 << 24) as f32
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[((self.unit() * v.len() as f32) as usize).min(v.len() - 1)]
    }
}

/// Invente une ambiance : des couleurs qui vont ensemble, un mouvement, et un nom.
pub fn surprise(seed: u64) -> (String, Lighting) {
    let mut d = Dice(seed);
    let hue = d.unit();
    // Harmonies classiques : voisines, triade, opposées, opposées adoucies.
    let steps = d.pick(&[[0.0f32, 0.07, 0.14], [0.0, -0.09, 0.11], [0.0, 0.33, 0.66], [0.0, 0.5, 0.06], [0.0, 0.42, 0.58]]);
    let mut colors: Vec<Rgb> = steps.iter().map(|s| Rgb::hsv(hue + s, 0.78 + 0.22 * d.unit(), 1.0)).collect();
    let effect = d.pick(&[Effect::Vague, Effect::Vague, Effect::Aurore, Effect::Aurore, Effect::Plasma, Effect::Plasma, Effect::Ondes, Effect::Mosaique, Effect::Cycle, Effect::Comete, Effect::Pluie, Effect::Etoiles]);
    if effect.meta().colors.1 == 2 {
        // Ces effets ont un trait vif sur un fond sombre.
        colors.truncate(2);
        colors[1] = colors[1].scale(0.5);
    }
    let mut l = Lighting { effect, colors, speed: 0.18 + 0.3 * d.unit(), direction: d.pick(&Direction::ALL), layers: vec![] };
    if matches!(effect, Effect::Aurore | Effect::Plasma | Effect::Vague) && d.unit() < 0.45 {
        l = stars(l, 0.35 + 0.35 * d.unit(), 0xFFFFFF);
    }
    l.fix();
    // Tous féminins : l'adjectif s'accorde toujours.
    let noun = d.pick(&["Lagune", "Comète", "Mangue", "Orchidée", "Banquise", "Cassette", "Braise", "Planète", "Limonade", "Tempête", "Lanterne", "Méduse", "Arcade", "Galaxie", "Mandarine", "Cascade"]);
    let adjective = d.pick(&["électrique", "endormie", "secrète", "polaire", "sauvage", "magnétique", "givrée", "volcanique", "perdue", "lunaire", "tropicale", "liquide", "rebelle", "boréale", "pétillante", "cosmique"]);
    (format!("{noun} {adjective}"), l)
}

/// Couleur qui résume un éclairage, pour teinter la fenêtre. `None` s'il a toutes les teintes.
pub fn tint(l: &Lighting) -> Option<Rgb> {
    match l.effect {
        Effect::Feu => return Some(rgb(0xFF7A1F)),
        e if e.meta().colors.1 == 0 => return None,
        _ => {}
    }
    let vivid = |c: &Rgb| {
        let (hi, lo) = (c.r.max(c.g).max(c.b) as f32, c.r.min(c.g).min(c.b) as f32);
        // La plus colorée, sans se laisser tromper par une couleur très sombre.
        (hi - lo) * (0.35 + 0.65 * hi / 255.0)
    };
    l.colors.iter().take(l.effect.meta().colors.1).max_by(|a, b| vivid(a).total_cmp(&vivid(b))).copied().filter(|c| vivid(c) > 25.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_ambiances_sont_valides_et_differentes() {
        let mut names: Vec<_> = ALL.iter().map(|a| a.name).collect();
        for a in &ALL {
            let l = a.lighting();
            let mut fixed = l.clone();
            fixed.fix();
            assert_eq!(l, fixed, "{}", a.name);
            assert!(l.colors.len() <= l.effect.meta().colors.1.max(2), "{}", a.name);
        }
        names.sort();
        names.dedup();
        assert_eq!(names.len(), ALL.len());
    }

    #[test]
    fn les_surprises_sont_variees_et_visibles() {
        let all: Vec<_> = (0..200).map(surprise).collect();
        for (n, l) in &all {
            let mut fixed = l.clone();
            fixed.fix();
            assert_eq!(*l, fixed);
            assert!(l.colors[0].r.max(l.colors[0].g).max(l.colors[0].b) > 200, "{n}");
            assert!(tint(l).is_some(), "{n}");
        }
        let distinct: std::collections::HashSet<_> = all.iter().map(|x| x.0.clone()).collect();
        assert!(distinct.len() > 100, "{}", distinct.len());
        assert_eq!(surprise(7), surprise(7));
    }

    #[test]
    fn teinte_de_la_fenetre() {
        assert_eq!(tint(&base(Effect::Statique, &[0xFF0000], 0.4)), Some(rgb(0xFF0000)));
        assert_eq!(tint(&base(Effect::ArcEnCiel, &[0xFF0000], 0.4)), None);
        assert_eq!(tint(&base(Effect::Statique, &[0xFFFFFF], 0.4)), None);
    }
}
