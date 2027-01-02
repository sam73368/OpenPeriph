//! Boutons reprogrammés et pavé tactile en souris. Seulement les décisions :
//! l'envoi des touches passe par `Hote`.

use super::entree::{self, Bouton, Brut, Tape};
use super::gyro::Gyro;
use super::Reglages;
use crate::config::HotAction;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fait {
    /// Modificateurs comme dans les macros : Alt = 1, Ctrl = 2, Maj = 4, Win = 8.
    Touche { mods: u32, vk: u16 },
    /// 1 gauche, 2 droit, 3 milieu, 4 précédent, 5 suivant.
    Souris { bouton: u8 },
    Molette { haut: bool },
    Commande { action: HotAction },
    /// Allume ou éteint le pavé en souris.
    PaveSouris,
    Eteindre,
    /// Devient un autre bouton ; demande la manette virtuelle.
    Bouton { bouton: Bouton },
    /// Ne fait plus rien ; demande la manette virtuelle.
    Rien,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lien {
    /// Un bouton, ou plusieurs à tenir ensemble.
    pub boutons: Vec<Bouton>,
    pub fait: Fait,
    /// Le jeu reçoit aussi le bouton (manette virtuelle).
    #[serde(default)]
    pub garde: bool,
}

impl Lien {
    pub fn mask(&self) -> u64 {
        self.boutons.iter().fold(0, |m, b| m | b.mask())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pave {
    pub souris: bool,
    pub vitesse: u8,
    pub tape: bool,
    /// Le clic de la moitié droite est un clic droit.
    pub droite: bool,
}

impl Default for Pave {
    fn default() -> Self {
        Self { souris: false, vitesse: 5, tape: true, droite: true }
    }
}

/// Ce que la manette fait au PC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sortie {
    Touche(u16, bool),
    Souris(u8, bool),
    Molette(i32),
    Bouge(i32, i32),
    Commande(HotAction),
    Eteindre,
}

pub struct Mapper {
    actifs: Vec<Lien>,
    tape: Tape,
    pub gyro: Gyro,
    /// Pavé en souris inversé par un bouton.
    bascule: bool,
    pave: Option<Doigts>,
    clic: Option<u8>,
    last_now: f64,
}

struct Doigts {
    start: f64,
    max: usize,
    now: usize,
    id: u8,
    at: (i32, i32),
    when: f64,
    travel: i32,
    clicked: bool,
    frac: (f64, f64),
    scroll: f64,
}

impl Mapper {
    pub fn new(calib: Option<&[u8]>) -> Self {
        Self { actifs: vec![], tape: Tape::default(), gyro: Gyro::new(calib), bascule: false, pave: None, clic: None, last_now: 0.0 }
    }

    pub fn pave_actif(&self, r: &Reglages) -> bool {
        r.pave.souris ^ self.bascule
    }

    /// Traite un état. `s` devient ce que le jeu verrait avec la manette virtuelle. `now` en ms.
    pub fn step(&mut self, s: &mut Brut, now: f64, r: &Reglages, out: &mut Vec<Sortie>) {
        self.last_now = now;
        let held = entree::lire(s);
        let (x, y) = self.gyro.step(s, held, r);
        if (x, y) != (0, 0) {
            out.push(Sortie::Bouge(x, y));
        }
        let held = held | self.tape.update(s, now);
        let (l2, r2) = (s[4], s[5]);
        let mut hide = 0;
        let (mut press, mut pl, mut pr) = (0, 0, 0);

        self.actifs.retain(|a| {
            let keep = held & a.mask() == a.mask() && r.liens.contains(a);
            if !keep {
                fire(&a.fait, false, out);
            }
            keep
        });
        for l in r.liens.iter().filter(|l| !l.boutons.is_empty() && held & l.mask() == l.mask()) {
            if !self.actifs.contains(l) {
                self.actifs.push(l.clone());
                if l.fait == Fait::PaveSouris {
                    self.bascule = !self.bascule;
                }
                fire(&l.fait, true, out);
            }
            if let Fait::Bouton { bouton } = l.fait {
                hide |= l.mask();
                press |= bouton.mask();
                let v = if l.boutons.contains(&Bouton::L2) { l2 } else if l.boutons.contains(&Bouton::R2) { r2 } else { 255 };
                match bouton {
                    Bouton::L2 => pl = pl.max(v),
                    Bouton::R2 => pr = pr.max(v),
                    _ => {}
                }
            } else if !l.garde {
                hide |= l.mask();
            }
        }

        if self.pave_actif(r) {
            self.touchpad(s, now, r, out);
            hide |= Bouton::Pave.mask();
            s[32] |= 0x80;
            s[36] |= 0x80;
        } else {
            self.stop_pad(out);
        }
        entree::cacher(s, hide);
        entree::presser(s, press, pl, pr);
    }

    fn stop_pad(&mut self, out: &mut Vec<Sortie>) {
        if let Some(b) = self.clic.take() {
            out.push(Sortie::Souris(b, false));
        }
        self.pave = None;
    }

    /// Relâche tout : une touche ne doit jamais rester coincée quand la manette s'éteint.
    pub fn release(&mut self, out: &mut Vec<Sortie>) {
        for a in std::mem::take(&mut self.actifs) {
            fire(&a.fait, false, out);
        }
        self.stop_pad(out);
        self.bascule = false;
    }

    fn touchpad(&mut self, s: &Brut, now: f64, r: &Reglages, out: &mut Vec<Sortie>) {
        let (a, b) = (entree::doigt(s, 0), entree::doigt(s, 1));
        let n = a.is_some() as usize + b.is_some() as usize;
        let click = s[9] & 2 != 0;
        let first = a.or(b);
        if click && self.clic.is_none() {
            let right = n >= 2 || r.pave.droite && first.is_some_and(|f| f.1 >= entree::TOUCH_W / 2);
            let k = if right { 2 } else { 1 };
            self.clic = Some(k);
            out.push(Sortie::Souris(k, true));
        } else if !click {
            if let Some(k) = self.clic.take() {
                out.push(Sortie::Souris(k, false));
            }
        }
        let Some((id, x, y)) = first else {
            if let Some(d) = self.pave.take() {
                if r.pave.tape && !d.clicked && d.travel < 40 && now - d.start < 180.0 {
                    let k = if d.max >= 2 { 2 } else { 1 };
                    out.extend([Sortie::Souris(k, true), Sortie::Souris(k, false)]);
                }
            }
            return;
        };
        let d = self.pave.get_or_insert(Doigts { start: now, max: 0, now: 0, id: 0xFF, at: (x, y), when: now, travel: 0, clicked: false, frac: (0.0, 0.0), scroll: 0.0 });
        d.max = d.max.max(n);
        d.clicked |= click;
        // Un doigt de plus ou de moins : le pointeur ne saute pas.
        if (d.id, d.now) != (id, n) {
            (d.id, d.now, d.at, d.when, d.frac) = (id, n, (x, y), now, (0.0, 0.0));
            return;
        }
        let (dx, dy) = (x - d.at.0, y - d.at.1);
        let ms = (now - d.when).max(0.5);
        (d.at, d.when) = ((x, y), now);
        d.travel += dx.abs() + dy.abs();
        if (dx, dy) == (0, 0) {
            return;
        }
        if n >= 2 {
            d.scroll -= dy as f64;
            let k = (d.scroll / 70.0).trunc();
            if k != 0.0 {
                d.scroll -= k * 70.0;
                out.push(Sortie::Molette(k as i32));
            }
            return;
        }
        let speed = (dx as f64).hypot(dy as f64) / ms;
        let gain = 0.35 * r.pave.vitesse.clamp(1, 10) as f64 / 5.0 * (1.0 + (speed / 3.0).clamp(0.0, 2.0));
        d.frac.0 += dx as f64 * gain;
        d.frac.1 += dy as f64 * gain;
        let (mx, my) = (d.frac.0.trunc(), d.frac.1.trunc());
        d.frac.0 -= mx;
        d.frac.1 -= my;
        if (mx, my) != (0.0, 0.0) {
            out.push(Sortie::Bouge(mx as i32, my as i32));
        }
    }
}

fn fire(f: &Fait, down: bool, out: &mut Vec<Sortie>) {
    match f {
        Fait::Touche { mods, vk } if *vk != 0 => {
            let m = crate::macros::MODS.iter().filter(|m| mods & m.0 != 0).map(|m| m.1);
            if down {
                out.extend(m.map(|v| Sortie::Touche(v, true)));
                out.push(Sortie::Touche(*vk, true));
            } else {
                out.push(Sortie::Touche(*vk, false));
                out.extend(m.rev().map(|v| Sortie::Touche(v, false)));
            }
        }
        Fait::Souris { bouton } => out.push(Sortie::Souris((*bouton).clamp(1, 5), down)),
        Fait::Molette { haut } if down => out.push(Sortie::Molette(if *haut { 1 } else { -1 })),
        Fait::Commande { action } if down => out.push(Sortie::Commande(*action)),
        Fait::Eteindre if down => out.push(Sortie::Eteindre),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use entree::{lire, poser, presser, repos};

    fn pad(m: u64) -> Brut {
        let mut s = repos();
        presser(&mut s, m, 200, 200);
        s
    }
    fn go(m: &mut Mapper, mut s: Brut, now: f64, r: &Reglages) -> (Vec<Sortie>, Brut) {
        let mut o = vec![];
        m.step(&mut s, now, r, &mut o);
        (o, s)
    }

    #[test]
    fn un_bouton_devient_ctrl_c() {
        let r = Reglages { liens: vec![Lien { boutons: vec![Bouton::Croix], fait: Fait::Touche { mods: 2, vk: 0x43 }, garde: false }], ..Default::default() };
        let mut m = Mapper::new(None);
        let (o, s) = go(&mut m, pad(Bouton::Croix.mask()), 0.0, &r);
        assert_eq!(o, [Sortie::Touche(0xA2, true), Sortie::Touche(0x43, true)]);
        assert_eq!(lire(&s), 0, "caché au jeu");
        assert!(go(&mut m, pad(Bouton::Croix.mask()), 4.0, &r).0.is_empty(), "tenu : rien de plus");
        assert_eq!(go(&mut m, pad(0), 8.0, &r).0, [Sortie::Touche(0x43, false), Sortie::Touche(0xA2, false)]);
    }

    /// Un réglage effacé pendant que le bouton est tenu relâche quand même la touche.
    #[test]
    fn jamais_de_touche_coincee() {
        let r = Reglages { liens: vec![Lien { boutons: vec![Bouton::L1, Bouton::R1], fait: Fait::Souris { bouton: 1 }, garde: false }], ..Default::default() };
        let mut m = Mapper::new(None);
        let both = Bouton::L1.mask() | Bouton::R1.mask();
        assert!(go(&mut m, pad(Bouton::L1.mask()), 0.0, &r).0.is_empty());
        assert_eq!(go(&mut m, pad(both), 1.0, &r).0, [Sortie::Souris(1, true)]);
        assert_eq!(go(&mut m, pad(both), 2.0, &Reglages::default()).0, [Sortie::Souris(1, false)]);
        go(&mut m, pad(both), 3.0, &r);
        let mut o = vec![];
        m.release(&mut o);
        assert_eq!(o, [Sortie::Souris(1, false)]);
    }

    #[test]
    fn echange_de_boutons() {
        let l = |a, b| Lien { boutons: vec![a], fait: Fait::Bouton { bouton: b }, garde: false };
        let r = Reglages { liens: vec![l(Bouton::Croix, Bouton::Rond), l(Bouton::Rond, Bouton::Croix), l(Bouton::L1, Bouton::L2)], ..Default::default() };
        let mut m = Mapper::new(None);
        assert_eq!(lire(&go(&mut m, pad(Bouton::Croix.mask()), 0.0, &r).1), Bouton::Rond.mask());
        assert_eq!(lire(&go(&mut m, pad(Bouton::Rond.mask()), 1.0, &r).1), Bouton::Croix.mask());
        assert_eq!(go(&mut m, pad(Bouton::L1.mask()), 2.0, &r).1[4], 255);
    }

    #[test]
    fn pave_en_souris() {
        let r = Reglages { pave: Pave { souris: true, ..Default::default() }, ..Default::default() };
        let mut m = Mapper::new(None);
        let f = |x, y| {
            let mut s = repos();
            poser(&mut s, 0, 1, x, y);
            s
        };
        assert!(go(&mut m, f(400, 400), 0.0, &r).0.is_empty());
        let (o, s) = go(&mut m, f(460, 400), 10.0, &r);
        assert!(matches!(o[..], [Sortie::Bouge(x, 0)] if x > 20), "{o:?}");
        assert_eq!(lire(&s), 0, "le jeu ne voit plus le doigt");
        assert!(go(&mut m, repos(), 20.0, &r).0.is_empty(), "un glissé n'est pas un clic");
        go(&mut m, f(400, 400), 1000.0, &r);
        assert_eq!(go(&mut m, repos(), 1080.0, &r).0, [Sortie::Souris(1, true), Sortie::Souris(1, false)]);
        let mut c = f(1500, 400);
        c[9] |= 2;
        assert_eq!(go(&mut m, c, 2000.0, &r).0, [Sortie::Souris(2, true)]);
        assert_eq!(go(&mut m, repos(), 2100.0, &r).0, [Sortie::Souris(2, false)]);
    }
}
