//! Couleurs RGB, mélanges et codes hexadécimaux.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    pub const WHITE: Rgb = Rgb::new(255, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Teinte (0..1, circulaire), saturation et valeur (0..1).
    pub fn hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(1.0) * 6.0;
        let f = |n: f32| {
            let k = (n + h).rem_euclid(6.0);
            let x = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
            (x * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Rgb::new(f(5.0), f(3.0), f(1.0))
    }

    pub fn scale(self, k: f32) -> Self {
        let f = |c: u8| (c as f32 * k).round().clamp(0.0, 255.0) as u8;
        Rgb::new(f(self.r), f(self.g), f(self.b))
    }

    pub fn mix(self, o: Rgb, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb::new(f(self.r, o.r), f(self.g, o.g), f(self.b, o.b))
    }

    fn both(self, o: Rgb, f: impl Fn(u16, u16) -> u16) -> Self {
        let g = |a: u8, b: u8| f(a as u16, b as u16).min(255) as u8;
        Self::new(g(self.r, o.r), g(self.g, o.g), g(self.b, o.b))
    }
    /// Additionne deux lumières.
    pub fn add(self, o: Rgb) -> Self {
        self.both(o, |a, b| a + b)
    }
    /// Garde la plus vive, composante par composante.
    pub fn max(self, o: Rgb) -> Self {
        self.both(o, |a, b| a.max(b))
    }
    /// Filtre une lumière par une autre : le noir éteint, le blanc laisse passer.
    pub fn filter(self, o: Rgb) -> Self {
        self.both(o, |a, b| (a * b + 127) / 255)
    }

    pub fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(Rgb::new(b(0)?, b(2)?, b(4)?))
    }
}

/// Couleur à la position `t` (0..1) dans une suite de couleurs.
/// `cyclic` : la dernière couleur rejoint la première.
pub fn gradient(colors: &[Rgb], t: f32, cyclic: bool) -> Rgb {
    match colors.len() {
        0 => Rgb::BLACK,
        1 => colors[0],
        n => {
            let (t, segs) = if cyclic {
                (t.rem_euclid(1.0), n)
            } else {
                (t.clamp(0.0, 1.0), n - 1)
            };
            let p = t * segs as f32;
            let i = (p.floor() as usize).min(segs - 1);
            colors[i].mix(colors[(i + 1) % n], p - i as f32)
        }
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("couleur invalide : {s}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_aller_retour() {
        assert_eq!(Rgb::parse("#ff8800"), Some(Rgb::new(255, 136, 0)));
        assert_eq!(Rgb::parse("12345"), None);
        assert_eq!(Rgb::parse("é12345"), None);
        assert_eq!(Rgb::parse(&Rgb::new(1, 2, 3).hex()), Some(Rgb::new(1, 2, 3)));
    }

    #[test]
    fn teintes() {
        assert_eq!(Rgb::hsv(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(Rgb::hsv(1.0 / 3.0, 1.0, 1.0), Rgb::new(0, 255, 0));
        assert_eq!(Rgb::hsv(2.0 / 3.0, 1.0, 1.0), Rgb::new(0, 0, 255));
    }

    #[test]
    fn degrades() {
        let c = [Rgb::BLACK, Rgb::WHITE];
        assert_eq!(gradient(&c, 0.0, false), Rgb::BLACK);
        assert_eq!(gradient(&c, 1.0, false), Rgb::WHITE);
        assert_eq!(gradient(&c, 1.0, true), Rgb::BLACK);
        assert_eq!(gradient(&[], 0.5, true), Rgb::BLACK);
    }
}
