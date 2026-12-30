//! Touches du clavier : un seul code par touche physique, son nom, et sa place sur le dessin.
//!
//! Windows donne parfois le même numéro à deux touches, ou deux numéros à la même. Ici :
//! - sous 0x100, le code virtuel de Windows ;
//! - `PAD_ENTER`, l'Entrée du pavé numérique ;
//! - à partir de `UNKNOWN`, une touche que Windows ne sait pas nommer, d'après son code de balayage.

pub const PAD_ENTER: u16 = 0x10D;
pub const UNKNOWN: u16 = 0x1000;

/// Codes de balayage des touches qui écrivent, à partir du code HID 0x04. Ils dépendent de la
/// position, pas de la langue du clavier.
#[rustfmt::skip]
pub const SCAN: [u8; 53] = [
    0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13,
    0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
    0x1C, 0x01, 0x0E, 0x0F, 0x39, 0x0C, 0x0D, 0x1A, 0x1B, 0x2B, 0x2B, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35,
];

/// Touches qui ne changent pas avec la langue : code HID, code de touche.
#[rustfmt::skip]
pub const FIXED: &[(u8, u16)] = &[
    (0x28, 0x0D), (0x29, 0x1B), (0x2A, 0x08), (0x2B, 0x09), (0x2C, 0x20),
    (0x39, 0x14), (0x3A, 0x70), (0x3B, 0x71), (0x3C, 0x72), (0x3D, 0x73), (0x3E, 0x74), (0x3F, 0x75), (0x40, 0x76),
    (0x41, 0x77), (0x42, 0x78), (0x43, 0x79), (0x44, 0x7A), (0x45, 0x7B), (0x46, 0x2C), (0x47, 0x91), (0x48, 0x13),
    (0x49, 0x2D), (0x4A, 0x24), (0x4B, 0x21), (0x4C, 0x2E), (0x4D, 0x23), (0x4E, 0x22), (0x4F, 0x27), (0x50, 0x25),
    (0x51, 0x28), (0x52, 0x26), (0x53, 0x90), (0x54, 0x6F), (0x55, 0x6A), (0x56, 0x6D), (0x57, 0x6B), (0x58, PAD_ENTER), (0x59, 0x61),
    (0x5A, 0x62), (0x5B, 0x63), (0x5C, 0x64), (0x5D, 0x65), (0x5E, 0x66), (0x5F, 0x67), (0x60, 0x68), (0x61, 0x69),
    (0x62, 0x60), (0x63, 0x6E), (0x65, 0x5D), (0xE0, 0xA2), (0xE1, 0xA0), (0xE2, 0xA4), (0xE3, 0x5B), (0xE4, 0xA3), (0xE5, 0xA1),
    (0xE6, 0xA5), (0xE7, 0x5C),
];

/// Un seul code par touche, quelle que soit la façon dont Windows l'annonce.
pub fn code(vk: u16, scan: u16, ext: bool) -> u16 {
    match vk {
        // Ctrl + Pause arrive sous un autre nom.
        0x03 => 0x13,
        0x0D if ext => PAD_ENTER,
        0x10 => if scan == 0x36 { 0xA1 } else { 0xA0 },
        0x11 => if ext { 0xA3 } else { 0xA2 },
        0x12 => if ext { 0xA5 } else { 0xA4 },
        // Pavé numérique quand Verr. num est éteint.
        0x0C | 0x21..=0x28 | 0x2D | 0x2E if !ext => match scan {
            0x47 => 0x67, 0x48 => 0x68, 0x49 => 0x69, 0x4B => 0x64, 0x4C => 0x65, 0x4D => 0x66,
            0x4F => 0x61, 0x50 => 0x62, 0x51 => 0x63, 0x52 => 0x60, 0x53 => 0x6E,
            _ => vk,
        },
        0 | 0xFF => UNKNOWN | (ext as u16) << 8 | (scan & 0xFF),
        _ => vk,
    }
}

/// Place de la touche sur un clavier (code HID), pour l'allumer sur le dessin.
pub fn place(code: u16, scan: u16, ext: bool) -> Option<u8> {
    if let Some(x) = FIXED.iter().find(|x| x.1 == code) {
        return Some(x.0);
    }
    match (scan, ext) {
        (0, _) | (_, true) => None,
        (0x56, _) => Some(0x64),
        _ => SCAN.iter().position(|s| *s as u16 == scan).map(|i| i as u8 + 4),
    }
}

/// Code d'une touche d'après sa place, dans la langue du clavier.
pub fn at(hid: u8) -> Option<u16> {
    if let Some(x) = FIXED.iter().find(|x| x.0 == hid) {
        return Some(x.1);
    }
    let scan = match hid {
        0x64 => 0x56,
        4..=0x38 => SCAN[hid as usize - 4],
        _ => return None,
    };
    crate::platform::scan_vk(scan as u16).filter(|v| *v != 0)
}

/// Touche qui peut agir seule sans gêner l'écriture ni un jeu.
pub fn quiet(code: u16) -> bool {
    matches!(code, 0x13 | 0x91 | 0x2C | 0x5D | 0x7C..=0x87 | 0xA6..=0xB7)
}

/// Nom français des touches qui n'écrivent pas.
pub fn name(code: u16) -> Option<String> {
    let fixed = match code {
        0x08 => "Retour arrière", 0x09 => "Tab", 0x0D => "Entrée", PAD_ENTER => "Entrée (pavé)", 0x13 => "Pause", 0x14 => "Verr. Maj",
        0x1B => "Échap", 0x20 => "Espace", 0x21 => "Page préc.", 0x22 => "Page suiv.", 0x23 => "Fin", 0x24 => "Début",
        0x25 => "Gauche", 0x26 => "Haut", 0x27 => "Droite", 0x28 => "Bas", 0x2C => "Impr. écran", 0x2D => "Inser", 0x2E => "Suppr",
        0x5B => "Win gauche", 0x5C => "Win droite", 0x5D => "Menu", 0x5F => "Veille",
        0x6A => "* (pavé)", 0x6B => "+ (pavé)", 0x6D => "- (pavé)", 0x6E => ". (pavé)", 0x6F => "/ (pavé)",
        0x90 => "Verr. num", 0x91 => "Arrêt défil.",
        0xA0 => "Maj gauche", 0xA1 => "Maj droite", 0xA2 => "Ctrl gauche", 0xA3 => "Ctrl droite", 0xA4 => "Alt", 0xA5 => "Alt Gr",
        0xA6 => "Précédent (navigateur)", 0xA7 => "Suivant (navigateur)", 0xA8 => "Actualiser", 0xA9 => "Arrêter", 0xAA => "Recherche", 0xAB => "Favoris", 0xAC => "Page d'accueil",
        0xAD => "Son coupé", 0xAE => "Volume moins", 0xAF => "Volume plus", 0xB0 => "Morceau suivant", 0xB1 => "Morceau précédent",
        0xB2 => "Arrêter la musique", 0xB3 => "Lecture ou pause", 0xB4 => "Courriel", 0xB5 => "Lecteur de musique", 0xB6 => "Application 1", 0xB7 => "Calculatrice",
        _ => "",
    };
    match code {
        _ if !fixed.is_empty() => Some(fixed.into()),
        0x60..=0x69 => Some(format!("{} (pavé)", code - 0x60)),
        0x70..=0x87 => Some(format!("F{}", code - 0x6F)),
        c if c >= UNKNOWN => Some(format!("Touche spéciale {}{:02X}", if c & 0x100 != 0 { "E0 " } else { "" }, c & 0xFF)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_touche_un_code() {
        // Pause, seule ou avec Ctrl, telle que l'écoute puis la lecture brute la voient.
        for (vk, scan) in [(0x13, 0x45), (0x03, 0x46), (0x13, 0x1D)] {
            assert_eq!(code(vk, scan, false), 0x13);
            assert_eq!(place(0x13, scan, false), Some(0x48));
        }
        assert_eq!((code(0x90, 0x45, true), place(0x90, 0x45, true)), (0x90, Some(0x53)), "Verr. num n'est pas Pause");
        assert_eq!((code(0x0D, 0x1C, false), code(0x0D, 0x1C, true)), (0x0D, PAD_ENTER));
        assert_eq!((code(0x23, 0x4F, false), code(0x23, 0x4F, true)), (0x61, 0x23), "1 du pavé et Fin");
        assert_eq!((code(0x10, 0x36, false), code(0x11, 0x1D, true)), (0xA1, 0xA3));
        assert_eq!(code(0xFF, 0x5A, true), 0x115A);
        assert_eq!(place(0x115A, 0x5A, true), None);
        assert_eq!((place(0x41, 0x1E, false), place(0xE2, 0x56, false)), (Some(4), Some(0x64)));
    }

    #[test]
    fn chaque_place_a_un_code_et_un_nom() {
        for hid in (4..=0x65).chain(0xE0..=0xE7) {
            let c = at(hid).unwrap_or_else(|| panic!("{hid:#X}"));
            if FIXED.iter().any(|x| x.0 == hid) {
                assert!(name(c).is_some(), "{hid:#X}");
                assert_eq!(place(c, 0, false), Some(hid));
            }
        }
    }

    #[test]
    fn touches_qui_agissent_seules() {
        assert!(quiet(0x13) && quiet(0x91) && quiet(0x7C) && quiet(0xB3));
        assert!(!quiet(0x41) && !quiet(0x20) && !quiet(0x74) && !quiet(0x14) && !quiet(0xA2));
    }
}
