//! Réglages propres à certaines webcams, en plus de ceux que Windows connaît.
//!
//! Les messages viennent de projets ouverts : cameractrls (Logitech, Razer, Dell,
//! AnkerWork), lente (Elgato), open-360-link (Insta360) et meet4k (OBSBOT).
//! Un réglage ne s'affiche que si la caméra répond. Aucun enregistrement dans la
//! caméra, et le témoin lumineux ne peut pas être éteint : c'est le seul signe
//! qu'elle filme.

/// Un réglage caché de webcam.
pub struct Extra {
    pub name: &'static str,
    pub note: &'static str,
    pub choices: &'static [&'static str],
    vid: u16,
    /// Vide : tous les modèles de la marque qui répondent.
    pids: &'static [u16],
    /// Morceau du nom exigé (vide : aucun).
    named: &'static str,
    /// Unité de la caméra (GUID), réglage et longueur du message.
    pub unit: u128,
    pub selector: u32,
    pub len: usize,
    how: How,
}

enum How {
    /// Un octet du message, une valeur par choix.
    Byte { at: usize, values: &'static [u8] },
    /// Un bit : éteint, allumé.
    Bit(u8),
    /// Un nombre d'un octet, de 0 à `max`.
    Number { max: i32 },
    /// Le message entier, un par choix.
    Whole(&'static [&'static [u8]]),
    /// Des ordres, sans moyen de lire le réglage en cours.
    Say(&'static [&'static [&'static [u8]]]),
}

const LOGI: u16 = 0x046D;
const LOGI_PERIPH: u128 = 0xffe52d21_8030_4e2c_82d9_f587d00540bd;
const LOGI_USER: u128 = 0x63610682_5070_49ab_b8cc_b3855e8d221f;
const LOGI_BRIO: u128 = 0x49e40215_f434_47fe_b158_0e885023e51b;
/// Unité commune à plusieurs caméras faites avec la même puce.
const EU1: u128 = 0x23e49ed0_1178_4f31_ae52_d2fb8a8d3b48;
const ANKER: u128 = 0x41769ea2_04de_e347_8b2b_f4341aff003b;
const ELGATO: u128 = 0x23e49ed0_1178_4f31_ae52_d2fb8a8d3001;
const ELGATO2: u128 = 0x2c49d16a_32b8_4485_3ea8_643a15236002;
const INSTA: u128 = 0xfaf1672d_b71b_4793_8c91_7b1c9b7f95f8;
const OBSBOT: u128 = 0x9a1e7291_6843_4683_6d92_39bc7906ee49;

const FACECAMS: &[u16] = &[0x91, 0x92, 0x93, 0x94, 0xD6, 0xD7];
const LINKS: &[u16] = &[0x4C01, 0x4C02, 0x4C03, 0x4C04, 0x4C05, 0x4C06];
const NO_YES: &[&str] = &["Non", "Oui"];
const LED: &str = "Témoin lumineux";
const LED_NOTE: &str = "Il dit que la caméra filme : OpenPeriph ne permet pas de l'éteindre.";
const LED_CHOICES: &[&str] = &["Automatique", "Toujours allumé", "Clignotant"];
const LED_VALUES: &[u8] = &[3, 1, 2];

const NONE: Extra = Extra { name: "", note: "", choices: &[], vid: 0, pids: &[], named: "", unit: 0, selector: 0, len: 0, how: How::Bit(0) };

pub const EXTRAS: &[Extra] = &[
    // Logitech (C920, C922, C930e, StreamCam… selon ce que la caméra annonce)
    Extra { name: LED, note: LED_NOTE, choices: LED_CHOICES, vid: LOGI, unit: LOGI_PERIPH, selector: 9, len: 5, how: How::Byte { at: 1, values: LED_VALUES }, ..NONE },
    Extra { name: LED, note: LED_NOTE, choices: LED_CHOICES, vid: LOGI, unit: LOGI_USER, selector: 1, len: 3, how: How::Byte { at: 0, values: LED_VALUES }, ..NONE },
    Extra { name: "Champ de vision", choices: &["90°", "78°", "65°"], vid: LOGI, pids: &[0x085E, 0x0943, 0x0946, 0x0919, 0x086B, 0x0944], unit: LOGI_BRIO, selector: 5, len: 1, how: How::Byte { at: 0, values: &[0, 1, 2] }, ..NONE },
    // Razer Kiyo Pro
    Extra {
        name: "Champ de vision", choices: &["Large", "Moyen", "Étroit"], vid: 0x1532, pids: &[0x0E05], unit: EU1, selector: 1, len: 8,
        how: How::Say(&[&[&[0xFF, 1, 0, 3]], &[&[0xFF, 1, 0, 3, 1], &[0xFF, 1, 1, 3, 1]], &[&[0xFF, 1, 0, 3, 2], &[0xFF, 1, 1, 3, 2]]]), ..NONE
    },
    Extra { name: "HDR", choices: NO_YES, vid: 0x1532, pids: &[0x0E05], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 2]], &[&[0xFF, 2, 1]]]), ..NONE },
    Extra { name: "Style du HDR", choices: &["Sombre", "Clair"], vid: 0x1532, pids: &[0x0E05], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 7]], &[&[0xFF, 7, 1]]]), ..NONE },
    Extra { name: "Mise au point auto", choices: &["Réactive", "Posée"], vid: 0x1532, pids: &[0x0E05], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 6]], &[&[0xFF, 6, 1]]]), ..NONE },
    // Dell UltraSharp WB7022
    Extra { name: "Champ de vision", choices: &["90°", "78°", "65°"], vid: 0x413C, pids: &[0xC015], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 0x10, 1, 0x5A]], &[&[0xFF, 0x10, 1, 0x4E]], &[&[0xFF, 0x10, 1, 0x41]]]), ..NONE },
    Extra { name: "HDR", choices: NO_YES, vid: 0x413C, pids: &[0xC015], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 0x11, 0]], &[&[0xFF, 0x11, 1]]]), ..NONE },
    Extra { name: "Suivre mon visage", choices: NO_YES, vid: 0x413C, pids: &[0xC015], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 0x14, 1, 0]], &[&[0xFF, 0x14, 1, 1]]]), ..NONE },
    Extra { name: "Cadrage du suivi", choices: &["Normal", "Serré"], vid: 0x413C, pids: &[0xC015], unit: EU1, selector: 1, len: 8, how: How::Say(&[&[&[0xFF, 0x14, 0x12, 1]], &[&[0xFF, 0x14, 0x12, 2]]]), ..NONE },
    // AnkerWork C310
    Extra {
        name: "Champ de vision", choices: &["95°", "78°", "65°", "Suivi automatique"], vid: 0x291A, pids: &[0x3367], unit: ANKER, selector: 0x10, len: 7,
        how: How::Whole(&[&[0, 1, 0x41, 0, 0, 0, 0], &[0, 1, 0x4E, 0, 0, 0, 0], &[0, 1, 0x5F, 0, 0, 0, 0], &[2, 1, 0x5F, 0, 0, 0, 0]]), ..NONE
    },
    Extra { name: "Mise au point sur le visage", choices: NO_YES, vid: 0x291A, pids: &[0x3367], unit: ANKER, selector: 0x1B, len: 1, how: How::Byte { at: 0, values: &[0, 1] }, ..NONE },
    Extra { name: "Micro : réduire le bruit", choices: NO_YES, vid: 0x291A, pids: &[0x3367], unit: ANKER, selector: 0x1D, len: 1, how: How::Byte { at: 0, values: &[0, 1] }, ..NONE },
    Extra { name: "Micro : direction", choices: &["Tout autour", "Devant"], vid: 0x291A, pids: &[0x3367], unit: ANKER, selector: 0x1F, len: 2, how: How::Whole(&[&[0, 0], &[0x5A, 0]]), ..NONE },
    // Elgato Facecam 4K et MK.2
    Extra { name: "HDR", choices: NO_YES, vid: 0x0FD9, pids: FACECAMS, unit: ELGATO, selector: 21, len: 1, how: How::Byte { at: 0, values: &[0, 1] }, ..NONE },
    Extra { name: "Mesure de la lumière", choices: &["Centre", "Point", "Toute l'image"], vid: 0x0FD9, pids: FACECAMS, unit: ELGATO, selector: 2, len: 1, how: How::Byte { at: 0, values: &[0, 1, 2] }, ..NONE },
    Extra { name: "Réduction du bruit (image)", vid: 0x0FD9, pids: FACECAMS, unit: ELGATO2, selector: 3, len: 1, how: How::Number { max: 100 }, ..NONE },
    Extra { name: "Réduction du bruit (mouvement)", vid: 0x0FD9, pids: FACECAMS, unit: ELGATO2, selector: 20, len: 1, how: How::Number { max: 100 }, ..NONE },
    // Insta360 Link, Link 2 et 2C
    Extra { name: "HDR", choices: NO_YES, vid: 0x2E1A, pids: LINKS, unit: INSTA, selector: 0x1B, len: 2, how: How::Bit(2), ..NONE },
    Extra { name: "Image en miroir", choices: NO_YES, vid: 0x2E1A, pids: LINKS, unit: INSTA, selector: 0x1B, len: 2, how: How::Bit(3), ..NONE },
    Extra { name: "Zoom intelligent", choices: NO_YES, vid: 0x2E1A, pids: LINKS, unit: INSTA, selector: 0x1B, len: 2, how: How::Bit(0), ..NONE },
    Extra { name: "Gestes de la main", choices: NO_YES, vid: 0x2E1A, pids: LINKS, unit: INSTA, selector: 0x1B, len: 2, how: How::Bit(4), ..NONE },
    // OBSBOT Meet
    Extra { name: "Champ de vision", choices: &["86°", "78°", "65°"], vid: 0x3564, named: "meet", unit: OBSBOT, selector: 6, len: 60, how: How::Say(&[&[&[4, 1, 0]], &[&[4, 1, 1]], &[&[4, 1, 2]]]), ..NONE },
    Extra { name: "HDR", choices: NO_YES, vid: 0x3564, named: "meet", unit: OBSBOT, selector: 6, len: 60, how: How::Say(&[&[&[1, 1, 0]], &[&[1, 1, 1]]]), ..NONE },
    Extra { name: "Effet", choices: &["Aucun", "Flou derrière moi", "Cadrage automatique"], vid: 0x3564, named: "meet", unit: OBSBOT, selector: 6, len: 60, how: How::Say(&[&[&[0, 1, 0]], &[&[5, 1, 0x12], &[0, 1, 1]], &[&[0, 1, 2]]]), ..NONE },
    Extra { name: "Micro : réduire le bruit", choices: NO_YES, vid: 0x3564, named: "meet", unit: OBSBOT, selector: 6, len: 60, how: How::Say(&[&[&[0x0A, 1, 0]], &[&[0x0A, 1, 1]]]), ..NONE },
];

impl Extra {
    /// Du plus petit au plus grand.
    pub fn range(&self) -> (i32, i32) {
        match self.how {
            How::Number { max } => (0, max),
            _ => (0, self.choices.len() as i32 - 1),
        }
    }

    /// La valeur en cours. Rien si la caméra ne la dit pas ou qu'elle est inconnue.
    pub fn read(&self, d: &[u8]) -> Option<i32> {
        match &self.how {
            How::Byte { at, values } => values.iter().position(|v| Some(v) == d.get(*at)).map(|i| i as i32),
            How::Bit(b) => d.get(*b as usize / 8).map(|x| (x >> (b % 8) & 1) as i32),
            How::Number { max } => d.first().map(|x| (*x as i32).min(*max)),
            How::Whole(all) => all.iter().position(|m| *m == d).map(|i| i as i32),
            How::Say(_) => None,
        }
    }

    /// Les messages à envoyer. `now` : ce que la caméra vient de répondre ; ses autres octets ne changent pas.
    pub fn write(&self, now: &[u8], value: i32) -> Option<Vec<Vec<u8>>> {
        let i = usize::try_from(value).ok()?;
        let full = |m: &[u8]| {
            let mut v = m.to_vec();
            v.resize(self.len, 0);
            v
        };
        if now.len() != self.len {
            return None;
        }
        let mut b = now.to_vec();
        match &self.how {
            How::Byte { at, values } => b[*at] = *values.get(i)?,
            How::Bit(n) if i < 2 => b[*n as usize / 8] = b[*n as usize / 8] & !(1 << (n % 8)) | (i as u8) << (n % 8),
            How::Number { max } if value <= *max => b[0] = value as u8,
            How::Whole(all) => b = full(all.get(i)?),
            How::Say(all) => return Some(all.get(i)?.iter().map(|m| full(m)).collect()),
            _ => return None,
        }
        Some(vec![b])
    }
}

/// Les réglages à essayer sur cette webcam.
pub fn extras(vid: u16, pid: u16, name: &str) -> impl Iterator<Item = &'static Extra> {
    let name = name.to_lowercase();
    EXTRAS.iter().filter(move |e| e.vid == vid && (e.pids.is_empty() || e.pids.contains(&pid)) && name.contains(e.named))
}

/// Numéros USB dans le chemin d'un appareil (« …vid_046d&pid_082d… »).
pub fn ids(path: &str) -> Option<(u16, u16)> {
    let p = path.to_lowercase();
    let n = |k: &str| u16::from_str_radix(p.split_once(k)?.1.get(..4)?, 16).ok();
    Some((n("vid_")?, n("pid_")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_coherente() {
        for e in EXTRAS {
            assert!(!e.name.is_empty() && e.unit != 0 && e.selector > 0 && e.len > 0 && e.vid != 0);
            assert!(!e.pids.is_empty() || !e.named.is_empty() || e.vid == LOGI, "{} : trop large", e.name);
            let (lo, hi) = e.range();
            let now = vec![0x55u8; e.len];
            for v in lo..=hi {
                let m = e.write(&now, v).unwrap_or_else(|| panic!("{} {v}", e.name));
                assert!(!m.is_empty() && m.iter().all(|b| b.len() == e.len), "{}", e.name);
                if !matches!(e.how, How::Say(_)) {
                    assert_eq!(e.read(&m[0]), Some(v), "{}", e.name);
                }
            }
            assert!(e.write(&now, hi + 1).is_none() && e.write(&now, -1).is_none() && e.write(&[], lo).is_none());
        }
    }

    /// Le témoin d'une webcam ne peut pas être éteint, et rien ne s'enregistre dans une Kiyo Pro.
    #[test]
    fn jamais_de_camera_qui_filme_en_cachette() {
        for e in EXTRAS.iter().filter(|e| e.name == LED) {
            for v in 0..3 {
                let m = &e.write(&vec![0; e.len], v).unwrap()[0];
                assert_ne!(m[if e.len == 5 { 1 } else { 0 }], 0);
            }
        }
        for e in EXTRAS.iter().filter(|e| e.vid == 0x1532) {
            let (lo, hi) = e.range();
            assert!((lo..=hi).flat_map(|v| e.write(&[0; 8], v).unwrap()).all(|m| m[0] == 0xFF));
        }
    }

    #[test]
    fn ne_touche_qu_a_son_octet() {
        let led = extras(LOGI, 0x082D, "HD Pro Webcam C920").next().unwrap();
        assert_eq!(led.write(&[1, 3, 7, 8, 9], 1), Some(vec![vec![1, 1, 7, 8, 9]]));
        assert_eq!(led.read(&[1, 0, 7, 8, 9]), None, "éteint par un autre logiciel");
        let hdr = extras(0x2E1A, 0x4C04, "Insta360 Link 2").next().unwrap();
        assert_eq!(hdr.write(&[0b1000_0011, 0xAA], 1), Some(vec![vec![0b1000_0111, 0xAA]]));
    }

    #[test]
    fn numeros_dans_le_chemin() {
        assert_eq!(ids(r"\\?\usb#vid_046d&pid_082d&mi_00#7&1a2b&0&0000#{65e8773d}\global"), Some((0x046D, 0x082D)));
        assert_eq!(ids(r"\\?\root#media#0000"), None);
        assert_eq!(extras(LOGI, 0x082D, "C920").map(|e| e.name).collect::<Vec<_>>(), [LED, LED]);
        assert_eq!(extras(0x3564, 1, "OBSBOT Tiny").count(), 0);
    }
}
