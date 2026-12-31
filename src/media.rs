//! Webcam et volumes, gérés par un fil séparé pour ne jamais figer l'interface.

use crate::config::{CamValue, Config};
use crate::platform::{self, Camera, Endpoint, Media, Picture, Session};
use crate::state::Shared;
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum Cmd {
    ScanCameras,
    Cam { cam: usize, control: &'static str, value: i32, auto: bool },
    Volume(String, f32),
    Mute(String, bool),
    /// Suivre les volumes en direct (page Audio ouverte).
    WatchAudio(bool),
    Default(String),
    Session(String, f32, bool),
    /// Sortie d'une application : son nom, et le nom de la sortie (vide : celle du PC).
    AppOutput(String, String),
    ToggleMic,
    NextOutput,
    /// Sortie par défaut, d'après son nom.
    Output(String),
    /// Volume de la sortie par défaut.
    Master(f32),
    /// Couper ou réactiver le micro par défaut.
    Mic(bool),
}

static TX: std::sync::OnceLock<Mutex<Sender<Cmd>>> = std::sync::OnceLock::new();

/// Commande envoyée d'ailleurs que l'interface (raccourcis clavier).
pub fn post(c: Cmd) {
    if let Some(t) = TX.get() {
        let _ = t.lock().unwrap().send(c);
    }
}

/// Envoie une application sur la sortie qui porte ce nom.
fn send_app(m: &mut Media, app: &str, name: &str) -> Result<(), String> {
    let id = match name {
        "" => String::new(),
        n => m.endpoints().into_iter().find(|e| !e.input && e.name == n).map(|e| e.id).ok_or(format!("sortie « {n} » introuvable"))?,
    };
    match m.sessions().into_iter().find(|s| s.name.eq_ignore_ascii_case(app)) {
        Some(s) => m.set_app_output(&s.pids, &id).map_err(|e| format!("{app} n'a pas changé de sortie : {e}")),
        None => Ok(()),
    }
}

/// Remet chaque application sur sa sortie, si cette sortie est branchée.
fn place_apps(m: &mut Media, wanted: &BTreeMap<String, String>) {
    let ends = m.endpoints();
    for s in m.sessions() {
        let Some(e) = wanted.get(&s.name.to_lowercase()).and_then(|n| ends.iter().find(|e| !e.input && e.name == *n)) else { continue };
        if s.out.as_deref() != Some(e.id.as_str()) {
            let _ = m.set_app_output(&s.pids, &e.id);
        }
    }
}

#[derive(Default)]
pub struct View {
    pub cameras: Vec<Camera>,
    pub scanned: bool,
    pub endpoints: Vec<Endpoint>,
    pub sessions: Vec<Session>,
    pub picture: Option<Picture>,
    pub picture_rev: u64,
    /// Webcam dont on montre l'image.
    pub filming: String,
    pub mic_level: f32,
    /// Son spatial actif sur la sortie par défaut.
    pub spatial: Option<bool>,
    /// Position en cours du test 3D.
    pub tour: Option<usize>,
    pub error: Option<String>,
}

pub struct MediaHandle {
    tx: Sender<Cmd>,
    pub view: Arc<Mutex<View>>,
    pub preview: Arc<AtomicBool>,
    /// Numéro du dernier aperçu demandé, et verrou de celui qui tourne : jamais deux à la fois.
    turn: Arc<AtomicU32>,
    filming: Arc<Mutex<()>>,
    pub mic_test: Arc<AtomicBool>,
    pub tour: Arc<AtomicBool>,
}

impl MediaHandle {
    pub fn start(cfg: &Config, shared: Shared) -> Self {
        let (tx, rx) = channel();
        let _ = TX.set(Mutex::new(tx.clone()));
        let view: Arc<Mutex<View>> = Default::default();
        let v = view.clone();
        let restore = if cfg.settings.restore_cameras { cfg.cameras.clone() } else { BTreeMap::new() };
        let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
            let mut m = Media::new();
            let mut cams = m.cameras();
            for (i, c) in cams.iter_mut().enumerate() {
                let Some(saved) = restore.get(&c.name) else { continue };
                for k in &mut c.controls {
                    if let Some(s) = saved.get(k.name) {
                        if !k.choices.is_empty() && !(k.min..=k.max).contains(&s.value) {
                            continue;
                        }
                        let val = s.value.clamp(k.min, k.max);
                        if m.set_camera(i, k.name, val, s.auto).is_ok() {
                            (k.value, k.auto) = (val, s.auto);
                        }
                    }
                }
            }
            {
                let mut g = v.lock().unwrap();
                g.cameras = cams;
                g.scanned = true;
            }
            let mut watch = false;
            let mut spatial_at: Option<std::time::Instant> = None;
            let mut placed: Option<std::time::Instant> = None;
            loop {
                let first = match rx.recv_timeout(Duration::from_millis(if watch { 150 } else { 700 })) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                // Un curseur qu'on glisse envoie beaucoup de valeurs : seule la dernière compte.
                let mut queue: Vec<Cmd> = first.into_iter().chain(rx.try_iter()).collect();
                let same = |a: &Cmd, b: &Cmd| match (a, b) {
                    (Cmd::Cam { cam, control, .. }, Cmd::Cam { cam: c2, control: k2, .. }) => cam == c2 && control == k2,
                    (Cmd::Volume(a, _), Cmd::Volume(b, _)) => a == b,
                    (Cmd::Session(a, ..), Cmd::Session(b, ..)) => a == b,
                    _ => false,
                };
                let mut i = 0;
                while i < queue.len() {
                    if queue[i + 1..].iter().any(|n| same(&queue[i], n)) {
                        queue.remove(i);
                    } else {
                        i += 1;
                    }
                }
                let mut result = Ok(());
                for c in queue {
                    let r = match c {
                        Cmd::ScanCameras => {
                            let cams = m.cameras();
                            v.lock().unwrap().cameras = cams;
                            Ok(())
                        }
                        Cmd::Cam { cam, control, value, auto } => m.set_camera(cam, control, value, auto).map_err(|e| format!("{control} : {e}")),
                        Cmd::Volume(id, x) => m.set_volume(&id, x),
                        Cmd::Mute(id, x) => m.set_mute(&id, x),
                        Cmd::Default(id) => m.set_default(&id),
                        Cmd::Session(id, v, mute) => m.set_session(&id, v, mute),
                        Cmd::AppOutput(app, name) => send_app(&mut m, &app, &name),
                        Cmd::ToggleMic => match m.endpoints().into_iter().find(|e| e.input && e.default) {
                            Some(e) => m.set_mute(&e.id, !e.muted),
                            None => Err("aucun micro".into()),
                        },
                        Cmd::Mic(off) => match m.endpoints().into_iter().find(|e| e.input && e.default) {
                            Some(e) => m.set_mute(&e.id, off),
                            None => Err("aucun micro".into()),
                        },
                        Cmd::Master(x) => match m.endpoints().into_iter().find(|e| !e.input && e.default) {
                            Some(e) => m.set_volume(&e.id, x.clamp(0.0, 1.0)),
                            None => Err("aucune sortie audio".into()),
                        },
                        Cmd::Output(name) => match m.endpoints().into_iter().find(|e| !e.input && e.name == name) {
                            Some(e) if e.default => Ok(()),
                            Some(e) => m.set_default(&e.id),
                            None => Err(format!("sortie « {name} » introuvable")),
                        },
                        Cmd::NextOutput => {
                            let mut o: Vec<_> = m.endpoints().into_iter().filter(|e| !e.input).collect();
                            o.sort_by(|a, b| a.id.cmp(&b.id));
                            match o.iter().position(|e| e.default) {
                                Some(i) if o.len() > 1 => m.set_default(&o[(i + 1) % o.len()].id),
                                _ => Ok(()),
                            }
                        }
                        Cmd::WatchAudio(w) => {
                            watch = w;
                            Ok(())
                        }
                    };
                    if r.is_err() {
                        result = r;
                    }
                }
                // Un programme qui s'ouvre, ou qui vient de se mettre à jour, retrouve sa sortie.
                let wanted = shared.lock().cfg.app_outputs.clone();
                if !wanted.is_empty() && placed.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                    placed = Some(std::time::Instant::now());
                    place_apps(&mut m, &wanted);
                }
                let lamp = shared.lock().cfg.settings.show_mic;
                let ends = (watch || lamp).then(|| m.endpoints());
                if let Some(e) = &ends {
                    shared.lock().mic_muted = e.iter().any(|e| e.input && e.default && e.muted);
                }
                let apps = watch.then(|| m.sessions());
                if watch && spatial_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                    spatial_at = Some(std::time::Instant::now());
                    let id = ends.as_ref().and_then(|e| e.iter().find(|e| !e.input && e.default)).map(|e| e.id.clone());
                    let on = id.and_then(|i| platform::spatial_active(&i));
                    v.lock().unwrap().spatial = on;
                }
                let mut g = v.lock().unwrap();
                g.error = result.err();
                if let Some(e) = ends {
                    g.endpoints = e;
                }
                if let Some(a) = apps {
                    g.sessions = a;
                }
            }
        });
        Self { tx, view, preview: Default::default(), turn: Default::default(), filming: Default::default(), mic_test: Default::default(), tour: Default::default() }
    }

    /// Allume l'aperçu de la webcam dans son propre fil.
    pub fn start_preview(&self, name: String) {
        let mine = self.turn.fetch_add(1, Relaxed) + 1;
        self.preview.store(true, Relaxed);
        let (on, view, turn, one) = (self.preview.clone(), self.view.clone(), self.turn.clone(), self.filming.clone());
        std::thread::spawn(move || {
            // L'aperçu d'avant finit de libérer sa webcam.
            let _one = one.lock().unwrap_or_else(|e| e.into_inner());
            let r = platform::camera_preview(&name, &|| on.load(Relaxed) && turn.load(Relaxed) == mine, &mut |p| {
                let mut g = view.lock().unwrap();
                g.picture = Some(p);
                g.picture_rev += 1;
            });
            if turn.load(Relaxed) != mine {
                return;
            }
            on.store(false, Relaxed);
            let mut g = view.lock().unwrap();
            g.picture = None;
            g.error = r.err().map(|e| format!("Aperçu : {e}"));
        });
    }

    /// Fait tourner un bruit autour de la tête, dans la sortie `id`.
    pub fn start_tour(&self, id: String) {
        if self.tour.swap(true, Relaxed) {
            return;
        }
        let (on, view) = (self.tour.clone(), self.view.clone());
        std::thread::spawn(move || {
            let run = on.clone();
            let r = platform::surround_test(&id, &move || run.load(Relaxed), &mut |i| view.lock().unwrap().tour = Some(i));
            on.store(false, Relaxed);
            let mut g = view.lock().unwrap();
            g.tour = None;
            if let Err(e) = r {
                g.error = Some(format!("Test du son : {e}"));
            }
        });
    }

    /// Mesure le niveau du micro tant que le test est actif.
    pub fn start_mic_test(&self) {
        if self.mic_test.swap(true, Relaxed) {
            return;
        }
        let (on, view) = (self.mic_test.clone(), self.view.clone());
        std::thread::spawn(move || {
            let run = on.clone();
            let r = platform::listen(true, &move || run.load(Relaxed), &mut |s, _| {
                let p = s.iter().fold(0.0f32, |a, x| a.max(x.abs()));
                let mut g = view.lock().unwrap();
                g.mic_level = p.max(g.mic_level * 0.9);
            });
            on.store(false, Relaxed);
            let mut g = view.lock().unwrap();
            g.mic_level = 0.0;
            g.error = r.err().map(|e| format!("Micro : {e}"));
        });
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

/// Garde un réglage de webcam pour le réappliquer au prochain démarrage.
pub fn remember(cfg: &mut Config, cam: &str, control: &str, value: i32, auto: bool) {
    cfg.cameras.entry(cam.into()).or_default().insert(control.into(), CamValue { value, auto });
}
