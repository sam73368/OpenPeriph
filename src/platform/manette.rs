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

/// Numéro commun à toutes les parties d'un même appareil (boutons, carte son…).
fn container(path: &str) -> Option<GUID> {
    unsafe {
        let p = HSTRING::from(path);
        let mut kind = DEVPROPTYPE(0);
        let mut b = [0u16; 400];
        let mut n = size_of_val(&b) as u32;
        let r = CM_Get_Device_Interface_PropertyW(&p, &DEVPKEY_Device_InstanceId, &mut kind, Some(b.as_mut_ptr() as *mut u8), &mut n, 0);
        if r != CR_SUCCESS {
            return None;
        }
        let mut node = 0;
        if CM_Locate_DevNodeW(&mut node, PCWSTR(b.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return None;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Sans manette ni carte son, chaque appel rend une erreur claire et rien ne plante.
    #[test]
    fn appels_de_windows() {
        pad_send(&[]);
        assert!(pid_alive(std::process::id()) && !pid_alive(u32::MAX - 3));
        assert!(container("n'importe quoi").is_none());
        assert!(pad_speaker("n'importe quoi", &|| false, &mut |_, _| false).is_err());
        println!("bluetooth : {:?}", bluetooth_off(0));
        for p in [Some(std::process::id()), None] {
            let t = Instant::now();
            println!("écoute {p:?} : {:?}", listen_stereo(p, &|| t.elapsed() < Duration::from_millis(300), &mut |_| {}));
        }
    }
}
