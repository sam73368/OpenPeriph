//! Un faux Windows se branche sur la prise. Ses questions, et les réponses attendues, viennent du
//! vrai serveur de ZerkSense5 (outils/banc_usb).

use super::appareils::{self, Vraie};
use super::{usbip::Serveur, Mode};
use crate::color::Rgb;
use crate::manette::etat::{self, Etat};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn hex(s: &str) -> Vec<u8> {
    if s == "-" { vec![] } else { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect() }
}
fn txt(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Note tout ce qu'on lui demande.
#[derive(Default)]
struct Carnet {
    l: Mutex<Vec<String>>,
    son: Mutex<Vec<[f32; 4]>>,
}

impl Carnet {
    fn note(&self, s: String) {
        self.l.lock().unwrap().push(s);
    }
    fn prends(&self) -> Vec<String> {
        std::mem::take(&mut self.l.lock().unwrap())
    }
}

impl Vraie for Carnet {
    fn donnees(&self, id: u8) -> Option<Vec<u8>> {
        matches!(id, 5 | 9 | 0x20 | 0x22).then(|| (0..63u32).map(|i| (id as u32 * 7 + i * 3) as u8).collect())
    }
    fn regle(&self, e: Etat) {
        self.note(format!("t {}", txt(&e.0)));
    }
    fn jeu(&self, e: Etat) {
        self.note(format!("j {}", txt(&e.0)));
    }
    fn moteurs(&self, a: u8, b: u8) {
        self.note(format!("m {a} {b}"));
    }
    fn lumiere(&self, c: Rgb) {
        self.note(format!("c {} {} {}", c.r, c.g, c.b));
    }
    fn joueur(&self, n: u8) {
        self.note(format!("n {n}"));
    }
    fn joue(&self, s: &[[f32; 4]]) {
        self.son.lock().unwrap().extend(s);
    }
    fn haut_parleur(&self, o: bool) {
        self.note(format!("hp {o}"));
    }
    fn micro(&self, o: bool) {
        self.note(format!("micro {o}"));
    }
    fn parle(&self, out: &mut [i16]) {
        out.iter_mut().enumerate().for_each(|(i, o)| *o = i as i16 + 1);
    }
}

fn appareil(mode: Mode, v: Arc<dyn Vraie>, pc: &str) -> Arc<dyn appareils::Manette> {
    match mode {
        Mode::Xbox360 => Arc::new(appareils::Xbox360::new(v, pc)),
        Mode::DualShock4 => Arc::new(appareils::DualShock4::new(v, pc)),
        _ => Arc::new(appareils::DualSense::new(v)),
    }
}

/// Le côté de Windows.
struct Client(TcpStream, u32);

impl Client {
    fn brancher(port: u16) -> (Self, Vec<u8>) {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut b = hex("0111800300000000");
        b.extend([b'1', b'-', b'1']);
        b.resize(40, 0);
        c.write_all(&b).unwrap();
        let mut r = vec![0; 8];
        c.read_exact(&mut r).unwrap();
        if r[7] == 0 {
            r.resize(320, 0);
            c.read_exact(&mut r[8..]).unwrap();
        }
        (Self(c, 0), r)
    }
    fn envoie(&mut self, ep: u32, entree: bool, len: usize, data: &[u8], setup: &[u8], iso: &[(u32, u32)]) -> u32 {
        self.1 += 1;
        let mut h = vec![0u8; 48];
        for (o, v) in [(0, 1), (4, self.1), (8, 0x10001), (12, entree as u32), (16, ep), (24, len as u32), (32, if iso.is_empty() { u32::MAX } else { iso.len() as u32 })] {
            h[o..o + 4].copy_from_slice(&v.to_be_bytes());
        }
        h[40..40 + setup.len()].copy_from_slice(setup);
        h.extend(data);
        for (o, n) in iso {
            for v in [*o, *n, 0, 0] {
                h.extend(v.to_be_bytes());
            }
        }
        self.0.write_all(&h).unwrap();
        self.1
    }
    /// Commande, numéro, code et taille.
    fn tete(&mut self) -> (u32, u32, i32, usize) {
        let mut h = [0u8; 48];
        self.0.read_exact(&mut h).unwrap();
        let g = |o: usize| u32::from_be_bytes(h[o..o + 4].try_into().unwrap());
        (g(0), g(4), g(20) as i32, g(24) as usize)
    }
    fn recoit(&mut self, entree: bool) -> (i32, Vec<u8>) {
        let (c, n, code, len) = self.tete();
        assert_eq!((c, n), (3, self.1));
        let mut b = vec![0; if entree { len } else { 0 }];
        self.0.read_exact(&mut b).unwrap();
        (code, b)
    }
}

/// Ce que notre manette note en plus ou autrement que l'original.
fn traduit(l: Vec<String>) -> Vec<String> {
    l.into_iter()
        .filter_map(|s| match s.as_str() {
            "hp true" | "hp false" => None,
            "micro true" => Some("o 1".into()),
            "micro false" => Some("o 0".into()),
            _ => Some(s),
        })
        .collect()
}

#[test]
fn comme_zerksense5() {
    let lines: Vec<Vec<&str>> = include_str!("../../../tests/reference/manettes_virtuelles.txt").lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').collect()).collect();
    let pc = lines[0][1];
    let mut i = 1;
    let mut compte = 0;
    while lines[i][1] != "son" {
        let mode = match lines[i][1] {
            "dualsense" => Mode::DualSense,
            "dualshock4" => Mode::DualShock4,
            _ => Mode::Xbox360,
        };
        let v = Arc::new(Carnet::default());
        let a = appareil(mode, v.clone(), pc);
        let s = Serveur::start(a.clone(), 0).unwrap();
        // Liste.
        let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        c.write_all(&hex("0111800500000000")).unwrap();
        let mut b = vec![];
        c.read_to_end(&mut b).unwrap();
        assert_eq!(txt(&b), lines[i + 1][1]);
        let (mut w, r) = Client::brancher(s.port);
        assert_eq!(txt(&r), lines[i + 2][1]);
        // Une seule place : un deuxième client est refusé.
        assert_eq!(Client::brancher(s.port).1, hex("0111000300000001"));
        i += 3;
        while lines[i][0] != "appareil" {
            let l = &lines[i];
            match l[0] {
                "q" => {
                    let (setup, data) = (hex(l[1]), hex(l[2]));
                    let e = setup[0] & 0x80 != 0;
                    w.envoie(0, e, l[3].parse().unwrap(), &data, &setup, &[]);
                    let (code, b) = w.recoit(e);
                    // Le numéro de série porte notre nom.
                    if !(mode == Mode::Xbox360 && l[1].starts_with("80060303")) {
                        assert_eq!((code, if b.is_empty() { "-".into() } else { txt(&b) }), (l[4].parse().unwrap(), l[5].to_string()), "{mode:?} {}", l[1]);
                    }
                }
                "e" => {
                    let st = hex(l[1]).try_into().unwrap();
                    let (ep, r) = if l[2] == "0" {
                        w.envoie(if mode == Mode::Xbox360 { 1 } else { 4 }, true, 64, &[], &[], &[]);
                        std::thread::sleep(Duration::from_millis(3));
                        a.etat(&st)
                    } else {
                        // Deux états d'avance : Windows ne lit que le plus récent.
                        let (ep, r) = a.etat(&hex(&"0102030405060708090000".repeat(6)[..126]).try_into().unwrap());
                        s.entree(ep, &r);
                        a.etat(&st)
                    };
                    s.entree(ep, &r);
                    if l[2] == "1" {
                        w.envoie(ep as u32, true, 64, &[], &[], &[]);
                    }
                    assert_eq!(txt(&w.recoit(true).1), l[3], "{mode:?}");
                    v.l.lock().unwrap().retain(|n| !n.starts_with('t') || l[2] == "0");
                }
                "s" => {
                    let d = hex(l[2]);
                    w.envoie(l[1].parse().unwrap(), false, d.len(), &d, &[], &[]);
                    assert_eq!(w.recoit(false).0, l[3].parse::<i32>().unwrap());
                }
                _ => unreachable!("{l:?}"),
            }
            compte += 1;
            let q = l[0];
            i += 1;
            let mut want = vec![];
            while !matches!(lines[i][0], "q" | "e" | "s" | "appareil") {
                want.push(lines[i].join(" "));
                i += 1;
            }
            // L'original répète aussi le message du jeu à la manette : ici, c'est `jeu` qui décide.
            if want.first().is_some_and(|w| w.starts_with('j')) {
                want.truncate(1);
            }
            let mut got = traduit(v.prends());
            // La couleur est redite par l'original seulement si elle change : ici, c'est la manette qui trie.
            if want.is_empty() && got.len() == 1 && got[0].starts_with('c') {
                got.clear();
            }
            if q == "e" {
                continue;
            }
            assert_eq!(got, want, "{mode:?} {l:?}");
        }
        s.stop();
    }
    assert!(compte > 250, "{compte}");
    // Messages de son, et changement de cadence.
    let mut n = 0u8;
    for l in &lines[i + 1..] {
        let on = |i: usize| l[i] == "1";
        match l[0] {
            "p" => {
                if l[3] == "0" {
                    n = 0;
                }
                let t = hex(l[5]);
                let p = etat::sound(&hex(l[4]).try_into().unwrap(), &[t[..200].try_into().unwrap(), t[200..].try_into().unwrap()], &mut n, 48, on(1), on(2));
                assert_eq!(txt(&p), l[6]);
            }
            "v" => assert_eq!(txt(&etat::haptics(&hex(l[2]), &mut 0, 48, on(1))), l[3]),
            "u" => assert_eq!(txt(&etat::micro(on(1))), l[2]),
            "r" => {
                let (mut c, mut o) = (super::son::Cadence::new(l[1].parse().unwrap(), l[2].parse().unwrap()), vec![]);
                for i in 0..100 {
                    c.push([(i as f32 * 0.3).sin(), (i as f32 * 0.11).cos()], &mut o);
                }
                assert_eq!(o.len(), l.len() - 3);
                for (a, w) in o.iter().zip(&l[3..]) {
                    let (x, y) = w.split_once(':').unwrap();
                    assert!((a[0] - x.parse::<f32>().unwrap()).abs() < 1e-4 && (a[1] - y.parse::<f32>().unwrap()).abs() < 1e-4, "{a:?} {w}");
                }
            }
            _ => unreachable!("{l:?}"),
        }
    }
}

#[test]
fn son_cadence_et_annulation() {
    let v = Arc::new(Carnet::default());
    let a = appareil(Mode::DualSense, v.clone(), "");
    let s = Serveur::start(a, 0).unwrap();
    let (mut w, _) = Client::brancher(s.port);
    for q in ["010b010001000000", "010b010002000000"] {
        w.envoie(0, false, 0, &[], &hex(q), &[]);
        assert_eq!(w.recoit(false).0, 0);
    }
    assert!(v.prends().iter().any(|l| l == "micro true"));
    // 200 ms de haut-parleur, par paquets de 10 ms : ça doit prendre 200 ms.
    let t = Instant::now();
    let iso: Vec<(u32, u32)> = (0..10).map(|i| (i * 384, 384)).collect();
    let data: Vec<u8> = (0..480).flat_map(|i: u16| [i as u8, (i >> 8) as u8, 0, 0, 0, 0x40, 0, 0xC0]).collect();
    for _ in 0..20 {
        w.envoie(1, false, data.len(), &data, &[], &iso);
    }
    for _ in 0..20 {
        let (_, _, code, n) = w.tete();
        let mut d = vec![0; 160];
        w.0.read_exact(&mut d).unwrap();
        assert_eq!((code, n, u32::from_be_bytes(d[24..28].try_into().unwrap())), (0, 3840, 384));
    }
    let e = t.elapsed().as_millis();
    assert!((190..400).contains(&e), "{e} ms");
    let son = v.son.lock().unwrap().clone();
    assert_eq!((son.len(), son[1]), (9600, [1.0 / 32768.0, 0.0, 0.5, -0.5]));
    // Micro : 192 octets par milliseconde, même si Windows en accepte plus.
    w.envoie(2, true, 1960, &[], &[], &(0..5).map(|i| (i * 392, 392)).collect::<Vec<_>>());
    let (_, _, _, n) = w.tete();
    let mut d = vec![0; n + 80];
    w.0.read_exact(&mut d).unwrap();
    assert_eq!((n, &d[..8]), (960, &[1, 0, 1, 0, 2, 0, 2, 0][..]));
    // Une lecture en attente peut être annulée ; une inconnue aussi.
    let seq = w.envoie(4, true, 64, &[], &[], &[]);
    for (who, want) in [(seq, -104), (999, 0)] {
        let mut h = vec![0u8; 48];
        h[3] = 2;
        h[4..8].copy_from_slice(&7000u32.to_be_bytes());
        h[20..24].copy_from_slice(&who.to_be_bytes());
        w.0.write_all(&h).unwrap();
        let r = w.tete();
        assert_eq!((r.0, r.1, r.2), (4, 7000, want));
    }
    // Une taille absurde ferme la prise sans planter, et un nouveau client peut venir.
    w.envoie(3, false, 1 << 30, &[], &[], &[]);
    let t = Instant::now();
    while s.branchee() {
        assert!(t.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(v.prends().iter().any(|l| l == "micro false"));
    let (_, r) = Client::brancher(s.port);
    assert_eq!(r.len(), 320);
    s.stop();
    std::thread::sleep(Duration::from_millis(80));
    assert!(!s.branchee());
}

/// La vraie chaîne, sauf la manette : un système branche la manette virtuelle avec ses propres pilotes.
/// Demande usbip (Linux, en root) ou usbip-win2 (Windows). Lancé par .github/workflows/manette.yml.
mod reel {
    use super::super::Pont;
    use super::*;
    use crate::guard::{Guard, Rules};
    use crate::manette::entree::{self, Bouton, Brut};
    use crate::manette::lien::{Fausse, Manette};
    use crate::manette::{Reglages, SONY};

    struct Banc {
        m: Arc<Manette>,
        log: crate::transport::Log,
        etat: Arc<Mutex<Brut>>,
    }

    fn banc() -> Banc {
        let log = crate::transport::Log::default();
        let etat = Arc::new(Mutex::new(entree::repos()));
        let mut a = Fausse::new(false);
        a.force = Some(etat.clone());
        let mut b = Fausse::new(false);
        b.journal = Some(log.clone());
        let mut calib = vec![0u8; 40];
        for (i, v) in [0i16, 0, 0, 8900, -8900, 8900, -8900, 8900, -8900, 540, 540, 8192, -8192, 8192, -8192, 8192, -8192].iter().enumerate() {
            calib[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        let mut paire = vec![0u8; 19];
        paire[..6].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        b.memoire = [(5, calib), (9, paire), (0x20, super::super::descripteurs::DS_MICROLOGICIEL.to_vec())].into();
        let m = Manette::open("054c:0ce6".into(), false, false, String::new(), Box::new(a), Box::new(Guard::new(Box::new(b), Rules::Vendor(SONY))));
        m.regler(&Arc::new(Reglages::default()), true, false);
        Banc { m, log, etat }
    }

    fn attends(quoi: &str, mut f: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while !f() {
            if t.elapsed() > Duration::from_secs(20) {
                println!("  ✗ {quoi}");
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("  ✓ {quoi} ({} ms)", t.elapsed().as_millis());
        true
    }

    /// Effet, couleur et voyants dans un message de câble.
    fn message() -> Vec<u8> {
        let e = Etat::default().color(Rgb::new(10, 200, 30)).trigger(1, &crate::manette::gachettes::zones(0x21, [0, 0, 5, 5, 5, 5, 5, 5, 5, 5]));
        e.report02()
    }

    impl Banc {
        fn vu(&self, f: impl Fn(&[u8]) -> bool) -> bool {
            self.log.lock().unwrap().iter().any(|p| f(p))
        }
        fn couleur_recue(&self) -> bool {
            self.vu(|p| p[0] == 0x31 && p[3 + 44..3 + 47] == [10, 200, 30]) && self.vu(|p| p[0] == 0x31 && p[3 + 10] == 0x21)
        }
        fn son_recu(&self) -> bool {
            let l = self.log.lock().unwrap();
            let l: Vec<_> = l.iter().filter(|p| p[0] == 0x39).collect();
            l.len() > 20 && l.iter().any(|p| p[12..140].iter().any(|b| *b != 0)) && l.iter().any(|p| p[142..342].iter().filter(|b| **b != 0).count() > 50)
        }
    }

    #[cfg(target_os = "linux")]
    fn sh(c: &str) -> String {
        let o = std::process::Command::new("sh").args(["-c", c]).output().unwrap();
        (String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr)).trim().to_string()
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn reel_linux() {
        let mut ok = true;
        for (mode, id, nom, pilote) in [(Mode::DualSense, "054C:0CE6", "DualSense Wireless Controller", "playstation"), (Mode::DualShock4, "054C:09CC", "Wireless Controller", "playstation"), (Mode::Xbox360, "", "X-Box 360 pad", "xpad")] {
            println!("{}", mode.name());
            let b = banc();
            let p = Pont::new(b.m.clone(), mode, 0).unwrap();
            *b.m.virtuelle.lock().unwrap() = Some(p.clone());
            println!("  {}", sh(&format!("usbip --tcp-port {} list -r 127.0.0.1; usbip --tcp-port {0} attach -r 127.0.0.1 -b 1-1", p.port())));
            ok &= attends("branchée", || p.branche());
            let ev = || sh(&format!("grep -l '{nom}$' /sys/class/input/event*/device/name | while read f; do n=$(cat $f); case \"$n\" in *'{nom}') echo $f;; esac; done | head -1")).split('/').nth(4).map(String::from);
            ok &= attends("manette reconnue", || ev().is_some());
            if let Some(e) = ev() {
                println!("  nom : {}", sh(&format!("cat /sys/class/input/{e}/device/name")));
                let lu = std::process::Command::new("timeout").args(["6", "cat", &format!("/dev/input/{e}")]).stdout(std::process::Stdio::piped()).spawn().unwrap();
                std::thread::sleep(Duration::from_millis(500));
                entree::presser(&mut b.etat.lock().unwrap(), Bouton::Croix.mask(), 0, 0);
                std::thread::sleep(Duration::from_millis(300));
                *b.etat.lock().unwrap() = entree::repos();
                let o = lu.wait_with_output().unwrap().stdout;
                // BTN_SOUTH enfoncé, puis relâché.
                let s: Vec<(u16, i32)> = o.chunks_exact(24).filter(|x| x[16..18] == [1, 0]).map(|x| (u16::from_le_bytes([x[18], x[19]]), i32::from_le_bytes(x[20..24].try_into().unwrap()))).collect();
                println!("  touches : {s:?}");
                ok &= s.contains(&(0x130, 1)) && s.contains(&(0x130, 0));
            }
            println!("  pilote : {}", sh("ls -l /sys/bus/hid/devices/*/driver /sys/bus/usb/drivers/xpad 2>/dev/null | grep -i '054c\\|xpad'"));
            ok &= attends("bon pilote", || sh("dmesg | tail -60; ls /sys/bus/usb/drivers/xpad /sys/bus/hid/drivers/playstation").to_lowercase().contains(pilote));
            if mode == Mode::DualSense {
                let h = sh(&format!("ls -d /sys/class/hidraw/*/device/uevent | xargs grep -l 'HID_ID=0003:0000{}:0000{}' | head -1", &id[..4], &id[5..]));
                let h = h.split('/').nth(4).unwrap_or("").to_string();
                println!("  {h}");
                std::fs::write(format!("/dev/{h}"), message()).unwrap();
                ok &= attends("couleur et gâchette du jeu arrivées à la manette", || b.couleur_recue());
                println!("  {}", sh("cat /proc/asound/cards"));
                // Certains noyaux de serveur n'ont pas de pilote de son USB.
                if !std::path::Path::new("/sys/module/snd_usb_audio").exists() {
                    println!("  – pas de son USB dans ce noyau : non vérifié ici");
                    sh("usbip detach -p 0");
                    ok &= attends("débranchée", || !p.branche());
                    p.stop();
                    *b.m.virtuelle.lock().unwrap() = None;
                    b.m.close();
                    continue;
                }
                let c = sh("grep -il 'dualsense\\|wireless' /proc/asound/card*/stream0 | head -1").split('/').nth(3).unwrap_or("card0").replace("card", "");
                println!("  {}", sh(&format!("cat /proc/asound/card{c}/stream0")));
                let s: Vec<u8> = (0..96_000).flat_map(|i| [(i as f32 * 0.0576).sin() * 0.5, (i as f32 * 0.05).sin() * 0.5, (i as f32 * 0.02).sin() * 0.8, (i as f32 * 0.01).sin() * 0.8]).flat_map(|v| ((v * 32767.0) as i16).to_le_bytes()).collect();
                std::fs::write("/tmp/son.raw", s).unwrap();
                println!("  {}", sh(&format!("arecord -D hw:{c} -f S16_LE -r 48000 -c 2 -d 1 /tmp/micro.wav & aplay -t raw -D hw:{c} -f S16_LE -r 48000 -c 4 /tmp/son.raw; wait; ls -l /tmp/micro.wav")));
                ok &= attends("haut-parleur et poignées arrivés à la manette", || b.son_recu());
                ok &= attends("micro ouvert puis fermé", || b.vu(|p| p[0] == 0x32 && p[3] == 1 && p[4] == 3) && b.vu(|p| p[0] == 0x32 && p[3] == 1 && p[4] == 2));
            }
            sh("usbip detach -p 0");
            ok &= attends("débranchée", || !p.branche());
            p.stop();
            *b.m.virtuelle.lock().unwrap() = None;
            b.m.close();
        }
        println!("{}", sh("dmesg | tail -80"));
        assert!(ok);
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn reel_windows() {
        use crate::platform as w;
        use std::process::Command;
        let ps = |c: &str| String::from_utf8_lossy(&Command::new("powershell").args(["-NoProfile", "-Command", c]).output().unwrap().stdout).trim().to_string();
        if w::usbip_exe().is_none() {
            let f = super::super::installer::chercher(super::super::installer::Outil::Usbip).unwrap();
            println!("installateur vérifié : {}", f.display());
            println!("{}", ps(&format!("(Get-AuthenticodeSignature '{}').SignerCertificate.Subject", f.display())));
            println!("{:?}", Command::new(&f).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL"]).status());
        }
        let exe = w::usbip_exe().expect("usbip-win2 installé");
        println!("{}", ps("Get-PnpDevice | ? { $_.InstanceId -like 'ROOT*' } | ft -auto Status,Class,FriendlyName,InstanceId | Out-String -Width 200"));
        let mut ok = true;
        for (mode, id) in [(Mode::DualSense, (0x054C, 0x0CE6)), (Mode::DualShock4, (0x054C, 0x09CC)), (Mode::Xbox360, (0x045E, 0x028E))] {
            println!("{}", mode.name());
            let b = banc();
            let p = Pont::new(b.m.clone(), mode, 3240).unwrap();
            *b.m.virtuelle.lock().unwrap() = Some(p.clone());
            let n = w::usbip_attach(&exe, p.port(), false);
            println!("  branchement : {n:?}");
            ok &= n.as_ref().is_ok_and(|n| n.is_some()) && attends("branchée", || p.branche());
            let find = || {
                let api = hidapi::HidApi::new().unwrap();
                let r = api.device_list().find(|d| (d.vendor_id(), d.product_id()) == id).map(|d| (d.path().to_owned(), d.open_device(&api).ok()));
                r
            };
            if mode == Mode::Xbox360 {
                // xinput1_4.dll, comme un jeu.
                let lire = || unsafe {
                    use windows::core::{s, w};
                    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
                    let f = GetProcAddress(LoadLibraryW(w!("xinput1_4.dll")).ok()?, s!("XInputGetState"))?;
                    let f: extern "system" fn(u32, *mut [u8; 16]) -> u32 = std::mem::transmute(f);
                    let mut s = [0u8; 16];
                    (f(0, &mut s) == 0).then_some(s)
                };
                // Windows Server n'a pas toujours le pilote Xbox de Windows 10 et 11.
                std::thread::sleep(Duration::from_secs(5));
                println!("  {}", ps("Get-ChildItem C:\\Windows\\INF\\xusb*.inf, C:\\Windows\\System32\\xinput*.dll, C:\\Windows\\System32\\drivers\\xusb*.sys -ErrorAction SilentlyContinue | % FullName; Get-PnpDevice -PresentOnly | ? InstanceId -match 'VID_045E' | fl Status,Class,FriendlyName,InstanceId,Problem,Service; Get-PnpDevice -PresentOnly | ? InstanceId -match 'VID_045E' | Get-PnpDeviceProperty -KeyName DEVPKEY_Device_HardwareIds,DEVPKEY_Device_CompatibleIds,DEVPKEY_Device_ProblemStatus | % { $_.Data }"));
                let pilote = std::path::Path::new(r"C:\Windows\INF\xusb22.inf").exists();
                if !pilote {
                    println!("  – pas de pilote Xbox dans ce Windows : XInput non vérifié ici");
                    if let Ok(Some(n)) = n {
                        w::usbip_detach(n);
                    }
                    ok &= attends("débranchée", || !p.branche());
                    p.stop();
                    *b.m.virtuelle.lock().unwrap() = None;
                    b.m.close();
                    continue;
                }
                ok &= attends("vue par XInput", || lire().is_some());
                entree::presser(&mut b.etat.lock().unwrap(), Bouton::Croix.mask(), 0, 0);
                ok &= attends("bouton A reçu", || lire().is_some_and(|s| s[5] & 0x10 != 0));
            } else {
                ok &= attends("vue par Windows", || find().is_some_and(|f| f.1.is_some()));
                if let Some((path, Some(d))) = find() {
                    let path = path.to_string_lossy().to_string();
                    println!("  {path}");
                    ok &= w::virtual_device(&path);
                    println!("  reconnue comme virtuelle : {}, {:?}", w::virtual_device(&path), w::instance(&path));
                    entree::presser(&mut b.etat.lock().unwrap(), Bouton::Croix.mask(), 0, 0);
                    let at = if mode == Mode::DualSense { 8 } else { 5 };
                    ok &= attends("bouton croix reçu", || {
                        let mut r = [0u8; 64];
                        d.read_timeout(&mut r, 100).is_ok_and(|n| n == 64) && r[at] & 0x20 != 0
                    });
                    if mode == Mode::DualSense {
                        println!("  écriture : {:?}", d.write(&message()));
                        ok &= attends("couleur et gâchette du jeu arrivées à la manette", || b.couleur_recue());
                        println!("  {}", ps("Start-Service audiosrv; Start-Sleep 3; Get-PnpDevice -PresentOnly | ? { $_.InstanceId -match 'VID_054C|MMDEVAPI' } | ft -auto Status,Class,FriendlyName,InstanceId | Out-String -Width 200"));
                        // Notre propre lecture par câble : elle trouve la carte son de la manette virtuelle.
                        let mut t = 0f32;
                        let depuis = Instant::now();
                        let r = w::pad_speaker(&path, &|| depuis.elapsed() < Duration::from_secs(3), &mut |o, _| {
                            for v in o {
                                t += 0.02;
                                *v = [t.sin() * 0.8; 2];
                            }
                            true
                        });
                        println!("  son : {r:?}");
                        ok &= attends("vibrations du son arrivées à la manette", || b.vu(|p| p[0] == 0x39 && p[12..140].iter().any(|b| *b != 0)));
                        // Le micro de la manette virtuelle est le seul micro de cette machine.
                        let fin = std::sync::atomic::AtomicBool::new(false);
                        let mut entendu = 0f32;
                        std::thread::scope(|s| {
                            s.spawn(|| {
                                for p in super::super::son::note(400) {
                                    b.m.entend(&p);
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                fin.store(true, std::sync::atomic::Ordering::Relaxed);
                            });
                            let r = w::listen(true, &|| !fin.load(std::sync::atomic::Ordering::Relaxed), &mut |s, _| entendu = s.iter().fold(entendu, |a, v| a.max(v.abs())));
                            println!("  micro : {r:?}, niveau {entendu}");
                        });
                        ok &= entendu > 0.2;
                        ok &= attends("micro ouvert puis fermé", || b.vu(|p| p[0] == 0x32 && p[3] == 1 && p[4] == 3) && b.vu(|p| p[0] == 0x32 && p[3] == 1 && p[4] == 2));
                    }
                }
            }
            if let Ok(Some(n)) = n {
                w::usbip_detach(n);
            }
            ok &= attends("débranchée", || !p.branche());
            p.stop();
            *b.m.virtuelle.lock().unwrap() = None;
            b.m.close();
        }
        assert!(ok);
    }
}
