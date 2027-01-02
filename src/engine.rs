//! Le moteur : calcule les images, les distribue aux appareils et surveille le PC.
//! Tout tourne en dehors de l'interface, qui peut donc être fermée.

use crate::color::Rgb;
use crate::config::Config;
use crate::conflits;
use crate::config::{HotAction, OledPage};
use crate::device::{Device, DeviceDesc, DeviceKind, Heard, Onboard, ScreenBits, Sound, Steps, Tune};
use crate::drivers::steelseries as ss;
use crate::alerts::{self, When};
use crate::macros;
use crate::media;
use crate::oled;
use crate::drivers;
use crate::effects::{self, Effect, Lighting};
use crate::platform::{self, Power};
use crate::state::{DevView, Gpu, Job, Ripple, Shared, State, TRIAL, TRIAL_COLORS};
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};


// ------------------------------------------------------------------ Appareils

/// Ce que le moteur veut pour un appareil. Le fil de l'appareil s'en approche à son rythme.
#[derive(Default)]
struct Want {
    frame: Vec<Rgb>,
    dpi: Option<u16>,
    rate: Option<u16>,
    host: bool,
    screen: Option<ScreenBits>,
    job: Option<Job>,
    sound: Option<Sound>,
    stop: bool,
    /// Essai en cours : renvoyer l'image sans arrêt, et compter.
    hold: bool,
    /// Un autre logiciel peut repeindre l'appareil : renvoyer plus souvent.
    contested: bool,
    tune: Tune,
    steps: Steps,
}

/// Délai avant de renvoyer une image qui n'a pas changé. `same` : renvois déjà faits.
fn resend(headset: bool, hold: bool, contested: bool, same: u32) -> Duration {
    // Une lumière qui doit être éteinte se remarque : un contrôle de plus ne coûte rien.
    const CHECKS: u32 = 3;
    Duration::from_millis(match (hold, contested) {
        // Le casque demande beaucoup de messages par image : on le ménage un peu.
        (true, _) => if headset { 250 } else { 100 },
        // Il peut en perdre un : des contrôles dès que la couleur s'arrête, puis de loin en loin.
        _ if headset && same < CHECKS => 200,
        (_, true) => 1000,
        _ => if headset { 10_000 } else { 3000 },
    })
}

struct Worker {
    want: Arc<(Mutex<Want>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn start(dev: Box<dyn Device>, shared: Shared) -> Self {
        let want: Arc<(Mutex<Want>, Condvar)> = Default::default();
        let w = want.clone();
        let thread = std::thread::Builder::new().name("appareil".into()).spawn(move || run_device(dev, w, shared)).ok();
        Self { want, thread }
    }
    fn update(&self, f: impl FnOnce(&mut Want)) {
        f(&mut self.want.0.lock().unwrap());
        self.want.1.notify_one();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.update(|w| w.stop = true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Une souris annonce ses boutons : on l'écoute au moins à ce rythme.
const LISTEN: Duration = Duration::from_millis(12);

/// Transmet ce que l'appareil annonce : boutons, nouvelle sensibilité, profil rechargé.
fn hear(dev: &mut dyn Device, want: &(Mutex<Want>, Condvar), shared: &Shared, dpi: &mut Option<u16>, sent: &mut Vec<Rgb>) {
    let heard = dev.poll();
    if heard.is_empty() {
        return;
    }
    let desc = dev.desc().clone();
    let mut s = shared.lock();
    for h in heard {
        match h {
            Heard::Button(_) => {}
            Heard::Reload => {
                *dpi = None;
                sent.clear();
            }
            Heard::Dpi { now, ours } => {
                let cur = s.current();
                let c = s.cfg.profiles[cur].device(&desc.key);
                // La souris choisit seule : OpenPeriph suit, sans s'en mêler la prochaine fois.
                if (ours || c.dpi.is_some()) && c.dpi != Some(now) {
                    c.dpi = Some(now);
                    s.touch();
                }
                if ours || dpi.is_some() {
                    *dpi = Some(now);
                    want.0.lock().unwrap().dpi = Some(now);
                }
            }
        }
    }
    if let Some(v) = s.devices.iter_mut().find(|v| v.desc.key == desc.key) {
        v.desc = desc;
    }
}

fn run_device(mut dev: Box<dyn Device>, want: Arc<(Mutex<Want>, Condvar)>, shared: Shared) {
    let key = dev.desc().key.clone();
    let period = Duration::from_secs_f32(1.0 / dev.desc().fps.max(1) as f32);
    let mut sent: Vec<Rgb> = vec![];
    let mut sent_at = Instant::now();
    let headset = dev.desc().kind == DeviceKind::Headset;
    let mut same = 0u32;
    let mut tune = Tune::default();
    let mut dark = false;
    let (mut dpi, mut rate, mut host) = (None, None, false);
    let mut steps = Steps::default();
    let mut screen: Option<ScreenBits> = None;
    let mut sound: Option<Sound> = None;
    let mut failures = 0u32;
    let (mut rest, mut pace, mut told) = (Duration::ZERO, 0f32, Instant::now());
    // Certaines souris gardent leur DPI en mémoire : on attend la fin du geste avant d'écrire.
    let mut settle: Option<(Option<u16>, Instant)> = None;

    let report = |desc: Option<DeviceDesc>, error: Option<Option<String>>| {
        let mut s = shared.lock();
        if let Some(Some(e)) = &error {
            s.note(format!("{key} : {e}"));
        }
        if let Some(v) = s.devices.iter_mut().find(|v| v.desc.key == key) {
            if let Some(d) = desc {
                v.desc = d;
            }
            if let Some(e) = error {
                v.error = e;
            }
        }
    };

    loop {
        let t0 = Instant::now();
        let (frame, w_dpi, w_rate, w_host, w_screen, w_sound, job, stop, hold, w_tune, w_steps, every) = {
            let g = want.0.lock().unwrap();
            let every = resend(headset, g.hold, g.contested, same).min(dev.keep().unwrap_or(Duration::MAX));
            let nap = every.saturating_sub(sent_at.elapsed()).max(Duration::from_millis(5));
            // Rien de neuf : on dort jusqu'au prochain changement ou au rappel périodique.
            let (mut g, _) = want
                .1
                .wait_timeout_while(g, if dev.listens() { nap.min(LISTEN) } else { nap }, |w| {
                    !w.stop && w.job.is_none() && w.screen == screen && w.sound == sound && w.frame == sent && w.dpi == dpi && w.rate == rate && w.host == host && w.steps == steps
                })
                .unwrap();
            (g.frame.clone(), g.dpi, g.rate, g.host, g.screen, g.sound, g.job.take(), g.stop, g.hold, g.tune, g.steps.clone(), every)
        };
        if w_tune != tune {
            tune = w_tune;
            dev.set_tune(tune);
        }
        if stop {
            dev.release();
            return;
        }
        if w_steps != steps {
            steps = w_steps;
            dev.set_steps(&steps);
            report(Some(dev.desc().clone()), None);
        }
        if dev.listens() {
            hear(&mut *dev, &want, &shared, &mut dpi, &mut sent);
        }

        if let Some(j) = job {
            let r = match j {
                Job::ReadOnboard => dev.read_onboard(),
                Job::WriteOnboard(p) => backup(&key, &*p, &mut *dev).and_then(|_| dev.write_onboard(&p)),
                Job::Look => {
                    let before = dev.desc().dpi.clone();
                    if dev.look().is_ok() && dev.desc().dpi != before {
                        report(Some(dev.desc().clone()), None);
                    }
                    continue;
                }
                Job::Levels(v) => {
                    let r = if dev.desc().host_mode.is_some() {
                        dev.read_onboard().and_then(|p| backup(&key, &drivers::logitech::with_levels(p, &v), &mut *dev)).and_then(|_| dev.write_levels(&v))
                    } else {
                        dev.write_levels(&v)
                    };
                    let e = r.err().map(|e| format!("Paliers de DPI : {e}"));
                    report(Some(dev.desc().clone()), Some(e));
                    if let Some(v) = shared.lock().devices.iter_mut().find(|v| v.desc.key == key) {
                        (v.onboard, v.busy) = (None, false);
                    }
                    (dpi, rate) = (None, None);
                    sent.clear();
                    continue;
                }
                Job::KeepSide(v) => {
                    let e = dev.keep_side(v).err().map(|e| format!("Lumières du côté : {e}"));
                    report(Some(dev.desc().clone()), Some(e));
                    if let Some(v) = shared.lock().devices.iter_mut().find(|v| v.desc.key == key) {
                        v.busy = false;
                    }
                    continue;
                }
            };
            let desc = dev.desc().clone();
            let mut s = shared.lock();
            if let Err(e) = &r {
                s.note(format!("{key} : mémoire interne : {e}"));
            }
            if let Some(v) = s.devices.iter_mut().find(|v| v.desc.key == key) {
                v.desc = desc;
                v.onboard = Some(r.map_err(|e| e.to_string()));
                v.busy = false;
            }
            drop(s);
            // La souris vient de recharger son profil : on remet les réglages d'OpenPeriph.
            (dpi, rate) = (None, None);
            sent.clear();
        }
        if w_screen != screen {
            screen = w_screen;
            if let Some(b) = &screen {
                if let Err(e) = dev.draw_screen(b) {
                    shared.lock().note(format!("{key} : écran : {e}"));
                }
            }
        }

        if w_sound != sound {
            sound = w_sound;
            if let Some(v) = &sound {
                let r = dev.set_sound(v).err().map(|e| format!("Son du casque : {e}"));
                report(None, Some(r));
            }
        }

        if w_host != host {
            host = w_host;
            if dev.desc().host_mode.is_some() {
                let r = dev.set_host_mode(host).err().map(|e| format!("Contrôle logiciel : {e}"));
                report(Some(dev.desc().clone()), Some(r));
                // Changer de mode remet les réglages de la souris : on les réapplique.
                (dpi, rate) = (None, None);
            }
        }
        if w_rate != rate {
            rate = w_rate;
            if let Some(hz) = rate {
                let r = match dev.set_rate(hz) {
                    Ok(now) if now == hz => None,
                    Ok(now) => Some(format!("La souris est restée à {now} Hz. Active le contrôle logiciel sur la page Souris.")),
                    Err(e) => Some(format!("Fréquence : {e}")),
                };
                report(Some(dev.desc().clone()), Some(r));
            }
        }
        if w_dpi == dpi {
            settle = None;
        } else if settle.is_none_or(|x| x.0 != w_dpi) {
            settle = Some((w_dpi, Instant::now()));
        }
        if settle.is_some_and(|x| x.1.elapsed() > Duration::from_millis(if dev.desc().vendor == "Logitech" { 80 } else { 500 })) {
            settle = None;
            dpi = w_dpi;
            if let Some(v) = dpi {
                let r = match dev.set_dpi(v) {
                    Ok(now) if now.abs_diff(v) <= 50 => None,
                    Ok(now) => Some(format!("La souris est restée à {now} DPI. Active le contrôle logiciel sur la page Souris.")),
                    Err(e) => Some(format!("DPI : {e}")),
                };
                report(Some(dev.desc().clone()), Some(r));
            }
        }

        let stale = sent_at.elapsed() >= every;
        if !frame.is_empty() && (frame != sent || stale) {
            same = if frame == sent { same.saturating_add(1) } else { 0 };
            if stale {
                dev.refresh();
            }
            let w0 = Instant::now();
            let result = dev.write_leds(&frame);
            let took = w0.elapsed();
            // Toujours un petit silence entre deux images, proportionnel à l'effort demandé.
            rest = (took / 6).min(Duration::from_millis(40));
            // Un renvoi de contrôle prend son temps exprès : il ne dit rien du rythme normal.
            if !stale || !headset {
                pace += (took.as_secs_f32() * 1000.0 - pace) * 0.1;
            }
            if told.elapsed() > Duration::from_secs(2) || (stale && headset) {
                told = Instant::now();
                if let Some(v) = shared.lock().devices.iter_mut().find(|v| v.desc.key == key) {
                    v.write_ms = pace;
                    (v.health, v.trace) = (dev.health(), dev.trace());
                }
            }
            if hold {
                // Un essai ne dure que quelques secondes : un refus se dit tout de suite.
                let mut s = shared.lock();
                let mut first = None;
                if let Some(t) = &mut s.trial {
                    match &result {
                        Ok(()) => t.sent += 1,
                        Err(e) => {
                            t.refused += 1;
                            if t.error.is_none() {
                                t.error = Some(e.to_string());
                                first = Some(format!("{key} : {e}"));
                            }
                        }
                    }
                }
                if let Some(m) = first {
                    s.note(m);
                }
            }
            match result {
                Ok(()) => {
                    if failures > 0 {
                        report(None, Some(None));
                    }
                    failures = 0;
                }
                Err(e) => {
                    failures += 1;
                    if failures == 3 && !hold {
                        report(None, Some(Some(format!("Éclairage : {e}"))));
                    }
                    // Souvent un réveil de l'ordinateur : l'appareil a changé d'adresse.
                    if failures % 5 == 0 && !hold && dev.desc().kind != DeviceKind::Lamp {
                        let mut s = shared.lock();
                        if s.auto_scan.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
                            s.auto_scan = Some(Instant::now());
                            s.want_rescan = true;
                        }
                    }
                    if failures >= 3 && !hold {
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
            // Le casque n'est sûr qu'après un envoi de contrôle.
            let now_dark = failures == 0 && frame.iter().all(|c| *c == Rgb::BLACK) && (!headset || same > 0);
            if now_dark != dark {
                dark = now_dark;
                if let Some(v) = shared.lock().devices.iter_mut().find(|v| v.desc.key == key) {
                    v.dark = dark;
                    v.desc.mouse.side.clone_from(&dev.desc().mouse.side);
                }
            }
            sent = frame;
            sent_at = Instant::now();
        }
        let end = Instant::now() + period.saturating_sub(t0.elapsed()).max(rest);
        rest = Duration::ZERO;
        // Entre deux images, un bouton de souris n'attend pas.
        while dev.listens() && end.saturating_duration_since(Instant::now()) > LISTEN {
            std::thread::sleep(LISTEN);
            hear(&mut *dev, &want, &shared, &mut dpi, &mut sent);
        }
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
    }
}

/// Avant toute écriture, garde une copie exacte du profil qui se trouve dans la souris.
fn backup(key: &str, new: &Onboard, dev: &mut dyn Device) -> crate::device::Res<()> {
    let old = dev.read_onboard()?;
    if old.raw == new.raw && old.buttons == new.buttons && old.dpi == new.dpi && old.default_dpi == new.default_dpi && old.shift_dpi == new.shift_dpi {
        return Ok(());
    }
    let dir = backups();
    let n = platform::now();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let file = dir.join(format!("{}_{stamp}_{:02}-{:02}_{:02}h{:02}.bin", key.replace(':', "-"), n.month, n.day, n.hour, n.minute));
    std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&file, [&old.sector.to_be_bytes()[..], &old.raw].concat()))
        .map_err(|e| crate::device::DeviceError::Protocol(format!("copie de sécurité impossible, rien n'a été changé ({e})")))
}

pub fn backups() -> std::path::PathBuf {
    Config::dir().join("sauvegardes")
}

/// Copies de sécurité d'une souris, de la plus récente à la plus ancienne.
pub fn list_backups(key: &str) -> Vec<std::path::PathBuf> {
    let prefix = key.replace(':', "-");
    let mut v: Vec<_> = std::fs::read_dir(backups())
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&prefix)))
        .collect();
    v.sort();
    v.reverse();
    v
}

// -------------------------------------------------------------------- Images

/// Place d'un appareil sur le bureau (x, y, largeur, hauteur), pour que les
/// effets passent naturellement de l'un à l'autre.
pub fn desk(kind: DeviceKind) -> [f32; 4] {
    match kind {
        DeviceKind::Keyboard => [0.0, 0.5, 0.67, 0.5],
        DeviceKind::Mouse => [0.8, 0.2, 0.1, 0.6],
        DeviceKind::Mousepad => [0.7, 0.05, 0.3, 0.95],
        DeviceKind::Headset => [0.12, 0.2, 0.22, 0.25],
        DeviceKind::Motherboard => [0.45, 0.0, 0.17, 0.48],
        DeviceKind::Gpu => [0.36, 0.05, 0.28, 0.35],
        DeviceKind::Gamepad => [0.42, 0.70, 0.2, 0.28],
        DeviceKind::Speaker => [0.0, 0.0, 0.67, 0.45],
        DeviceKind::Microphone => [0.48, 0.05, 0.08, 0.4],
        DeviceKind::Lamp | DeviceKind::Other => [0.0, 0.0, 1.0, 1.0],
    }
}

#[derive(Default)]
struct Renderer {
    /// L'horloge commune, en secondes.
    time: f64,
    /// Temps d'animation de chaque éclairage, par profil (« » = éclairage commun).
    clocks: HashMap<String, Clock>,
    /// Effet et profil affichés, et remises à l'heure : un changement déclenche un fondu.
    signature: HashMap<String, (usize, Vec<Effect>, u32, u32)>,
    fade: HashMap<String, (Instant, Vec<Rgb>)>,
    level: f32,
    dim: f32,
    /// Touches enfoncées récemment : position sur le clavier et âge.
    presses: Vec<(f32, f32, f32)>,
    down: Vec<u8>,
}

const FADE: f32 = 0.35;

/// Le temps d'un effet. Il se déduit de l'horloge commune : deux appareils à la même vitesse
/// sont donc au même point, même réglés séparément. Pendant qu'on bouge le curseur de vitesse,
/// il avance de lui-même pour éviter les sauts, puis se remet à l'heure dans un fondu.
struct Clock {
    phase: f64,
    speed: f32,
    effect: Effect,
    /// Dernier changement de vitesse, tant que l'effet n'est pas remis à l'heure.
    moved: Option<f64>,
    /// Nombre de remises à l'heure.
    set: u32,
}

const WRAP: f64 = 8192.0;
/// Attente après le dernier geste sur le curseur de vitesse.
const SETTLE: f64 = 0.6;

/// Avance donnée à un appareil lent, pour que sa couleur arrive en même temps que les autres.
fn lead(write_ms: f32) -> f32 {
    (write_ms / 1000.0).clamp(0.0, 0.2)
}

impl Renderer {
    fn phase(&mut self, id: &str, l: &Lighting, dt: f64) -> (f32, u32) {
        let rate = effects::rate(l.speed) as f64;
        let exact = self.time * rate % WRAP;
        let c = self.clocks.entry(id.to_string()).or_insert(Clock { phase: exact, speed: l.speed, effect: l.effect, moved: None, set: 0 });
        if c.effect != l.effect {
            // Un nouvel effet arrive déjà dans un fondu : on le met tout de suite à l'heure.
            (c.effect, c.speed, c.moved) = (l.effect, l.speed, None);
        } else if c.speed != l.speed {
            (c.speed, c.moved) = (l.speed, Some(self.time));
        }
        if c.moved.is_some_and(|t| self.time - t > SETTLE) {
            c.moved = None;
            c.set += 1;
        }
        c.phase = if c.moved.is_some() { (c.phase + dt * rate) % WRAP } else { exact };
        (c.phase as f32, c.set)
    }

    /// Temps du fond et de chaque calque, et nombre de remises à l'heure.
    fn phases(&mut self, id: &str, l: &Lighting, dt: f64) -> (Vec<f32>, u32) {
        let first = self.phase(id, l, dt);
        let mut v = (vec![first.0], first.1);
        for (i, y) in l.layers.iter().enumerate() {
            let p = self.phase(&format!("{id}#{i}"), &y.light, dt);
            v.0.push(p.0);
            v.1 += p.1;
        }
        v
    }

    /// Calcule l'image de chaque appareil. Retourne vrai si quelque chose bouge encore.
    fn render(&mut self, s: &mut State, dt: f64) -> bool {
        self.time += dt;
        let cur = s.current();
        let Some(mut profile) = s.cfg.profiles.get(cur).cloned() else { return false };
        // Couleurs de la chanson ou du fond d'écran : le mouvement de l'ambiance reste le même.
        let mut dress = 0;
        if let Some((n, c)) = s.palette.as_ref().filter(|_| s.cfg.colors_from != crate::palette::From::Ambiance) {
            profile.lighting = crate::palette::dress(&profile.lighting, c);
            dress = *n;
        }
        let target = if s.lights_on && !s.idle && !s.gone() { 1.0 } else { 0.0 };
        let gone = s.gone();
        if gone && (s.away.ending || s.away.asleep) {
            // Le PC n'attend pas : pas de fondu.
            self.level = 0.0;
        }
        self.level += (target - self.level).clamp(-dt as f32 * 3.0, dt as f32 * 3.0);
        let set = &s.cfg.settings;
        s.night = set.is_night(platform::now().hour);
        let dim = if s.night { 1.0 - set.night_level } else { 0.0 };
        self.dim += (dim - self.dim).clamp(-dt as f32, dt as f32);
        let mut moving = (target - self.level).abs() > 1e-4 || (dim - self.dim).abs() > 1e-4;
        let lamps = [
            (set.show_caps && s.caps).then_some((&[52usize][..], set.caps_color)),
            (set.show_mic && s.mic_muted).then_some((&[65usize, 66, 67][..], set.mic_color)),
        ];

        let shared_phase = profile.sync.then(|| self.phases(&format!("{cur}/"), &profile.lighting, dt));
        let mut inputs = std::mem::take(&mut s.inputs);
        self.poll_keys(s, &profile, dt as f32);
        inputs.presses = self.presses.clone();
        // Un appareil avec son propre effet voit les touches à leur place sur lui, pas sur le bureau.
        let alone = s.devices.iter().any(|d| profile.own(&d.desc.key)).then(|| inputs.clone());
        {
            let [x, y, w, h] = desk(DeviceKind::Keyboard);
            inputs.presses.iter_mut().for_each(|p| (p.0, p.1) = (x + p.0 * w, y + p.1 * h));
        }
        let now = Instant::now();
        s.alerts.retain(|a| a.level(now).is_some());
        moving |= !s.alerts.is_empty();
        s.ripples.retain(|r| r.at.elapsed().as_secs_f32() < Ripple::LIFE);
        moving |= !s.ripples.is_empty();
        // La partie en cours se pose sur l'effet habituel.
        let mut live = s.live.take().filter(|l| !l.over(now));
        if let Some(l) = &mut live {
            l.tidy(now);
            moving |= l.busy();
        }
        let ripples: Vec<_> = s.ripples.iter().map(|r| (r.x, r.y, r.at.elapsed().as_secs_f32())).collect();
        let shown: Vec<_> = s.alerts.iter().filter_map(|a| Some((a.alert.clone(), a.level(now)?))).collect();
        for (n, v) in s.devices.iter_mut().enumerate() {
            let key = v.desc.key.clone();
            let l = profile.lighting_for(&key);
            let own = profile.own(&key);
            let (mut phase, set) = shared_phase.clone().filter(|_| !own).unwrap_or_else(|| self.phases(&format!("{cur}/{key}"), &l, dt));
            // Un appareil lent reçoit la couleur du moment où elle s'affichera.
            let early = lead(v.write_ms);
            for (p, x) in phase.iter_mut().zip(std::iter::once(&l).chain(l.layers.iter().map(|y| &y.light))) {
                *p += early * effects::rate(x.speed);
            }
            moving |= l.uses(Effect::animated);

            let sig = (cur, l.shape(), set, if own { 0 } else { dress });
            if self.signature.insert(key.clone(), sig.clone()).is_some_and(|old| old != sig) {
                self.fade.insert(key.clone(), (Instant::now(), v.frame.clone()));
            }

            let inputs = alone.as_ref().filter(|_| own).unwrap_or(&inputs);
            let [dx, dy, dw, dh] = if !own { desk(v.desc.kind) } else { [0.0, 0.0, 1.0, 1.0] };
            // Un casque porte la même couleur des deux côtés, sauf si on préfère que la vague le traverse.
            let pair = v.desc.kind == DeviceKind::Headset && profile.devices.get(&key).is_none_or(|d| d.pair);
            let place = |i: usize, led: &crate::device::Led| if pair { (0, 0.5, 0.5) } else { (i, led.x, led.y) };
            let mut frame: Vec<Rgb> = v
                .desc
                .leds
                .iter()
                .enumerate()
                .map(|(i, led)| {
                    let (at, x, y) = place(i, led);
                    effects::compose(&l, effects::Spot { x: dx + x * dw, y: dy + y * dh, seed: (n * 1000 + at) as i32, kind: v.desc.kind, led: i }, &phase, inputs)
                })
                .collect();
            for p in profile.devices.get(&key).map(|d| d.painted.as_slice()).unwrap_or(&[]) {
                if let Some(c) = frame.get_mut(p.led) {
                    *c = p.color;
                }
            }
            let k = profile.level_of(&key) * self.level * (1.0 - self.dim);
            frame.iter_mut().for_each(|c| *c = c.scale(k));
            if matches!(v.desc.layout, crate::device::Layout::Keys(b) if b.each) {
                for (leds, c) in lamps.into_iter().flatten() {
                    leds.iter().for_each(|i| frame[*i] = c.scale(self.level));
                }
            }

            if let Some(l) = &live {
                l.draw(&mut frame, &v.desc, s.cfg.settings.iso_keyboard, s.cfg.games.dim, self.level * (1.0 - self.dim), now);
            }

            if let Some(t) = s.trial.as_ref().filter(|t| t.key == drivers::base(&key)) {
                frame.fill(TRIAL_COLORS[t.step()].0);
                self.fade.remove(&key);
            }
            // Réglage du casque : pour la synchro, tout le bureau change avec lui.
            if let Some(t) = s.tuning.as_ref().filter(|t| (t.sync || t.key == key) && !gone) {
                frame.fill(t.color());
                self.fade.remove(&key);
                moving = true;
            }
            if let Some((t, from)) = self.fade.get(&key) {
                let a = t.elapsed().as_secs_f32() / FADE;
                if a < 1.0 && from.len() == frame.len() {
                    frame.iter_mut().zip(from).for_each(|(c, f)| *c = f.mix(*c, a));
                    moving = true;
                } else {
                    self.fade.remove(&key);
                }
            }
            if !ripples.is_empty() && s.lights_on && s.trial.is_none() && s.tuning.is_none() && !gone {
                let [x, y, w, h] = desk(v.desc.kind);
                for (c, led) in frame.iter_mut().zip(&v.desc.leds) {
                    let k = ripples.iter().map(|r| Ripple::force(r.2, x + led.x * w - r.0, y + led.y * h - r.1)).fold(0.0, f32::max);
                    if k > 0.01 {
                        *c = c.mix(Rgb::WHITE.scale(1.0 - self.dim), k);
                    }
                }
            }
            // Alertes : par-dessus tout, sauf pendant un essai et si les lumières sont éteintes.
            if s.lights_on && s.trial.is_none() && s.tuning.is_none() && !gone {
                for (a, k) in &shown {
                    for (i, c) in frame.iter_mut().enumerate() {
                        if a.zone.has(v.desc.kind, i) {
                            *c = c.mix(a.color.scale(1.0 - self.dim), *k);
                        }
                    }
                }
            }
            v.frame = frame;
        }
        inputs.presses.clear();
        s.live = live;
        s.inputs = inputs;
        moving
    }

    /// Lit les touches seulement quand un effet réactif est affiché.
    fn poll_keys(&mut self, s: &State, profile: &crate::config::Profile, dt: f32) {
        let used = s.devices.iter().any(|d| profile.lighting_for(&d.desc.key).uses(|e| matches!(e, Effect::Reactif | Effect::Frappe)));
        if !used {
            self.presses.clear();
            self.down.clear();
            return;
        }
        self.presses.iter_mut().for_each(|p| p.2 += dt);
        self.presses.retain(|p| p.2 < 3.5);
        let mut now = vec![];
        platform::keys_down(&mut now);
        let leds = s.devices.iter().find(|d| matches!(d.desc.layout, crate::device::Layout::Keys(b) if b.each)).map(|d| &d.desc.leds);
        for k in &now {
            let Some(l) = leds.and_then(|l| l.get(ss::led_of(*k)?)) else { continue };
            // Une touche tenue reste allumée.
            self.presses.retain(|p| (p.0, p.1) != (l.x, l.y) || (self.down.contains(k) && p.2 > 0.0 && profile_is_wave(profile)));
            if !self.down.contains(k) || !profile_is_wave(profile) {
                self.presses.push((l.x, l.y, 0.0));
            }
        }
        self.presses.truncate(40);
        self.down = now;
    }
}

// -------------------------------------------------------------------- Moteur

fn profile_is_wave(p: &crate::config::Profile) -> bool {
    let wave = |l: &Lighting| l.uses(|e| e == Effect::Frappe);
    wave(&p.lighting) || p.devices.iter().any(|(k, d)| p.own(k) && wave(&d.lighting))
}

pub struct Engine {
    threads: Vec<JoinHandle<()>>,
    shared: Shared,
}

impl Engine {
    pub fn start(shared: Shared) -> Self {
        let mut threads = vec![];
        let mut go = |name: &str, f: fn(Shared)| {
            let s = shared.clone();
            threads.extend(std::thread::Builder::new().name(name.into()).spawn(move || f(s)));
        };
        go("moteur", render_loop);
        go("surveillance", monitor_loop);
        go("ecran", screen_loop);
        go("son", audio_loop);
        go("raccourcis", hotkey_loop);
        go("morceau", playing_loop);
        go("touches", keys_loop);
        go("manette", crate::manette::service::run);
        go("signaux", signal_loop);
        go("alertes", flash_loop);
        go("veille", power_loop);
        go("jeux", crate::jeux::run);
        go("télécommande", crate::telecommande::run);
        go("fond d'écran", wallpaper_loop);
        go("routines", crate::routines::watch);
        go("santé", crate::sante::watch);
        go("écrans", crate::ecran::run);
        go("usb", crate::usb::watch);
        go("mises à jour", update_loop);
        Self { threads, shared }
    }

    /// Rend l'éclairage aux appareils et enregistre les réglages.
    pub fn stop(&mut self) {
        self.shared.flags.quit.store(true, Relaxed);
        crate::manette::virtuel::attendre();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        let cfg = self.shared.lock().cfg.clone();
        let _ = cfg.save();
    }
}

fn render_loop(shared: Shared) {
    let mut catalog = drivers::catalog();
    let builtin = catalog.len();
    let mut workers: HashMap<String, Worker> = HashMap::new();
    let mut r = Renderer::default();
    let mut last = Instant::now();
    let (mut saved_rev, mut seen_rev, mut dirty_at) = (0, 0, Instant::now());
    // Au démarrage de Windows, un appareil peut ne pas être prêt : on réessaie.
    let mut retry: Option<Instant> = None;
    let mut tries = 0;
    let start = Instant::now();
    let mut oled_at = Instant::now();
    shared.lock().oled_image = std::fs::read(Config::dir().join("ecran.bin")).ok().and_then(|b| b.try_into().ok());

    while !shared.flags.quit.load(Relaxed) {
        // Détection
        let (scan, demo) = {
            let mut s = shared.lock();
            if retry.is_some_and(|t| Instant::now() > t) {
                retry = None;
                s.want_rescan = true;
            }
            let scan = std::mem::take(&mut s.want_rescan);
            s.scanning = scan;
            for (k, j) in std::mem::take(&mut s.jobs) {
                if let Some(w) = workers.get(&k) {
                    w.update(|w| {
                        // Une simple relecture ne remplace jamais un vrai travail.
                        if !matches!(j, Job::Look) || w.job.is_none() {
                            w.job = Some(j);
                        }
                    });
                }
            }
            (scan, s.demo)
        };
        if scan {
            // Les fichiers de l'utilisateur sont relus à chaque recherche. Un pilote livré passe avant.
            let (mut own, files) = drivers::fichier::user(&Config::dir().join("pilotes"));
            catalog.truncate(builtin);
            own.retain(|e| !catalog.iter().any(|c| (c.vid, c.pid) == (e.vid, e.pid)));
            catalog.extend(own);
            let (approved, trial, board, gpu) = {
                let s = shared.lock();
                (s.cfg.approved.clone(), s.trial.as_ref().filter(|t| t.until.is_some()).map(|t| t.key.clone()), s.cfg.settings.motherboard, s.cfg.settings.gpu)
            };
            let permit = |v: u16, p: u16| {
                let k = drivers::key(v, p);
                if v == 0x048D && !board || v == drivers::gpu::VID && !gpu {
                    drivers::Permit::Ignore
                } else if v == crate::manette::SONY || approved.contains(&k) || trial.as_ref() == Some(&k) {
                    drivers::Permit::Use
                } else {
                    drivers::Permit::Look
                }
            };
            workers.clear(); // ferme les appareils avant de les rouvrir
            let mut found = if demo {
                drivers::detect_demo(&permit)
            } else {
                drivers::detect(&catalog, &permit)
            };
            let lamps: Vec<_> = shared.lock().cfg.connected.iter().filter(|c| c.on).cloned().collect();
            for c in lamps {
                match drivers::reseau::Lamp::open(&c, drivers::reseau::PORTS) {
                    Ok(d) => found.devices.push(Box::new(d)),
                    Err(e) => found.errors.push(format!("{} : {e}", c.name)),
                }
            }
            if found.errors.is_empty() {
                tries = 0;
            } else if tries < 3 {
                tries += 1;
                retry = Some(Instant::now() + Duration::from_secs(4 * tries));
            }
            let mut s = shared.lock();
            for e in &found.errors {
                s.note(e.clone());
            }
            let names: Vec<_> = found.devices.iter().map(|d| d.desc().name.clone()).collect();
            let waiting: Vec<_> = found.pending.iter().map(|p| p.name.clone()).collect();
            s.note(match (names.is_empty(), waiting.is_empty()) {
                (true, true) => "Aucun appareil pris en charge détecté".into(),
                (true, false) => format!("Reconnu, à essayer : {}", waiting.join(", ")),
                (false, true) => format!("Géré : {}", names.join(", ")),
                (false, false) => format!("Géré : {}. À essayer : {}", names.join(", "), waiting.join(", ")),
            });
            let old = std::mem::take(&mut s.devices);
            s.devices = found
                .devices
                .iter()
                .map(|d| {
                    let desc = d.desc().clone();
                    let frame = old.iter().find(|o| o.desc.key == desc.key).map(|o| o.frame.clone()).unwrap_or_default();
                    DevView { desc, frame, error: None, onboard: None, busy: false, write_ms: 0.0, health: None, trace: None, dark: false }
                })
                .collect();
            s.hid = found.hid;
            s.cards = found.cards;
            s.board = if demo { ("Gigabyte Technology Co., Ltd.".into(), "X570 AORUS ELITE".into()) } else { platform::board() };
            s.pending = found.pending;
            for f in &files {
                if let Err(e) = &f.result {
                    s.note(format!("Pilote {} refusé : {e}", f.name));
                }
            }
            s.files = files;
            let dark = |k: &str| {
                let mut v = found.devices.iter().filter(|d| drivers::base(&d.desc().key) == k).peekable();
                v.peek().is_some() && v.all(|d| d.desc().leds.is_empty())
            };
            if let Some(t) = &mut s.trial {
                t.dark |= dark(&t.key);
                // L'essai commence quand l'appareil est vraiment ouvert.
                if t.until.is_some() {
                    t.until = Some(Instant::now() + TRIAL);
                    t.error = found.errors.iter().find(|e| e.starts_with(&t.name)).cloned();
                }
            }
            s.scanning = false;
            drop(s);
            for d in found.devices {
                workers.insert(d.desc().key.clone(), Worker::start(d, shared.clone()));
            }
        }

        // Fin d'un essai : l'appareil est refermé, puis on pose la question.
        {
            let mut s = shared.lock();
            if s.trial.as_ref().is_some_and(|t| t.until.is_some_and(|u| Instant::now() > u)) {
                let k = s.trial.as_ref().map(|t| t.key.clone()).unwrap_or_default();
                let err = s.devices.iter().find(|d| drivers::base(&d.desc.key) == k).and_then(|d| d.error.clone());
                let mut done = String::new();
                if let Some(t) = &mut s.trial {
                    t.until = None;
                    t.error = t.error.take().or(err);
                    done = format!("Essai terminé : {}, {}", crate::sante::many(t.sent as usize, "image acceptée", "images acceptées"), crate::sante::many(t.refused as usize, "refusée", "refusées"));
                }
                s.note(done);
                s.want_rescan = true;
            }
        }

        // Image
        let t0 = Instant::now();
        let dt = (t0 - last).as_secs_f64().min(0.25);
        last = t0;
        let (moving, fps, to_save) = {
            let mut s = shared.lock();
            if s.timer.is_some_and(|t| t.left().is_zero()) {
                s.timer = None;
                s.note("Minuteur terminé");
                alerts::fire(&mut s, When::Minuteur, "Minuteur terminé".into(), None);
            }
            s.caps = s.cfg.settings.show_caps && platform::caps_lock();
            let moving = r.render(&mut s, dt);
            let cur = s.current();
            let profile = s.cfg.profiles[cur].clone();
            let uses = |e: Effect| s.devices.iter().any(|d| profile.lighting_for(&d.desc.key).uses(|x| x == e));
            let has_screen = s.devices.iter().any(|d| d.desc.screen);
            let oled_on = s.cfg.oled.on && has_screen && s.lights_on && !s.idle && !s.gone();
            let pages = &s.cfg.oled.pages;
            shared.flags.screen.store(uses(Effect::Ecran), Relaxed);
            shared.flags.audio.store(uses(Effect::Musique) || uses(Effect::Spectre) || (oled_on && pages.contains(&OledPage::Spectre)), Relaxed);
            shared.flags.music.store(oled_on && pages.contains(&OledPage::Morceau) || s.cfg.colors_from == crate::palette::From::Chanson || s.remote.seen.is_some_and(|t| t.elapsed().as_secs() < 10), Relaxed);
            if has_screen && s.cfg.oled.on && oled_at.elapsed() > Duration::from_millis(90) {
                oled_at = Instant::now();
                let t = start.elapsed().as_secs_f32();
                let bits = if oled_on { oled_image(&s, t) } else { [0; 640] };
                s.oled_frame = Some(bits);
            } else if !s.cfg.oled.on {
                s.oled_frame = None;
            }
            let screen = s.oled_frame;
            for v in &s.devices {
                let Some(w) = workers.get(&v.desc.key) else { continue };
                let d = profile.devices.get(&v.desc.key);
                let trying = s.trial.as_ref().is_some_and(|t| t.key == drivers::base(&v.desc.key));
                // Pendant un essai, les couleurs partent telles quelles : c'est elles qu'on vérifie.
                let order = s.cfg.color_order.get(drivers::base(&v.desc.key)).filter(|_| !trying);
                w.update(|w| {
                    w.hold = trying && s.trial.as_ref().is_some_and(|t| t.until.is_some());
                    w.contested = !s.conflicts.is_empty();
                    w.tune = s.tuning.as_ref().filter(|t| t.key == v.desc.key).map_or(s.cfg.settings.headset, |t| t.tune());
                    match order {
                        Some(o) => {
                            w.frame.clear();
                            w.frame.extend(v.frame.iter().map(|c| c.reorder(*o)));
                        }
                        None if w.frame != v.frame => w.frame.clone_from(&v.frame),
                        None => {}
                    }
                    // Pendant un essai, seulement la couleur : aucun autre réglage n'est touché.
                    let trial = trying;
                    w.dpi = d.and_then(|d| d.dpi).filter(|_| !trial);
                    w.rate = d.and_then(|d| d.rate).filter(|_| !trial);
                    w.host = s.cfg.settings.host_mode && !trial;
                    if let Some(d) = d.filter(|_| !trial) {
                        if (&w.steps.list, w.steps.button, w.steps.side) != (&d.steps, d.step_button, d.side) {
                            w.steps = Steps { list: d.steps.clone(), button: d.step_button, side: d.side };
                        }
                    }
                    w.screen = screen.filter(|_| v.desc.screen && !trial);
                    w.sound = v.desc.sound.then_some(profile.sound).filter(|_| !trial);
                });
            }
            // Enregistrement, une seconde après la dernière modification
            if s.cfg_rev != seen_rev {
                seen_rev = s.cfg_rev;
                dirty_at = Instant::now();
            }
            let save = seen_rev != saved_rev && dirty_at.elapsed() > Duration::from_secs(1);
            (moving, s.cfg.settings.fps, save.then(|| s.cfg.clone()))
        };
        if let Some(c) = to_save {
            saved_rev = seen_rev;
            if let Err(e) = Config::save(&c) {
                shared.lock().note(format!("Réglages non enregistrés : {e}"));
            }
        }

        let period = if moving { Duration::from_secs_f32(1.0 / fps as f32) } else { Duration::from_millis(60) };
        std::thread::sleep(period.saturating_sub(t0.elapsed()));
    }
    workers.clear();
}

/// Page affichée par le petit écran à l'instant `t`.
fn oled_image(s: &State, t: f32) -> ScreenBits {
    let o = &s.cfg.oled;
    let every = o.seconds.max(3) as f32;
    // Une alerte passe avant tout ; le minuteur s'ajoute aux pages.
    if let Some(a) = s.alerts.iter().rev().find(|a| a.alert.oled) {
        return oled::render(OledPage::Texte, &oled::Data { text: a.text.clone(), t: a.since.elapsed().as_secs_f32(), ..Default::default() });
    }
    if let Some(b) = s.live.as_ref().and_then(|l| l.screen(t)) {
        return b;
    }
    let slot = (t / every) as usize % (o.pages.len() + s.timer.is_some() as usize).max(1);
    if let (Some(m), true) = (s.timer, slot == o.pages.len()) {
        return oled::shift(&oled::timer(&alerts::clock(m.left()), 1.0 - m.left().as_secs_f32() / m.total.as_secs_f32().max(1.0)), platform::now().minute);
    }
    if o.pages.is_empty() {
        return [0; 640];
    }
    let page = o.pages[slot];
    let st = &s.stats;
    let now = platform::now();
    let bits = oled::render(
        page,
        &oled::Data {
            now,
            cpu: st.cpu,
            ram: st.ram_used as f32 / st.ram_total.max(1) as f32,
            gpu: st.gpu.as_ref().map(|g| (g.usage, g.temp)),
            playing: s.playing.clone(),
            spectrum: s.inputs.spectrum,
            profile: s.cfg.profiles[s.current()].name.clone(),
            text: o.text.clone(),
            image: s.oled_image,
            t: if o.pages.len() > 1 { t % every } else { t },
        },
    );
    oled::shift(&bits, now.minute)
}

fn hotkey_loop(shared: Shared) {
    let run = || !shared.flags.quit.load(Relaxed);
    let list = || {
        let s = shared.lock();
        // Pendant un test, une touche s'affiche et ne déclenche rien.
        if s.keys_test || s.capture { vec![] } else { global_keys(&s).into_iter().map(|x| x.0).collect() }
    };
    let hit = |i: usize| {
        let a = global_keys(&shared.lock()).get(i).map(|x| x.1);
        if let Some(a) = a {
            act(&shared, a);
        }
    };
    platform::hotkeys(&run, &list, &hit, &|bad| {
        let mut s = shared.lock();
        let (all, own) = (global_keys(&s), s.cfg.hotkeys.len());
        s.refused = bad.iter().filter(|i| **i >= own).filter_map(|i| all.get(*i)).map(|x| x.0).collect();
        s.bad_hotkeys = bad.into_iter().filter(|i| *i < own).collect();
    });
}

/// Raccourcis confiés à Windows : ceux de la liste, puis les touches qui lancent une commande.
fn global_keys(s: &State) -> Vec<((u32, u32), HotAction)> {
    let name = &s.cfg.profiles[s.current()].name;
    let own = s.cfg.hotkeys.iter().map(|h| ((h.mods, h.vk), h.action));
    let keys = s.cfg.macros.iter().filter(|m| m.profile.is_empty() || m.profile == *name).filter_map(|m| match m.action {
        macros::Action::Commande { action } => m.global().map(|k| (k, action)),
        _ => None,
    });
    own.chain(keys).collect()
}

pub fn act(shared: &Shared, a: HotAction) {
    let mut s = shared.lock();
    let cur = s.current();
    match a {
        HotAction::Lumieres => s.lights_on = !s.lights_on,
        HotAction::ProfilSuivant => {
            s.cfg.active = (cur + 1) % s.cfg.profiles.len();
            s.auto_profile = None;
        }
        HotAction::PlusLumineux | HotAction::MoinsLumineux => {
            let d = if a == HotAction::PlusLumineux { 0.1 } else { -0.1 };
            let b = &mut s.cfg.profiles[cur].brightness;
            *b = ((*b + d) * 10.0).round().clamp(0.0, 10.0) / 10.0;
        }
        HotAction::DpiSuivant => {
            let m = s.devices.iter().find(|d| d.desc.dpi.is_some()).map(|d| (d.desc.key.clone(), d.desc.dpi.as_ref().map_or(0, |d| d.current), d.desc.mouse.levels.clone()));
            if let Some((k, now, own)) = m {
                let c = s.cfg.profiles[cur].device(&k);
                let list = if !c.steps.is_empty() { c.steps.clone() } else if own.len() > 1 { own } else { vec![800, 1600, 3200] };
                c.dpi = crate::device::next_step(&list, c.dpi.unwrap_or(now), true).or(c.dpi);
            }
        }
        HotAction::MicroCoupe => media::post(media::Cmd::ToggleMic),
        HotAction::SortieSuivante => media::post(media::Cmd::NextOutput),
        HotAction::Minuteur => {
            if s.timer.take().is_none() {
                let m = s.cfg.timer;
                s.start_timer(m);
            }
            return;
        }
        HotAction::EcranPlus => return crate::ecran::post(crate::ecran::Cmd::Step(10)),
        HotAction::EcranMoins => return crate::ecran::post(crate::ecran::Cmd::Step(-10)),
        HotAction::LireEcran => return crate::lire::start(shared),
        HotAction::EntreeEcran => return crate::ecran::post(crate::ecran::Cmd::NextInput),
        HotAction::Ouvrir => {
            drop(s);
            #[cfg(windows)]
            platform::show_window(true);
            return;
        }
    }
    s.touch();
}

/// Range les nouvelles couleurs. `last` : sans image, on revient à celles de l'ambiance.
fn wear_palette(shared: &Shared, from: crate::palette::From, colors: Option<Vec<Rgb>>, last: bool) {
    let mut s = shared.lock();
    if s.cfg.colors_from != from {
        return;
    }
    match colors {
        Some(c) if s.palette.as_ref().is_none_or(|p| p.1 != c) => {
            let n = s.palette.as_ref().map_or(1, |p| p.0 + 1);
            s.palette = Some((n, c));
        }
        None if last => s.palette = None,
        _ => {}
    }
}

/// Suit le fond d'écran de Windows, seulement si l'utilisateur veut ses couleurs.
fn wallpaper_loop(shared: Shared) {
    let mut seen = None;
    while !shared.flags.quit.load(Relaxed) {
        let from = shared.lock().cfg.colors_from;
        if from == crate::palette::From::FondEcran {
            let f = platform::wallpaper();
            let now = f.as_ref().and_then(|f| Some((f.clone(), std::fs::metadata(f).ok()?.modified().ok()?)));
            if now != seen {
                seen = now;
                let c = f.and_then(|f| std::fs::read(f).ok()).and_then(|b| crate::palette::read(&b)).map(|i| crate::palette::of(&i));
                wear_palette(&shared, from, c, true);
            }
        } else {
            seen = None;
            if from == crate::palette::From::Ambiance {
                shared.lock().palette = None;
            }
        }
        for _ in 0..10 {
            if shared.flags.quit.load(Relaxed) || shared.lock().cfg.colors_from != from {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// Arrêt, veille et verrouillage de Windows.
fn power_loop(shared: Shared) {
    let run = shared.clone();
    platform::power_events(&move || !run.flags.quit.load(Relaxed), Box::new(move |p| on_power(&shared, p)));
}

/// Windows attend la fin de cette fonction avant de s'endormir ou de s'arrêter : deux secondes au plus.
fn on_power(shared: &Shared, p: Power) {
    let wait = {
        let mut s = shared.lock();
        match p {
            Power::End => s.away.ending = true,
            Power::Sleep => s.away.asleep = true,
            Power::Wake => {
                s.away.asleep = false;
                // Les appareils ont pu perdre leur réglage ou changer d'adresse.
                s.want_rescan = true;
            }
            Power::Lock => s.away.locked = true,
            Power::Unlock => s.away.locked = false,
        }
        if p == Power::End {
            let _ = s.cfg.save();
        }
        s.gone() && matches!(p, Power::End | Power::Sleep)
    };
    let t = Instant::now();
    while wait && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(40));
        if t.elapsed() > Duration::from_millis(120) && shared.lock().all_dark() {
            return;
        }
    }
}

/// Titre en cours, demandé à Windows seulement quand une page de l'écran l'affiche.
fn playing_loop(shared: Shared) {
    // Morceau dont la pochette a été lue, et moment de la lecture suivante : elle arrive souvent après le titre.
    let mut song: Option<(String, String)> = None;
    let mut again: Vec<Instant> = vec![];
    while !shared.flags.quit.load(Relaxed) {
        if shared.flags.music.load(Relaxed) {
            let p = platform::now_playing();
            let now = p.as_ref().map(|p| (p.title.clone(), p.artist.clone()));
            let want = {
                let mut s = shared.lock();
                s.playing = p;
                s.cfg.colors_from == crate::palette::From::Chanson
            };
            if !want {
                song = None;
            } else if now != song {
                song = now;
                again = [0, 1, 4].map(|s| Instant::now() + Duration::from_secs(s)).to_vec();
                if song.is_none() {
                    shared.lock().palette = None;
                }
            }
            if want && song.is_some() && again.first().is_some_and(|t| Instant::now() >= *t) {
                again.remove(0);
                let c = platform::cover().and_then(|b| crate::palette::read(&b)).map(|i| crate::palette::of(&i));
                wear_palette(&shared, crate::palette::From::Chanson, c, again.is_empty());
            }
        }
        for _ in 0..10 {
            if shared.flags.quit.load(Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Capteurs, jeu au premier plan, inactivité, branchements et logiciels concurrents.
/// Une question à GitHub par jour, si l'utilisateur le veut et si un dépôt est connu.
fn update_loop(shared: Shared) {
    use crate::update::{self, Status};
    let mut next = Instant::now() + Duration::from_secs(20);
    while !shared.flags.quit.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        if Instant::now() < next {
            continue;
        }
        next = Instant::now() + Duration::from_secs(24 * 3600);
        let repo = {
            let s = shared.lock();
            let quiet = matches!(s.update, Status::Idle | Status::UpToDate | Status::Failed(_));
            (s.cfg.settings.check_updates && quiet && !s.demo).then(|| update::repo(&s.cfg.settings.repo)).flatten()
        };
        let Some(r) = repo else { continue };
        match update::check(&r) {
            Ok(Some(v)) => {
                let mut s = shared.lock();
                s.note(format!("Nouvelle version disponible : {}", v.version));
                s.update = Status::Available(v);
            }
            Ok(None) => {}
            // Un échec automatique ne dérange pas : une ligne au journal suffit.
            Err(e) => shared.lock().note(format!("Mises à jour : {e}")),
        }
    }
}

/// Applications qui clignotent dans la barre des tâches.
fn flash_loop(shared: Shared) {
    let run = || !shared.flags.quit.load(Relaxed);
    let want = || shared.lock().cfg.alerts.iter().any(|a| a.on && a.when == When::Appli);
    platform::flashes(&run, &want, &|exe| {
        let mut s = shared.lock();
        // Seul le nom de la dernière application est retenu, pour aider à choisir.
        let name = exe.strip_suffix(".exe").unwrap_or(&exe).to_string();
        alerts::fire(&mut s, When::Appli, name, Some(&exe));
    });
}

/// Macros actives maintenant : profil en cours, et rien en plein écran sauf accord.
fn active_macros(s: &State) -> Vec<macros::Macro> {
    if s.in_game && !s.cfg.settings.macros_in_game {
        return vec![];
    }
    let name = &s.cfg.profiles[s.current()].name;
    s.cfg.macros.iter().filter(|m| m.ready() && (m.profile.is_empty() || m.profile == *name)).filter(|m| m.global().is_none_or(|k| s.refused.contains(&k))).cloned().collect()
}

/// Touches hors clavier standard : multimédia ou propres à une marque. Lecture seule.
fn signal_loop(shared: Shared) {
    use crate::sonde;
    let run = || !shared.flags.quit.load(Relaxed);
    let want = || {
        let mut s = shared.lock();
        if s.keys_test {
            // Une touche retenue par un autre logiciel n'est jamais « enfoncée » pour Windows.
            s.probe.confirm(&platform::key_is_down);
        }
        let mut groups: Vec<(u16, u16)> = active_macros(&s).iter().filter_map(|m| sonde::group(&m.signal)).collect();
        groups.sort();
        groups.dedup();
        platform::RawWant { test: s.keys_test, keyboard: s.keys_watch || s.capture, groups }
    };
    let mut running = macros::Running::default();
    let mut list: Vec<macros::Macro> = vec![];
    // Dernier signal de chaque source, et la macro qu'il a lancée.
    let mut last: HashMap<String, (Option<String>, Option<usize>)> = HashMap::new();
    let mut event = |e: sonde::Raw| {
        let now = {
            let mut s = shared.lock();
            // Fenêtre au premier plan : Windows y coupe l'écoute normale du clavier, cette voie la remplace.
            if let sonde::Raw::Key { vk, scan, ext, down, .. } = &e {
                if *vk != 0xFF && (s.keys_watch || s.capture) {
                    let code = crate::keymap::code(*vk, *scan, *ext);
                    s.key_seen(code, crate::keymap::place(code, *scan, *ext).unwrap_or(0), *down);
                }
            }
            if s.keys_test {
                s.probe.push(e, Instant::now());
                s.probe.confirm(&platform::key_is_down);
                return;
            }
            active_macros(&s)
        };
        let sonde::Raw::Hid { dev, page, usage, data } = e else { return };
        if now != list {
            running.stop_all();
            last.clear();
            list = now;
        }
        let sig = sonde::signal(&dev, page, usage, &data);
        let old = last.entry(sonde::source(&dev, page, usage)).or_default();
        if old.0 == sig {
            return;
        }
        if let Some(i) = old.1.take() {
            running.release(i, list[i].repeat);
        }
        old.1 = sig.as_ref().and_then(|x| list.iter().position(|m| m.signal == *x));
        old.0 = sig;
        if let Some(i) = old.1 {
            let mut m = list[i].clone();
            if let macros::Action::Touche { mods, vk } = m.action {
                m.action = macros::Action::Suite { steps: vec![macros::Step::Touche { mods, vk }] };
            }
            run_macro(&shared, m, i, &mut running);
        }
    };
    platform::raw_input(&run, &want, &mut event);
    running.stop_all();
}

/// Touches reprogrammées et macros.
fn keys_loop(shared: Shared) {
    let run = || !shared.flags.quit.load(Relaxed);
    let list = std::cell::RefCell::new(Arc::new(vec![]));
    let want = || {
        // Relu à chaque tour : les macros doivent se couper dès que le jeu apparaît.
        let full = platform::fullscreen();
        let mut s = shared.lock();
        s.in_game = full;
        platform::allow_in_game(s.cfg.settings.macros_in_game);
        let v = active_macros(&s);
        let mut l = list.borrow_mut();
        if **l != v {
            *l = Arc::new(v);
        }
        platform::KeyWant { list: l.clone(), capture: s.capture, watch: s.keys_watch, test: s.keys_test }
    };
    let running = std::cell::RefCell::new(macros::Running::default());
    let mut event = |e: platform::KeyEvent| {
        use platform::KeyEvent::*;
        match e {
            Captured(vk, down) => shared.lock().key_seen(vk, crate::keymap::place(vk, 0, false).unwrap_or(0), down),
            Seen { vk, scan, ext, down, injected } => {
                let mut s = shared.lock();
                let code = crate::keymap::code(vk, scan, ext);
                s.key_seen(code, crate::keymap::place(code, scan, ext).unwrap_or(0), down);
                if s.keys_test {
                    s.probe.push(crate::sonde::Raw::Hook { vk, scan, ext, down, injected }, Instant::now());
                }
            }
            CaptureLost => shared.lock().capture = false,
            Released(i) => {
                if let Some(m) = list.borrow().get(i) {
                    running.borrow_mut().release(i, m.repeat);
                }
            }
            Run(i) => {
                let Some(m) = list.borrow().get(i).cloned() else { return };
                run_macro(&shared, m, i, &mut running.borrow_mut());
            }
        }
    };
    platform::listen_keys(&run, &want, &mut event, &mut || running.borrow_mut().stop_all());
    running.borrow_mut().stop_all();
}

fn run_macro(shared: &Shared, m: macros::Macro, i: usize, running: &mut macros::Running) {
    let steps = match m.action {
        macros::Action::Texte { text } => vec![macros::Step::Texte { text }],
        macros::Action::Suite { steps } => steps,
        macros::Action::Commande { action } => return act(shared, action),
        macros::Action::Lancer { path } => {
            let shared = shared.clone();
            // Un programme lent à s'ouvrir ne doit pas retenir le clavier.
            std::thread::spawn(move || {
                if let Err(e) = platform::launch(&path) {
                    shared.lock().note(format!("Macro : {e}"));
                }
            });
            return;
        }
        macros::Action::Touche { .. } | macros::Action::Rien => return,
    };
    if let Some(stop) = running.press(i, m.repeat) {
        std::thread::spawn(move || {
            platform::release_mods();
            macros::play(&steps, m.repeat != macros::Repeat::UneFois, &stop, &platform::RealKeys);
        });
    }
}

fn monitor_loop(shared: Shared) {
    let mut before = platform::cpu_times();
    shared.lock().stats.cpu_name = platform::cpu_name();
    let nvml = nvml_wrapper::Nvml::init().ok();
    let mut hid = platform::hid_signature();
    let mut net = (platform::net_totals(), Instant::now());
    let mut tick = 0u32;
    let mut watch = alerts::Watch::default();
    let started = Instant::now();
    let mut tried: Vec<usize> = vec![];

    while !shared.flags.quit.load(Relaxed) {
        // Interroger la carte graphique pour rien l'empêcherait de se mettre au repos.
        let want_gpu = {
            let s = shared.lock();
            let p = &s.cfg.profiles[s.current()];
            let oled = s.cfg.oled.on && s.cfg.oled.pages.contains(&OledPage::Systeme) && s.devices.iter().any(|d| d.desc.screen);
            s.visible || oled || p.lighting.uses(|e| e == Effect::Temperature) || p.devices.values().any(|d| d.lighting.uses(|e| e == Effect::Temperature)) || s.cfg.alerts.iter().any(|a| a.on && a.when == When::CarteGraphique)
        };
        let gpu = nvml.as_ref().filter(|_| want_gpu).and_then(|n| {
            let d = n.device_by_index(0).ok()?;
            let m = d.memory_info().ok()?;
            Some(Gpu {
                name: d.name().unwrap_or_default(),
                temp: d.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu).ok()? as f32,
                usage: d.utilization_rates().map_or(0.0, |u| u.gpu as f32),
                mem_used: m.used,
                mem_total: m.total,
                fan: d.fan_speed(0).ok(),
                watts: d.power_usage().ok().map(|w| w as f32 / 1000.0),
                clock: d.clock_info(nvml_wrapper::enum_wrappers::device::Clock::Graphics).ok(),
            })
        });

        let conflicts = (tick % 10 == 0).then(|| conflits::found(&platform::processes()));

        // Charge = part du temps écoulé qui n'était pas inactif.
        let now = platform::cpu_times();
        let load = |a: (u64, u64), b: (u64, u64)| {
            let total = b.1.saturating_sub(a.1);
            if total == 0 { 0.0 } else { 100.0 - b.0.saturating_sub(a.0) as f32 / total as f32 * 100.0 }.clamp(0.0, 100.0)
        };
        let cores: Vec<f32> = before.iter().zip(&now).map(|(a, b)| load(*a, *b)).collect();
        before = now;
        let ram = platform::memory();
        let total = platform::net_totals();
        let secs = net.1.elapsed().as_secs_f32().max(0.1);
        let speed = (total.0.saturating_sub((net.0).0) as f32 / secs, total.1.saturating_sub((net.0).1) as f32 / secs);
        net = (total, Instant::now());
        let disks = (tick % 30 == 0).then(platform::disks);

        let fg = platform::foreground_exe();
        let idle = platform::idle_seconds();
        let full = platform::fullscreen();
        let count = platform::hid_signature();
        let souci = (tick % 4 == 0).then(platform::pad_souci);

        {
            let mut s = shared.lock();
            if count != hid {
                hid = count;
                s.want_rescan = true;
            }
            if let Some(n) = souci.filter(|n| *n != s.pad_souci) {
                // Un autre logiciel vient de la rendre : elle se prend tout de suite.
                if n.is_none() {
                    s.want_rescan = true;
                }
                s.pad_souci = n;
            }
            if let Some(c) = conflicts {
                s.conflicts = c;
                // Au démarrage seulement : un logiciel rouvert plus tard l'est exprès.
                let auto: Vec<usize> = s.conflicts.iter().copied().filter(|i| !tried.contains(i)).collect();
                if s.cfg.settings.close_conflicts && !s.demo && s.closing.is_none() && started.elapsed().as_secs() < 180 && !auto.is_empty() {
                    tried.extend(&auto);
                    conflits::start(&shared, &mut s, auto, false);
                }
            }
            let limit = s.cfg.settings.idle_minutes as f32 * 60.0;
            s.idle = limit > 0.0 && idle > limit;

            if let Some(f) = fg {
                // OpenPeriph au premier plan ne change rien : on peut régler le profil du jeu.
                if !f.starts_with("openperiph") {
                    let auto = s.cfg.settings.auto_profiles.then(|| find_profile(&s.cfg, &f)).flatten();
                    if auto != s.auto_profile {
                        s.auto_profile = auto;
                        if let Some(i) = auto {
                            let n = s.cfg.profiles[i].name.clone();
                            s.note(format!("Profil « {n} » activé par {f}"));
                        }
                    }
                    s.foreground = Some(f);
                }
            }

            s.inputs.gpu_temp = gpu.as_ref().map(|g| g.temp);
            let st = &mut s.stats;
            st.net = speed;
            st.uptime = platform::uptime();
            if let Some(d) = disks {
                st.disks = d;
            }
            st.self_ram = platform::own_memory();
            st.cpu = cores.iter().sum::<f32>() / cores.len().max(1) as f32;
            st.cores = cores;
            (st.ram_used, st.ram_total) = ram;
            let ram = st.ram_used as f32 / st.ram_total.max(1) as f32 * 100.0;
            let cpu = st.cpu;
            let add = |h: &mut std::collections::VecDeque<f32>, v: f32| {
                h.push_back(v);
                while h.len() > 90 {
                    h.pop_front();
                }
            };
            add(&mut st.cpu_hist, cpu);
            add(&mut st.ram_hist, ram);
            add(&mut st.net_hist, speed.0 + speed.1);
            if let Some(g) = &gpu {
                add(&mut st.gpu_hist, g.usage);
                add(&mut st.temp_hist, g.temp);
            }
            st.gpu = gpu;
            s.inputs.cpu = cpu / 100.0;
            s.in_game = full;
            let temp = s.inputs.gpu_temp;
            let rules: Vec<_> = s.cfg.alerts.iter().filter(|a| a.on).map(|a| (a.when, a.limit)).collect();
            for (when, limit) in rules {
                let (value, text) = match when {
                    When::Processeur => (cpu, format!("Processeur à {cpu:.0} %")),
                    When::Memoire => (ram, format!("Mémoire à {ram:.0} %")),
                    When::CarteGraphique => (temp.unwrap_or(0.0), format!("Carte graphique à {:.0} °C", temp.unwrap_or(0.0))),
                    _ => continue,
                };
                if watch.step(when, value, limit) {
                    s.note(format!("Alerte : {text}"));
                    alerts::fire(&mut s, when, text, None);
                }
            }
        }
        tick += 1;
        for _ in 0..10 {
            if shared.flags.quit.load(Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

pub fn find_profile(cfg: &Config, exe: &str) -> Option<usize> {
    let norm = |s: &str| s.trim().to_lowercase().trim_end_matches(".exe").to_string();
    let exe = norm(exe);
    cfg.profiles.iter().position(|p| p.apps.iter().any(|a| !a.trim().is_empty() && norm(a) == exe))
}

fn screen_loop(shared: Shared) {
    let mut img = vec![];
    while !shared.flags.quit.load(Relaxed) {
        if shared.flags.screen.load(Relaxed) {
            let ok = platform::capture_screen(&mut img);
            let mut s = shared.lock();
            if ok {
                // Lissage : évite les sautes brusques d'une image à l'autre.
                if s.inputs.screen.len() == img.len() {
                    s.inputs.screen.iter_mut().zip(&img).for_each(|(a, b)| *a = a.mix(*b, 0.45));
                } else {
                    s.inputs.screen.clone_from(&img);
                }
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(66));
        } else {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Analyse de fréquences : 16 bandes logarithmiques de 40 Hz à 14 kHz.
pub struct Spectrum {
    ring: Vec<f32>,
    peak: f32,
    out: [f32; 16],
}

const FFT: usize = 2048;

impl Default for Spectrum {
    fn default() -> Self {
        Self { ring: vec![0.0; FFT], peak: 0.0, out: [0.0; 16] }
    }
}

impl Spectrum {
    pub fn feed(&mut self, samples: &[f32], rate: f32) -> [f32; 16] {
        self.ring.extend(samples.iter().map(|s| if s.is_finite() { *s } else { 0.0 }));
        if samples.is_empty() {
            self.ring.extend([0.0; 720]);
        }
        let cut = self.ring.len() - FFT;
        self.ring.drain(..cut);
        let mut re: Vec<f32> = self.ring.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())).collect();
        let mut im = vec![0.0; FFT];
        fft(&mut re, &mut im);
        let mut v = [0.0f32; 16];
        for (b, out) in v.iter_mut().enumerate() {
            let hz = |k: f32| 40.0 * 350f32.powf(k / 16.0);
            let bin = |f: f32| (f * FFT as f32 / rate.max(8000.0)) as usize;
            let lo = bin(hz(b as f32)).clamp(1, FFT / 2 - 2);
            let hi = bin(hz(b as f32 + 1.0)).clamp(lo + 1, FFT / 2 - 1);
            let m = (lo..hi).map(|i| re[i].hypot(im[i])).fold(0.0, f32::max);
            // Les aigus portent moins d'énergie : on les remonte.
            *out = m * (1.0 + b as f32 * 0.22);
        }
        let top = v.iter().copied().fold(0.0, f32::max);
        self.peak = (self.peak * 0.995).max(top).max(0.8);
        for (o, x) in self.out.iter_mut().zip(v) {
            let x = (x / self.peak).powf(0.6);
            *o = if x > *o { x * 0.75 + *o * 0.25 } else { *o * 0.85 + x * 0.15 };
        }
        self.out
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -std::f32::consts::TAU / len as f32;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (a * k as f32).sin_cos();
                let (p, q) = (i + k, i + k + len / 2);
                let (x, y) = (re[q] * c - im[q] * s, re[q] * s + im[q] * c);
                (re[q], im[q]) = (re[p] - x, im[p] - y);
                re[p] += x;
                im[p] += y;
            }
        }
        len <<= 1;
    }
}

/// Sépare le son en graves, médiums et aigus, avec un gain automatique.
pub struct Bands {
    low: f32,
    mid: f32,
    peak: [f32; 3],
    out: [f32; 3],
}

impl Default for Bands {
    fn default() -> Self {
        Self { low: 0.0, mid: 0.0, peak: [0.02; 3], out: [0.0; 3] }
    }
}

impl Bands {
    pub fn feed(&mut self, samples: &[f32], rate: f32) -> [f32; 3] {
        let k = |f: f32| 1.0 - (-std::f32::consts::TAU * f / rate.max(8000.0)).exp();
        let (kl, km) = (k(180.0), k(2200.0));
        let mut e = [0.0f32; 3];
        for &s in samples {
            let s = if s.is_finite() { s } else { 0.0 };
            self.low += (s - self.low) * kl;
            self.mid += (s - self.mid) * km;
            for (a, v) in e.iter_mut().zip([self.low, self.mid - self.low, s - self.mid]) {
                *a += v * v;
            }
        }
        for i in 0..3 {
            let rms = (e[i] / samples.len().max(1) as f32).sqrt();
            self.peak[i] = (self.peak[i] * 0.997).max(rms).max(0.004);
            let v = (rms / self.peak[i]).clamp(0.0, 1.0);
            // Monte vite, redescend doucement.
            self.out[i] = if v > self.out[i] { v * 0.7 + self.out[i] * 0.3 } else { self.out[i] * 0.88 + v * 0.12 };
        }
        self.out
    }
}

fn audio_loop(shared: Shared) {
    let run = {
        let f = shared.flags.clone();
        move || f.audio.load(Relaxed) && !f.quit.load(Relaxed)
    };
    while !shared.flags.quit.load(Relaxed) {
        if run() {
            let mut b = Bands::default();
            let mut sp = Spectrum::default();
            let r = platform::listen(false, &run, &mut |s, rate| {
                let v = b.feed(s, rate);
                let f = sp.feed(s, rate);
                let mut st = shared.lock();
                (st.inputs.bands, st.inputs.spectrum) = (v, f);
            });
            let mut s = shared.lock();
            s.inputs.bands = [0.0; 3];
            s.inputs.spectrum = [0.0; 16];
            s.audio_error = r.err();
            let wait = s.audio_error.is_some();
            drop(s);
            for _ in 0..if wait { 20 } else { 1 } {
                if shared.flags.quit.load(Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        } else {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(10), "délai dépassé : {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn moteur_complet_en_demo() {
        std::env::set_var("XDG_CONFIG_HOME", std::env::temp_dir().join("openperiph-test"));
        let mut cfg = Config::default();
        // Sur un serveur, personne ne touche au clavier : les lumières s'éteindraient pour absence.
        cfg.settings.idle_minutes = 0;
        let shared = Shared::new(cfg);
        shared.lock().demo = true;
        let mut e = Engine::start(shared.clone());
        wait("détection", || shared.lock().devices.len() == 5);
        wait("images", || shared.lock().devices.iter().all(|d| d.frame.len() == d.desc.leds.len() && d.frame.iter().any(|c| *c != Rgb::BLACK)));

        // DPI relus dans la souris simulée
        {
            let mut s = shared.lock();
            let d = s.cfg.profiles[0].device("046d:c08b");
            (d.dpi, d.rate) = (Some(3200), Some(500));
            s.touch();
        }
        let mouse = |f: &dyn Fn(&DeviceDesc) -> bool| shared.lock().devices.iter().any(|d| d.desc.key == "046d:c08b" && f(&d.desc));
        wait("DPI", || mouse(&|d| d.dpi.as_ref().unwrap().current == 3200 && d.rate == 500));
        shared.lock().cfg.settings.host_mode = true;
        wait("mode logiciel", || mouse(&|d| d.host_mode == Some(true)));

        // Une touche peinte garde sa couleur par-dessus l'effet
        {
            let mut s = shared.lock();
            s.cfg.profiles[0].device("1038:161c").painted.push(crate::config::Painted { led: 0, color: Rgb::new(1, 250, 3) });
        }
        wait("touche peinte", || shared.lock().devices.iter().any(|d| d.desc.key == "1038:161c" && d.frame[0] == Rgb::new(1, 250, 3)));

        // Écran, mémoire de la souris et copie de sécurité
        wait("écran", || shared.lock().oled_frame.is_some_and(|b| b.iter().any(|x| *x != 0)));
        let _ = std::fs::remove_dir_all(backups());
        shared.lock().jobs.push(("046d:c08b".into(), Job::ReadOnboard));
        let onboard = || shared.lock().devices.iter().find(|d| d.desc.key == "046d:c08b").and_then(|d| d.onboard.clone());
        wait("lecture", || matches!(onboard(), Some(Ok(_))));
        let mut p = onboard().unwrap().unwrap();
        let first = p.raw.clone();
        p.buttons[7] = crate::device::Action::Media(0xCD);
        shared.lock().jobs.push(("046d:c08b".into(), Job::WriteOnboard(Box::new(p.clone()))));
        wait("écriture", || matches!(onboard(), Some(Ok(q)) if q.buttons == p.buttons && q.raw != first));
        let copies = list_backups("046d:c08b");
        assert_eq!(copies.len(), 1);
        assert_eq!(std::fs::read(&copies[0]).unwrap()[2..], first);

        // Raccourcis
        act(&shared, HotAction::ProfilSuivant);
        assert_eq!(shared.lock().current(), 1);
        act(&shared, HotAction::MoinsLumineux);
        assert!((shared.lock().cfg.profiles[1].brightness - 0.4).abs() < 0.06);

        // Extinction en douceur
        shared.lock().lights_on = false;
        wait("extinction", || shared.lock().devices.iter().all(|d| d.frame.iter().all(|c| *c == Rgb::BLACK)));
        wait("enregistrement", || Config::load().0.profiles[0].devices.contains_key("046d:c08b"));
        e.stop();
    }

    /// Faux appareil : compte les images, et peut les refuser.
    struct Compteur(DeviceDesc, Arc<Mutex<(u32, u32)>>, bool);
    impl Device for Compteur {
        fn desc(&self) -> &DeviceDesc {
            &self.0
        }
        fn write_leds(&mut self, _c: &[Rgb]) -> crate::device::Res<()> {
            self.1.lock().unwrap().0 += 1;
            if self.2 { Err(crate::device::DeviceError::Timeout) } else { Ok(()) }
        }
        fn refresh(&mut self) {
            self.1.lock().unwrap().1 += 1;
        }
    }

    #[test]
    fn un_essai_insiste_et_dit_les_refus() {
        let desc = || drivers::demo().remove(0).desc().clone();
        for refuse in [false, true] {
            let shared = Shared::new(Config::default());
            shared.lock().trial = Some(crate::state::Trial { until: Some(Instant::now() + TRIAL), ..Default::default() });
            let n = Arc::new(Mutex::new((0, 0)));
            let w = Worker::start(Box::new(Compteur(desc(), n.clone(), refuse)), shared.clone());
            w.update(|w| (w.frame, w.hold) = (vec![Rgb::new(255, 0, 0); 3], true));
            std::thread::sleep(Duration::from_millis(1500));
            w.update(|w| w.hold = false);
            std::thread::sleep(Duration::from_millis(200));
            let (writes, refreshed) = *n.lock().unwrap();
            // L'image ne change jamais : sans insister, elle ne partirait qu'une fois.
            assert!((6..=17).contains(&writes) && refreshed >= 5, "{writes} {refreshed}");
            let t = shared.lock().trial.clone().unwrap();
            assert_eq!((t.sent > 5, t.refused > 5, t.error.is_some()), (!refuse, refuse, refuse));
        }
    }

    /// Le bouton de DPI d'une souris change le profil, et rien d'autre ne le renvoie en arrière.
    #[test]
    fn suit_le_bouton_de_dpi() {
        struct Souris(DeviceDesc, Vec<Heard>);
        impl Device for Souris {
            fn desc(&self) -> &DeviceDesc {
                &self.0
            }
            fn write_leds(&mut self, _: &[Rgb]) -> crate::device::Res<()> {
                Ok(())
            }
            fn poll(&mut self) -> Vec<Heard> {
                std::mem::take(&mut self.1)
            }
        }
        let shared = Shared::new(Config::default());
        *shared.lock() = bureau();
        let desc = shared.lock().devices.iter().find(|d| d.desc.key == SOURIS).unwrap().desc.clone();
        let want: (Mutex<Want>, Condvar) = Default::default();
        let (mut dpi, mut sent) = (None, vec![Rgb::WHITE]);
        let mut go = |h: Vec<Heard>| {
            hear(&mut Souris(desc.clone(), h), &want, &shared, &mut dpi, &mut sent);
            let cfg = shared.lock().cfg.profiles[0].device(SOURIS).dpi;
            (dpi, cfg, sent.len())
        };
        // La souris change toute seule : OpenPeriph ne s'en mêle pas.
        assert_eq!(go(vec![Heard::Button(7), Heard::Dpi { now: 3200, ours: false }]), (None, None, 1));
        // Un de nos paliers : réglage, profil et fil de l'appareil disent la même chose.
        assert_eq!(go(vec![Heard::Dpi { now: 2400, ours: true }]), (Some(2400), Some(2400), 1));
        assert_eq!(want.0.lock().unwrap().dpi, Some(2400));
        assert_eq!(go(vec![Heard::Dpi { now: 800, ours: false }]), (Some(800), Some(800), 1));
        // Profil interne rechargé : tout est à renvoyer.
        assert_eq!(go(vec![Heard::Reload]), (None, Some(800), 0));
    }

    /// Un bureau de démonstration, sans moteur : seulement les images calculées.
    fn bureau() -> State {
        let mut cfg = Config::default();
        cfg.settings.night = false;
        let shared = Shared::new(cfg);
        let mut s = shared.lock();
        s.devices = drivers::demo()
            .iter()
            .map(|d| DevView { desc: d.desc().clone(), frame: vec![], error: None, onboard: None, busy: false, write_ms: 0.0, health: None, trace: None, dark: false })
            .collect();
        std::mem::replace(&mut *s, State::new(Config::default()))
    }

    const CASQUE: &str = "1038:12aa";
    const SOURIS: &str = "046d:c08b";

    fn look(s: &State, key: &str) -> Vec<Rgb> {
        s.devices.iter().find(|d| d.desc.key == key).unwrap().frame.clone()
    }

    #[test]
    fn un_appareil_regle_a_part_reste_a_l_heure() {
        let mut s = bureau();
        let mut r = Renderer::default();
        let cycle = |speed: f32| Lighting { effect: Effect::Cycle, colors: vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)], speed, ..Default::default() };
        s.cfg.profiles[0].lighting = cycle(0.5);
        let mut go = |s: &mut State, n: u32| (0..n).for_each(|_| { r.render(s, 0.033); });
        go(&mut s, 97);
        // Le casque passe à ses propres couleurs bien après le démarrage, avec le même effet.
        let d = s.cfg.profiles[0].device(CASQUE);
        (d.follow, d.lighting) = (crate::config::Follow::Own, cycle(0.5));
        go(&mut s, 41);
        assert_eq!(look(&s, CASQUE)[0], look(&s, SOURIS)[0]);
        // Vitesse changée puis remise : l'écart ne reste pas.
        s.cfg.profiles[0].device(CASQUE).lighting.speed = 0.9;
        go(&mut s, 10);
        s.cfg.profiles[0].device(CASQUE).lighting.speed = 0.5;
        go(&mut s, 10);
        assert_ne!(look(&s, CASQUE)[0], look(&s, SOURIS)[0]);
        go(&mut s, 15);
        std::thread::sleep(Duration::from_secs_f32(FADE + 0.05));
        go(&mut s, 1);
        assert_eq!(look(&s, CASQUE)[0], look(&s, SOURIS)[0]);
    }

    #[test]
    fn un_casque_lent_recoit_la_couleur_a_venir() {
        let mut s = bureau();
        let mut r = Renderer::default();
        s.cfg.profiles[0].lighting = Lighting { effect: Effect::Cycle, colors: vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)], speed: 1.0, ..Default::default() };
        s.devices.iter_mut().find(|d| d.desc.key == CASQUE).unwrap().write_ms = 100.0;
        (0..60).for_each(|_| { r.render(&mut s, 0.02); });
        let now = look(&s, CASQUE)[0];
        // Cinq images plus tard, soit 100 ms, la souris arrive à la même couleur.
        (0..5).for_each(|_| { r.render(&mut s, 0.02); });
        let m = look(&s, SOURIS)[0];
        assert!(now.r.abs_diff(m.r) <= 1 && now.b.abs_diff(m.b) <= 1 && now != look(&s, CASQUE)[0], "{now:?} {m:?}");
    }

    #[test]
    fn meme_couleur_des_deux_cotes() {
        let mut s = bureau();
        let mut r = Renderer::default();
        r.render(&mut s, 1.0);
        r.render(&mut s, 1.0);
        let f = look(&s, CASQUE);
        assert_eq!(f[0], f[1]);
        s.cfg.profiles[0].device(CASQUE).pair = false;
        r.render(&mut s, 0.03);
        let f = look(&s, CASQUE);
        assert_ne!(f[0], f[1], "l'arc-en-ciel traverse le bureau");
    }

    #[test]
    fn une_couleur_arretee_est_controlee_puis_laissee_tranquille() {
        let ms = |h, same| resend(h, false, false, same).as_millis();
        assert_eq!([ms(true, 0), ms(true, 2), ms(true, 3), ms(false, 0)], [200, 200, 10_000, 3000]);
        // Un vrai fil d'appareil : l'image fixe part, puis trois contrôles, puis plus rien.
        let desc = drivers::demo().iter().find(|d| d.desc().key == CASQUE).unwrap().desc().clone();
        let n = Arc::new(Mutex::new((0, 0)));
        let w = Worker::start(Box::new(Compteur(desc, n.clone(), false)), Shared::new(Config::default()));
        w.update(|w| w.frame = vec![Rgb::new(255, 0, 0); 2]);
        std::thread::sleep(Duration::from_millis(2000));
        assert_eq!(*n.lock().unwrap(), (4, 3));
    }

    #[test]
    fn le_pc_s_endort_dans_le_noir() {
        let mut cfg = Config::default();
        cfg.settings.idle_minutes = 0;
        let shared = Shared::new(cfg);
        shared.lock().demo = true;
        let mut e = Engine::start(shared.clone());
        wait("détection", || shared.lock().devices.len() == 5);
        let lit = || shared.lock().devices.iter().all(|d| d.frame.iter().any(|c| *c != Rgb::BLACK) && !d.dark);
        wait("allumé", lit);
        let t = Instant::now();
        on_power(&shared, Power::Sleep);
        assert!(shared.lock().all_dark(), "tout est noir avant que Windows s'endorme");
        assert!(t.elapsed() < Duration::from_millis(1900), "{:?}", t.elapsed());
        on_power(&shared, Power::Wake);
        wait("réveil", lit);
        // Le verrouillage respecte le réglage.
        shared.lock().cfg.settings.dark_lock = false;
        on_power(&shared, Power::Lock);
        assert!(!shared.lock().gone());
        shared.lock().cfg.settings.dark_lock = true;
        wait("verrouillé", || shared.lock().all_dark());
        on_power(&shared, Power::Unlock);
        wait("déverrouillé", lit);
        e.stop();
    }

    #[test]
    fn le_reglage_du_casque_montre_chaque_facon() {
        let mut s = bureau();
        let mut r = Renderer::default();
        r.render(&mut s, 0.1);
        s.lights_on = false;
        let mut t = crate::state::Tuning::new(CASQUE);
        assert_eq!((t.ways(), t.tune()), (3, Tune::default()));
        t.way = 2;
        assert_eq!(t.tune().off, crate::device::Off::Lueur);
        s.tuning = Some(t.clone());
        (0..30).for_each(|_| { r.render(&mut s, 0.05); });
        assert_eq!(look(&s, CASQUE)[0], t.color(), "visible même lumières éteintes");
        assert_eq!(look(&s, SOURIS)[0], Rgb::BLACK, "les autres n'y participent pas");
        (t.sync, t.way) = (true, 3);
        assert_eq!((t.tune().split, t.tune().gap), (true, 8));
        s.tuning = Some(t.clone());
        r.render(&mut s, 0.05);
        assert_eq!((look(&s, CASQUE)[0], look(&s, SOURIS)[0]), (t.color(), t.color()));
    }

    #[test]
    fn l_essai_montre_trois_couleurs() {
        let at = |s: f32| crate::state::Trial { until: Some(Instant::now() + TRIAL - Duration::from_secs_f32(s)), ..Default::default() }.step();
        assert_eq!([at(0.2), at(1.8), at(2.2), at(3.8), at(4.2), at(5.9), at(5.99)], [0, 0, 1, 1, 2, 2, 2]);
    }

    #[test]
    fn une_vague_traverse_le_bureau_puis_disparait() {
        assert!(Ripple::force(0.0, 0.0, 0.0) > 0.9, "elle part du clic");
        assert!(Ripple::force(0.0, 0.4, 0.0) < 0.01, "loin, rien encore");
        assert!(Ripple::force(0.45, 0.4, 0.0) > 0.5, "elle y arrive plus tard");
        assert!(Ripple::force(0.45, 0.0, 0.0) < 0.01, "et a quitté le centre");
        assert_eq!(Ripple::force(Ripple::LIFE, 0.5, 0.5), 0.0);
    }

    #[test]
    fn profil_selon_le_jeu() {
        let mut c = Config::default();
        c.profiles[2].apps = vec!["".into(), " CS2.exe ".into()];
        assert_eq!(find_profile(&c, "cs2.exe"), Some(2));
        assert_eq!(find_profile(&c, "notepad.exe"), None);
        assert_eq!(find_profile(&c, ""), None);
    }

    #[test]
    fn spectre_trouve_la_bonne_bande() {
        let band = |f: f32| {
            let mut s = Spectrum::default();
            let w: Vec<f32> = (0..4096).map(|i| (i as f32 / 48000.0 * f * std::f32::consts::TAU).sin() * 0.5).collect();
            let v = s.feed(&w, 48000.0);
            (0..16).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap()
        };
        let (a, b, c) = (band(80.0), band(1000.0), band(9000.0));
        assert!(a < 4 && (7..11).contains(&b) && c > 12, "{a} {b} {c}");
        assert!(Spectrum::default().feed(&[], 0.0).iter().all(|v| v.is_finite()));
    }

    #[test]
    fn bandes_audio() {
        let sine = |f: f32| (0..4800).map(|i| (i as f32 / 48000.0 * f * std::f32::consts::TAU).sin() * 0.5).collect::<Vec<_>>();
        let mut b = Bands::default();
        let mut raw = |f: f32| {
            b = Bands::default();
            b.feed(&sine(f), 48000.0);
            b.peak
        };
        let (l, h) = (raw(60.0), raw(9000.0));
        assert!(l[0] > l[2] && h[2] > h[0], "{l:?} {h:?}");
        assert!(Bands::default().feed(&[], 48000.0).iter().all(|v| v.is_finite()));
        assert!(Bands::default().feed(&[f32::NAN], 0.0).iter().all(|v| v.is_finite()));
    }
}
