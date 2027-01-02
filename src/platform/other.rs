use super::*;
use crate::color::Rgb;
use std::path::Path;

pub fn clock() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}
pub fn now() -> Now {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Now { weekday: ((s / 86400 + 4) % 7) as u32, day: 28, month: 12, hour: (s / 3600 % 24) as u32, minute: (s / 60 % 60) as u32 }
}
pub fn uptime() -> u64 {
    std::fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split('.').next()?.parse().ok()).unwrap_or(0)
}
pub fn net_totals() -> (u64, u64) {
    let t = std::fs::read_to_string("/proc/net/dev").unwrap_or_default();
    t.lines().filter_map(|l| l.split_once(':')).filter(|(n, _)| n.trim() != "lo").fold((0, 0), |a, (_, v)| {
        let f: Vec<u64> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        (a.0 + f.first().unwrap_or(&0), a.1 + f.get(8).unwrap_or(&0))
    })
}
pub fn disks() -> Vec<Disk> {
    vec![
        Disk { name: "C:".into(), used: 312 << 30, total: 931 << 30 },
        Disk { name: "D:".into(), used: 1700 << 30, total: 1863 << 30 },
    ]
}
pub fn caps_lock() -> bool {
    false
}
pub fn keys_down(_out: &mut Vec<u8>) {}
pub fn now_playing() -> Option<crate::oled::NowPlaying> {
    None
}
pub fn cover() -> Option<Vec<u8>> {
    None
}
pub fn wallpaper() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENPERIPH_FOND").map(Into::into)
}
pub fn lock_pc() {}
pub fn winget(_args: &[&str]) -> Result<(u32, String), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn startup() -> Vec<crate::logiciels::Startup> {
    vec![]
}
pub fn set_startup(_p: crate::logiciels::Place, _name: &str, _on: bool) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
/// Souris simulée à 1000 Hz.
pub fn mouse_packets(run: &dyn Fn() -> bool, hit: &mut dyn FnMut(u32)) -> Result<(), String> {
    while run() {
        std::thread::sleep(std::time::Duration::from_millis(100));
        hit(99);
    }
    Ok(())
}
pub fn hotkeys(_run: &dyn Fn() -> bool, _list: &dyn Fn() -> Vec<(u32, u32)>, _hit: &dyn Fn(usize), _refused: &dyn Fn(Vec<usize>)) {}
pub fn camera_preview(_name: &str, run: &dyn Fn() -> bool, show: &mut dyn FnMut(Picture)) -> Result<(), String> {
    let mut k = 0usize;
    while run() {
        let (w, h) = (320, 180);
        let rgb = (0..w * h).flat_map(|i| [((i % w + k) % 256) as u8, (i / w) as u8, 120]).collect();
        show(Picture { width: w, height: h, rgb });
        k += 4;
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    Ok(())
}
pub fn idle_seconds() -> f32 {
    0.0
}
pub fn cpu_times() -> Vec<(u64, u64)> {
    let t = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    t.lines()
        .filter(|l| l.starts_with("cpu") && !l.starts_with("cpu "))
        .map(|l| {
            let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            (v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0), v.iter().sum())
        })
        .collect()
}
pub fn cpu_name() -> String {
    let t = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    t.lines().find_map(|l| l.strip_prefix("model name")).map(|l| l.trim_start_matches([' ', '\t', ':']).to_string()).unwrap_or_default()
}
fn kb(path: &str, key: &str) -> u64 {
    let t = std::fs::read_to_string(path).unwrap_or_default();
    t.lines().find_map(|l| l.strip_prefix(key)).and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}
pub fn memory() -> (u64, u64) {
    let total = kb("/proc/meminfo", "MemTotal:");
    (total - kb("/proc/meminfo", "MemAvailable:"), total)
}
pub fn own_memory() -> u64 {
    kb("/proc/self/status", "VmRSS:")
}
pub fn processes() -> Vec<String> {
    vec![]
}
pub fn process_list() -> Vec<super::Proc> {
    vec![]
}
pub fn kill(_pid: u32, _exe: &str) -> super::Kill {
    super::Kill::Gone
}
pub fn stop_service(_pid: u32) {}
pub fn run_as_admin(_args: &str) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn foreground_exe() -> Option<String> {
    None
}
pub fn hid_signature() -> u64 {
    0
}
pub fn set_autostart(_on: bool) -> Result<(), String> {
    Ok(())
}
pub fn autostart_enabled() -> Option<bool> {
    None
}
pub fn allow_in_game(_ok: bool) {}
pub fn adopt_autostart() {}
pub fn note_version(_v: &str) {}
pub fn single_instance(_wait: bool) -> bool {
    true
}
pub fn open_path(p: &Path) {
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}
pub fn fatal(msg: &str) {
    eprintln!("{msg}");
}
pub fn capture_screen(out: &mut Vec<Rgb>) -> bool {
    use crate::effects::{SCREEN_H, SCREEN_W};
    *out = (0..SCREEN_W * SCREEN_H).map(|i| Rgb::hsv((i % SCREEN_W) as f32 / 40.0, 0.8, 0.9)).collect();
    true
}
/// Pas de capture du son hors de Windows.
pub fn listen(_mic: bool, _run: &dyn Fn() -> bool, _samples: &mut dyn FnMut(&[f32], f32)) -> Result<(), String> {
    Err("non disponible sur ce système".into())
}

/// Remplaçant de l'accès webcam et audio, avec des appareils fictifs.
pub struct Media {
    cams: Vec<Camera>,
    ends: Vec<Endpoint>,
    apps: Vec<Session>,
}

impl Media {
    pub fn new() -> Self {
        let c = |name, min, max, value, can_auto| CamControl {
            name, min, max, step: 1, default: (min + max) / 2, value, auto: can_auto, can_auto, can_manual: true, choices: &[], note: "",
        };
        // Les réglages cachés d'une vraie C920, pour voir la page.
        let pick = |name, note, choices: &'static [&'static str], value| CamControl { choices, note, default: -1, ..c(name, 0, choices.len() as i32 - 1, value, false) };
        let led = crate::webcam::extras(0x046D, 0x082D, "").next().unwrap();
        let e = |id: &str, name: &str, input, default, volume| Endpoint {
            id: id.into(), name: name.into(), input, default, volume, muted: false, peak: volume * 0.6,
        };
        Self {
            cams: vec![Camera {
                name: "Webcam de démonstration".into(),
                controls: vec![
                    c("Luminosité", 0, 255, 128, false),
                    c("Contraste", 0, 255, 128, false),
                    c("Saturation", 0, 255, 140, false),
                    c("Netteté", 0, 255, 128, false),
                    c("Balance des blancs", 2000, 6500, 4000, true),
                    c("Gain", 0, 255, 40, false),
                    c("Zoom", 100, 500, 100, false),
                    c("Exposition", -11, -2, -5, true),
                    c("Mise au point", 0, 250, 20, true),
                    pick("Anti-scintillement", "Selon le courant : 60 Hz en Amérique du Nord, 50 Hz en Europe.", &["Non", "50 Hz", "60 Hz", "Automatique"], 2),
                    pick("Ralentir dans le noir", "Oui : image plus claire, mais moins fluide. Non : garde ses 30 images par seconde.", &["Non", "Oui"], 1),
                    pick(led.name, led.note, led.choices, 0),
                ],
            }],
            ends: vec![
                e("1", "Casque (Arctis 5 Game)", false, true, 0.62),
                e("2", "Casque (Arctis 5 Chat)", false, false, 0.8),
                e("3", "Haut-parleurs (Realtek Audio)", false, false, 0.35),
                e("4", "Microphone (Arctis 5 Chat)", true, true, 0.9),
                e("5", "Microphone (Webcam)", true, false, 0.5),
            ],
            apps: [("Discord", 0.8), ("Spotify", 0.45), ("cs2", 1.0), ("Sons système", 0.3)]
                .map(|(n, volume)| Session { id: n.into(), name: n.into(), volume, muted: false, pids: vec![1], out: None })
                .to_vec(),
        }
    }
    pub fn cameras(&mut self) -> Vec<Camera> {
        self.cams.clone()
    }
    pub fn set_camera(&mut self, cam: usize, control: &str, value: i32, auto: bool) -> Result<(), String> {
        for c in self.cams[cam].controls.iter_mut().filter(|c| c.name == control) {
            (c.value, c.auto) = (value, auto);
        }
        Ok(())
    }
    pub fn endpoints(&mut self) -> Vec<Endpoint> {
        self.ends.clone()
    }
    pub fn sessions(&mut self) -> Vec<Session> {
        self.apps.clone()
    }
    pub fn set_session(&mut self, id: &str, volume: f32, muted: bool) -> Result<(), String> {
        self.apps.iter_mut().filter(|a| a.id == id).for_each(|a| (a.volume, a.muted) = (volume, muted));
        Ok(())
    }
    pub fn set_app_output(&mut self, pids: &[u32], id: &str) -> Result<(), String> {
        // Hors de Windows, chaque application fictive a le même numéro : seule la première suit.
        let _ = pids;
        if let Some(a) = self.apps.first_mut() {
            a.out = (!id.is_empty()).then(|| id.to_string());
        }
        Ok(())
    }
    pub fn set_default(&mut self, id: &str) -> Result<(), String> {
        let input = self.ends.iter().find(|e| e.id == id).map(|e| e.input);
        self.ends.iter_mut().filter(|e| Some(e.input) == input).for_each(|e| e.default = e.id == id);
        Ok(())
    }
    pub fn set_volume(&mut self, id: &str, v: f32) -> Result<(), String> {
        self.ends.iter_mut().filter(|e| e.id == id).for_each(|e| e.volume = v);
        Ok(())
    }
    pub fn set_mute(&mut self, id: &str, m: bool) -> Result<(), String> {
        self.ends.iter_mut().filter(|e| e.id == id).for_each(|e| e.muted = m);
        Ok(())
    }
}

pub fn window_shown() -> bool {
    true
}

pub fn spatial_active(_id: &str) -> Option<bool> {
    Some(false)
}
pub fn surround_test(_id: &str, run: &dyn Fn() -> bool, step: &mut dyn FnMut(usize)) -> Result<(), String> {
    for i in 0..super::TOUR.len() {
        for _ in 0..45 {
            if !run() {
                return Ok(());
            }
            step(i);
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
    Ok(())
}

pub struct RealKeys;
impl crate::macros::Keys for RealKeys {
    fn key(&self, _: u16, _: bool) {}
    fn text(&self, _: &str) {}
    fn pause(&self, d: std::time::Duration) {
        std::thread::sleep(d);
    }
}
pub fn release_mods() {}
#[allow(dead_code)]
pub enum KeyEvent {
    Run(usize),
    Released(usize),
    Captured(u16, bool),
    Seen { vk: u16, scan: u16, ext: bool, down: bool, injected: bool },
    CaptureLost,
}
pub fn listen_keys(_run: &dyn Fn() -> bool, _want: &dyn Fn() -> KeyWant, _event: &mut dyn FnMut(KeyEvent), _changed: &mut dyn FnMut()) {}
pub fn launch(path: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}
pub fn fullscreen() -> bool {
    false
}
pub fn steam() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENPERIPH_STEAM").map(Into::into)
}
pub fn power_events(_run: &dyn Fn() -> bool, _hit: Box<dyn Fn(super::Power)>) {}
pub fn flashes(_run: &dyn Fn() -> bool, _want: &dyn Fn() -> bool, _hit: &dyn Fn(String)) {}
#[allow(dead_code)]
pub struct KeyWant {
    pub list: std::sync::Arc<Vec<crate::macros::Macro>>,
    pub capture: bool,
    pub watch: bool,
    pub test: bool,
}
#[allow(dead_code)]
pub struct RawWant {
    pub test: bool,
    pub keyboard: bool,
    pub groups: Vec<(u16, u16)>,
}
pub fn raw_input(_run: &dyn Fn() -> bool, _want: &dyn Fn() -> RawWant, _event: &mut dyn FnMut(crate::sonde::Raw)) {}
pub fn raw_devices() -> Vec<(String, u16, u16)> {
    vec![]
}
/// Clavier américain, pour le développement.
pub fn scan_vk(scan: u16) -> Option<u16> {
    let i = crate::keymap::SCAN.iter().position(|s| *s as u16 == scan);
    Some(match i {
        Some(i @ 0..=25) => 0x41 + i as u16,
        Some(35) => 0x30,
        Some(i @ 26..=34) => 0x31 + i as u16 - 26,
        Some(i) => [0xBD, 0xBB, 0xDB, 0xDD, 0xDC, 0xDC, 0xBA, 0xDE, 0xC0, 0xBC, 0xBE, 0xBF][i.checked_sub(41)?],
        None if scan == 0x56 => 0xE2,
        None => return None,
    })
}
pub fn key_char(vk: u16) -> Option<char> {
    const OEM: [(u16, char); 12] = [(0xBD, '-'), (0xBB, '='), (0xDB, '['), (0xDD, ']'), (0xDC, '\\'), (0xBA, ';'), (0xDE, '\''), (0xC0, '`'), (0xBC, ','), (0xBE, '.'), (0xBF, '/'), (0xE2, '<')];
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk as u32),
        _ => OEM.iter().find(|o| o.0 == vk).map(|o| o.1),
    }
}
pub fn key_name(_vk: u16) -> Option<String> {
    None
}

pub fn devices() -> Vec<crate::pilotes::Found> {
    vec![]
}
pub fn driver_search() -> Result<Vec<crate::pilotes::Offer>, String> {
    Err("disponible seulement sous Windows".into())
}
pub fn driver_install(_list: &[(String, i32, bool)]) -> u32 {
    crate::pilotes::NOT_FOUND
}
pub fn driver_copies() -> Vec<crate::pilotes::Copy> {
    vec![]
}
pub fn driver_back(_b: &crate::pilotes::Back) -> u32 {
    crate::pilotes::NOT_FOUND
}
pub fn pick_profile() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENPERIPH_PROFIL").map(Into::into)
}
pub fn pick_backup() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENPERIPH_SAUVEGARDE").map(Into::into)
}
pub fn save_as(name: &str) -> Option<std::path::PathBuf> {
    Some(std::env::temp_dir().join(name))
}
pub fn run_as_admin_for(_args: &str, _ms: u32) -> Result<Option<u32>, String> {
    Err("disponible seulement sous Windows".into())
}
pub fn key_is_down(_vk: u16) -> bool {
    false
}
pub fn board() -> (String, String) {
    Default::default()
}
pub fn pick_photos() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENPERIPH_PAQUET").map(Into::into)
}
pub fn pick_image() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENPERIPH_PHOTO").map(Into::into)
}
pub fn pc() -> crate::sources::Pc {
    Default::default()
}
pub fn signed_by(_file: &std::path::Path, _who: &str) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}

pub fn local(unix: u64) -> super::Local {
    let (y, m, d) = crate::pilotes::ole_date(unix as f64 / 86_400.0 + 25_569.0).unwrap_or((1970, 1, 1));
    super::Local { year: y as u32, month: m as u32, day: d as u32, hour: (unix / 3600 % 24) as u32, minute: (unix / 60 % 60) as u32 }
}
pub fn events(_log: &str, _query: &str, _max: usize) -> Vec<String> {
    vec![]
}
pub fn dumps() -> Vec<(String, u64, u32, Option<crate::sante::Blame>)> {
    vec![]
}
pub fn hidden_dumps() -> bool {
    false
}
pub fn health_save() -> bool {
    false
}
pub fn driver_files(_files: &[String]) -> Vec<crate::sante::DriverInfo> {
    vec![]
}
pub fn drives() -> Vec<crate::sante::Drive> {
    vec![]
}
pub fn screens() -> Vec<crate::ecran::Screen> {
    vec![]
}
pub fn screen_set(_id: &str, _code: u8, _value: u32) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn screen_rate(_id: &str, _hz: u32) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn usb_tree() -> Vec<crate::usb::Hub> {
    vec![]
}
pub fn usb_names() -> std::collections::HashMap<String, String> {
    Default::default()
}
pub fn usb_changes(_run: &dyn Fn() -> bool, _hit: Box<dyn Fn(String, bool) + Send>) {}
pub fn usb_eco() -> Option<bool> {
    None
}
pub fn set_usb_eco(_on: bool) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn read_screen() -> Result<Option<String>, String> {
    Err("disponible seulement sous Windows".into())
}
pub fn bin_size() -> (u64, u64) {
    (0, 0)
}
pub fn bin_empty() -> Result<(), String> {
    Ok(())
}
pub fn installed() -> Vec<crate::menage::Installed> {
    vec![]
}
pub fn recycle(_list: &[std::path::PathBuf]) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn uninstall(_line: &str) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn pad_send(_l: &[crate::manette::touches::Sortie]) {}
pub fn foreground_pid() -> u32 {
    0
}
pub fn pid_alive(_pid: u32) -> bool {
    false
}
pub fn dsx_port_file(_port: u16) {}
/// Un grave qui bat deux fois par seconde.
pub fn listen_stereo(_pid: Option<u32>, run: &dyn Fn() -> bool, samples: &mut dyn FnMut(&[f32])) -> Result<(), String> {
    let mut t = 0u32;
    while run() {
        let b: Vec<f32> = (0..480)
            .flat_map(|i| {
                let x = (t + i) as f32 / 48_000.0;
                [(x * 377.0).sin() * 0.3 * (-(x * 2.0).fract() * 6.0).exp(); 2]
            })
            .collect();
        t += 480;
        samples(&b);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}
pub fn pad_speaker(_path: &str, run: &dyn Fn() -> bool, fill: &mut dyn FnMut(&mut [[f32; 2]], f32) -> bool) -> Result<(), String> {
    let mut b = [[0.0; 2]; 480];
    while run() && fill(&mut b, 48_000.0) {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}
pub fn bluetooth_off(_adresse: u64) -> Result<(), String> {
    Err("non disponible sur ce système".into())
}
/// Variable d'essai : montrer l'interface comme si les pilotes étaient là.
pub fn usbip_exe() -> Option<std::path::PathBuf> {
    hidhide_ready().then(|| "usbip".into())
}
pub fn usbip_attach(_exe: &std::path::Path, _port: u16, _admin: bool) -> Result<Option<u32>, crate::manette::virtuel::Statut> {
    Ok(None)
}
pub fn usbip_admin(_port: &str) -> bool {
    false
}
pub fn usbip_detach(_n: u32) {}
pub fn hidhide_ready() -> bool {
    std::env::var_os("OPENPERIPH_PILOTES").is_some()
}
pub fn exe_path(_pid: u32) -> Option<String> {
    None
}
/// Variable d'essai : « cachee » ou « prise ».
pub fn pad_souci() -> Option<crate::manette::Souci> {
    use crate::manette::Souci;
    match std::env::var("OPENPERIPH_SOUCI").ok()?.as_str() {
        "cachee" => Some(Souci::Cachee),
        "prise" => Some(Souci::Prise),
        _ => None,
    }
}
pub fn allow_pad() -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn allow_pad_admin(_: &str) -> bool {
    false
}
pub fn instance(_path: &str) -> Option<String> {
    None
}
pub fn hide_pad(_instance: &str, _hide: bool) -> Result<(), String> {
    Err("disponible seulement sous Windows".into())
}
pub fn hide_pad_admin(_instance: &str, _hide: bool) -> bool {
    false
}
pub fn virtual_device(_path: &str) -> bool {
    false
}
