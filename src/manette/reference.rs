//! Compare, octet par octet, avec ce qu'écrit le vrai code de ZerkSense5 (outils/banc_dualsense).

use super::entree::{self, Brut};
use super::etat::{self, Etat};
use super::gachettes::{Effet, Genre};
use super::gyro::{Axe, Gyro, Mode, Quand, Visee};
use super::vibrations::{Ecoute, Son};
use super::{dsx, Reglages};

fn lignes(k: &str) -> Vec<Vec<&'static str>> {
    let v: Vec<Vec<&str>> = include_str!("../../tests/reference/dualsense.txt").lines().map(|l| l.split(' ').collect::<Vec<_>>()).filter(|l| l[0] == k).collect();
    assert!(!v.is_empty(), "{k}");
    v
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

#[test]
fn gachettes() {
    let g = [Genre::Libre, Genre::Resistance, Genre::Pente, Genre::Detente, Genre::Arc, Genre::Vibration];
    for l in lignes("g") {
        let n: Vec<u8> = l[1..7].iter().map(|x| x.parse().unwrap()).collect();
        let e = Effet { genre: g[n[0] as usize], debut: n[1], fin: n[2], force: n[3], force_fin: n[4], frequence: n[5], brut: None };
        assert_eq!(e.encode().to_vec(), hex(l[7]), "{l:?}");
    }
}

#[test]
fn mods_dsx() {
    for l in lignes("d") {
        let v = if l[2] == "-" { String::new() } else { format!(",{}", l[2]) };
        let m = format!("{{\"instructions\":[{{\"type\":1,\"parameters\":[0,2,{}{v}]}}]}}", l[1]);
        let [dsx::Ordre::Gachette(1, e)] = dsx::lire(m.as_bytes())[..] else { panic!("{l:?}") };
        assert_eq!(e.to_vec(), hex(l[3]), "{l:?}");
    }
}

#[test]
fn messages_bluetooth() {
    let mut seq = 0;
    for l in lignes("b") {
        let mut p = Etat(hex(l[1]).try_into().unwrap()).report31();
        etat::seal(&mut p, &mut seq);
        assert_eq!(p, hex(l[2]));
    }
    let mut n = 0;
    for l in lignes("v") {
        let mut p = etat::haptics(&hex(l[1]), &mut n, 48, false);
        etat::seal(&mut p, &mut seq);
        assert_eq!(p, hex(l[2]));
    }
}

#[test]
fn boutons() {
    for l in lignes("l") {
        let s: Brut = hex(l[1]).try_into().unwrap();
        let m = |i: usize| u64::from_str_radix(l[i], 16).unwrap();
        assert_eq!(entree::lire(&s), m(2), "{l:?}");
        let (mut a, mut b) = (s, s);
        entree::cacher(&mut a, m(3));
        assert_eq!(a.to_vec(), hex(l[4]), "cacher {:x}", m(3));
        entree::presser(&mut b, m(3) & 0x7F_801F_FFFF, 100, 200);
        assert_eq!(b.to_vec(), hex(l[5]), "presser {:x}", m(3));
    }
}

#[test]
fn vibrations_du_son() {
    for l in lignes("h") {
        let n: Vec<u16> = l[1..7].iter().map(|x| x.parse().unwrap()).collect();
        let r = Son { force: n[0], grave: n[1], seuil: n[2] as u8, douceur: n[3], chocs: n[4] == 1, complet: n[5] == 1, ..Default::default() };
        let (mut e, mut o) = (Ecoute::default(), vec![]);
        for b in 0..100 {
            let x: Vec<f32> = (0..480)
                .flat_map(|i| {
                    let t = (b * 480 + i) as f64 / 48_000.0;
                    let w = |hz: f64| (t * std::f64::consts::TAU * hz).sin();
                    [(w(55.0) * 0.3 * (-(t * 4.0 % 1.0) * 8.0).exp() + w(700.0) * 0.05) as f32, (w(90.0) * 0.1) as f32]
                })
                .collect();
            e.feed(&x, &r, &mut o);
        }
        for (i, w) in l[7..].iter().enumerate() {
            let (a, b) = w.split_once(':').unwrap();
            let got = o[i * 40];
            for (g, w) in got.iter().zip([a, b]) {
                assert!((g - w.parse::<f32>().unwrap()).abs() < 2e-3, "{n:?} {i} : {got:?}, {w}");
            }
        }
    }
}

#[test]
fn gyroscope() {
    for l in lignes("y") {
        let axe = [Axe::Lacet, Axe::Roulis, Axe::Deux][l[2].parse::<usize>().unwrap()];
        let mode = [Mode::Non, Mode::Souris, Mode::Stick][l[4].parse::<usize>().unwrap()];
        let r = Reglages { visee: Visee { mode, axe, quand: Quand::Toujours, inverse: l[3] == "1", ..Default::default() }, ..Default::default() };
        let mut g = Gyro::new(Some(&hex(l[1])));
        let (mut x, mut y) = (0, 0);
        for i in 0..300u32 {
            let mut s = entree::repos();
            let t = i as f64;
            for (o, v) in [(15, 900.0 * (t / 20.0).sin()), (17, 1500.0 * (t / 33.0).cos()), (19, 700.0 * (t / 11.0).sin())] {
                s[o..o + 2].copy_from_slice(&(v as i16).to_le_bytes());
            }
            s[27..31].copy_from_slice(&(i * 12_000).to_le_bytes());
            let d = g.step(&mut s, 0, &r);
            (x, y) = (x + d.0, y + d.1);
            if i % 25 == 24 {
                assert_eq!(format!("{x},{y},{},{}", s[2], s[3]), l[5 + i as usize / 25], "{l:?}");
            }
        }
    }
}
