//! Touches reprogrammées et macros. Ici, seulement les décisions : l'écoute du clavier
//! et l'envoi des touches se trouvent dans `platform`.
//!
//! Rien n'écoute le clavier tant qu'aucune touche n'est reprogrammée, et l'écoute s'arrête
//! complètement en jeu, sauf si l'utilisateur en décide autrement.

#![cfg_attr(not(windows), allow(dead_code))]

use crate::config::HotAction;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

/// Modificateurs : Alt = 1, Ctrl = 2, Maj = 4, Win = 8 (comme les raccourcis).
pub const MODS: [(u32, u16, &str); 4] = [(2, 0xA2, "Ctrl"), (1, 0xA4, "Alt"), (4, 0xA0, "Maj"), (8, 0x5B, "Win")];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Appuyer, puis relâcher.
    Touche { mods: u32, vk: u16 },
    Enfoncer { vk: u16 },
    Relacher { vk: u16 },
    Pause { ms: u32 },
    Texte { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// La touche devient une autre touche, tenue aussi longtemps.
    Touche { mods: u32, vk: u16 },
    Texte { text: String },
    /// Programme, dossier ou page web.
    Lancer { path: String },
    Suite { steps: Vec<Step> },
    #[serde(alias = "prisme")]
    Commande { action: HotAction },
    Rien,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    UneFois,
    /// Tant que la touche est tenue.
    Tenue,
    /// Un appui démarre, le suivant arrête.
    Bascule,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    pub on: bool,
    pub mods: u32,
    pub vk: u16,
    /// Touche hors clavier standard, telle que le testeur l'a vue. Remplace `vk`.
    pub signal: String,
    pub repeat: Repeat,
    /// Profil où elle est active. Vide = partout.
    pub profile: String,
    pub action: Action,
}

impl Default for Macro {
    fn default() -> Self {
        Self { on: true, mods: 0, vk: 0, signal: String::new(), repeat: Repeat::default(), profile: String::new(), action: Action::Rien }
    }
}

pub const MAX_STEPS: usize = 300;
pub const MAX_PAUSE: u32 = 10_000;

impl Macro {
    pub fn fix(&mut self) {
        if let Action::Suite { steps } = &mut self.action {
            steps.truncate(MAX_STEPS);
            for s in steps {
                match s {
                    Step::Pause { ms } => *ms = (*ms).min(MAX_PAUSE),
                    Step::Texte { text } if text.chars().count() > 2000 => *text = text.chars().take(2000).collect(),
                    _ => {}
                }
            }
        }
        if let Action::Texte { text } = &mut self.action {
            if text.chars().count() > 2000 {
                *text = text.chars().take(2000).collect();
            }
        }
    }

    /// Prête à servir ? Une touche doit être choisie et l'action remplie.
    pub fn ready(&self) -> bool {
        self.on && (self.vk != 0 || !self.signal.is_empty()) && self.complete()
    }

    /// Son rôle est-il choisi ?
    pub fn complete(&self) -> bool {
        match &self.action {
                Action::Touche { vk, .. } => *vk != 0,
                Action::Texte { text } => !text.is_empty(),
                Action::Lancer { path } => !path.trim().is_empty(),
                Action::Suite { steps } => !steps.is_empty(),
                Action::Commande { .. } | Action::Rien => true,
            }
    }

    /// Commande confiée à Windows plutôt qu'à l'écoute du clavier : elle marche aussi en jeu.
    pub fn global(&self) -> Option<(u32, u32)> {
        let alone = crate::keymap::quiet(self.vk) || self.mods & 0b1011 != 0;
        (self.ready() && self.signal.is_empty() && self.vk < 0x100 && alone && matches!(self.action, Action::Commande { .. })).then_some((self.mods, self.vk as u32))
    }
}

/// Ce qu'il faut faire d'un appui.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// Laisser passer.
    Pass,
    /// Avaler la touche sans rien faire de plus.
    Swallow,
    /// Avaler, et envoyer ces changements tout de suite.
    Send(Vec<(u16, bool)>),
    /// Avaler, et lancer la macro numéro `n`.
    Run(usize),
    /// Avaler ; la touche d'une macro vient d'être relâchée.
    Released(usize),
}

/// Suit les touches tenues, pour que chaque appui avalé ait son relâchement.
#[derive(Default)]
pub struct Machine {
    held: HashMap<u16, (usize, Vec<u16>)>,
}

impl Machine {
    /// `mods` : modificateurs tenus en ce moment, sans compter la touche elle-même.
    pub fn key(&mut self, list: &[Macro], vk: u16, down: bool, mods: u32) -> Verdict {
        if !down {
            // Le relâchement suit l'appui, même si les réglages ont changé entre-temps.
            return match self.held.remove(&vk) {
                Some((_, keys)) if !keys.is_empty() => Verdict::Send(keys.into_iter().rev().map(|k| (k, false)).collect()),
                Some((i, _)) => Verdict::Released(i),
                None => Verdict::Pass,
            };
        }
        if let Some((_, keys)) = self.held.get(&vk) {
            // Répétition automatique : utile pour une touche remplacée, pas pour une macro.
            return match keys.last() {
                Some(k) => Verdict::Send(vec![(*k, true)]),
                None => Verdict::Swallow,
            };
        }
        let found = list.iter().enumerate().find(|(_, m)| m.vk == vk && m.signal.is_empty() && if m.mods == 0 && matches!(m.action, Action::Touche { .. } | Action::Rien) { true } else { m.mods == mods });
        let Some((i, m)) = found else { return Verdict::Pass };
        match &m.action {
            Action::Touche { mods, vk: to } => {
                let keys: Vec<u16> = MODS.iter().filter(|x| mods & x.0 != 0).map(|x| x.1).chain([*to]).collect();
                self.held.insert(vk, (i, keys.clone()));
                Verdict::Send(keys.into_iter().map(|k| (k, true)).collect())
            }
            Action::Rien => {
                self.held.insert(vk, (i, vec![]));
                Verdict::Swallow
            }
            _ => {
                self.held.insert(vk, (i, vec![]));
                Verdict::Run(i)
            }
        }
    }

    /// Touches remplacées encore enfoncées : à relâcher quand l'écoute s'arrête.
    pub fn drain(&mut self) -> Vec<u16> {
        self.held.drain().flat_map(|(_, (_, k))| k.into_iter().rev()).collect()
    }
}

/// Clavier virtuel : le vrai dans `platform`, un faux dans les tests.
pub trait Keys {
    fn key(&self, vk: u16, down: bool);
    fn text(&self, t: &str);
    fn pause(&self, d: Duration);
}

/// Laisse le temps au programme de voir la touche enfoncée.
const TAP: Duration = Duration::from_millis(25);
/// Une macro répétée ne monopolise jamais le clavier.
const LOOP: Duration = Duration::from_millis(30);

/// Joue une macro. S'arrête dès que `stop` devient vrai, sans laisser de touche enfoncée.
pub fn play(steps: &[Step], again: bool, stop: &AtomicBool, k: &dyn Keys) {
    let mut down: Vec<u16> = vec![];
    let wait = |d: Duration| {
        let mut left = d;
        while !left.is_zero() && !stop.load(Relaxed) {
            let part = left.min(Duration::from_millis(20));
            k.pause(part);
            left -= part;
        }
    };
    'all: loop {
        for s in steps {
            if stop.load(Relaxed) {
                break 'all;
            }
            match s {
                Step::Touche { mods, vk } => {
                    let keys: Vec<u16> = MODS.iter().filter(|x| mods & x.0 != 0).map(|x| x.1).chain([*vk]).collect();
                    keys.iter().for_each(|v| k.key(*v, true));
                    k.pause(TAP);
                    keys.iter().rev().for_each(|v| k.key(*v, false));
                }
                Step::Enfoncer { vk } => {
                    k.key(*vk, true);
                    if !down.contains(vk) {
                        down.push(*vk);
                    }
                }
                Step::Relacher { vk } => {
                    k.key(*vk, false);
                    down.retain(|d| d != vk);
                }
                Step::Pause { ms } => wait(Duration::from_millis(*ms as u64)),
                Step::Texte { text } => k.text(text),
            }
        }
        if !again || stop.load(Relaxed) {
            break;
        }
        wait(LOOP);
    }
    down.iter().rev().for_each(|v| k.key(*v, false));
}

/// Macros en cours, une seule à la fois par touche.
#[derive(Default)]
pub struct Running(HashMap<usize, Arc<AtomicBool>>);

impl Running {
    /// Appui sur la touche. Retourne le signal d'arrêt si la macro doit démarrer.
    pub fn press(&mut self, i: usize, r: Repeat) -> Option<Arc<AtomicBool>> {
        // Un signal que plus personne d'autre ne tient appartient à une macro finie.
        self.0.retain(|_, s| Arc::strong_count(s) > 1);
        if let Some(s) = self.0.get(&i) {
            if r == Repeat::Bascule {
                s.store(true, Relaxed);
            }
            return None;
        }
        let s = Arc::new(AtomicBool::new(false));
        self.0.insert(i, s.clone());
        Some(s)
    }
    pub fn release(&mut self, i: usize, r: Repeat) {
        if let (Repeat::Tenue, Some(s)) = (r, self.0.get(&i)) {
            s.store(true, Relaxed);
        }
    }
    pub fn stop_all(&mut self) {
        self.0.drain().for_each(|(_, s)| s.store(true, Relaxed));
    }
}

/// Transforme un enregistrement en suite d'étapes lisible.
pub fn from_recording(rec: &[(u16, bool, u32)], timing: bool) -> Vec<Step> {
    let mut v: Vec<Step> = vec![];
    let mut i = 0;
    while i < rec.len() && v.len() < MAX_STEPS {
        let (vk, down, ms) = rec[i];
        if timing && ms >= 15 && !v.is_empty() {
            v.push(Step::Pause { ms: ms.min(MAX_PAUSE) });
        }
        // Appui suivi aussitôt du même relâchement : une seule étape.
        if down && rec.get(i + 1).is_some_and(|n| (n.0, n.1) == (vk, false) && (!timing || n.2 < 160)) {
            v.push(Step::Touche { mods: 0, vk });
            i += 2;
        } else {
            v.push(if down { Step::Enfoncer { vk } } else { Step::Relacher { vk } });
            i += 1;
        }
    }
    // Une touche restée enfoncée à la fin de l'enregistrement est relâchée.
    let mut open: Vec<u16> = vec![];
    for s in &v {
        match s {
            Step::Enfoncer { vk } if !open.contains(vk) => open.push(*vk),
            Step::Relacher { vk } => open.retain(|o| o != vk),
            _ => {}
        }
    }
    v.extend(open.into_iter().rev().map(|vk| Step::Relacher { vk }));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake(RefCell<Vec<String>>, RefCell<Option<(usize, Arc<AtomicBool>)>>);
    impl Keys for Fake {
        fn key(&self, vk: u16, down: bool) {
            self.0.borrow_mut().push(format!("{}{vk:X}", if down { '+' } else { '-' }));
            if let Some((n, s)) = &*self.1.borrow() {
                if self.0.borrow().len() >= *n {
                    s.store(true, Relaxed);
                }
            }
        }
        fn text(&self, t: &str) {
            self.0.borrow_mut().push(t.into());
        }
        fn pause(&self, _: Duration) {}
    }

    fn m(vk: u16, mods: u32, action: Action) -> Macro {
        Macro { vk, mods, action, ..Default::default() }
    }

    #[test]
    fn remplace_une_touche() {
        // Verr. Maj devient Ctrl gauche ; F13 devient Ctrl + C
        let l = [m(0x14, 0, Action::Touche { mods: 0, vk: 0xA2 }), m(0x7C, 0, Action::Touche { mods: 2, vk: 0x43 }), m(0x5B, 0, Action::Rien)];
        let mut k = Machine::default();
        assert_eq!(k.key(&l, 0x41, true, 0), Verdict::Pass);
        assert_eq!(k.key(&l, 0x14, true, 4), Verdict::Send(vec![(0xA2, true)]));
        assert_eq!(k.key(&l, 0x14, true, 0), Verdict::Send(vec![(0xA2, true)]), "répétition");
        assert_eq!(k.key(&l, 0x7C, true, 0), Verdict::Send(vec![(0xA2, true), (0x43, true)]));
        assert_eq!(k.key(&l, 0x7C, true, 0), Verdict::Send(vec![(0x43, true)]));
        // Relâchement correct même si la liste a changé
        assert_eq!(k.key(&[], 0x7C, false, 0), Verdict::Send(vec![(0x43, false), (0xA2, false)]));
        assert_eq!(k.key(&l, 0x5B, true, 0), Verdict::Swallow);
        assert_eq!(k.key(&l, 0x5B, false, 0), Verdict::Released(2));
        assert_eq!(k.drain(), vec![0xA2], "Ctrl ne reste pas coincé");
        assert_eq!(k.key(&l, 0x14, false, 0), Verdict::Pass);
    }

    #[test]
    fn combinaison_exacte_pour_les_macros() {
        let l = [m(0x4D, 3, Action::Texte { text: "x".into() })];
        let mut k = Machine::default();
        assert_eq!(k.key(&l, 0x4D, true, 2), Verdict::Pass);
        assert_eq!(k.key(&l, 0x4D, false, 2), Verdict::Pass);
        assert_eq!(k.key(&l, 0x4D, true, 3), Verdict::Run(0));
        assert_eq!(k.key(&l, 0x4D, true, 3), Verdict::Swallow, "tenue : ne relance pas");
        assert_eq!(k.key(&l, 0x4D, false, 0), Verdict::Released(0));
    }

    #[test]
    fn joue_et_s_arrete_proprement() {
        let f = Fake::default();
        let steps = [Step::Enfoncer { vk: 0xA0 }, Step::Touche { mods: 2, vk: 0x41 }, Step::Pause { ms: 500 }, Step::Texte { text: "é€".into() }, Step::Relacher { vk: 0xA0 }];
        play(&steps, false, &AtomicBool::new(false), &f);
        assert_eq!(*f.0.borrow(), ["+A0", "+A2", "+41", "-41", "-A2", "é€", "-A0"]);
        // Arrêt au milieu d'une répétition : la touche enfoncée est relâchée.
        let stop = Arc::new(AtomicBool::new(false));
        let f = Fake(Default::default(), RefCell::new(Some((9, stop.clone()))));
        play(&steps, true, &stop, &f);
        let v = f.0.borrow();
        assert_eq!(v.iter().filter(|x| *x == "+A0").count(), v.iter().filter(|x| *x == "-A0").count());
        assert!(v.len() < 20);
    }

    #[test]
    fn une_seule_execution_par_touche() {
        let mut r = Running::default();
        let a = r.press(1, Repeat::Bascule).unwrap();
        assert!(r.press(1, Repeat::Bascule).is_none() && a.load(Relaxed), "deuxième appui : arrêt");
        drop(a);
        let b = r.press(1, Repeat::Tenue).unwrap();
        r.release(1, Repeat::UneFois);
        assert!(!b.load(Relaxed));
        r.release(1, Repeat::Tenue);
        assert!(b.load(Relaxed));
        let c = r.press(2, Repeat::UneFois).unwrap();
        r.stop_all();
        assert!(c.load(Relaxed));
    }

    #[test]
    fn enregistrement() {
        let rec = [(0xA2, true, 0), (0x43, true, 80), (0x43, false, 60), (0xA2, false, 40), (0x42, true, 900)];
        assert_eq!(
            from_recording(&rec, true),
            [
                Step::Enfoncer { vk: 0xA2 },
                Step::Pause { ms: 80 },
                Step::Touche { mods: 0, vk: 0x43 },
                Step::Pause { ms: 40 },
                Step::Relacher { vk: 0xA2 },
                Step::Pause { ms: 900 },
                Step::Enfoncer { vk: 0x42 },
                Step::Relacher { vk: 0x42 },
            ]
        );
        assert_eq!(from_recording(&rec[..4], false).len(), 3);
        // Les réglages survivent à un aller-retour
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct T {
            l: Vec<Macro>,
        }
        let t = T { l: vec![m(1, 2, Action::Suite { steps: from_recording(&rec, true) }), m(3, 0, Action::Rien), m(4, 0, Action::Commande { action: HotAction::Lumieres })] };
        assert_eq!(toml::from_str::<T>(&toml::to_string_pretty(&t).unwrap()).unwrap(), t);
    }
}
