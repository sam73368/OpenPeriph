//! Haut-parleur et micro de la manette en Bluetooth : compression Opus et changement de cadence.

use unsafe_libopus as o;

/// Octets d'une trame vers le haut-parleur, et d'une trame du micro.
pub const TRAME: usize = 200;
pub const MICRO: usize = 71;
/// Échantillons par trame et par côté.
pub const N: usize = 480;

pub struct Encodeur(*mut o::OpusEncoder);
// Chaque encodeur n'est utilisé que par un fil à la fois.
unsafe impl Send for Encodeur {}

impl Encodeur {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut e = 0;
            let p = o::opus_encoder_create(48_000, 2, o::OPUS_APPLICATION_RESTRICTED_LOWDELAY, &mut e);
            if p.is_null() || e != o::OPUS_OK {
                return None;
            }
            o::opus_encoder_ctl!(p, o::OPUS_SET_BITRATE_REQUEST, (TRAME * 800) as i32);
            o::opus_encoder_ctl!(p, o::OPUS_SET_VBR_REQUEST, 0i32);
            o::opus_encoder_ctl!(p, o::OPUS_SET_COMPLEXITY_REQUEST, 0i32);
            Some(Self(p))
        }
    }
    /// `s` : N échantillons stéréo.
    pub fn encode(&mut self, s: &[[f32; 2]; N]) -> [u8; TRAME] {
        let mut b = [0; TRAME];
        unsafe { o::opus_encode_float(self.0, s.as_ptr() as *const f32, N as i32, b.as_mut_ptr(), TRAME as i32) };
        b
    }
}

impl Drop for Encodeur {
    fn drop(&mut self) {
        unsafe { o::opus_encoder_destroy(self.0) }
    }
}

pub struct Decodeur(*mut o::OpusDecoder);
unsafe impl Send for Decodeur {}

impl Decodeur {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut e = 0;
            let p = o::opus_decoder_create(48_000, 1, &mut e);
            (!p.is_null() && e == o::OPUS_OK).then_some(Self(p))
        }
    }
    pub fn decode(&mut self, d: &[u8]) -> Vec<i16> {
        let mut v = vec![0i16; N];
        let n = unsafe { o::opus_decode(self.0, d.as_ptr(), d.len() as i32, v.as_mut_ptr(), N as i32, 0) };
        v.truncate(n.max(0) as usize);
        v
    }
}

impl Drop for Decodeur {
    fn drop(&mut self) {
        unsafe { o::opus_decoder_destroy(self.0) }
    }
}

/// Ralentit un son de `p` échantillons vers `q`, par interpolation.
pub struct Cadence {
    p: f64,
    pos: f64,
    last: [f32; 2],
}

impl Cadence {
    pub fn new(p: u32, q: u32) -> Self {
        Self { p: p as f64 / q as f64, pos: 1.0, last: [0.0; 2] }
    }
    pub fn push(&mut self, s: [f32; 2], out: &mut impl Extend<[f32; 2]>) {
        // `pos` : où tombe le prochain échantillon voulu, entre `last` (0) et `s` (1).
        while self.pos <= 1.0 {
            let k = self.pos as f32;
            out.extend([[self.last[0] + (s[0] - self.last[0]) * k, self.last[1] + (s[1] - self.last[1]) * k]]);
            self.pos += self.p;
        }
        self.pos -= 1.0;
        self.last = s;
    }
}

/// Paquets comme ceux du micro de la manette : une note à 440 Hz, pour les essais.
#[cfg(test)]
pub fn note(trames: usize) -> Vec<Vec<u8>> {
    unsafe {
        let mut e = 0;
        let p = o::opus_encoder_create(48_000, 1, o::OPUS_APPLICATION_RESTRICTED_LOWDELAY, &mut e);
        o::opus_encoder_ctl!(p, o::OPUS_SET_BITRATE_REQUEST, (MICRO * 800) as i32);
        o::opus_encoder_ctl!(p, o::OPUS_SET_VBR_REQUEST, 0i32);
        let v = (0..trames)
            .map(|t| {
                let s: Vec<f32> = (0..N).map(|i| ((t * N + i) as f32 * 0.057_596).sin() * 0.5).collect();
                let mut b = vec![0; MICRO];
                assert_eq!(o::opus_encode_float(p, s.as_ptr(), N as i32, b.as_mut_ptr(), MICRO as i32), MICRO as i32);
                b
            })
            .collect();
        o::opus_encoder_destroy(p);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_aller_retour() {
        let mut e = Encodeur::new().unwrap();
        let mut d = unsafe {
            let mut x = 0;
            o::opus_decoder_create(48_000, 2, &mut x)
        };
        let mut energy = 0.0;
        for t in 0..20 {
            let s: [[f32; 2]; N] = std::array::from_fn(|i| [((t * N + i) as f32 * 0.0576).sin() * 0.5; 2]);
            let b = e.encode(&s);
            assert!(b.iter().any(|x| *x != 0));
            let mut out = [0i16; N * 2];
            let n = unsafe { o::opus_decode(d, b.as_ptr(), TRAME as i32, out.as_mut_ptr(), N as i32, 0) };
            assert_eq!(n, N as i32, "une trame fait bien 10 ms et 200 octets");
            if t > 5 {
                energy += out.iter().map(|x| (*x as f32 / 32768.0).powi(2)).sum::<f32>() / out.len() as f32;
            }
        }
        unsafe { o::opus_decoder_destroy(std::mem::replace(&mut d, std::ptr::null_mut())) };
        let rms = (energy / 14.0).sqrt();
        assert!((rms - 0.354).abs() < 0.03, "{rms}");
        assert!(Decodeur::new().unwrap().decode(&[1, 2, 3]).len() <= N);
    }

    #[test]
    fn bonne_cadence() {
        for (p, q, want) in [(16, 15, 45_000), (16, 1, 3000)] {
            let (mut c, mut o) = (Cadence::new(p, q), vec![]);
            for i in 0..48_000 {
                c.push([i as f32, 0.0], &mut o);
            }
            assert!((o.len() as i32 - want).abs() <= 1, "{}", o.len());
            // Une rampe reste une rampe : aucun saut.
            assert!(o.windows(2).skip(1).all(|w| (w[1][0] - w[0][0] - p as f32 / q as f32).abs() < 0.02));
        }
    }
}
