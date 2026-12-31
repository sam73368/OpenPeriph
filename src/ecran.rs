//! Les écrans : luminosité, contraste, volume et entrée vidéo par le câble (norme DDC/CI), et fréquence d'affichage.

use crate::platform;
use crate::state::Shared;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Réglages permis, tous réversibles avec les boutons de l'écran. Rien d'autre n'est jamais envoyé.
pub const LIGHT: u8 = 0x10;
pub const CONTRAST: u8 = 0x12;
pub const INPUT: u8 = 0x60;
pub const VOLUME: u8 = 0x62;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Screen {
    /// Nom que lui donne Windows (« \\.\DISPLAY1 »).
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    /// Fréquences possibles à cette définition, de la plus basse à la plus haute.
    pub rates: Vec<u32>,
    /// L'écran répond aux commandes : valeur et maximum de chaque réglage.
    pub light: Option<(u32, u32)>,
    pub contrast: Option<(u32, u32)>,
    pub volume: Option<(u32, u32)>,
    pub input: Option<u8>,
    pub inputs: Vec<u8>,
}

impl Screen {
    pub fn answers(&self) -> bool {
        self.light.is_some() || self.contrast.is_some() || self.input.is_some()
    }
    /// Réglages lus, sauf l'entrée.
    fn slot(&mut self, code: u8) -> Option<&mut (u32, u32)> {
        match code {
            LIGHT => self.light.as_mut(),
            CONTRAST => self.contrast.as_mut(),
            VOLUME => self.volume.as_mut(),
            _ => None,
        }
    }
    /// Fréquence nettement plus haute que l'écran sait faire et qui n'est pas utilisée.
    pub fn better_rate(&self) -> Option<u32> {
        self.rates.last().copied().filter(|r| *r >= self.hz + 10)
    }
}

pub fn input_name(code: u8) -> String {
    match code {
        0x01 => "VGA 1".into(),
        0x02 => "VGA 2".into(),
        0x03 => "DVI 1".into(),
        0x04 => "DVI 2".into(),
        0x0F => "DisplayPort 1".into(),
        0x10 => "DisplayPort 2".into(),
        0x11 => "HDMI 1".into(),
        0x12 => "HDMI 2".into(),
        0x1B => "USB-C".into(),
        c => format!("Entrée {c}"),
    }
}

/// Entrées annoncées dans la fiche de l'écran : « …vcp(02 10 12 60(11 12 0F) 62)… ».
pub fn inputs(caps: &str) -> Vec<u8> {
    let low = caps.to_ascii_lowercase();
    let Some(vcp) = low.find("vcp(").map(|i| &low[i + 4..]) else { return vec![] };
    let (mut depth, mut word, mut last) = (0, String::new(), String::new());
    let mut v = vec![];
    for c in vcp.chars() {
        if c.is_ascii_hexdigit() {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            if depth == 0 {
                last = std::mem::take(&mut word);
            } else {
                let w = std::mem::take(&mut word);
                if depth == 1 && last == "60" {
                    v.extend(u8::from_str_radix(&w, 16));
                }
            }
        }
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => break,
            ')' => depth -= 1,
            _ => {}
        }
    }
    v.dedup();
    v.truncate(12);
    v
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Read,
    Set { id: String, code: u8, value: u32 },
    /// Luminosité de tous les écrans, en %.
    Level(u32),
    /// Un peu plus ou un peu moins, en %.
    Step(i32),
    /// Entrée choisie par une routine : nom de l'écran et numéro.
    Input(String, u8),
    NextInput,
    Rate { id: String, hz: u32 },
    KeepRate,
    UndoRate,
}

static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

pub fn post(c: Cmd) {
    if let Some(t) = TX.get() {
        let _ = t.lock().unwrap_or_else(|e| e.into_inner()).send(c);
    }
}

/// État de la page Écrans.
#[derive(Default)]
pub struct Screens {
    pub list: Vec<Screen>,
    pub read: bool,
    pub busy: bool,
    pub message: Option<String>,
    /// Fréquence à l'essai : écran, ancienne valeur, fin de l'essai.
    pub trial: Option<(String, u32, Instant)>,
}

pub const TRIAL: Duration = Duration::from_secs(15);

/// Garde seulement le dernier ordre de chaque réglage : l'écran est lent et la glissière rapide.
fn squeeze(list: Vec<Cmd>) -> Vec<Cmd> {
    let mut out: Vec<Cmd> = vec![];
    for c in list {
        match &c {
            Cmd::Set { id, code, .. } => out.retain(|o| !matches!(o, Cmd::Set { id: i, code: k, .. } if i == id && k == code)),
            Cmd::Level(_) => out.retain(|o| !matches!(o, Cmd::Level(_) | Cmd::Step(_))),
            Cmd::Read => out.retain(|o| *o != Cmd::Read),
            _ => {}
        }
        if let (Cmd::Step(n), Some(Cmd::Step(last))) = (&c, out.last_mut()) {
            *last += n;
            continue;
        }
        out.push(c);
    }
    out
}

/// Fil des écrans. Il n'envoie rien tant que personne ne le demande.
pub fn run(shared: Shared) {
    let (tx, rx): (_, Receiver<Cmd>) = std::sync::mpsc::channel();
    if TX.set(Mutex::new(tx)).is_err() {
        return;
    }
    while !shared.flags.quit.load(Relaxed) {
        let late = shared.lock().screens.trial.as_ref().is_some_and(|t| t.2 <= Instant::now());
        if late {
            step(&shared, Cmd::UndoRate);
        }
        let first = match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return,
        };
        let all = std::iter::once(first).chain(rx.try_iter()).collect();
        for c in squeeze(all) {
            step(&shared, c);
        }
    }
    // Un essai de fréquence ne survit pas à la fermeture.
    step(&shared, Cmd::UndoRate);
}

fn step(shared: &Shared, c: Cmd) {
    let (demo, known) = {
        let s = shared.lock();
        (s.demo, s.screens.read)
    };
    // Une touche ou une routine peut servir avant l'ouverture de la page.
    let wants = matches!(c, Cmd::Level(_) | Cmd::Step(_) | Cmd::Input(..) | Cmd::NextInput);
    if c == Cmd::Read || (wants && !known) {
        shared.lock().screens.busy = true;
        let l = if demo { sample() } else { platform::screens() };
        let mut s = shared.lock();
        s.screens.busy = false;
        s.screens.read = true;
        s.screens.list = l;
    }
    let list = shared.lock().screens.list.clone();
    let set = |x: &Screen, code: u8, value: u32| {
        let r = if demo { Ok(()) } else { platform::screen_set(&x.id, code, value) };
        let mut s = shared.lock();
        match r {
            Ok(()) => {
                if let Some(x) = s.screens.list.iter_mut().find(|y| y.id == x.id) {
                    if code == INPUT {
                        x.input = Some(value as u8);
                    } else if let Some(v) = x.slot(code) {
                        v.0 = value;
                    }
                }
            }
            Err(e) => s.note(format!("Écran {} : réglage refusé ({e})", x.name)),
        }
    };
    let part = |max: u32, pct: i32| (max as f32 * pct.clamp(0, 100) as f32 / 100.0).round() as u32;
    match c {
        Cmd::Read => {}
        Cmd::Set { id, code, value } => {
            if let Some(x) = list.iter().find(|x| x.id == id) {
                set(x, code, value);
            }
        }
        Cmd::Level(p) => {
            for x in &list {
                if let Some((_, max)) = x.light {
                    set(x, LIGHT, part(max, p as i32));
                }
            }
        }
        Cmd::Step(d) => {
            for x in &list {
                if let Some((v, max)) = x.light {
                    let now = (v as f32 / max.max(1) as f32 * 100.0).round() as i32;
                    set(x, LIGHT, part(max, now + d));
                }
            }
        }
        Cmd::Input(name, code) => {
            if let Some(x) = list.iter().find(|x| x.name == name && x.inputs.contains(&code)) {
                set(x, INPUT, code as u32);
            }
        }
        Cmd::NextInput => {
            let x = list.iter().find(|x| x.primary && x.inputs.len() > 1).or_else(|| list.iter().find(|x| x.inputs.len() > 1));
            if let Some(x) = x {
                let i = x.inputs.iter().position(|i| Some(*i) == x.input).map_or(0, |i| i + 1) % x.inputs.len();
                set(x, INPUT, x.inputs[i] as u32);
            }
        }
        Cmd::Rate { id, hz } => {
            let Some(x) = list.iter().find(|x| x.id == id && x.rates.contains(&hz)) else { return };
            let r = if demo { Ok(()) } else { platform::screen_rate(&id, hz) };
            let mut s = shared.lock();
            match r {
                Ok(()) => {
                    // Un deuxième essai garde la fréquence du tout début.
                    let old = s.screens.trial.take().filter(|t| t.0 == id).map_or(x.hz, |t| t.1);
                    s.screens.trial = Some((id.clone(), old, Instant::now() + TRIAL));
                    s.screens.message = None;
                    s.screens.list.iter_mut().filter(|x| x.id == id).for_each(|x| x.hz = hz);
                }
                Err(e) => s.screens.message = Some(format!("Windows a refusé {hz} Hz : {e}.")),
            }
        }
        Cmd::KeepRate => shared.lock().screens.trial = None,
        Cmd::UndoRate => {
            let Some((id, old, _)) = shared.lock().screens.trial.take() else { return };
            if !demo {
                let _ = platform::screen_rate(&id, old);
            }
            shared.lock().screens.list.iter_mut().filter(|x| x.id == id).for_each(|x| x.hz = old);
        }
    }
}

fn sample() -> Vec<Screen> {
    vec![
        Screen {
            id: r"\\.\DISPLAY1".into(), name: "LG ULTRAGEAR".into(), primary: true, width: 2560, height: 1440, hz: 60, rates: vec![60, 100, 120, 144, 165],
            light: Some((80, 100)), contrast: Some((70, 100)), volume: None, input: Some(0x0F), inputs: vec![0x0F, 0x11, 0x12],
        },
        Screen { id: r"\\.\DISPLAY2".into(), name: "BenQ GW2480".into(), width: 1920, height: 1080, hz: 60, rates: vec![50, 60, 75], ..Default::default() },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_les_entrees() {
        assert_eq!(inputs("(prot(monitor)type(LCD)model(X)cmds(01 02 03)vcp(02 04 10 12 14(05 08 0B) 60(11 12 0F) 62 D6(01 04))mswhql(1))"), [0x11, 0x12, 0x0F]);
        assert_eq!(inputs("(vcp(10 60 (01 03 ) AC))"), [1, 3]);
        assert_eq!(inputs("(vcp(10 60 AC))"), Vec::<u8>::new());
        assert_eq!(inputs("vcp(60(11"), Vec::<u8>::new());
        assert!(inputs("").is_empty() && inputs("(60(11))").is_empty());
        assert_eq!(input_name(0x11), "HDMI 1");
    }

    #[test]
    fn glissiere_resumee() {
        let s = |v| Cmd::Set { id: "a".into(), code: LIGHT, value: v };
        let c = Cmd::Set { id: "a".into(), code: CONTRAST, value: 5 };
        assert_eq!(squeeze(vec![s(1), s(2), c.clone(), s(3)]), [c, s(3)]);
        assert_eq!(squeeze(vec![Cmd::Step(10), Cmd::Step(10), Cmd::Step(-5)]), [Cmd::Step(15)]);
        assert_eq!(squeeze(vec![Cmd::Step(10), Cmd::Level(30)]), [Cmd::Level(30)]);
    }

    #[test]
    fn ordres_en_demonstration() {
        let sh = Shared::new(Default::default());
        sh.lock().demo = true;
        step(&sh, Cmd::Step(-30));
        assert_eq!(sh.lock().screens.list[0].light, Some((50, 100)), "les écrans sont lus au premier besoin");
        step(&sh, Cmd::Level(20));
        step(&sh, Cmd::NextInput);
        step(&sh, Cmd::Rate { id: r"\\.\DISPLAY1".into(), hz: 165 });
        step(&sh, Cmd::Rate { id: r"\\.\DISPLAY1".into(), hz: 999 });
        {
            let s = sh.lock();
            let x = &s.screens.list[0];
            assert_eq!((x.light, x.input, x.hz, x.better_rate()), (Some((20, 100)), Some(0x11), 165, None));
        }
        step(&sh, Cmd::UndoRate);
        assert_eq!(sh.lock().screens.list[0].hz, 60);
        assert!(sh.lock().screens.trial.is_none());
        step(&sh, Cmd::Input("LG ULTRAGEAR".into(), 0x12));
        step(&sh, Cmd::Input("LG ULTRAGEAR".into(), 0x03));
        assert_eq!(sh.lock().screens.list[0].input, Some(0x12), "une entrée inconnue est refusée");
    }
}
