//! Ce que la manette demande à Windows : frappes et souris, son du jeu, carte son par câble, Bluetooth.

use super::win::err;
use crate::manette::touches::Sortie;
use windows::core::*;
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

type Rep<T> = std::result::Result<T, String>;

/// Frappes et souris venues de la manette. Contrairement aux macros du clavier, elles marchent
/// dans les jeux : l'utilisateur les a choisies pour ça, bouton par bouton.
pub fn pad_send(l: &[Sortie]) {
    let mouse = |f: MOUSE_EVENT_FLAGS, x: i32, y: i32, data: i32| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: f, time: 0, dwExtraInfo: super::win::MARK } },
    };
    let v: Vec<INPUT> = l
        .iter()
        .filter_map(|s| {
            Some(match *s {
                Sortie::Touche(vk, down) => super::win::key_input(vk, down),
                Sortie::Bouge(x, y) => mouse(MOUSEEVENTF_MOVE, x, y, 0),
                Sortie::Molette(n) => mouse(MOUSEEVENTF_WHEEL, 0, 0, n * 120),
                Sortie::Souris(b, down) => match (b, down) {
                    (1, true) => mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0),
                    (1, false) => mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0),
                    (2, true) => mouse(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0),
                    (2, false) => mouse(MOUSEEVENTF_RIGHTUP, 0, 0, 0),
                    (3, true) => mouse(MOUSEEVENTF_MIDDLEDOWN, 0, 0, 0),
                    (3, false) => mouse(MOUSEEVENTF_MIDDLEUP, 0, 0, 0),
                    (b, true) => mouse(MOUSEEVENTF_XDOWN, 0, 0, b as i32 - 3),
                    (b, false) => mouse(MOUSEEVENTF_XUP, 0, 0, b as i32 - 3),
                },
                Sortie::Commande(_) | Sortie::Eteindre => return None,
            })
        })
        .collect();
    if !v.is_empty() {
        unsafe { SendInput(&v, size_of::<INPUT>() as i32) };
    }
}

pub fn foreground_pid() -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid
}

pub fn pid_alive(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0;
        let ok = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        ok
    }
}

/// Les mods DSX cherchent le port dans ce fichier.
pub fn dsx_port_file(port: u16) {
    let d = std::path::Path::new(r"C:\Temp\DualSenseX");
    if std::fs::create_dir_all(d).is_ok() {
        let _ = std::fs::write(d.join("DualSenseX_PortNumber.txt"), port.to_string());
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Fini(HANDLE);

impl IActivateAudioInterfaceCompletionHandler_Impl for Fini_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        unsafe { SetEvent(self.0) }
    }
}
impl IAgileObject_Impl for Fini_Impl {}

/// Le son d'un seul programme et de ceux qu'il a lancés (Windows 10 version 2004 ou plus récent).
unsafe fn process_client(pid: u32) -> Rep<IAudioClient> {
    let mut p = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } },
    };
    // Une variante « bloc d'octets » écrite à la main. Jamais libérée : le bloc nous appartient.
    let mut var = [0u64; 3];
    var[0] = 65;
    var[1] = size_of_val(&p) as u64;
    var[2] = &mut p as *mut _ as u64;
    let done = CreateEventW(None, false, false, None).map_err(err)?;
    let h: IActivateAudioInterfaceCompletionHandler = Fini(done).into();
    let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(var.as_ptr() as *const PROPVARIANT), &h);
    let r = op.map_err(err).and_then(|op| {
        if WaitForSingleObject(done, 5000) != WAIT_OBJECT_0 {
            return Err("Windows n'a pas répondu".into());
        }
        let (mut code, mut out) = (HRESULT(0), None);
        op.GetActivateResult(&mut code, &mut out).map_err(err)?;
        code.ok().map_err(err)?;
        out.ok_or("aucun son donné")?.cast::<IAudioClient>().map_err(err)
    });
    // En cas de retard, Windows peut encore signaler : la poignée reste alors ouverte.
    if r.is_ok() {
        let _ = CloseHandle(done);
    }
    r
}

/// Son d'un programme, ou de tout le PC, en stéréo à 48 kHz. Rien n'est enregistré.
pub fn listen_stereo(pid: Option<u32>, run: &dyn Fn() -> bool, samples: &mut dyn FnMut(&[f32])) -> Rep<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let client = match pid {
            Some(p) => process_client(p)?,
            None => {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
                en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(err)?.Activate(CLSCTX_ALL, None).map_err(err)?
            }
        };
        let f = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: 48_000, nAvgBytesPerSec: 384_000, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &f, None).map_err(err)?;
        let cap: IAudioCaptureClient = client.GetService().map_err(err)?;
        client.Start().map_err(err)?;
        let mut n_ticks = 0u32;
        while run() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            while cap.GetNextPacketSize().map_err(err)? > 0 {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut data, &mut n, &mut flags, None, None).map_err(err)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                    samples(std::slice::from_raw_parts(data as *const f32, n as usize * 2));
                }
                cap.ReleaseBuffer(n).map_err(err)?;
            }
            // Tout le PC : reprend de temps en temps, au cas où la sortie aurait changé.
            n_ticks += 1;
            if pid.is_none() && n_ticks > 6000 {
                break;
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

/// Nom Windows d'un appareil, d'après son chemin.
fn instance_of(path: &str) -> Option<String> {
    unsafe {
        let p = HSTRING::from(path);
        let mut kind = DEVPROPTYPE(0);
        let mut b = [0u16; 400];
        let mut n = size_of_val(&b) as u32;
        let r = CM_Get_Device_Interface_PropertyW(&p, &DEVPKEY_Device_InstanceId, &mut kind, Some(b.as_mut_ptr() as *mut u8), &mut n, 0);
        if r != CR_SUCCESS {
            return None;
        }
        Some(String::from_utf16_lossy(&b).trim_end_matches('\0').to_string())
    }
}

fn node_of(path: &str) -> Option<u32> {
    let id = HSTRING::from(instance_of(path)?);
    let mut node = 0;
    unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS }.then_some(node)
}

/// Numéro commun à toutes les parties d'un même appareil (boutons, carte son…).
fn container(path: &str) -> Option<GUID> {
    let node = node_of(path)?;
    unsafe {
        let mut kind = DEVPROPTYPE(0);
        let mut g = GUID::zeroed();
        let mut n = size_of::<GUID>() as u32;
        let r = CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_ContainerId, &mut kind, Some(&mut g as *mut _ as *mut u8), &mut n, 0);
        (r == CR_SUCCESS && g != GUID::zeroed()).then_some(g)
    }
}

/// La carte son qui appartient à la manette.
unsafe fn endpoint(path: &str) -> Rep<IMMDevice> {
    let want = container(path).ok_or("Windows ne dit pas quelle carte son appartient à la manette")?;
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
    let l = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).map_err(err)?;
    let key = PROPERTYKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };
    for i in 0..l.GetCount().map_err(err)? {
        let d = l.Item(i).map_err(err)?;
        let Ok(s) = d.OpenPropertyStore(STGM_READ) else { continue };
        let Ok(v) = s.GetValue(&key) else { continue };
        // VT_CLSID : la valeur pointe vers le numéro.
        let raw = &v as *const _ as *const u64;
        if *(raw as *const u16) == 72 {
            let g = *raw.add(1) as *const GUID;
            if !g.is_null() && *g == want {
                return Ok(d);
            }
        }
    }
    Err("La carte son de la manette est introuvable dans Windows, donc pas de vibrations par câble. Vérifie qu'elle n'est pas désactivée".into())
}

/// Joue dans les poignées, par câble : les canaux 3 et 4 de la carte son de la manette.
/// `fill` rend faux quand il n'y a plus rien à jouer.
pub fn pad_speaker(path: &str, run: &dyn Fn() -> bool, fill: &mut dyn FnMut(&mut [[f32; 2]], f32) -> bool) -> Rep<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let client: IAudioClient = endpoint(path)?.Activate(CLSCTX_ALL, None).map_err(err)?;
        let f = client.GetMixFormat().map_err(err)?;
        let (ch, bits, rate) = ((*f).nChannels as usize, (*f).wBitsPerSample, (*f).nSamplesPerSec as f32);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 400_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        init.map_err(err)?;
        if ch < 4 || bits != 32 {
            return Err(format!("La carte son de la manette est réglée sur {ch} canaux. Choisis « Quadriphonie » dans ses réglages Windows pour sentir les vibrations"));
        }
        let size = client.GetBufferSize().map_err(err)?;
        let out: IAudioRenderClient = client.GetService().map_err(err)?;
        client.Start().map_err(err)?;
        let mut b = vec![[0f32; 2]; size as usize];
        let mut go = true;
        while go && run() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let n = (size - client.GetCurrentPadding().map_err(err)?) as usize;
            if n == 0 {
                continue;
            }
            go = fill(&mut b[..n], rate);
            let p = out.GetBuffer(n as u32).map_err(err)?;
            let s = std::slice::from_raw_parts_mut(p as *mut f32, n * ch);
            s.fill(0.0);
            for (o, v) in s.chunks_mut(ch).zip(&b) {
                (o[2], o[3]) = (v[0].clamp(-1.0, 1.0), v[1].clamp(-1.0, 1.0));
            }
            out.ReleaseBuffer(n as u32, 0).map_err(err)?;
        }
        let _ = client.Stop();
        Ok(())
    }
}

/// Coupe la liaison Bluetooth : la manette s'éteint. Elle reste jumelée.
pub fn bluetooth_off(adresse: u64) -> Rep<()> {
    const DISCONNECT: u32 = 0x0041_000C;
    unsafe {
        let p = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
        let mut radio = HANDLE::default();
        let find = BluetoothFindFirstRadio(&p, &mut radio).map_err(|_| "Aucun Bluetooth sur ce PC")?;
        let mut ok = false;
        loop {
            ok |= DeviceIoControl(radio, DISCONNECT, Some(&adresse as *const _ as _), 8, None, 0, None, None).is_ok();
            let _ = CloseHandle(radio);
            if ok || BluetoothFindNextRadio(find, &mut radio).is_err() {
                break;
            }
        }
        let _ = BluetoothFindRadioClose(find);
        if ok { Ok(()) } else { Err("Windows n'a pas pu éteindre la manette".into()) }
    }
}

// ——— Manette virtuelle ———

/// Lance un outil sans fenêtre. Code de fin et texte ; code -1 s'il ne répond pas.
fn outil(exe: &std::path::Path, args: &[&str]) -> (i32, String) {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let c = Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x0800_0000).spawn();
    let mut c = match c {
        Ok(c) => c,
        Err(e) => return (-1, e.to_string()),
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let code = loop {
        match c.try_wait() {
            Ok(Some(s)) => break s.code().unwrap_or(-1),
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                let _ = c.kill();
                return (-1, "l'outil ne répond pas".into());
            }
        }
    };
    let mut b = vec![];
    if let Some(mut o) = c.stdout.take() {
        let _ = o.read_to_end(&mut b);
    }
    if let Some(mut o) = c.stderr.take() {
        let _ = o.read_to_end(&mut b);
    }
    (code, String::from_utf8_lossy(&b).trim().to_string())
}

fn program_files() -> std::path::PathBuf {
    std::env::var_os("ProgramFiles").unwrap_or(r"C:\Program Files".into()).into()
}

/// Dossier d'installation noté par Windows pour un programme.
fn installed_in(ok: &dyn Fn(&str) -> bool) -> Option<std::path::PathBuf> {
    for root in [r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"] {
        for k in super::win::reg_keys(HKEY_LOCAL_MACHINE, root) {
            let l = super::win::reg_values(HKEY_LOCAL_MACHINE, &format!(r"{root}\{k}"));
            let get = |n: &str| l.iter().find(|x| x.0.eq_ignore_ascii_case(n)).map(|x| x.1.trim().to_string()).filter(|x| !x.is_empty());
            if get("DisplayName").is_some_and(|n| ok(&n)) {
                return get("InstallLocation").or(get("Inno Setup: App Path")).map(Into::into);
            }
        }
    }
    None
}

pub fn usbip_exe() -> Option<std::path::PathBuf> {
    [Some(program_files().join("USBip")), installed_in(&|n| n.starts_with("USBip "))].into_iter().flatten().map(|d| d.join("usbip.exe")).find(|p| p.is_file())
}

fn attach(exe: &std::path::Path, port: u16) -> (i32, String) {
    let p = port.to_string();
    let base = ["--tcp-port", &p, "attach", "-r", "127.0.0.1", "-b", crate::manette::virtuel::usbip::PRISE];
    // Un ancien essai resté en attente prendrait la place.
    let _ = outil(exe, &[&base[..], &["--stop"]].concat());
    let r = outil(exe, &[&base[..], &["--once"]].concat());
    // Les versions d'avant 0.9.7.5 ne connaissent pas « --once ».
    if r.0 != 0 && r.1.contains("--once") { outil(exe, &base) } else { r }
}

fn refused(t: &str) -> bool {
    let e = std::io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32).to_string();
    let e = e.split(" (os").next().unwrap_or("?").trim_end_matches('.').to_lowercase();
    let t = t.to_lowercase();
    t.contains(&e) || t.contains("access is denied")
}

/// Demande au pilote usbip-win2 de se brancher sur la prise d'OpenPeriph. Rend son numéro de port.
pub fn usbip_attach(exe: &std::path::Path, port: u16, admin: bool) -> std::result::Result<Option<u32>, crate::manette::virtuel::Statut> {
    use crate::manette::virtuel::Statut;
    let (code, t) = attach(exe, port);
    if code == 0 {
        let low = t.to_lowercase();
        let n = low.split("port").nth(1).and_then(|r| r.trim().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
        return Ok(n);
    }
    if refused(&t) {
        if !admin {
            return Err(Statut::Accord);
        }
        return match super::win::run_as_admin_for(&format!("--brancher {port}"), 45_000) {
            Ok(Some(0)) => Ok(None),
            Ok(_) => Err(Statut::Erreur("Windows n'a pas branché la manette virtuelle".into())),
            Err(e) => Err(Statut::Erreur(e)),
        };
    }
    Err(Statut::Erreur(if code == -1 || t.to_lowercase().contains("driver") || t.contains("vhci") {
        "Le pilote usbip-win2 ne répond pas. S'il vient d'être installé, redémarre Windows.".into()
    } else {
        format!("usbip-win2 a refusé : {}", t.lines().next().unwrap_or("sans explication").chars().take(200).collect::<String>())
    }))
}

/// Partie lancée en administrateur, si Windows l'exige.
pub fn usbip_admin(port: &str) -> bool {
    port.parse::<u16>().ok().zip(usbip_exe()).is_some_and(|(p, exe)| attach(&exe, p).0 == 0)
}

pub fn usbip_detach(n: u32) {
    if let Some(exe) = usbip_exe() {
        outil(&exe, &["detach", "-p", &n.to_string()]);
    }
}

pub fn hidhide_cli() -> Option<std::path::PathBuf> {
    let d = [
        super::win::reg_values(HKEY_LOCAL_MACHINE, r"SOFTWARE\Nefarius Software Solutions e.U.\HidHide").into_iter().find(|x| x.0.eq_ignore_ascii_case("Path")).map(|x| x.1.trim().into()),
        installed_in(&|n| n == "HidHide"),
        Some(program_files().join(r"Nefarius Software Solutions\HidHide")),
    ];
    d.into_iter().flatten().flat_map(|d: std::path::PathBuf| [d.join(r"x64\HidHideCLI.exe"), d.join("HidHideCLI.exe")]).find(|p| p.is_file())
}

pub fn hidhide_ready() -> bool {
    hidhide_cli().is_some()
}

/// Nom Windows de l'appareil, tiré de son chemin.
pub fn instance(path: &str) -> Option<String> {
    instance_of(path).filter(|s| good_instance(s))
}

/// Seulement une manette Sony, et rien qui puisse passer pour une autre commande.
fn good_instance(s: &str) -> bool {
    s.to_uppercase().starts_with(r"HID\") && s.to_uppercase().contains("054C") && s.len() < 300 && s.chars().all(|c| c.is_ascii_alphanumeric() || r"\&{}_-.".contains(c))
}

/// Cache la vraie manette aux jeux, ou la remontre. Windows demande l'accord.
pub fn hide_pad(instance: &str, hide: bool) -> std::result::Result<(), String> {
    if !good_instance(instance) {
        return Err("Le nom de la manette est inattendu".into());
    }
    match super::win::run_as_admin_for(&format!("{} {instance}", if hide { "--cacher" } else { "--montrer" }), 45_000)? {
        Some(0) => Ok(()),
        _ => Err("HidHide n'a pas accepté. S'il vient d'être installé, redémarre Windows.".into()),
    }
}

/// Chemins des vraies manettes PS5 que Windows voit, même celles qu'on ne peut pas ouvrir.
fn pads() -> Vec<String> {
    const HID: GUID = GUID::from_u128(0x4D1E55B2_F16F_11CF_88CB_001111000030);
    let mut n = 0;
    let mut b;
    unsafe {
        // La liste peut grandir entre les deux appels.
        loop {
            if CM_Get_Device_Interface_List_SizeW(&mut n, &HID, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
                return vec![];
            }
            b = vec![0u16; n as usize + 64];
            match CM_Get_Device_Interface_ListW(&HID, PCWSTR::null(), &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) {
                CR_SUCCESS => break,
                CR_BUFFER_SMALL => continue,
                _ => return vec![],
            }
        }
    }
    b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).filter(|p| is_pad(p) && !virtual_device(p)).collect()
}

/// Par câble : « vid_054c&pid_0ce6 ». En Bluetooth : « vid&0002054c_pid&0ce6 ».
fn is_pad(path: &str) -> bool {
    let p = path.to_lowercase();
    (p.contains("vid_054c&pid_") || p.contains("vid&0002054c_pid&")) && crate::manette::MODELES.iter().any(|m| p.contains(&format!("{:04x}", m.0)))
}

/// Une vraie manette est là, mais aucun programme comme le nôtre ne peut l'ouvrir.
pub fn pad_souci() -> Option<crate::manette::Souci> {
    use crate::manette::Souci;
    use windows::Win32::Storage::FileSystem::*;
    let l = pads();
    let mut r = None;
    for p in &l {
        let h = HSTRING::from(p.as_str());
        match unsafe { CreateFileW(&h, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) } {
            Ok(f) => {
                let _ = unsafe { CloseHandle(f) };
                // Une manette ouverte suffit : il n'y a rien à signaler.
                return None;
            }
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() && hidhide_ready() => r = Some(Souci::Cachee),
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() || e.code() == ERROR_SHARING_VIOLATION.to_hresult() => r = r.or(Some(Souci::Prise)),
            // Débranchée à l'instant, ou pas encore prête.
            Err(_) => {}
        }
    }
    r
}

/// Ajoute OpenPeriph aux programmes que HidHide laisse voir les manettes cachées. Windows demande l'accord.
pub fn allow_pad() -> std::result::Result<(), String> {
    match super::win::run_as_admin_for("--autoriser oui", 45_000)? {
        Some(0) => Ok(()),
        _ => Err("HidHide n'a pas accepté. S'il vient d'être installé, redémarre Windows.".into()),
    }
}

/// Partie lancée en administrateur.
pub fn allow_pad_admin(_: &str) -> bool {
    let (Some(cli), Ok(me)) = (hidhide_cli(), std::env::current_exe()) else { return false };
    outil(&cli, &["--app-reg", &me.to_string_lossy()]).0 == 0
}

/// Partie lancée en administrateur.
pub fn hide_pad_admin(instance: &str, hide: bool) -> bool {
    let (Some(cli), true, Ok(me)) = (hidhide_cli(), good_instance(instance), std::env::current_exe()) else { return false };
    if !hide {
        return outil(&cli, &["--dev-unhide", instance]).0 == 0;
    }
    outil(&cli, &["--app-reg", &me.to_string_lossy()]).0 == 0 && outil(&cli, &["--dev-hide", instance]).0 == 0 && outil(&cli, &["--cloak-on"]).0 == 0
}

/// Essais : une manette sans interfaces multiples, branchée par usbip-win2, compte comme vraie.
#[cfg(test)]
pub static VRAIE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// L'appareil est-il une manette virtuelle, et non une vraie ? OpenPeriph ne doit pas se commander lui-même.
pub fn virtual_device(path: &str) -> bool {
    #[cfg(test)]
    if VRAIE.load(std::sync::atomic::Ordering::Relaxed) && !path.to_lowercase().contains("&mi_") {
        return false;
    }
    let Some(mut node) = node_of(path) else { return false };
    unsafe {
        for _ in 0..8 {
            let mut up = 0;
            if CM_Get_Parent(&mut up, node, 0) != CR_SUCCESS {
                return false;
            }
            node = up;
            let mut b = [0u16; 300];
            if CM_Get_Device_IDW(node, &mut b, 0) != CR_SUCCESS {
                return false;
            }
            let id = String::from_utf16_lossy(&b).trim_end_matches('\0').to_uppercase();
            if id.contains("USBIP") {
                return true;
            }
            if !id.starts_with(r"USB\") && !id.starts_with(r"HID\") {
                return id.starts_with(r"ROOT\");
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Sans manette ni carte son, chaque appel rend une erreur claire et rien ne plante.
    #[test]
    fn appels_de_windows() {
        pad_send(&[]);
        assert!(pid_alive(std::process::id()) && !pid_alive(u32::MAX - 3));
        assert!(container("n'importe quoi").is_none() && !virtual_device("n'importe quoi") && instance("n'importe quoi").is_none());
        for bad in ["", r"HID\VID_046D", "HID\\VID_054C\" --dev-list", r"USB\VID_054C\1", "HID\\054C a"] {
            assert!(!good_instance(bad), "{bad}");
        }
        assert!(good_instance(r"HID\{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0ce6\8&1f2b3c&0&0000"));
        assert!(refused("error: Access is denied.") && !refused("error: device not found"));
        assert!(is_pad(r"\\?\HID#VID_054C&PID_0CE6&MI_03#9&1a&0&0000#{4d1e55b2}") && is_pad(r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0df2#8&1#{4d1e}"));
        assert!(!is_pad(r"\\?\HID#VID_046D&PID_0CE6#1") && !is_pad(r"\\?\HID#VID_054C&PID_05C4#1"));
        println!("manettes : {:?}, souci : {:?}", pads(), pad_souci());
        println!("usbip : {:?}, hidhide : {}", usbip_exe(), hidhide_ready());
        assert!(pad_speaker("n'importe quoi", &|| false, &mut |_, _| false).is_err());
        println!("bluetooth : {:?}", bluetooth_off(0));
        for p in [Some(std::process::id()), None] {
            let t = Instant::now();
            println!("écoute {p:?} : {:?}", listen_stereo(p, &|| t.elapsed() < Duration::from_millis(300), &mut |_| {}));
        }
    }
}
