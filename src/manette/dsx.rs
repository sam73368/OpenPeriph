//! Mods écrits pour DSX : ils envoient leurs effets sur le port local 6969. OpenPeriph
//! comprend les mêmes messages, sans DSX. Porté de ZerkSense5 (MIT).

use super::gachettes::{entre, zones, Brut, Effet, Genre, LIBRE};
use crate::color::Rgb;
use serde_json::Value;

pub const PORT: u16 = 6969;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ordre {
    /// 0 gauche, 1 droite.
    Gachette(usize, Brut),
    Couleur(Rgb),
    Joueurs(u8),
    Micro(u8),
    Rendre,
}

fn int(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Value::Bool(b) => *b as i64,
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Un nombre, ou son nom dans la liste.
fn named(v: &Value, names: &[&str]) -> usize {
    v.as_str().and_then(|s| names.iter().position(|n| n.eq_ignore_ascii_case(s))).unwrap_or(int(v).clamp(0, 255) as usize)
}

const KINDS: [&str; 8] = ["Invalid", "TriggerUpdate", "RGBUpdate", "PlayerLED", "TriggerThreshold", "MicLED", "PlayerLEDNewRevision", "ResetToUserSettings"];
const MODES: [&str; 19] = [
    "Normal", "GameCube", "VerySoft", "Soft", "Hard", "VeryHard", "Hardest", "Rigid", "VibrateTrigger", "Choppy", "Medium", "VibrateTriggerPulse", "CustomTriggerValue", "Resistance", "Bow", "Galloping",
    "SemiAutomaticGun", "AutomaticGun", "Machine",
];
const CUSTOM: [u8; 17] = [0, 1, 0x21, 5, 0x25, 2, 0x22, 6, 0x26, 6, 0x26, 6, 0x26, 6, 0x26, 6, 0x26];

fn effect(mode: usize, a: &[i64]) -> Brut {
    let at = |i: usize| a.get(i).copied().unwrap_or(0).clamp(0, 255) as u8;
    let e = |genre, debut, fin, force: u8, force_fin, frequence| {
        let mut f = Effet { genre, debut, fin, force, force_fin, frequence, brut: None };
        f.fix();
        f.encode()
    };
    let hard = |debut, force| if force == 0 { LIBRE } else { e(Genre::Resistance, debut, 9, force, 1, 1) };
    let pair = |a: u8, b: u8| (b & 7) << 3 | a & 7;
    match mode {
        1 => hard(8, 8),
        2 => hard(0, 1),
        3 => hard(0, 3),
        4 => hard(0, 6),
        5 => hard(0, 7),
        6 | 7 => hard(0, 8),
        8 => e(Genre::Vibration, 0, 9, 8, 1, if a.is_empty() { 10 } else { at(0) }),
        9 => zones(0x21, [8, 0, 8, 0, 8, 0, 8, 0, 8, 0]),
        10 => hard(0, 4),
        11 => e(Genre::Vibration, 0, 9, 4, 1, 10),
        12 => {
            let mut b = [0; 11];
            b[0] = CUSTOM.get(at(0) as usize).copied().unwrap_or(0);
            for i in 0..7 {
                b[1 + i] = at(1 + i);
            }
            b
        }
        13 => hard(at(0), at(1)),
        14 => e(Genre::Arc, at(0), at(1), at(2), at(3), 1),
        15 => entre(0x23, at(0), at(1), &[pair(at(2), at(3)), at(4)]),
        16 => e(Genre::Detente, at(0), at(1), at(2), 1, 1),
        17 if at(1) == 0 => LIBRE,
        17 => e(Genre::Vibration, at(0), 9, at(1), 1, at(2)),
        18 => entre(0x27, at(0), at(1), &[pair(at(2), at(3)), at(4), at(5)]),
        _ => LIBRE,
    }
}

/// Lit un message. Ce qui est incompréhensible est ignoré.
pub fn lire(d: &[u8]) -> Vec<Ordre> {
    let d = d.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(d);
    let Ok(v) = serde_json::from_slice::<Value>(d) else { return vec![] };
    let mut out = vec![];
    for i in v["instructions"].as_array().into_iter().flatten().take(64) {
        let p: &[Value] = i["parameters"].as_array().map_or(&[], |p| p);
        let n = |k: usize| int(&p[k]).clamp(0, 255) as u8;
        out.push(match named(&i["type"], &KINDS) {
            1 if p.len() >= 3 => {
                let a: Vec<i64> = p[3..].iter().map(int).collect();
                Ordre::Gachette(if named(&p[1], &["Invalid", "Left", "Right"]) == 1 { 0 } else { 1 }, effect(named(&p[2], &MODES), &a))
            }
            2 if p.len() >= 4 => Ordre::Couleur(Rgb::new(n(1), n(2), n(3))),
            3 if p.len() >= 6 => Ordre::Joueurs((0..5).fold(0, |m, k| m | ((n(1 + k) != 0) as u8) << k)),
            5 if p.len() >= 2 => Ordre::Micro([1, 2, 0][n(1).min(2) as usize]),
            6 if p.len() >= 2 => Ordre::Joueurs([4, 0x0A, 0x15, 0x1B, 0x1F, 0][n(1).min(5) as usize]),
            7 => Ordre::Rendre,
            _ => continue,
        });
    }
    out
}

/// Réponse que certains mods attendent.
pub fn reponse(batterie: Option<u8>) -> Vec<u8> {
    let n = crate::platform::now();
    serde_json::json!({
        "Status": "DSX Received UDP Instructions",
        "TimeReceived": format!("{:02}:{:02}", n.hour, n.minute),
        "isControllerConnected": batterie.is_some(),
        "BatteryLevel": batterie.unwrap_or(0),
    })
    .to_string()
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_d_un_mod() {
        let m = br#"{"instructions":[{"type":1,"parameters":[0,1,13,2,5]},{"type":"TriggerUpdate","parameters":[0,"Right","Bow",1,7,5,8]},{"type":2,"parameters":[0,10,20,300]},{"type":5,"parameters":[0,1]},{"type":6,"parameters":[0,0]},{"type":7,"parameters":[0]}]}"#;
        assert_eq!(
            lire(m),
            [
                Ordre::Gachette(0, Effet { genre: Genre::Resistance, debut: 2, force: 5, ..Default::default() }.encode()),
                Ordre::Gachette(1, Effet { genre: Genre::Arc, debut: 1, fin: 7, force: 5, force_fin: 8, ..Default::default() }.encode()),
                Ordre::Couleur(Rgb::new(10, 20, 255)),
                Ordre::Micro(2),
                Ordre::Joueurs(4),
                Ordre::Rendre,
            ]
        );
    }

    #[test]
    fn n_importe_quoi_est_ignore() {
        for m in [&b""[..], b"{}", b"{\"instructions\":3}", b"{\"instructions\":[1,{\"type\":1},{\"type\":1,\"parameters\":[1]},{\"type\":99,\"parameters\":[]}]}", b"\xFF\xFE"] {
            assert!(lire(m).is_empty());
        }
        for mode in 0..40 {
            for x in [-5i64, 0, 9, 999] {
                effect(mode, &[x; 7]);
                effect(mode, &[]);
            }
        }
        assert!(String::from_utf8(reponse(Some(55))).unwrap().contains("\"BatteryLevel\":55"));
    }
}
