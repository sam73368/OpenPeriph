use super::{CamControl, Camera, Disk, Endpoint, Kill, Now, Picture, Proc, Session};
use crate::keymap;
use crate::oled::NowPlaying;
use crate::color::Rgb;
use crate::effects::{SCREEN_H, SCREEN_W};
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::*;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessorPerformanceInformation};
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::DirectShow::*;
use windows::Win32::Media::KernelStreaming::{IKsControl, IKsTopologyInfo, KSNODETYPE_DEV_SPECIFIC, KSPROPERTY_TYPE_GET, KSPROPERTY_TYPE_SET, KSPROPERTY_TYPE_TOPOLOGY, PROPSETID_VIDCAP_CAMERACONTROL, PROPSETID_VIDCAP_VIDEOPROCAMP};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::{VARIANT, VT_LPWSTR};
use windows::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
use windows::Win32::UI::Input::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[allow(non_upper_case_globals)]
const CLSID_SystemDeviceEnum: GUID = GUID::from_u128(0x62be5d10_60eb_11d0_bd3b_00a0c911ce86);
#[allow(non_upper_case_globals)]
const CLSID_VideoInputDeviceCategory: GUID = GUID::from_u128(0x860bb310_5d01_11d0_bd3b_00a0c911ce86);

pub(super) fn err(e: Error) -> String {
    match e.message().trim() {
        "" => format!("code {:#010X}", e.code().0),
        m => m.to_string(),
    }
}

pub fn now() -> Now {
    let t = unsafe { GetLocalTime() };
    Now { weekday: t.wDayOfWeek as u32, day: t.wDay as u32, month: t.wMonth as u32, hour: t.wHour as u32, minute: t.wMinute as u32 }
}

/// Secondes depuis le démarrage de Windows.
pub fn uptime() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

/// Octets reçus et envoyés par les cartes réseau physiques.
pub fn net_totals() -> (u64, u64) {
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // Bit 0 = matériel réel : évite de compter deux fois les cartes virtuelles et les filtres.
        let r = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0).fold((0u64, 0u64), |a, r| (a.0 + r.InOctets, a.1 + r.OutOctets));
        FreeMibTable(t.cast());
        r
    }
}

/// Disques fixes.
pub fn disks() -> Vec<Disk> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let name = format!("{}:", (b'A' + i) as char);
            let root = HSTRING::from(format!("{name}\\"));
            let (mut free, mut total) = (0u64, 0u64);
            unsafe {
                if GetDriveTypeW(&root) != 3 {
                    return None;
                }
                GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)).ok()?;
            }
            Some(Disk { name, used: total.saturating_sub(free), total })
        })
        .collect()
}

pub fn caps_lock() -> bool {
    unsafe { { let v = GetKeyState(VK_CAPITAL.0 as i32); GetAsyncKeyState(VK_CAPITAL.0 as i32); v & 1 != 0 } }
}

/// Touches enfoncées en ce moment (codes HID). Sert seulement aux effets réactifs :
/// rien n'est gardé ni écrit.
pub fn keys_down(out: &mut Vec<u8>) {
    static MAP: std::sync::OnceLock<Vec<(u8, u16)>> = std::sync::OnceLock::new();
    let map = MAP.get_or_init(|| {
        let mut v: Vec<(u8, u16)> = keymap::FIXED.iter().filter(|x| x.1 < 0x100).copied().collect();
        for (i, sc) in keymap::SCAN.iter().enumerate() {
            let vk = unsafe { MapVirtualKeyW(*sc as u32, MAPVK_VSC_TO_VK_EX) };
            if vk != 0 && !v.iter().any(|x| x.0 == i as u8 + 4) {
                v.push((i as u8 + 4, vk as u16));
            }
        }
        v
    });
    out.clear();
    out.extend(map.iter().filter(|m| unsafe { GetAsyncKeyState(m.1 as i32) } < 0).map(|m| m.0));
}

/// Raccourcis clavier globaux. `list` donne (modificateurs, touche), `hit` reçoit l'indice.
pub fn hotkeys(run: &dyn Fn() -> bool, list: &dyn Fn() -> Vec<(u32, u32)>, hit: &dyn Fn(usize), refused: &dyn Fn(Vec<usize>)) {
    let mut now: Vec<(u32, u32)> = vec![];
    // Une fenêtre invisible reçoit les raccourcis : plus fiable qu'un fil sans fenêtre.
    let owner = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("OpenPeriph raccourcis"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).ok() };
    let clear = |n: usize| (0..n).for_each(|i| unsafe {
        let _ = UnregisterHotKey(owner, i as i32 + 1);
    });
    while run() {
        let want = list();
        if want != now {
            clear(now.len());
            let bad = want
                .iter()
                .enumerate()
                // Avec Ctrl, Windows donne un autre nom à Pause.
                .map(|(i, (m, vk))| (i, (m, if *vk == 0x13 && m & 2 != 0 { 0x03 } else { *vk })))
                .filter(|(i, (m, vk))| unsafe { RegisterHotKey(owner, *i as i32 + 1, HOT_KEY_MODIFIERS(**m) | MOD_NOREPEAT, *vk).is_err() })
                .map(|(i, _)| i)
                .collect();
            refused(bad);
            now = want;
        }
        unsafe {
            MsgWaitForMultipleObjects(None, false, 300, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_HOTKEY && m.wParam.0 >= 1 {
                    hit(m.wParam.0 - 1);
                }
            }
        }
    }
    clear(now.len());
}

/// Titre joué par Spotify, le navigateur, etc., tel que Windows l'affiche.
pub fn now_playing() -> Option<NowPlaying> {
    use windows::Media::Control::*;
    let m = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.join().ok()?;
    let s = m.GetCurrentSession().ok()?;
    let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = p.Title().ok()?.to_string();
    if title.is_empty() {
        return None;
    }
    let status = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).ok()?;
    Some(NowPlaying {
        title,
        artist: p.Artist().map(|a| a.to_string()).unwrap_or_default(),
        playing: status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing,
    })
}

/// Pochette du morceau en cours, telle que le lecteur la donne à Windows.
pub fn cover() -> Option<Vec<u8>> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    use windows::Storage::Streams::DataReader;
    let m = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.join().ok()?;
    let p = m.GetCurrentSession().ok()?.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let s = p.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let n = u32::try_from(s.Size().ok()?).ok().filter(|n| (1..=16 << 20).contains(n))?;
    let r = DataReader::CreateDataReader(&s).ok()?;
    let got = r.LoadAsync(n).ok()?.join().ok()?;
    let mut b = vec![0u8; got as usize];
    r.ReadBytes(&mut b).ok()?;
    Some(b)
}

/// Image du fond d'écran. Windows en garde une copie à jour, même pendant un diaporama.
pub fn wallpaper() -> Option<std::path::PathBuf> {
    let copy = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    if copy.exists() {
        return Some(copy);
    }
    let mut b = [0u16; 520];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, Some(b.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(&b[..end]))).filter(|p| p.exists())
}

pub fn lock_pc() {
    let _ = unsafe { windows::Win32::System::Shutdown::LockWorkStation() };
}

/// Heure locale, pour le journal.
pub fn clock() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

pub fn idle_seconds() -> f32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut i).as_bool() {
            return 0.0;
        }
        GetTickCount().wrapping_sub(i.dwTime) as f32 / 1000.0
    }
}

fn exe_name(pid: u32) -> Option<String> {
    exe_path(pid)?.rsplit('\\').next().map(str::to_string)
}

pub fn exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

pub fn foreground_exe() -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    exe_name(pid).map(|n| n.to_lowercase())
}

/// Temps (inactif, total) de chaque fil d'exécution depuis le démarrage.
pub fn cpu_times() -> Vec<(u64, u64)> {
    let mut v = vec![SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); 256];
    let mut n = 0u32;
    let size = size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>();
    unsafe {
        if NtQuerySystemInformation(SystemProcessorPerformanceInformation, v.as_mut_ptr().cast(), (v.len() * size) as u32, &mut n).is_err() {
            return vec![];
        }
    }
    v.truncate(n as usize / size);
    // Le temps « noyau » comprend déjà le temps inactif.
    v.iter().map(|p| (p.IdleTime as u64, (p.KernelTime + p.UserTime) as u64)).collect()
}

pub fn cpu_name() -> String {
    let mut buf = [0u16; 128];
    let mut n = size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            w!("ProcessorNameString"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut n),
        )
    };
    if r != ERROR_SUCCESS {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]).trim_matches(['\0', ' ']).to_string()
}

/// Mémoire vive (utilisée, totale), en octets.
pub fn memory() -> (u64, u64) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    match unsafe { GlobalMemoryStatusEx(&mut m) } {
        Ok(()) => (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys),
        Err(_) => (0, 0),
    }
}

pub fn own_memory() -> u64 {
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    match unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) } {
        Ok(()) => c.WorkingSetSize as u64,
        Err(_) => 0,
    }
}

/// Noms des programmes ouverts, en minuscules.
pub fn processes() -> Vec<String> {
    snapshot().into_iter().map(|p| p.1).collect()
}

/// Programmes ouverts, avec leur chemin quand Windows accepte de le donner. En minuscules.
pub fn process_list() -> Vec<Proc> {
    snapshot().into_iter().map(|(pid, exe)| Proc { path: exe_path(pid).unwrap_or_default().to_lowercase(), pid, exe }).collect()
}

/// Ferme un programme sans lui demander son avis.
pub fn kill(pid: u32, exe: &str) -> Kill {
    unsafe {
        if pid == 0 || pid == GetCurrentProcessId() {
            return Kill::Gone;
        }
        let h = match OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => h,
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return Kill::Denied,
            Err(_) => return Kill::Gone,
        };
        // Windows réutilise les numéros : on revérifie le nom avec ce programme sous la main.
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let same = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok()
            && String::from_utf16_lossy(&buf[..n as usize]).to_lowercase().rsplit('\\').next() == Some(exe);
        let r = if !same {
            Kill::Gone
        } else {
            match TerminateProcess(h, 1) {
                Ok(()) => {
                    WaitForSingleObject(h, 3000);
                    Kill::Closed
                }
                Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Kill::Denied,
                Err(_) => Kill::Gone,
            }
        };
        let _ = CloseHandle(h);
        r
    }
}

/// Arrête proprement le service qui tourne dans ce programme, s'il y en a un.
/// Sans ça, Windows croirait à une panne et le relancerait.
pub fn stop_service(pid: u32) {
    use windows::Win32::System::Services::*;
    unsafe {
        let Ok(m) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else { return };
        let (mut need, mut count) = (0, 0);
        let _ = EnumServicesStatusExW(m, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, None, &mut need, &mut count, None, None);
        // Marge : un service peut démarrer entre les deux appels. En u64 pour l'alignement.
        let mut buf = vec![0u64; need as usize / 8 + 512];
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<u8>(), buf.len() * 8);
        if EnumServicesStatusExW(m, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, Some(bytes), &mut need, &mut count, None, None).is_ok() {
            let list = std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize);
            for s in list.iter().filter(|s| s.ServiceStatusProcess.dwProcessId == pid) {
                let Ok(h) = OpenServiceW(m, PCWSTR(s.lpServiceName.0), SERVICE_STOP | SERVICE_QUERY_STATUS) else { continue };
                let mut st = SERVICE_STATUS::default();
                if ControlService(h, SERVICE_CONTROL_STOP, &mut st).is_ok() {
                    for _ in 0..50 {
                        if QueryServiceStatus(h, &mut st).is_err() || st.dwCurrentState == SERVICE_STOPPED {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                }
                let _ = CloseServiceHandle(h);
            }
        }
        let _ = CloseServiceHandle(m);
    }
}

/// Relance OpenPeriph en administrateur avec `args` et attend la fin. Windows demande
/// lui-même l'accord ; sans lui, rien ne se passe.
pub fn run_as_admin(args: &str) -> std::result::Result<(), String> {
    run_as_admin_for(args, 45_000).map(|_| ())
}

/// Comme `run_as_admin`, avec un délai choisi. Retourne le code de fin, `None` si le délai est dépassé.
pub fn run_as_admin_for(args: &str, ms: u32) -> std::result::Result<Option<u32>, String> {
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (exe, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    unsafe {
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(exe.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        // Recommandé par Microsoft avant ShellExecuteEx.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let r = ShellExecuteExW(&mut i);
        if com {
            CoUninitialize();
        }
        r.map_err(|e| if e.code() == ERROR_CANCELLED.to_hresult() { "tu as refusé la demande de Windows".to_string() } else { err(e) })?;
        if !i.hProcess.is_invalid() {
            let mut code = 0;
            let done = WaitForSingleObject(i.hProcess, ms) == WAIT_OBJECT_0 && GetExitCodeProcess(i.hProcess, &mut code).is_ok();
            let _ = CloseHandle(i.hProcess);
            return Ok(done.then_some(code));
        }
    }
    Ok(None)
}

fn snapshot() -> Vec<(u32, String)> {
    let mut v = vec![];
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            more = Process32NextW(h, &mut e).is_ok();
        }
        let _ = CloseHandle(h);
    }
    v
}

/// Empreinte des appareils HID branchés. Elle change au moindre branchement, même si
/// un appareil en remplace un autre entre deux vérifications.
pub fn hid_signature() -> u64 {
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut n = 0;
    unsafe {
        GetRawInputDeviceList(None, &mut n, size);
        // Un peu de marge : la liste peut grandir entre les deux appels.
        let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize + 16];
        n = list.len() as u32;
        let got = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, size);
        if got == u32::MAX {
            return 0;
        }
        let items = list.iter().take(got as usize).map(|d| {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let r = GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICENAME, Some(buf.as_mut_ptr().cast()), &mut len);
            let len = if r == u32::MAX { 0 } else { (r as usize).min(buf.len()) };
            (d.hDevice.0 as usize, String::from_utf16_lossy(&buf[..len]))
        });
        super::signature(items.collect())
    }
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Démarrage avec Windows, pour l'utilisateur courant seulement (aucun droit administrateur).
pub fn set_autostart(on: bool) -> std::result::Result<(), String> {
    unsafe {
        let mut k = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut k).ok().map_err(err)?;
        let r = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd: Vec<u8> = format!("\"{}\" --demarrage\0", exe.display()).encode_utf16().flat_map(u16::to_le_bytes).collect();
            RegSetValueExW(k, w!("OpenPeriph"), None, REG_SZ, Some(&cmd))
        } else {
            match RegDeleteValueW(k, w!("OpenPeriph")) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                e => e,
            }
        };
        let _ = RegCloseKey(k);
        r.ok().map_err(err)
    }
}

/// Reprend le démarrage automatique réglé quand l'application s'appelait Prisme.
pub fn adopt_autostart() {
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Prisme"), RRF_RT_REG_SZ, None, None, None) != ERROR_SUCCESS || set_autostart(true).is_err() {
            return;
        }
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut k).is_ok() {
            let _ = RegDeleteValueW(k, w!("Prisme"));
            let _ = RegCloseKey(k);
        }
    }
}

/// Lance winget, l'outil de Microsoft qui installe et met à jour les logiciels. Retourne son code et son texte.
pub fn winget(args: &[&str]) -> std::result::Result<(u32, String), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join(r"Microsoft\WindowsApps\winget.exe")).filter(|p| std::fs::symlink_metadata(p).is_ok());
    let Some(exe) = exe else { return Err("Il manque « Programme d'installation d'application », l'outil gratuit de Microsoft. Installe-le depuis le Microsoft Store, puis réessaie.".into()) };
    let o = std::process::Command::new(exe).args(args).stdin(std::process::Stdio::null()).creation_flags(0x0800_0000).output().map_err(|e| format!("L'outil de Microsoft ne démarre pas : {e}"))?;
    Ok((o.status.code().unwrap_or(-1) as u32, String::from_utf8_lossy(&o.stdout).into_owned()))
}

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// Racine du registre et nom de la liste où Windows note les programmes désactivés.
fn approved(p: crate::logiciels::Place) -> (HKEY, String) {
    use crate::logiciels::Place::*;
    let (root, list) = match p {
        User => (HKEY_CURRENT_USER, "Run"),
        Machine => (HKEY_LOCAL_MACHINE, "Run"),
        Machine32 => (HKEY_LOCAL_MACHINE, "Run32"),
        Folder => (HKEY_CURRENT_USER, "StartupFolder"),
        FolderAll => (HKEY_LOCAL_MACHINE, "StartupFolder"),
    };
    (root, format!(r"{APPROVED}\{list}"))
}

/// Tous les programmes qui se lancent avec Windows, sauf ceux du Microsoft Store.
pub fn startup() -> Vec<crate::logiciels::Startup> {
    use crate::logiciels::{Place, Startup};
    let on = |p: Place, name: &str| {
        let (root, key) = approved(p);
        let (mut b, mut n) = ([0u8; 64], 64u32);
        let r = unsafe { RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) };
        // Premier octet impair : désactivé. Rien de noté : actif.
        r != ERROR_SUCCESS || b[0] & 1 == 0
    };
    let mut v = vec![];
    for (p, root, key) in [(Place::User, HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run"), (Place::Machine, HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Run"), (Place::Machine32, HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run")] {
        for (name, command) in reg_values(root, key) {
            v.push(Startup { on: on(p, &name), name, command, place: p });
        }
    }
    let menu = r"Microsoft\Windows\Start Menu\Programs\Startup";
    for (p, base) in [(Place::Folder, "APPDATA"), (Place::FolderAll, "ProgramData")] {
        let Some(d) = std::env::var_os(base) else { continue };
        for e in std::fs::read_dir(Path::new(&d).join(menu)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.eq_ignore_ascii_case("desktop.ini") {
                v.push(Startup { on: on(p, &name), name, command: e.path().display().to_string(), place: p });
            }
        }
    }
    v
}

/// Active ou désactive un programme, comme le fait le Gestionnaire des tâches. Rien n'est effacé.
pub fn set_startup(p: crate::logiciels::Place, name: &str, on: bool) -> std::result::Result<(), String> {
    let (root, key) = approved(p);
    let mut b = [0u8; 12];
    b[0] = if on { 2 } else { 3 };
    if !on {
        // Date de désactivation : centaines de nanosecondes depuis 1601.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100 + 116_444_736_000_000_000);
        b[4..].copy_from_slice(&t.to_le_bytes());
    }
    unsafe {
        let mut k = HKEY::default();
        RegCreateKeyExW(root, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).ok().map_err(err)?;
        let r = RegSetValueExW(k, &HSTRING::from(name), None, REG_BINARY, Some(&b));
        let _ = RegCloseKey(k);
        r.ok().map_err(err)
    }
}

/// Noms et textes d'une clé du registre.
pub(super) fn reg_values(root: HKEY, key: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &mut h).is_err() {
            return v;
        }
        for i in 0..512 {
            let (mut name, mut data) = ([0u16; 512], vec![0u16; 4096]);
            let (mut n, mut size, mut kind) = (name.len() as u32, (data.len() * 2) as u32, 0u32);
            let r = RegEnumValueW(h, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut n, None, Some(&mut kind), Some(data.as_mut_ptr().cast()), Some(&mut size));
            if r == ERROR_NO_MORE_ITEMS {
                break;
            }
            if r.is_err() || (kind != REG_SZ.0 && kind != REG_EXPAND_SZ.0) {
                continue;
            }
            let t = String::from_utf16_lossy(&data[..size as usize / 2]);
            v.push((String::from_utf16_lossy(&name[..n as usize]), t.trim_end_matches('\0').to_string()));
        }
        let _ = RegCloseKey(h);
    }
    v
}

/// Compte les messages de la souris, sans rien savoir de ses mouvements. `hit` reçoit un compte tous les dixièmes de seconde.
pub fn mouse_packets(run: &dyn Fn() -> bool, hit: &mut dyn FnMut(u32)) -> std::result::Result<(), String> {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(plain_window), lpszClassName: w!("OpenPeriphSouris"), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("OpenPeriphSouris"), w!(""), WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).map_err(err)?;
        let want = |flags, target| RegisterRawInputDevices(&[RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: flags, hwndTarget: target }], size_of::<RAWINPUTDEVICE>() as u32);
        let r = want(RIDEV_INPUTSINK, h).map_err(err);
        let (mut n, mut from) = (0, std::time::Instant::now());
        while r.is_ok() && run() {
            MsgWaitForMultipleObjects(None, false, 20, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                n += (m.message == WM_INPUT) as u32;
                DispatchMessageW(&m);
            }
            if from.elapsed().as_millis() >= 100 {
                hit((n as f32 * 0.1 / from.elapsed().as_secs_f32()).round() as u32);
                (n, from) = (0, std::time::Instant::now());
            }
        }
        let _ = want(RIDEV_REMOVE, HWND::default());
        let _ = DestroyWindow(h);
        r
    }
}

unsafe extern "system" fn plain_window(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Tient à jour la version affichée dans « Applications installées ».
pub fn note_version(v: &str) {
    unsafe {
        let mut k = HKEY::default();
        // Absent si OpenPeriph n'a pas été installé : il n'y a alors rien à faire.
        const U: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OpenPeriph");
        let mut b = [0u16; 512];
        let mut n = size_of_val(&b) as u32;
        let _ = RegGetValueW(HKEY_CURRENT_USER, U, w!("DisplayIcon"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n));
        let installed = String::from_utf16_lossy(&b).trim_end_matches('\0').to_lowercase();
        // Une copie portable ne change pas la version de celle qui est installée.
        if std::env::current_exe().map_or(true, |e| e.to_string_lossy().to_lowercase() != installed) {
            return;
        }
        if RegOpenKeyExW(HKEY_CURRENT_USER, U, None, KEY_SET_VALUE, &mut k).is_ok() {
            let b: Vec<u8> = format!("{v}\0").encode_utf16().flat_map(u16::to_le_bytes).collect();
            let _ = RegSetValueExW(k, w!("DisplayVersion"), None, REG_SZ, Some(&b));
            let _ = RegCloseKey(k);
        }
    }
}

pub fn autostart_enabled() -> Option<bool> {
    unsafe { Some(RegGetValueW(HKEY_CURRENT_USER, RUN, w!("OpenPeriph"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS) }
}

/// Faux si OpenPeriph tourne déjà ; sa fenêtre est alors ramenée à l'avant.
/// `wait` : laisse quinze secondes à l'ancien OpenPeriph pour se fermer.
pub fn single_instance(wait: bool) -> bool {
    unsafe {
        let start = std::time::Instant::now();
        let (m, taken) = loop {
            let m = CreateMutexW(None, false, w!("Local\\OpenPeriph-instance-unique"));
            let taken = m.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS;
            if !(taken && wait) || start.elapsed().as_secs() >= 15 {
                break (m, taken);
            }
            if let Ok(h) = m {
                let _ = CloseHandle(h);
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        };
        if taken {
            if let Ok(h) = FindWindowW(None, w!("OpenPeriph")) {
                let _ = ShowWindow(h, SW_SHOW);
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
            }
            return false;
        }
        // L'application s'appelait Prisme jusqu'à la 1.4. Son verrou est pris aussi : deux
        // programmes ne doivent jamais parler ensemble aux mêmes appareils.
        // Deux secondes de patience : un programme qui se ferme lâche ses verrous un à un.
        let start = std::time::Instant::now();
        let old = loop {
            let m = CreateMutexW(None, false, w!("Local\\Prisme-instance-unique"));
            if !(m.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS) {
                break m;
            }
            if let Ok(h) = m {
                let _ = CloseHandle(h);
            }
            if start.elapsed().as_secs() >= 2 {
                fatal("Prisme, l'ancien nom d'OpenPeriph, est encore ouvert.\n\nFerme-le avec son icône près de l'horloge, puis rouvre OpenPeriph.");
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        };
        // Les verrous doivent vivre aussi longtemps que le programme.
        std::mem::forget(m);
        std::mem::forget(old);
        true
    }
}

pub fn open_path(p: &Path) {
    let _ = std::process::Command::new("explorer").arg(p).spawn();
}

pub fn fatal(msg: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(msg), w!("OpenPeriph"), MB_OK | MB_ICONERROR);
    }
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn remember_window(h: isize) {
    WINDOW.store(h, Ordering::Relaxed);
}

pub fn window_shown() -> bool {
    let h = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    h.0.is_null() || unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
}

/// Rend la fenêtre invisible même « affichée » : évite un éclair au démarrage caché.
pub fn cloak(on: bool) {
    let h = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    let v = BOOL::from(on);
    if !h.0.is_null() {
        let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, (&raw const v).cast(), size_of::<BOOL>() as u32) };
    }
}

/// Affiche ou cache la fenêtre directement : ça marche aussi quand
/// l'interface dort et ne traite plus ses propres commandes.
pub fn show_window(show: bool) {
    let h = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    if h.0.is_null() {
        return;
    }
    unsafe {
        if show {
            let _ = ShowWindow(h, SW_SHOW);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        } else {
            let _ = ShowWindow(h, SW_HIDE);
            // Une demande de dessin restée en attente ferait tourner la boucle à vide.
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if !window_shown() {
                    let h = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
                    let _ = RedrawWindow(Some(h), None, None, RDW_VALIDATE | RDW_NOINTERNALPAINT | RDW_NOERASE);
                }
            });
        }
    }
}

/// Réduit l'écran principal à 32 × 18 pixels.
pub fn capture_screen(out: &mut Vec<Rgb>) -> bool {
    unsafe {
        let (w, h) = (SCREEN_W as i32, SCREEN_H as i32);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let ok = StretchBlt(mem, 0, 0, w, h, Some(screen), 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), SRCCOPY).as_bool();
        SelectObject(mem, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = [0u32; SCREEN_W * SCREEN_H];
        let n = GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if ok && n == h {
            *out = px.iter().map(|p| Rgb::new((p >> 16) as u8, (p >> 8) as u8, *p as u8)).collect();
        }
        ok && n == h
    }
}

/// Son spatial (Windows Sonic, Dolby Atmos, DTS) actif sur cette sortie ?
pub fn spatial_active(id: &str) -> Option<bool> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let c: ISpatialAudioClient = en.GetDevice(&HSTRING::from(id)).ok()?.Activate(CLSCTX_ALL, None).ok()?;
        // Sans format spatial choisi, Windows n'offre aucun objet sonore.
        c.GetMaxDynamicObjectCount().ok().map(|n| n > 0)
    }
}

/// Joue un petit bruit tour à tour dans les sept enceintes virtuelles d'un son 7.1.
pub fn surround_test(id: &str, run: &dyn Fn() -> bool, step: &mut dyn FnMut(usize)) -> std::result::Result<(), String> {
    use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
        let client: IAudioClient = en.GetDevice(&HSTRING::from(id)).map_err(err)?.Activate(CLSCTX_ALL, None).map_err(err)?;
        let fmt = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX { wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16, nChannels: 8, nSamplesPerSec: 48000, nAvgBytesPerSec: 48000 * 32, nBlockAlign: 32, wBitsPerSample: 32, cbSize: 22 },
            Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 32 },
            dwChannelMask: 0x63F,
            SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &fmt.Format, None).map_err(err)?;
        let size = client.GetBufferSize().map_err(err)?;
        let out: IAudioRenderClient = client.GetService().map_err(err)?;
        client.Start().map_err(err)?;
        let mut t = 0usize;
        let mut noise = crate::platform::Noise::default();
        while run() && t < crate::platform::TOUR.len() * crate::platform::STEP {
            let free = (size - client.GetCurrentPadding().map_err(err)?) as usize;
            if free > 0 {
                let p = out.GetBuffer(free as u32).map_err(err)? as *mut f32;
                noise.fill(&mut t, std::slice::from_raw_parts_mut(p, free * 8));
                out.ReleaseBuffer(free as u32, 0).map_err(err)?;
            }
            step((t / crate::platform::STEP).min(crate::platform::TOUR.len() - 1));
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        let _ = client.Stop();
        Ok(())
    }
}

/// Écoute ce que joue le PC, ou le micro si `mic`, tant que `run` est vrai. Rien n'est enregistré.
pub fn listen(mic: bool, run: &dyn Fn() -> bool, samples: &mut dyn FnMut(&[f32], f32)) -> std::result::Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let (flow, flags) = if mic { (eCapture, 0) } else { (eRender, AUDCLNT_STREAMFLAGS_LOOPBACK) };
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
        let dev = en.GetDefaultAudioEndpoint(flow, eConsole).map_err(err)?;
        let id = dev.GetId().map_err(err)?;
        let current = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as _));
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(err)?;
        let fmt = client.GetMixFormat().map_err(err)?;
        let f = *fmt;
        let (channels, bits, rate) = (f.nChannels as usize, f.wBitsPerSample, f.nSamplesPerSec as f32);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, fmt, None);
        CoTaskMemFree(Some(fmt as _));
        init.map_err(err)?;
        if bits != 32 || channels == 0 {
            return Err(format!("format audio non géré ({bits} bits)"));
        }
        let cap: IAudioCaptureClient = client.GetService().map_err(err)?;
        client.Start().map_err(err)?;
        let mut mono = Vec::new();
        let (mut ticks, mut quiet) = (0u32, 0u32);
        while run() {
            std::thread::sleep(std::time::Duration::from_millis(15));
            mono.clear();
            while cap.GetNextPacketSize().map_err(err)? > 0 {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut data, &mut n, &mut flags, None, None).map_err(err)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                    let s = std::slice::from_raw_parts(data as *const f32, n as usize * channels);
                    mono.extend(s.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32));
                } else {
                    mono.resize(mono.len() + n as usize, 0.0);
                }
                cap.ReleaseBuffer(n).map_err(err)?;
            }
            // Sans son, Windows n'envoie plus rien : après un court instant, c'est du silence.
            quiet = if mono.is_empty() { quiet + 1 } else { 0 };
            if quiet == 0 || quiet > 6 {
                samples(&mono, rate);
            }
            // La sortie par défaut a changé (casque branché) : on recommence avec la nouvelle.
            ticks += 1;
            if ticks % 130 == 0 {
                if let Ok(d) = en.GetDefaultAudioEndpoint(flow, eConsole) {
                    if let Ok(i) = d.GetId() {
                        let now = i.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(i.0 as _));
                        if now != current {
                            break;
                        }
                    }
                }
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn GetMixFormat(&self) -> HRESULT;
    unsafe fn GetDeviceFormat(&self) -> HRESULT;
    unsafe fn ResetDeviceFormat(&self) -> HRESULT;
    unsafe fn SetDeviceFormat(&self) -> HRESULT;
    unsafe fn GetProcessingPeriod(&self) -> HRESULT;
    unsafe fn SetProcessingPeriod(&self) -> HRESULT;
    unsafe fn GetShareMode(&self) -> HRESULT;
    unsafe fn SetShareMode(&self) -> HRESULT;
    unsafe fn GetPropertyValue(&self) -> HRESULT;
    unsafe fn SetPropertyValue(&self) -> HRESULT;
    unsafe fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    unsafe fn SetEndpointVisibility(&self) -> HRESULT;
}

/// Interface de Windows qui range chaque application sur une sortie : celle qu'emploie la page « Mélangeur de
/// volume » des Paramètres. Microsoft ne la documente pas ; sa forme vient d'EarTrumpet (licence MIT).
macro_rules! audio_policy_shape {
    ($name:ident, $id:literal) => {
        #[interface($id)]
        unsafe trait $name: IUnknown {
            // Les trois premières places de toute interface WinRT.
            unsafe fn GetIids(&self) -> HRESULT;
            unsafe fn GetRuntimeClassName(&self) -> HRESULT;
            unsafe fn GetTrustLevel(&self) -> HRESULT;
            unsafe fn X1(&self) -> HRESULT;
            unsafe fn X2(&self) -> HRESULT;
            unsafe fn X3(&self) -> HRESULT;
            unsafe fn X4(&self) -> HRESULT;
            unsafe fn X5(&self) -> HRESULT;
            unsafe fn X6(&self) -> HRESULT;
            unsafe fn X7(&self) -> HRESULT;
            unsafe fn X8(&self) -> HRESULT;
            unsafe fn X9(&self) -> HRESULT;
            unsafe fn X10(&self) -> HRESULT;
            unsafe fn X11(&self) -> HRESULT;
            unsafe fn X12(&self) -> HRESULT;
            unsafe fn X13(&self) -> HRESULT;
            unsafe fn X14(&self) -> HRESULT;
            unsafe fn X15(&self) -> HRESULT;
            unsafe fn X16(&self) -> HRESULT;
            unsafe fn X17(&self) -> HRESULT;
            unsafe fn X18(&self) -> HRESULT;
            unsafe fn X19(&self) -> HRESULT;
            unsafe fn SetPersisted(&self, pid: u32, flow: EDataFlow, role: ERole, id: *mut std::ffi::c_void) -> HRESULT;
            unsafe fn GetPersisted(&self, pid: u32, flow: EDataFlow, role: ERole, id: *mut *mut std::ffi::c_void) -> HRESULT;
        }
    };
}
// Windows 11 et Windows 10 à partir de 21H2, puis les versions d'avant.
audio_policy_shape!(IAppAudioNew, "ab3d4648-e242-459f-b02f-541c70306324");
audio_policy_shape!(IAppAudioOld, "2a59116d-6c4f-45e0-a74f-707e3fef9258");

enum AppAudio {
    New(IAppAudioNew),
    Old(IAppAudioOld),
}

const APP_OUT: (&str, &str) = (r"\\?\SWD#MMDEVAPI#", "#{e6327cad-dcec-4949-ae8a-991e976a79d2}");

fn audio_policy() -> Option<AppAudio> {
    use windows::Win32::System::WinRT::RoGetActivationFactory;
    let class = h!("Windows.Media.Internal.AudioPolicyConfig");
    unsafe { RoGetActivationFactory(class).map(AppAudio::New).or_else(|_| RoGetActivationFactory(class).map(AppAudio::Old)).ok() }
}

impl AppAudio {
    /// Sortie choisie pour ce programme ; `None` : celle du PC.
    fn get(&self, pid: u32) -> Option<String> {
        let mut h = std::mem::ManuallyDrop::new(HSTRING::new());
        let p = &mut *h as *mut HSTRING as *mut *mut std::ffi::c_void;
        let r = unsafe {
            match self {
                AppAudio::New(x) => x.GetPersisted(pid, eRender, eMultimedia, p),
                AppAudio::Old(x) => x.GetPersisted(pid, eRender, eMultimedia, p),
            }
        };
        let t = std::mem::ManuallyDrop::into_inner(h).to_string();
        r.is_ok().then_some(())?;
        Some(t.strip_prefix(APP_OUT.0)?.strip_suffix(APP_OUT.1)?.to_string())
    }
    fn set(&self, pid: u32, id: &str) -> std::result::Result<(), String> {
        let t = if id.is_empty() { HSTRING::new() } else { HSTRING::from(format!("{}{id}{}", APP_OUT.0, APP_OUT.1)) };
        for role in [eMultimedia, eConsole] {
            // La poignée reste à nous : Windows en fait sa propre copie.
            unsafe {
                let p: *mut std::ffi::c_void = std::mem::transmute_copy(&t);
                match self {
                    AppAudio::New(x) => x.SetPersisted(pid, eRender, role, p),
                    AppAudio::Old(x) => x.SetPersisted(pid, eRender, role, p),
                }
                .ok()
                .map_err(err)?;
            }
        }
        Ok(())
    }
}

/// Image de la webcam en direct (Media Foundation). Les fonctions sont chargées à
/// la demande : OpenPeriph démarre donc aussi sur les Windows « N », qui ne les ont pas.
pub fn camera_preview(name: &str, run: &dyn Fn() -> bool, show: &mut dyn FnMut(Picture)) -> std::result::Result<(), String> {
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type NewAttr = unsafe extern "system" fn(*mut *mut std::ffi::c_void, u32) -> HRESULT;
    type NewType = unsafe extern "system" fn(*mut *mut std::ffi::c_void) -> HRESULT;
    type Enum = unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT;
    type Reader = unsafe extern "system" fn(*mut std::ffi::c_void, *mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT;
    unsafe {
        let load = |dll: PCWSTR, f: PCSTR| -> std::result::Result<unsafe extern "system" fn() -> isize, String> {
            let h = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| "Media Foundation n'est pas installé sur ce Windows".to_string())?;
            GetProcAddress(h, f).ok_or_else(|| "Media Foundation est incomplet".to_string())
        };
        let startup: Startup = std::mem::transmute(load(w!("mfplat.dll"), s!("MFStartup"))?);
        let new_attr: NewAttr = std::mem::transmute(load(w!("mfplat.dll"), s!("MFCreateAttributes"))?);
        let new_type: NewType = std::mem::transmute(load(w!("mfplat.dll"), s!("MFCreateMediaType"))?);
        let enumerate: Enum = std::mem::transmute(load(w!("mf.dll"), s!("MFEnumDeviceSources"))?);
        let new_reader: Reader = std::mem::transmute(load(w!("mfreadwrite.dll"), s!("MFCreateSourceReaderFromMediaSource"))?);
        let attrs = |n: u32| -> std::result::Result<IMFAttributes, String> {
            let mut p = std::ptr::null_mut();
            new_attr(&mut p, n).ok().map_err(err)?;
            Ok(IMFAttributes::from_raw(p))
        };

        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        startup(0x0002_0070, 0).ok().map_err(err)?;
        let a = attrs(1)?;
        a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).map_err(err)?;
        let (mut list, mut n) = (std::ptr::null_mut(), 0u32);
        enumerate(a.as_raw(), &mut list, &mut n).ok().map_err(err)?;
        let mut found = None;
        for i in 0..n as usize {
            let Some(act) = (*list.add(i)).take() else { continue };
            let mut buf = [0u16; 256];
            let mut len = 0;
            let _ = act.GetString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut buf, Some(&mut len));
            if found.is_none() && String::from_utf16_lossy(&buf[..len as usize]) == name {
                found = Some(act);
            }
        }
        if !list.is_null() {
            CoTaskMemFree(Some(list.cast()));
        }
        let src: IMFMediaSource = found.ok_or("webcam introuvable")?.ActivateObject().map_err(err)?;
        let opt = attrs(1)?;
        opt.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(err)?;
        let mut p = std::ptr::null_mut();
        new_reader(src.as_raw(), opt.as_raw(), &mut p).ok().map_err(err)?;
        let reader = IMFSourceReader::from_raw(p);
        let result = (|| -> std::result::Result<(), String> {
            let mut p = std::ptr::null_mut();
            new_type(&mut p).ok().map_err(err)?;
            let ty = IMFMediaType::from_raw(p);
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(err)?;
            const VIDEO: u32 = 0xFFFF_FFFC;
            reader.SetCurrentMediaType(VIDEO, None, &ty).map_err(err)?;
            let cur = reader.GetCurrentMediaType(VIDEO).map_err(err)?;
            let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(err)?;
            let (w, h) = ((size >> 32) as usize, size as u32 as usize);
            let flipped = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(false, |s| (s as i32) < 0);
            if w == 0 || h == 0 {
                return Err("format d'image inconnu".into());
            }
            // L'aperçu n'a pas besoin de plus de 640 pixels de large.
            let k = w.div_ceil(640);
            while run() {
                let (mut flags, mut sample) = (0u32, None);
                reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(err)?;
                if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                    return Err("la webcam s'est arrêtée".into());
                }
                let Some(sample) = sample else { continue };
                let b = sample.ConvertToContiguousBuffer().map_err(err)?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                b.Lock(&mut data, None, Some(&mut len)).map_err(err)?;
                if len as usize >= w * h * 4 {
                    let px = std::slice::from_raw_parts(data, w * h * 4);
                    let (pw, ph) = (w / k, h / k);
                    let mut rgb = Vec::with_capacity(pw * ph * 3);
                    for y in 0..ph {
                        let row = if flipped { h - 1 - y * k } else { y * k };
                        for x in 0..pw {
                            let i = (row * w + x * k) * 4;
                            rgb.extend_from_slice(&[px[i + 2], px[i + 1], px[i]]);
                        }
                    }
                    show(Picture { width: pw, height: ph, rgb });
                }
                let _ = b.Unlock();
            }
            Ok(())
        })();
        drop(reader);
        let _ = src.Shutdown();
        result
    }
}

struct Cam {
    name: String,
    /// Numéros USB (0 si la caméra n'est pas en USB).
    ids: (u16, u16),
    f: IBaseFilter,
}

/// Réglages que DirectShow ne montre pas : (nom, note, choix, valeurs, famille, numéro).
type KsChoice = (&'static str, &'static str, &'static [&'static str], &'static [i32], GUID, u32);
const KS_CHOICES: &[KsChoice] = &[
    ("Anti-scintillement", "Selon le courant : 60 Hz en Amérique du Nord, 50 Hz en Europe.", &["Non", "50 Hz", "60 Hz", "Automatique"], &[0, 1, 2, 3], PROPSETID_VIDCAP_VIDEOPROCAMP, 13),
    ("Ralentir dans le noir", "Oui : image plus claire, mais moins fluide. Non : garde ses 30 images par seconde.", &["Non", "Oui"], &[0, 1], PROPSETID_VIDCAP_CAMERACONTROL, 19),
];

/// Une valeur simple d'une webcam : lire (`set` vide) ou écrire.
fn ks_value(f: &IBaseFilter, family: GUID, id: u32, set: Option<i32>) -> Result<i32> {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Value {
        family: GUID,
        id: u32,
        flags: u32,
        value: i32,
        mode: u32,
        caps: u32,
    }
    let mut v = Value { family, id, flags: if set.is_some() { KSPROPERTY_TYPE_SET } else { KSPROPERTY_TYPE_GET }, value: set.unwrap_or(0), mode: MANUAL as u32, caps: 0 };
    let (q, n, mut got) = (v, size_of::<Value>() as u32, 0);
    unsafe { f.cast::<IKsControl>()?.KsProperty(&raw const q as _, n, &raw mut v as _, n, &mut got)? };
    Ok(v.value)
}

/// Une unité cachée d'une webcam. Le bon nœud est le premier qui répond à cette famille.
struct Hidden<'a> {
    f: &'a IBaseFilter,
    e: &'static crate::webcam::Extra,
}

impl Hidden<'_> {
    fn call(&self, node: u32, set: Option<&[u8]>) -> Option<Vec<u8>> {
        #[repr(C)]
        struct Ask {
            family: GUID,
            id: u32,
            flags: u32,
            node: u32,
            reserved: u32,
        }
        let ask = Ask {
            family: GUID::from_u128(self.e.unit),
            id: self.e.selector,
            flags: KSPROPERTY_TYPE_TOPOLOGY | if set.is_some() { KSPROPERTY_TYPE_SET } else { KSPROPERTY_TYPE_GET },
            node,
            reserved: 0,
        };
        let mut b = set.map_or(vec![0; self.e.len], <[u8]>::to_vec);
        let mut got = 0;
        let mut say = |c: IKsControl| unsafe { c.KsProperty(&raw const ask as _, size_of::<Ask>() as u32, b.as_mut_ptr() as _, b.len() as u32, &mut got) };
        // Par le nœud lui-même, sinon par la caméra : les pilotes n'acceptent pas tous les deux.
        let mut r = self.node(node).map(&mut say).unwrap_or(Err(E_FAIL.into()));
        if r.is_err() {
            r = say(self.f.cast().ok()?);
        }
        (r.is_ok() && (set.is_some() || got as usize == b.len())).then_some(b)
    }

    fn node(&self, i: u32) -> Option<IKsControl> {
        let mut p = std::ptr::null_mut();
        unsafe {
            self.f.cast::<IKsTopologyInfo>().ok()?.CreateNodeInstance(i, &IKsControl::IID, &mut p).ok()?;
            (!p.is_null()).then(|| IKsControl::from_raw(p))
        }
    }

    /// Le nœud qui répond, et ce qu'il dit.
    fn find(&self) -> Option<(u32, Vec<u8>)> {
        let t = self.f.cast::<IKsTopologyInfo>().ok()?;
        let n = unsafe { t.NumNodes() }.ok()?.min(64);
        (0..n).filter(|i| unsafe { t.get_NodeType(*i) }.is_ok_and(|g| g == KSNODETYPE_DEV_SPECIFIC)).find_map(|i| Some((i, self.call(i, None)?)))
    }
}

/// Réglages webcam (DirectShow) et volumes (Core Audio). À utiliser depuis un seul fil.
pub struct Media {
    filters: Vec<Cam>,
    en: Option<IMMDeviceEnumerator>,
}

const PROC_AMP: &[(&str, i32)] = &[
    ("Luminosité", 0),
    ("Contraste", 1),
    ("Teinte", 2),
    ("Saturation", 3),
    ("Netteté", 4),
    ("Gamma", 5),
    ("Balance des blancs", 7),
    ("Compensation du contre-jour", 8),
    ("Gain", 9),
];
const CAM_CTL: &[(&str, i32)] = &[
    ("Zoom", 3),
    ("Exposition", 4),
    ("Mise au point", 6),
    ("Cadrage horizontal", 0),
    ("Cadrage vertical", 1),
];
const AUTO: i32 = 1;
const MANUAL: i32 = 2;

impl Media {
    pub fn new() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Self { filters: vec![], en: CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
        }
    }

    fn load_filters(&mut self) -> Result<()> {
        self.filters.clear();
        unsafe {
            let de: ICreateDevEnum = CoCreateInstance(&CLSID_SystemDeviceEnum, None, CLSCTX_INPROC_SERVER)?;
            let mut em: Option<IEnumMoniker> = None;
            de.CreateClassEnumerator(&CLSID_VideoInputDeviceCategory, &mut em, 0)?;
            let Some(em) = em else { return Ok(()) }; // aucune caméra
            loop {
                let mut m = [None];
                if em.Next(&mut m, None) != S_OK {
                    break;
                }
                let Some(m) = m[0].take() else { break };
                let read = |k: PCWSTR| {
                    let bag = m.BindToStorage::<_, _, IPropertyBag>(None, None).ok()?;
                    let mut v = VARIANT::default();
                    bag.Read(k, &mut v, None).ok()?;
                    Some(BSTR::try_from(&v).ok()?.to_string())
                };
                let name = read(w!("FriendlyName")).unwrap_or_else(|| "Caméra".into());
                let ids = read(w!("DevicePath")).and_then(|p| crate::webcam::ids(&p)).unwrap_or_default();
                if let Ok(f) = m.BindToObject::<_, _, IBaseFilter>(None, None) {
                    self.filters.push(Cam { name, ids, f });
                }
            }
        }
        Ok(())
    }

    pub fn cameras(&mut self) -> Vec<Camera> {
        let _ = self.load_filters();
        self.filters
            .iter()
            .map(|Cam { name, ids, f }| {
                let mut controls = vec![];
                unsafe {
                    if let Ok(p) = f.cast::<IAMVideoProcAmp>() {
                        for &(n, id) in PROC_AMP {
                            let (mut lo, mut hi, mut st, mut df, mut caps, mut v, mut fl) = (0, 0, 0, 0, 0, 0, 0);
                            if p.GetRange(id, &mut lo, &mut hi, &mut st, &mut df, &mut caps).is_ok() && p.Get(id, &mut v, &mut fl).is_ok() {
                                push(&mut controls, n, lo, hi, st, df, caps, v, fl);
                            }
                        }
                    }
                    if let Ok(p) = f.cast::<IAMCameraControl>() {
                        for &(n, id) in CAM_CTL {
                            let (mut lo, mut hi, mut st, mut df, mut caps, mut v, mut fl) = (0, 0, 0, 0, 0, 0, 0);
                            if p.GetRange(id, &mut lo, &mut hi, &mut st, &mut df, &mut caps).is_ok() && p.Get(id, &mut v, &mut fl).is_ok() {
                                push(&mut controls, n, lo, hi, st, df, caps, v, fl);
                            }
                        }
                    }
                }
                for &(name, note, choices, values, family, id) in KS_CHOICES {
                    if let Ok(v) = ks_value(f, family, id, None) {
                        let value = values.iter().position(|x| *x == v).map_or(-1, |i| i as i32);
                        controls.push(CamControl { choices, note, ..plain(name, 0, choices.len() as i32 - 1, value) });
                    }
                }
                for e in crate::webcam::extras(ids.0, ids.1, name) {
                    // Deux générations d'un même réglage : la première qui répond suffit.
                    if controls.iter().any(|c: &CamControl| c.name == e.name) {
                        continue;
                    }
                    if let Some((_, now)) = (Hidden { f, e }).find() {
                        let (lo, hi) = e.range();
                        controls.push(CamControl { choices: e.choices, note: e.note, ..plain(e.name, lo, hi, e.read(&now).unwrap_or(-1)) });
                    }
                }
                Camera { name: name.clone(), controls }
            })
            .collect()
    }

    pub fn set_camera(&mut self, cam: usize, control: &str, value: i32, auto: bool) -> std::result::Result<(), String> {
        let Cam { name, ids, f } = self.filters.get(cam).ok_or("webcam débranchée")?;
        let flag = if auto { AUTO } else { MANUAL };
        unsafe {
            if let Some((_, id)) = PROC_AMP.iter().find(|c| c.0 == control) {
                f.cast::<IAMVideoProcAmp>().and_then(|p| p.Set(*id, value, flag)).map_err(err)
            } else if let Some((_, id)) = CAM_CTL.iter().find(|c| c.0 == control) {
                f.cast::<IAMCameraControl>().and_then(|p| p.Set(*id, value, flag)).map_err(err)
            } else if let Some(k) = KS_CHOICES.iter().find(|k| k.0 == control) {
                let v = *k.3.get(value as usize).ok_or("choix inconnu")?;
                ks_value(f, k.4, k.5, Some(v)).map_err(err)?;
                match ks_value(f, k.4, k.5, None) {
                    Ok(now) if now != v => Err("la caméra a gardé son réglage".into()),
                    _ => Ok(()),
                }
            } else {
                let mut why = "réglage inconnu";
                for e in crate::webcam::extras(ids.0, ids.1, name).filter(|e| e.name == control) {
                    let h = Hidden { f, e };
                    let Some((node, now)) = h.find() else { continue };
                    let msgs = e.write(&now, value).ok_or("choix inconnu")?;
                    if !msgs.iter().all(|m| h.call(node, Some(m)).is_some()) {
                        why = "la caméra a refusé";
                        continue;
                    }
                    // Les caméras qui savent se relire doivent confirmer.
                    if e.read(&now).is_some() && h.call(node, None).and_then(|d| e.read(&d)).is_some_and(|v| v != value) {
                        why = "la caméra a gardé son réglage";
                        continue;
                    }
                    return Ok(());
                }
                Err(why.into())
            }
        }
    }

    pub fn endpoints(&mut self) -> Vec<Endpoint> {
        let Some(en) = &self.en else { return vec![] };
        let mut out = vec![];
        unsafe {
            for (flow, input) in [(eRender, false), (eCapture, true)] {
                let text = |p: PWSTR| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as _));
                    s
                };
                let default = en.GetDefaultAudioEndpoint(flow, eConsole).and_then(|d| d.GetId()).map(text).unwrap_or_default();
                let Ok(list) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { continue };
                for i in 0..list.GetCount().unwrap_or(0) {
                    let r = (|| -> Result<Endpoint> {
                        let d = list.Item(i)?;
                        let id = text(d.GetId()?);
                        let key = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
                        let v = d.OpenPropertyStore(STGM_READ)?.GetValue(&key)?;
                        let inner = &v.Anonymous.Anonymous;
                        let name = if inner.vt == VT_LPWSTR { inner.Anonymous.pwszVal.to_string().unwrap_or_default() } else { "Appareil audio".into() };
                        let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
                        Ok(Endpoint {
                            default: id == default,
                            id,
                            name,
                            input,
                            volume: v.GetMasterVolumeLevelScalar()?,
                            muted: v.GetMute()?.as_bool(),
                            peak: d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).and_then(|m| m.GetPeakValue()).unwrap_or(0.0),
                        })
                    })();
                    out.extend(r);
                }
            }
        }
        out.sort_by_key(|e| (e.input, !e.default));
        out
    }

    /// Applications qui utilisent le son, sur toutes les sorties. `f` reçoit le nom, le programme et le volume.
    fn each_session(&self, f: &mut dyn FnMut(String, u32, bool, &ISimpleAudioVolume)) -> Result<()> {
        let en = self.en.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
        unsafe {
            let outs = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for k in 0..outs.GetCount()? {
                let Ok(m) = outs.Item(k).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
                let Ok(list) = m.GetSessionEnumerator() else { continue };
                for i in 0..list.GetCount().unwrap_or(0) {
                    let Ok(c) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                    let state = c.GetState();
                    if state == Ok(AudioSessionStateExpired) {
                        continue;
                    }
                    let pid = c.GetProcessId().unwrap_or(0);
                    let name = if c.IsSystemSoundsSession() == S_OK {
                        "Sons système".to_string()
                    } else {
                        exe_name(pid).map(|n| n.trim_end_matches(".exe").to_string()).unwrap_or_else(|| "Application".into())
                    };
                    if let Ok(v) = c.cast::<ISimpleAudioVolume>() {
                        f(name, pid, state == Ok(AudioSessionStateActive), &v);
                    }
                }
            }
        }
        Ok(())
    }

    /// Une ligne par application, même si elle joue à plusieurs endroits.
    pub fn sessions(&mut self) -> Vec<Session> {
        let mut out: Vec<(bool, Session)> = vec![];
        let _ = self.each_session(&mut |name, pid, active, v| {
            let (volume, muted) = unsafe { (v.GetMasterVolume().unwrap_or(1.0), v.GetMute().is_ok_and(|m| m.as_bool())) };
            match out.iter_mut().find(|x| x.1.name == name) {
                Some(x) => {
                    if !x.1.pids.contains(&pid) {
                        x.1.pids.push(pid);
                    }
                    // Celle qui joue vraiment donne le volume.
                    if active && !x.0 {
                        (x.0, x.1.volume, x.1.muted) = (true, volume, muted);
                    }
                }
                None => out.push((active, Session { id: name.clone(), name, volume, muted, pids: vec![pid], out: None })),
            }
        });
        let policy = audio_policy();
        let mut out: Vec<Session> = out.into_iter().map(|x| x.1).collect();
        for s in out.iter_mut().filter(|s| s.pids[0] != 0) {
            s.out = policy.as_ref().and_then(|p| p.get(s.pids[0]));
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }

    pub fn set_session(&mut self, id: &str, volume: f32, muted: bool) -> std::result::Result<(), String> {
        self.each_session(&mut |name, _, _, v| {
            if name == id {
                unsafe {
                    let _ = v.SetMasterVolume(volume.clamp(0.0, 1.0), std::ptr::null());
                    let _ = v.SetMute(muted, std::ptr::null());
                }
            }
        })
        .map_err(err)
    }

    /// Envoie une application sur une sortie. Vide : celle du PC. Windows le retient pour ce programme.
    pub fn set_app_output(&mut self, pids: &[u32], id: &str) -> std::result::Result<(), String> {
        let p = audio_policy().ok_or("ce Windows ne sait pas le faire")?;
        pids.iter().filter(|x| **x != 0).try_for_each(|x| p.set(*x, id))
    }

    /// Change l'appareil par défaut. Windows n'offre pas de fonction officielle ;
    /// celle-ci est la même qu'utilisent SoundSwitch et EarTrumpet.
    pub fn set_default(&mut self, id: &str) -> std::result::Result<(), String> {
        unsafe {
            let p: IPolicyConfig = CoCreateInstance(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL).map_err(err)?;
            let id = HSTRING::from(id);
            for role in [eConsole, eMultimedia, eCommunications] {
                p.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok().map_err(err)?;
            }
        }
        Ok(())
    }

    fn volume(&self, id: &str) -> Result<IAudioEndpointVolume> {
        let en = self.en.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
        unsafe { en.GetDevice(&HSTRING::from(id))?.Activate(CLSCTX_ALL, None) }
    }
    pub fn set_volume(&mut self, id: &str, v: f32) -> std::result::Result<(), String> {
        unsafe { self.volume(id).and_then(|e| e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null())).map_err(err) }
    }
    pub fn set_mute(&mut self, id: &str, m: bool) -> std::result::Result<(), String> {
        unsafe { self.volume(id).and_then(|e| e.SetMute(m, std::ptr::null())).map_err(err) }
    }
}

fn plain(name: &'static str, min: i32, max: i32, value: i32) -> CamControl {
    CamControl { name, min, max, step: 1, default: -1, value, auto: false, can_auto: false, can_manual: true, choices: &[], note: "" }
}

#[allow(clippy::too_many_arguments)]
fn push(v: &mut Vec<CamControl>, name: &'static str, min: i32, max: i32, step: i32, default: i32, caps: i32, value: i32, flags: i32) {
    if max > min {
        v.push(CamControl {
            name,
            min,
            max,
            step: step.max(1),
            default,
            value: value.clamp(min, max),
            auto: flags & AUTO != 0,
            can_auto: caps & AUTO != 0,
            can_manual: caps & MANUAL != 0,
            choices: &[],
            note: "",
        });
    }
}

// ------------------------------------------------- Touches reprogrammées

/// Marque nos propres frappes, pour ne jamais y réagir.
pub(super) const MARK: usize = 0x5052_4953;

fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2C | 0x2D | 0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5 | 0xA6..=0xB7)
}

fn send(list: &[INPUT]) {
    unsafe { SendInput(list, size_of::<INPUT>() as i32) };
}

pub(super) fn key_input(vk: u16, down: bool) -> INPUT {
    let mut f = KEYBD_EVENT_FLAGS(0);
    if !down {
        f |= KEYEVENTF_KEYUP;
    }
    if is_extended(vk) || vk == keymap::PAD_ENTER || vk >= keymap::UNKNOWN && vk & 0x100 != 0 {
        f |= KEYEVENTF_EXTENDEDKEY;
    }
    // Une touche sans nom s'envoie par son code de balayage.
    if vk >= keymap::UNKNOWN {
        return INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: vk & 0xFF, dwFlags: f | KEYEVENTF_SCANCODE, time: 0, dwExtraInfo: MARK } } };
    }
    let vk = vk & 0xFF;
    // Certains jeux lisent le code de balayage plutôt que la touche.
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: f, time: 0, dwExtraInfo: MARK } } }
}

pub struct RealKeys;

/// L'utilisateur accepte-t-il les macros en plein écran ?
static IN_GAME_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn allow_in_game(ok: bool) {
    IN_GAME_OK.store(ok, Ordering::Relaxed);
}

/// Relu juste avant chaque frappe : pas une seule touche ne doit atteindre un jeu sans accord.
fn blocked() -> bool {
    !IN_GAME_OK.load(Ordering::Relaxed) && fullscreen()
}

impl crate::macros::Keys for RealKeys {
    fn key(&self, vk: u16, down: bool) {
        // Un relâchement passe toujours : une touche ne doit jamais rester coincée.
        if down && blocked() {
            return;
        }
        send(&[key_input(vk, down)]);
    }
    fn text(&self, t: &str) {
        for c in t.chars() {
            if blocked() {
                return;
            }
            match c {
                '\n' => send(&[key_input(0x0D, true), key_input(0x0D, false)]),
                '\r' => {}
                _ => {
                    let mut b = [0u16; 2];
                    for u in c.encode_utf16(&mut b) {
                        let i = |up: bool| INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: *u, dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE }, time: 0, dwExtraInfo: MARK },
                            },
                        };
                        send(&[i(false), i(true)]);
                    }
                }
            }
            // Trop vite, certains programmes perdent des lettres.
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }
    fn pause(&self, d: std::time::Duration) {
        std::thread::sleep(d);
    }
}

fn mods_down(except: u16) -> u32 {
    let d = |v: u16| v != except && unsafe { GetAsyncKeyState(v as i32) } < 0;
    (d(0xA4) || d(0xA5)) as u32 | ((d(0xA2) || d(0xA3)) as u32) << 1 | ((d(0xA0) || d(0xA1)) as u32) << 2 | ((d(0x5B) || d(0x5C)) as u32) << 3
}

/// Relâche Ctrl, Alt, Maj et Win avant d'écrire : sinon « Ctrl + texte » ferait n'importe quoi.
pub fn release_mods() {
    for v in [0xA2u16, 0xA3, 0xA4, 0xA5, 0xA0, 0xA1, 0x5B, 0x5C] {
        if unsafe { GetAsyncKeyState(v as i32) } < 0 {
            send(&[key_input(v, false)]);
        }
    }
}

pub enum KeyEvent {
    Run(usize),
    Released(usize),
    Captured(u16, bool),
    /// Touche vue pendant que la page des touches est au premier plan.
    Seen { vk: u16, scan: u16, ext: bool, down: bool, injected: bool },
    /// OpenPeriph n'est plus au premier plan : le relevé s'arrête.
    CaptureLost,
}

/// Ce que l'écoute du clavier doit faire en ce moment.
pub struct KeyWant {
    pub list: std::sync::Arc<Vec<crate::macros::Macro>>,
    pub capture: bool,
    pub watch: bool,
    pub test: bool,
}

#[derive(Default)]
struct Hook {
    list: std::sync::Arc<Vec<crate::macros::Macro>>,
    machine: crate::macros::Machine,
    capture: bool,
    watch: bool,
    test: bool,
    events: Vec<KeyEvent>,
}

thread_local! {
    static HOOK: std::cell::RefCell<Hook> = Default::default();
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    use crate::macros::Verdict;
    let next = || unsafe { CallNextHookEx(None, code, w, l) };
    if code < 0 {
        return next();
    }
    let k = unsafe { *(l.0 as *const KBDLLHOOKSTRUCT) };
    if k.dwExtraInfo == MARK {
        return next();
    }
    let (raw, scan, ext) = (k.vkCode as u16, k.scanCode as u16, k.flags.0 & LLKHF_EXTENDED.0 != 0);
    let vk = keymap::code(raw, scan, ext);
    let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    // L'envoi peut rappeler cette fonction : la case est libérée avant.
    let v = HOOK.with(|h| {
        let Ok(mut h) = h.try_borrow_mut() else { return Verdict::Pass };
        let h = &mut *h;
        let mine = (h.watch || h.test) && ours();
        if mine {
            h.events.push(KeyEvent::Seen { vk: raw, scan, ext, down, injected: k.flags.0 & LLKHF_INJECTED.0 != 0 });
        }
        if h.test && mine {
            // Rien ne se déclenche pendant un test : ni un rôle, ni le menu Démarrer, ni une capture d'écran.
            let quiet = matches!(vk, 0x5B..=0x5D | 0x2C | 0xA4 | 0xA5 | 0xA6..=0xB7) || h.list.iter().any(|m| m.vk == vk);
            return if quiet { Verdict::Swallow } else { Verdict::Pass };
        }
        if h.capture {
            if !ours() {
                h.capture = false;
                h.events.push(KeyEvent::CaptureLost);
                return Verdict::Pass;
            }
            h.events.push(KeyEvent::Captured(vk, down));
            return Verdict::Swallow;
        }
        if down && h.list.iter().any(|m| m.vk == vk) && blocked() {
            return Verdict::Pass;
        }
        let v = h.machine.key(&h.list, vk, down, mods_down(vk));
        match v {
            Verdict::Run(i) => h.events.push(KeyEvent::Run(i)),
            Verdict::Released(i) => h.events.push(KeyEvent::Released(i)),
            _ => {}
        }
        v
    });
    match v {
        Verdict::Pass => next(),
        Verdict::Send(keys) => {
            send(&keys.iter().map(|(k, d)| key_input(*k, *d)).collect::<Vec<_>>());
            LRESULT(1)
        }
        _ => LRESULT(1),
    }
}

/// Écoute le clavier seulement quand `want` le demande. Le crochet est posé puis retiré
/// en entier : hors usage, Windows ne passe plus du tout par OpenPeriph.
pub fn listen_keys(run: &dyn Fn() -> bool, want: &dyn Fn() -> KeyWant, event: &mut dyn FnMut(KeyEvent), changed: &mut dyn FnMut()) {
    let mut hook: Option<HHOOK> = None;
    let release = || {
        for k in HOOK.with(|h| h.borrow_mut().machine.drain()) {
            send(&[key_input(k, false)]);
        }
    };
    while run() {
        let KeyWant { list, capture, watch, test } = want();
        let new = HOOK.with(|h| {
            let mut h = h.borrow_mut();
            h.capture = capture;
            (h.watch, h.test) = (watch, test);
            let new = h.list != list;
            h.list = list.clone();
            new
        });
        if new {
            release();
            changed();
        }
        let need = capture || watch || test || !list.is_empty();
        if need && hook.is_none() {
            hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0).ok() };
        } else if let (false, Some(h)) = (need, hook) {
            unsafe {
                let _ = UnhookWindowsHookEx(h);
            }
            hook = None;
            release();
        }
        unsafe {
            MsgWaitForMultipleObjects(None, false, if watch || test { 15 } else if capture { 40 } else { 200 }, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {}
        }
        let events = HOOK.with(|h| std::mem::take(&mut h.borrow_mut().events));
        events.into_iter().for_each(&mut *event);
    }
    if let Some(h) = hook {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    release();
}

/// Ouvre un programme, un dossier ou une page web.
pub fn launch(path: &str) -> std::result::Result<(), String> {
    let p = HSTRING::from(path.trim().trim_matches('"'));
    let r = unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL) };
    // D'après la documentation, un résultat de 32 ou moins est une erreur.
    if r.0 as isize > 32 { Ok(()) } else { Err(format!("impossible d'ouvrir « {} »", path.trim())) }
}

/// Le programme au premier plan occupe-t-il tout l'écran ? C'est presque toujours un jeu ou une vidéo.
pub fn fullscreen() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || h == GetDesktopWindow() || h == GetShellWindow() {
            return false;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class) as usize;
        if ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..n]).as_str()) {
            return false;
        }
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let ok = GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
        let s = m.rcMonitor;
        // Une fenêtre ordinaire agrandie a une barre de titre ; un jeu sans bordure n'en a pas.
        let titled = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        ok && r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom && !(IsZoomed(h).as_bool() && titled)
    }
}

/// Fenêtres qui viennent de clignoter dans la barre des tâches.
static FLASHED: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(vec![]);
static SHELL_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

unsafe extern "system" fn on_shell(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const HSHELL_FLASH: usize = 0x8006;
    if m == SHELL_MSG.load(Ordering::Relaxed) && w.0 == HSHELL_FLASH {
        if let Ok(mut f) = FLASHED.lock() {
            f.push(l.0);
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Prévient quand une application attire l'attention. `hit` reçoit « discord.exe ».
pub fn flashes(run: &dyn Fn() -> bool, want: &dyn Fn() -> bool, hit: &dyn Fn(String)) {
    let mut window: Option<HWND> = None;
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(on_shell), lpszClassName: w!("OpenPeriphAlertes"), ..Default::default() };
        RegisterClassW(&class);
        SHELL_MSG.store(RegisterWindowMessageW(w!("SHELLHOOK")), Ordering::Relaxed);
    }
    while run() {
        let need = want();
        unsafe {
            if need && window.is_none() {
                window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("OpenPeriphAlertes"), w!("OpenPeriph alertes"), WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok();
                if let Some(h) = window {
                    let _ = RegisterShellHookWindow(h);
                }
            } else if let (false, Some(h)) = (need, window) {
                let _ = DeregisterShellHookWindow(h);
                let _ = DestroyWindow(h);
                window = None;
            }
            MsgWaitForMultipleObjects(None, false, 300, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        for h in std::mem::take(&mut *FLASHED.lock().unwrap()) {
            let h = HWND(h as *mut _);
            let mut pid = 0;
            unsafe {
                if h == GetForegroundWindow() {
                    continue; // déjà sous les yeux
                }
                GetWindowThreadProcessId(h, Some(&mut pid));
            }
            if let Some(n) = exe_name(pid) {
                hit(n);
            }
        }
    }
}

thread_local! {
    /// Ce qu'il faut faire quand Windows annonce la veille, l'arrêt ou le verrouillage.
    static ON_POWER: std::cell::RefCell<Option<Box<dyn Fn(super::Power)>>> = const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn on_power(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use super::Power::*;
    let p = match (m, w.0 as u32) {
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some(Sleep),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => Some(Wake),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Some(Lock),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Some(Unlock),
        // w vaut 0 quand un programme a annulé l'arrêt.
        (WM_ENDSESSION, 1..) => Some(End),
        _ => None,
    };
    if let Some(p) = p {
        ON_POWER.with_borrow(|f| {
            if let Some(f) = f {
                f(p);
            }
        });
        if m == WM_POWERBROADCAST {
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Veille, arrêt et verrouillage. `hit` est appelé avant que Windows continue.
pub fn power_events(run: &dyn Fn() -> bool, hit: Box<dyn Fn(super::Power)>) {
    use windows::Win32::System::Power::RegisterSuspendResumeNotification;
    use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
    ON_POWER.set(Some(hit));
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(on_power), lpszClassName: w!("OpenPeriphVeille"), ..Default::default() };
        RegisterClassW(&class);
        // Une vraie fenêtre, jamais affichée : les fenêtres « message seulement » n'entendent pas ces annonces.
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("OpenPeriphVeille"), w!("OpenPeriph veille"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) else { return };
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterSuspendResumeNotification(HANDLE(h.0), DEVICE_NOTIFY_WINDOW_HANDLE);
        while run() {
            MsgWaitForMultipleObjects(None, false, 300, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        let _ = WTSUnRegisterSessionNotification(h);
        let _ = DestroyWindow(h);
    }
}

/// Nom d'une touche dans la langue du clavier.
pub fn key_name(vk: u16) -> Option<String> {
    unsafe {
        let mut l = (MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as i32) << 16;
        if l == 0 {
            return None;
        }
        if is_extended(vk) {
            l |= 1 << 24;
        }
        let mut b = [0u16; 64];
        let n = GetKeyNameTextW(l, &mut b);
        (n > 0).then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// Touche à cette position, dans la langue du clavier.
pub fn scan_vk(scan: u16) -> Option<u16> {
    let v = unsafe { MapVirtualKeyW(scan as u32, MAPVK_VSC_TO_VK_EX) };
    (v != 0).then_some(v as u16)
}

/// Caractère écrit par une touche, sans Maj.
pub fn key_char(vk: u16) -> Option<char> {
    // Le bit du haut signale un accent en attente.
    char::from_u32(unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0x7FFF_FFFF).filter(|c| !c.is_control() && *c != ' ')
}

// ------------------------------------------------- Lecture brute (testeur et touches spéciales)

pub struct RawWant {
    pub test: bool,
    /// Lire aussi le clavier lui-même, tant que la fenêtre d'OpenPeriph est au premier plan.
    pub keyboard: bool,
    /// Groupes de touches (page, usage) à écouter hors du test.
    pub groups: Vec<(u16, u16)>,
}

/// Identifiant « 1038:161C », page et usage d'un appareil d'entrée.
fn raw_device(h: HANDLE) -> Option<(String, u16, u16)> {
    unsafe {
        let mut i = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
        let mut n = i.cbSize;
        let r = GetRawInputDeviceInfoW(Some(h), RIDI_DEVICEINFO, Some((&raw mut i).cast()), &mut n);
        if r == u32::MAX || r == 0 {
            return None;
        }
        if i.dwType == RIM_TYPEHID {
            let d = i.Anonymous.hid;
            return Some((format!("{:04X}:{:04X}", d.dwVendorId & 0xFFFF, d.dwProductId & 0xFFFF), d.usUsagePage, d.usUsage));
        }
        if i.dwType != RIM_TYPEKEYBOARD {
            return None;
        }
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let r = GetRawInputDeviceInfoW(Some(h), RIDI_DEVICENAME, Some(b.as_mut_ptr().cast()), &mut n);
        let path = String::from_utf16_lossy(&b[..if r == u32::MAX { 0 } else { (r as usize).min(b.len()) }]).to_uppercase();
        // USB : VID_1038. Bluetooth : VID&0002046D, avec quatre chiffres de plus.
        let hex = |tag: &str| {
            let t = &path[path.find(tag)? + tag.len()..];
            let d: String = t.trim_start_matches(['_', '&']).chars().take_while(char::is_ascii_hexdigit).collect();
            (d.len() >= 4).then(|| d[d.len() - 4..].to_string())
        };
        Some((hex("VID").zip(hex("PID")).map_or_else(String::new, |(v, p)| format!("{v}:{p}")), 1, 6))
    }
}

/// Appareils qui peuvent contenir des touches : claviers, multimédia, et groupes propres aux marques.
pub fn raw_devices() -> Vec<(String, u16, u16)> {
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut n = 0;
    let mut v: Vec<_> = unsafe {
        GetRawInputDeviceList(None, &mut n, size);
        let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize + 16];
        n = list.len() as u32;
        let got = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, size);
        if got == u32::MAX {
            return vec![];
        }
        list.iter().take(got as usize).filter_map(|d| raw_device(d.hDevice)).collect()
    };
    v.retain(|(_, page, usage)| matches!((*page, *usage), (1, 6 | 7 | 0x80) | (0x0C, _) | (0xFF00.., _)));
    v.sort();
    v.dedup();
    v
}

/// Windows voit-il cette touche enfoncée ? Non si un autre logiciel l'a retenue.
pub fn key_is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) != 0 }
}

/// OpenPeriph est-il au premier plan ?
fn ours() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

const KEYBOARD: (u16, u16) = (1, 6);

/// Un programme qui lit le clavier en brut perd sa propre écoute (WH_KEYBOARD_LL) dès que sa fenêtre
/// est active. La bibliothèque de fenêtre s'inscrit d'elle-même : on la désinscrit.
fn free_keyboard() {
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    unsafe {
        let mut n = 0;
        GetRegisteredRawInputDevices(None, &mut n, size);
        let mut v = vec![RAWINPUTDEVICE::default(); n as usize + 4];
        n = v.len() as u32;
        let got = GetRegisteredRawInputDevices(Some(v.as_mut_ptr()), &mut n, size);
        if got != u32::MAX && v.iter().take(got as usize).any(|d| (d.usUsagePage, d.usUsage) == KEYBOARD) {
            let d = RAWINPUTDEVICE { usUsagePage: KEYBOARD.0, usUsage: KEYBOARD.1, dwFlags: RIDEV_REMOVE, hwndTarget: HWND::default() };
            let _ = RegisterRawInputDevices(&[d], size);
        }
    }
}

/// Lit les messages des touches hors clavier standard, et le clavier quand la page des touches en a besoin. Ne fait qu'écouter : rien n'est envoyé aux appareils.
pub fn raw_input(run: &dyn Fn() -> bool, want: &dyn Fn() -> RawWant, event: &mut dyn FnMut(crate::sonde::Raw)) {
    use crate::sonde::Raw;
    let owner = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("OpenPeriph touches"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).ok() };
    let Some(owner) = owner else { return };
    let mut now: Vec<(u16, u16)> = vec![];
    let mut names: std::collections::HashMap<isize, Option<(String, u16, u16)>> = Default::default();
    let mut seen = (std::time::Instant::now(), vec![]);
    let mut freed = std::time::Instant::now() - std::time::Duration::from_secs(2);
    let set = |g: (u16, u16), on: bool| unsafe {
        let d = RAWINPUTDEVICE { usUsagePage: g.0, usUsage: g.1, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { owner } else { HWND::default() } };
        RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32).is_ok()
    };
    while run() {
        let w = want();
        let mut groups = w.groups;
        // Jamais le clavier quand une autre fenêtre est active : ce qu'on y tape ne nous regarde pas.
        let front = (w.test || w.keyboard) && ours();
        if front {
            groups.push(KEYBOARD);
        }
        if w.test && front {
            // Relu de temps en temps : un clavier peut être branché pendant le test.
            if seen.1.is_empty() || seen.0.elapsed().as_secs() >= 2 {
                seen = (std::time::Instant::now(), raw_devices().into_iter().map(|d| (d.1, d.2)).filter(|g| *g != KEYBOARD).collect());
            }
            groups.extend_from_slice(&seen.1);
        }
        groups.sort();
        groups.dedup();
        if groups != now {
            now.iter().filter(|g| !groups.contains(g)).for_each(|g| {
                set(*g, false);
            });
            groups.iter().filter(|g| !now.contains(g)).for_each(|g| {
                set(*g, true);
            });
            now = groups;
            names.clear();
        }
        if !now.contains(&KEYBOARD) && freed.elapsed().as_millis() >= 1000 {
            freed = std::time::Instant::now();
            free_keyboard();
        }
        if now.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(if w.test || w.keyboard { 40 } else { 200 }));
            continue;
        }
        unsafe {
            MsgWaitForMultipleObjects(None, false, if front { 12 } else { 200 }, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_INPUT {
                    let h = HRAWINPUT(m.lParam.0 as *mut _);
                    let head = size_of::<RAWINPUTHEADER>() as u32;
                    let mut n = 0;
                    GetRawInputData(h, RID_INPUT, None, &mut n, head);
                    // Des u64 pour un tampon bien aligné.
                    let mut b = vec![0u64; (n as usize).max(size_of::<RAWINPUT>()).div_ceil(8)];
                    let got = GetRawInputData(h, RID_INPUT, Some(b.as_mut_ptr().cast()), &mut n, head);
                    if n > 0 && got == n {
                        let r = &*b.as_ptr().cast::<RAWINPUT>();
                        let id = names.entry(r.header.hDevice.0 as isize).or_insert_with(|| raw_device(r.header.hDevice)).clone();
                        if r.header.dwType == RIM_TYPEKEYBOARD.0 && !ours() {
                            // La fenêtre vient de changer : on oublie cette touche.
                        } else if r.header.dwType == RIM_TYPEKEYBOARD.0 {
                            let k = r.data.keyboard;
                            let f = k.Flags as u32;
                            event(Raw::Key { dev: id.map_or_else(String::new, |i| i.0), vk: k.VKey, scan: k.MakeCode, ext: f & RI_KEY_E0 != 0, down: f & RI_KEY_BREAK == 0 });
                        } else if let (true, Some((dev, page, usage))) = (r.header.dwType == RIM_TYPEHID.0, id) {
                            let (size, count) = (r.data.hid.dwSizeHid as usize, r.data.hid.dwCount as usize);
                            let start = (&raw const r.data.hid.bRawData).cast::<u8>();
                            let room = (b.len() * 8).saturating_sub(start as usize - b.as_ptr() as usize);
                            for i in 0..count.min(room.checked_div(size).unwrap_or(0)) {
                                let data = std::slice::from_raw_parts(start.add(i * size), size).to_vec();
                                event(Raw::Hid { dev: dev.clone(), page, usage, data });
                            }
                        }
                    }
                }
                DispatchMessageW(&m);
            }
        }
    }
    now.iter().for_each(|g| {
        set(*g, false);
    });
}

// ------------------------------------------------- Hub de pilotes

/// Appareils présents, tels que le Gestionnaire de périphériques les connaît. Lecture seule.
pub fn devices() -> Vec<crate::pilotes::Found> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::*;
    let mut v = vec![];
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else { return v };
        for i in 0..4096 {
            let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() {
                break;
            }
            let raw = |k: &DEVPROPKEY| {
                let (mut kind, mut b, mut n) = (DEVPROPTYPE(0), vec![0u8; 4096], 0u32);
                SetupDiGetDevicePropertyW(set, &d, k, &mut kind, Some(&mut b), Some(&mut n), 0).ok()?;
                b.truncate(n as usize);
                Some(b)
            };
            let texts = |k: &DEVPROPKEY| -> Vec<String> {
                let b = raw(k).unwrap_or_default();
                let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                w.split(|c| *c == 0).filter(|p| !p.is_empty()).map(String::from_utf16_lossy).collect()
            };
            let text = |k: &DEVPROPKEY| texts(k).into_iter().next().unwrap_or_default();
            let date = raw(&DEVPKEY_Device_DriverDate).filter(|b| b.len() == 8).and_then(|b| {
                // Centaines de nanosecondes depuis 1601 ; la date COM commence en 1899.
                let t = u64::from_le_bytes(b.try_into().ok()?);
                crate::pilotes::ole_date(t as f64 / 864e9 - 109_205.0)
            });
            let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS(0), CM_PROB(0));
            let known = CM_Get_DevNode_Status(&mut status, &mut problem, d.DevInst, 0) == CR_SUCCESS;
            let name = text(&DEVPKEY_Device_FriendlyName);
            v.push(crate::pilotes::Found {
                name: if name.is_empty() { text(&DEVPKEY_Device_DeviceDesc) } else { name },
                own_name: text(&DEVPKEY_Device_BusReportedDeviceDesc),
                class: text(&DEVPKEY_Device_Class),
                maker: text(&DEVPKEY_Device_Manufacturer),
                provider: text(&DEVPKEY_Device_DriverProvider),
                version: text(&DEVPKEY_Device_DriverVersion),
                date,
                ids: texts(&DEVPKEY_Device_HardwareIds),
                compat: texts(&DEVPKEY_Device_CompatibleIds),
                matching: text(&DEVPKEY_Device_MatchingDeviceId),
                inst: text(&DEVPKEY_Device_InstanceId),
                key: text(&DEVPKEY_Device_Driver),
                service: text(&DEVPKEY_Device_Service),
                inf: text(&DEVPKEY_Device_DriverInfPath),
                problem: if known && status.0 & DN_HAS_PROBLEM.0 != 0 { problem.0 } else { 0 },
            });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    v
}

mod maj {
    use super::*;
    use crate::pilotes::{self, Offer};
    use windows::Win32::System::UpdateAgent::*;

    /// Service « Microsoft Update », qui contient aussi les pilotes facultatifs.
    const SERVICE: &str = "7971f918-a847-4430-9279-4a52d1efe18d";
    const WANTED: &str = "IsInstalled=0 and Type='Driver' and IsHidden=0";

    /// COM ouvert le temps d'une opération.
    struct Com(bool);
    impl Com {
        fn open() -> Self {
            Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe fn found(session: &IUpdateSession) -> Result<IUpdateCollection> {
        unsafe {
            let s = session.CreateUpdateSearcher()?;
            // Tous les PC n'ont pas Microsoft Update : Windows Update prend alors le relais.
            let more = s.SetServerSelection(ssOthers).and_then(|_| s.SetServiceID(&BSTR::from(SERVICE))).and_then(|_| s.Search(&BSTR::from(WANTED)));
            let r = match more {
                Ok(r) => r,
                Err(_) => {
                    let s = session.CreateUpdateSearcher()?;
                    s.SetServerSelection(ssWindowsUpdate)?;
                    s.Search(&BSTR::from(WANTED))?
                }
            };
            r.Updates()
        }
    }

    pub fn search() -> Result<Vec<Offer>> {
        let _com = Com::open();
        unsafe {
            let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)?;
            let list = found(&session)?;
            let mut v = vec![];
            for i in 0..list.Count()? {
                let u = list.get_Item(i)?;
                let id = u.Identity()?;
                let d: Option<IWindowsDriverUpdate> = u.cast().ok();
                let t = |f: &dyn Fn(&IWindowsDriverUpdate) -> Result<BSTR>| d.as_ref().and_then(|d| f(d).ok()).map(|b| b.to_string()).unwrap_or_default();
                v.push(Offer {
                    id: id.UpdateID()?.to_string().to_lowercase(),
                    revision: id.RevisionNumber()?,
                    title: u.Title()?.to_string(),
                    maker: t(&|d| d.DriverManufacturer()),
                    model: t(&|d| d.DriverModel()),
                    class: t(&|d| d.DriverClass()),
                    hardware: t(&|d| d.DriverHardwareID()),
                    date: d.as_ref().and_then(|d| d.DriverVerDate().ok()).and_then(pilotes::ole_date),
                    size: u.MaxDownloadSize().map(|n| n.Anonymous2.Lo64).unwrap_or(0),
                    license: if u.EulaAccepted().is_ok_and(|a| !a.as_bool()) { Some(u.EulaText().map(|b| b.to_string()).unwrap_or_default()) } else { None },
                    ..Default::default()
                });
            }
            Ok(v)
        }
    }

    /// Demande un point de restauration à Windows, par son propre outil.
    pub fn restore_point() -> bool {
        use std::os::windows::process::CommandExt;
        let mut b = [0u16; 260];
        let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut b)) } as usize;
        let ps = std::path::PathBuf::from(String::from_utf16_lossy(&b[..n.min(b.len())])).join("WindowsPowerShell\\v1.0\\powershell.exe");
        std::process::Command::new(ps)
            .args(["-NoProfile", "-NonInteractive", "-Command", "Checkpoint-Computer -Description 'OpenPeriph : avant les pilotes' -RestorePointType DEVICE_DRIVER_INSTALL -ErrorAction Stop"])
            .creation_flags(0x0800_0000)
            .status()
            .is_ok_and(|s| s.success())
    }

    unsafe fn install_all(list: &[(String, i32, bool)], point: bool) -> std::result::Result<u32, u32> {
        use pilotes::*;
        unsafe {
            let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER).map_err(|_| NOT_FOUND)?;
            let all = found(&session).map_err(|_| NOT_FOUND)?;
            let new = || CoCreateInstance::<_, IUpdateCollection>(&UpdateCollection, None, CLSCTX_INPROC_SERVER);
            let wanted = new().map_err(|_| NOT_FOUND)?;
            for i in 0..all.Count().unwrap_or(0) {
                let Ok(u) = all.get_Item(i) else { continue };
                let Ok(id) = u.Identity() else { continue };
                let key = (id.UpdateID().map(|b| b.to_string().to_lowercase()).unwrap_or_default(), id.RevisionNumber().unwrap_or(-1));
                let Some(x) = list.iter().find(|x| x.0 == key.0 && x.1 == key.1) else { continue };
                if u.EulaAccepted().is_ok_and(|a| !a.as_bool()) {
                    // Seulement si l'utilisateur a accepté la licence dans la fenêtre.
                    if !x.2 || u.AcceptEula().is_err() {
                        continue;
                    }
                }
                let _ = wanted.Add(&u);
            }
            if wanted.Count().unwrap_or(0) == 0 {
                return Err(NOT_FOUND);
            }
            let d = session.CreateUpdateDownloader().map_err(|_| DOWNLOAD_FAILED)?;
            d.SetUpdates(&wanted).map_err(|_| DOWNLOAD_FAILED)?;
            d.Download().map_err(|_| DOWNLOAD_FAILED)?;
            let ready = new().map_err(|_| DOWNLOAD_FAILED)?;
            for i in 0..wanted.Count().unwrap_or(0) {
                if let Some(u) = wanted.get_Item(i).ok().filter(|u| u.IsDownloaded().is_ok_and(|x| x.as_bool())) {
                    let _ = ready.Add(&u);
                }
            }
            if ready.Count().unwrap_or(0) == 0 {
                return Err(DOWNLOAD_FAILED);
            }
            let extra = if !point || restore_point() { 0 } else { NO_RESTORE };
            let run = || -> Result<u32> {
                let i = session.CreateUpdateInstaller()?;
                i.SetUpdates(&ready)?;
                let r = i.Install()?;
                let n = ready.Count()?;
                let good = (0..n).filter(|k| r.GetUpdateResult(*k).and_then(|x| x.ResultCode()).is_ok_and(|c| c == orcSucceeded || c == orcSucceededWithErrors)).count();
                Ok(match good {
                    0 => INSTALL_FAILED,
                    g if g < list.len() => PARTIAL,
                    _ if r.RebootRequired()?.as_bool() => DONE_RESTART,
                    _ => DONE,
                })
            };
            Ok(run().unwrap_or(INSTALL_FAILED) + extra)
        }
    }

    pub fn install(list: &[(String, i32, bool)], point: bool) -> u32 {
        let _com = Com::open();
        unsafe { install_all(list, point) }.unwrap_or_else(|e| e)
    }
}

/// Pilotes plus adaptés proposés par Windows Update. Peut durer une minute.
pub fn driver_search() -> std::result::Result<Vec<crate::pilotes::Offer>, String> {
    maj::search().map_err(|e| match e.code().0 as u32 {
        0x8024_402C | 0x8024_4022 | 0x8024_001E | 0x8007_2EE7 | 0x8007_2EFD => "impossible de joindre Windows Update".to_string(),
        0x8007_0422 => "le service Windows Update est désactivé sur ce PC".to_string(),
        _ => err(e),
    })
}

/// Installe les pilotes choisis. Appelé dans la copie lancée en administrateur.
pub fn driver_install(list: &[(String, i32, bool)]) -> u32 {
    let before = devices();
    let code = driver_run(list);
    keep_old(&crate::pilotes::replaced(&before, &devices()));
    code
}

/// Dossier des anciens pilotes. Sous Program Files, où seul un administrateur écrit : personne ne peut
/// échanger les fichiers qu'OpenPeriph remettra plus tard.
fn copies_dir() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let t = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        Some(std::path::PathBuf::from(t?).join("OpenPeriph").join("Anciens pilotes"))
    }
}

/// Garde les pilotes qui viennent d'être remplacés. Windows les a encore dans sa réserve.
fn keep_old(list: &[crate::pilotes::Replaced]) {
    let Some(root) = copies_dir().filter(|_| !list.is_empty()) else { return };
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let dir = root.join(stamp.to_string());
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut kept = vec![];
    for r in list {
        // Les pilotes livrés avec Windows restent dans C:\Windows\INF.
        let ok = !r.inf.starts_with("oem") || {
            let to = dir.join(r.inf.trim_end_matches(".inf"));
            to.is_dir() || (std::fs::create_dir(&to).is_ok() && tool("pnputil.exe", &["/export-driver".as_ref(), r.inf.as_ref(), to.as_os_str()]) == Some(0))
        };
        if ok {
            kept.push(r.clone());
        }
    }
    if kept.is_empty() || std::fs::write(dir.join("liste.json"), serde_json::to_string(&kept).unwrap_or_default()).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // Un pilote de carte graphique pèse plus d'un gigaoctet : seules les trois dernières installations restent.
    for old in driver_copies().iter().skip(3) {
        let _ = std::fs::remove_dir_all(root.join(old.stamp.to_string()));
    }
}

/// Anciens pilotes gardés, du plus récent au plus ancien.
pub fn driver_copies() -> Vec<crate::pilotes::Copy> {
    let mut v: Vec<_> = copies_dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let stamp = e.file_name().to_string_lossy().parse().ok()?;
            let list = serde_json::from_str(&std::fs::read_to_string(e.path().join("liste.json")).ok()?).ok()?;
            Some(crate::pilotes::Copy { stamp, list })
        })
        .collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.stamp));
    v
}

/// Remet un ancien pilote. Appelé dans la copie lancée en administrateur.
pub fn driver_back(b: &crate::pilotes::Back) -> u32 {
    use crate::pilotes::*;
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    let mut again = windows::core::BOOL(0);
    let r = match b {
        Back::Kept(stamp, i) => {
            let Some(r) = driver_copies().into_iter().find(|c| c.stamp == *stamp).and_then(|c| c.list.into_iter().nth(*i)).filter(|r| plain_inf(&r.inf)) else { return NOT_FOUND };
            let inf = if r.inf.starts_with("oem") {
                let dir = copies_dir().unwrap_or_default().join(stamp.to_string()).join(r.inf.trim_end_matches(".inf"));
                std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("inf")))
            } else {
                system_dir().parent().map(|w| w.join("INF").join(&r.inf)).filter(|p| p.exists())
            };
            let Some(inf) = inf else { return NOT_FOUND };
            maj::restore_point();
            unsafe { UpdateDriverForPlugAndPlayDevicesW(None, &HSTRING::from(r.id.as_str()), &HSTRING::from(inf.as_os_str()), INSTALLFLAG_FORCE, Some(&mut again)) }
        }
        Back::Windows(inst) => {
            maj::restore_point();
            unsafe {
                let Ok(set) = SetupDiCreateDeviceInfoList(None, None) else { return INSTALL_FAILED };
                let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
                let r = SetupDiOpenDeviceInfoW(set, &HSTRING::from(inst.as_str()), None, 0, Some(&mut d)).and_then(|_| DiRollbackDriver(set, &d, None, ROLLBACK_FLAG_NO_UI, Some(&mut again)));
                let _ = SetupDiDestroyDeviceInfoList(set);
                r
            }
        }
    };
    match r {
        Ok(()) if again.as_bool() => DONE_RESTART,
        Ok(()) => DONE,
        Err(e) if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() || e.code() == ERROR_NO_SUCH_DEVINST.to_hresult() => NOT_FOUND,
        Err(_) => INSTALL_FAILED,
    }
}

fn driver_run(list: &[(String, i32, bool)]) -> u32 {
    use crate::pilotes::*;
    let (cat, wu): (Vec<_>, Vec<_>) = list.iter().cloned().partition(|x| x.1 == CATALOG);
    match (cat.is_empty(), wu.is_empty()) {
        (true, true) => NOT_FOUND,
        (true, false) => maj::install(&wu, true),
        (false, _) => {
            let extra = if maj::restore_point() { 0 } else { NO_RESTORE };
            let mut codes: Vec<u32> = cat.iter().map(|x| catalog_install(&x.0)).collect();
            if !wu.is_empty() {
                codes.push(maj::install(&wu, false));
            }
            combine(&codes) + extra
        }
    }
}

/// Dossier des outils de Windows, demandé au système plutôt qu'à l'environnement.
pub(super) fn system_dir() -> std::path::PathBuf {
    let mut b = [0u16; 260];
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut b)) } as usize;
    String::from_utf16_lossy(&b[..n.min(b.len())]).into()
}

fn tool(name: &str, args: &[&std::ffi::OsStr]) -> Option<i32> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(system_dir().join(name)).args(args).creation_flags(0x0800_0000).status().ok()?.code()
}

/// Un pilote du catalogue Microsoft : téléchargement, empreinte, puis installation par Windows, qui
/// vérifie la signature et refuse lui-même un pilote moins adapté que l'actuel.
fn catalog_install(id: &str) -> u32 {
    use crate::pilotes::*;
    // Sous C:\Windows, où seul un administrateur écrit : personne ne peut échanger les fichiers.
    let Some(win) = system_dir().parent().map(std::path::Path::to_path_buf) else { return INSTALL_FAILED };
    let dir = win.join(format!("OpenPeriph-{}-{}", std::process::id(), &id[..id.len().min(8)]));
    if std::fs::create_dir(&dir).is_err() {
        return INSTALL_FAILED;
    }
    let code = (|| {
        let cabs = crate::sources::cabs(id, &dir).map_err(|_| DOWNLOAD_FAILED)?;
        let mut results = vec![];
        for (i, cab) in cabs.iter().enumerate() {
            let out = dir.join(i.to_string());
            std::fs::create_dir(&out).map_err(|_| INSTALL_FAILED)?;
            if tool("expand.exe", &[cab.as_os_str(), "-F:*".as_ref(), out.as_os_str()]) != Some(0) {
                return Err(INSTALL_FAILED);
            }
            results.push(match tool("pnputil.exe", &["/add-driver".as_ref(), out.join("*.inf").as_os_str(), "/subdirs".as_ref(), "/install".as_ref()]) {
                Some(0) => DONE,
                Some(3010 | 1641) => DONE_RESTART,
                // Plus rien à installer : Windows juge le pilote en place aussi bon ou meilleur.
                Some(259) => KEPT,
                _ => INSTALL_FAILED,
            });
        }
        Ok(combine(&results))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    code.unwrap_or_else(|e| e)
}

/// Dossier de Steam, tel qu'il l'a noté pour cet utilisateur.
pub fn steam() -> Option<std::path::PathBuf> {
    reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(|p| p.replace('/', "\\").into())
}

/// Ce que les sources ont besoin de savoir du PC.
pub fn pc() -> crate::sources::Pc {
    use windows::Win32::System::Power::{PlatformRoleMobile, PlatformRoleSlate, PowerDeterminePlatformRoleEx, POWER_PLATFORM_ROLE_V2};
    let build = reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(19045);
    let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
    let chipset = [r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"].iter().find_map(|k| {
        reg_keys(HKEY_LOCAL_MACHINE, k).into_iter().find_map(|s| {
            let p = format!(r"{k}\{s}");
            (reg_text(HKEY_LOCAL_MACHINE, &p, "DisplayName")?.trim() == "AMD Chipset Software").then(|| reg_text(HKEY_LOCAL_MACHINE, &p, "DisplayVersion"))?
        })
    });
    let radeon = (0..10).find_map(|i| reg_text(HKEY_LOCAL_MACHINE, &format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}"), "RadeonSoftwareVersion"));
    crate::sources::Pc { build, laptop: role == PlatformRoleMobile || role == PlatformRoleSlate, board: board(), chipset, radeon }
}

pub(super) fn reg_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut b = [0u16; 256];
    let mut n = size_of_val(&b) as u32;
    unsafe { RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    Some(String::from_utf16_lossy(&b[..end]).trim().to_string()).filter(|t| !t.is_empty())
}

pub(super) fn reg_keys(root: HKEY, key: &str) -> Vec<String> {
    let mut v = vec![];
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &mut h).is_err() {
            return v;
        }
        for i in 0..4096 {
            let mut b = [0u16; 256];
            let mut n = b.len() as u32;
            if RegEnumKeyExW(h, i, Some(windows::core::PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            v.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        let _ = RegCloseKey(h);
    }
    v
}

/// La signature numérique du fichier est-elle valide, et bien celle de `who` ?
pub fn signed_by(file: &std::path::Path, who: &str) -> std::result::Result<(), String> {
    use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
    use windows::Win32::Security::WinTrust::*;
    let path = HSTRING::from(file.as_os_str());
    unsafe {
        let mut f = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(path.as_ptr()), ..Default::default() };
        let mut d = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut f },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let ok = WinVerifyTrust(HWND(-1isize as _), &mut action, (&mut d as *mut WINTRUST_DATA).cast()) == 0;
        let mut name = String::new();
        if ok {
            let p = WTHelperProvDataFromStateData(d.hWVTStateData);
            let s = if p.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(p, 0, false, 0) };
            if !s.is_null() && (*s).csCertChain > 0 && !(*s).pasCertChain.is_null() {
                let mut b = [0u16; 256];
                let n = CertGetNameStringW((*(*s).pasCertChain).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut b)) as usize;
                name = String::from_utf16_lossy(&b[..n.saturating_sub(1).min(b.len())]);
            }
        }
        d.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND(-1isize as _), &mut action, (&mut d as *mut WINTRUST_DATA).cast());
        match (ok, name.to_lowercase().starts_with(&who.to_lowercase())) {
            (true, true) => Ok(()),
            (true, false) => Err(format!("signé par « {name} » au lieu de {who}")),
            _ => Err("signature numérique absente ou invalide".into()),
        }
    }
}

/// Fabricant et modèle de la carte mère, écrits par le BIOS.
pub fn board() -> (String, String) {
    let read = |name: PCWSTR| unsafe {
        let mut b = [0u16; 128];
        let mut n = size_of_val(&b) as u32;
        let ok = RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"HARDWARE\DESCRIPTION\System\BIOS"), name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)).is_ok();
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        if ok { String::from_utf16_lossy(&b[..end]).trim().to_string() } else { String::new() }
    };
    (read(w!("BaseBoardManufacturer")), read(w!("BaseBoardProduct")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;

    /// Sur un vrai Windows seulement : une fenêtre au premier plan, une touche Pause envoyée, et ce que
    /// chaque voie en reçoit. Wine ne reproduit pas ce comportement.
    /// Démarrage, logiciels, veille et verrouillage sur un vrai Windows.
    #[test]
    #[ignore]
    fn vrai_outils() {
        use crate::logiciels::{table, Place};
        use crate::platform::Power;
        // OpenPeriph s'ajoute au démarrage, puis se désactive comme dans le Gestionnaire des tâches.
        set_autostart(true).unwrap();
        let me = || startup().into_iter().find(|s| s.name == "OpenPeriph" && s.place == Place::User).unwrap();
        assert!(me().on && me().exe().to_lowercase().ends_with(".exe"), "{:?}", me());
        set_startup(Place::User, "OpenPeriph", false).unwrap();
        assert!(!me().on);
        set_startup(Place::User, "OpenPeriph", true).unwrap();
        assert!(me().on);
        set_autostart(false).unwrap();
        println!("démarrage : {:?}", startup());
        let mut m = Media::new();
        println!("sorties : {:?}\napplications : {:?}", m.endpoints(), m.sessions());
        let me = std::process::id();
        println!("sortie par application : {:?}, choix : {:?}, remise : {:?}", audio_policy().is_some(), audio_policy().and_then(|p| p.get(me)), m.set_app_output(&[me], ""));
        println!("fond : {:?} ; pochette : {:?} ; Steam : {:?} ; anciens pilotes : {}", wallpaper(), cover().map(|c| c.len()), steam(), driver_copies().len());
        // Les annonces de Windows arrivent à la bonne fenêtre, et Windows attend la réponse.
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let end = stop.clone();
        let t = std::thread::spawn(move || power_events(&|| !end.load(Ordering::SeqCst), Box::new(move |p| tx.send(p).unwrap())));
        let h = (0..50).find_map(|_| { std::thread::sleep(std::time::Duration::from_millis(50)); unsafe { FindWindowW(w!("OpenPeriphVeille"), None) }.ok() }).unwrap();
        for (m, w) in [(WM_POWERBROADCAST, PBT_APMSUSPEND as usize), (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize), (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize), (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize), (WM_ENDSESSION, 0), (WM_ENDSESSION, 1)] {
            unsafe { SendMessageW(h, m, Some(WPARAM(w)), Some(LPARAM(0))) };
        }
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Power::Sleep, Power::Wake, Power::Lock, Power::Unlock, Power::End]);
        stop.store(true, Ordering::SeqCst);
        t.join().unwrap();
        let mut n = 0;
        let left = std::cell::Cell::new(5);
        mouse_packets(&|| left.replace(left.get() - 1) > 0, &mut |x| n += x).unwrap();
        println!("souris : {n} message(s)");
        // winget : seulement la liste, rien n'est installé.
        match winget(&["upgrade", "--accept-source-agreements", "--disable-interactivity"]) {
            Ok((c, t)) => {
                let l = table(&t);
                println!("winget {c:08X} : {} ligne(s) lue(s)\n{}\n{:?}", l.len(), t.lines().rev().take(12).collect::<Vec<_>>().join("\n"), l.iter().take(4).collect::<Vec<_>>());
            }
            Err(e) => println!("winget : {e}"),
        }
    }

    #[test]
    #[ignore]
    fn vrai_clavier() {
        let (stop, brut) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (hook, raw) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        unsafe {
            let w = CreateWindowExW(WS_EX_TOPMOST, w!("STATIC"), w!("essai"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, None, None, None, None).unwrap();
            // Comme la bibliothèque de fenêtre au démarrage.
            let d = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_DEVNOTIFY, hwndTarget: w };
            RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32).unwrap();
            let pump = |ms: u64| {
                let t = std::time::Instant::now();
                while t.elapsed().as_millis() < ms as u128 {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };
            let _ = SetForegroundWindow(w);
            pump(300);
            println!("premier plan : {}", ours());
            let (s, h) = (stop.clone(), hook.clone());
            let a = std::thread::spawn(move || {
                let want = || KeyWant { list: Default::default(), capture: false, watch: true, test: false };
                let mut e = |e: KeyEvent| {
                    if let KeyEvent::Seen { vk: 0x13, .. } = e {
                        h.fetch_add(1, SeqCst);
                    }
                };
                listen_keys(&|| !s.load(SeqCst), &want, &mut e, &mut || {});
            });
            let press = |n: &str| {
                for _ in 0..3 {
                    for up in [false, true] {
                        let mut i = key_input(0x13, !up);
                        i.Anonymous.ki.dwExtraInfo = 0;
                        send(&[i]);
                        pump(60);
                    }
                }
                pump(300);
                println!("{n} : écoute {}, brut {}", hook.swap(0, SeqCst), raw.swap(0, SeqCst));
            };
            pump(500);
            press("inscription de la bibliothèque");
            let (s, r, b) = (stop.clone(), raw.clone(), brut.clone());
            let c = std::thread::spawn(move || {
                let want = || RawWant { test: false, keyboard: b.load(SeqCst), groups: vec![] };
                let mut e = |e: crate::sonde::Raw| {
                    if let crate::sonde::Raw::Key { vk: 0x13, .. } = e {
                        r.fetch_add(1, SeqCst);
                    }
                };
                raw_input(&|| !s.load(SeqCst), &want, &mut e);
            });
            pump(1500);
            press("clavier libéré");
            brut.store(true, SeqCst);
            pump(800);
            press("page des touches ouverte");
            stop.store(true, SeqCst);
            let _ = (a.join(), c.join(), DestroyWindow(w));
        }
    }
}

/// Fenêtre « Ouvrir » de Windows, limitée aux images. Bloque le fil qui l'appelle.
pub fn pick_image() -> Option<std::path::PathBuf> {
    pick(w!("Images"), w!("*.jpg;*.jpeg;*.png;*.webp;*.bmp"), w!("Choisis une image"), None)
}

pub fn pick_photos() -> Option<std::path::PathBuf> {
    pick(w!("Paquets de photos OpenPeriph"), w!("*.opphotos"), w!("Choisis le paquet de photos"), None)
}

pub fn pick_profile() -> Option<std::path::PathBuf> {
    pick(w!("Profils et ambiances OpenPeriph"), w!("*.toml"), w!("Choisis le fichier à ajouter"), None)
}

pub fn pick_backup() -> Option<std::path::PathBuf> {
    pick(w!("Sauvegardes OpenPeriph"), w!("*.openperiph"), w!("Choisis la sauvegarde à reprendre"), None)
}

/// Fenêtre « Enregistrer sous ».
pub fn save_as(name: &str) -> Option<std::path::PathBuf> {
    if name.ends_with(".html") {
        return pick(w!("Page web"), w!("*.html"), w!("Où garder le rapport ?"), Some(name));
    }
    pick(w!("Sauvegardes OpenPeriph"), w!("*.openperiph"), w!("Où garder ta sauvegarde ?"), Some(name))
}

fn pick(kind: PCWSTR, files: PCWSTR, title: PCWSTR, save: Option<&str>) -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, SIGDN_FILESYSPATH};
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let pick = || -> windows::core::Result<std::path::PathBuf> {
            let d: IFileDialog = CoCreateInstance(if save.is_some() { &FileSaveDialog } else { &FileOpenDialog }, None, CLSCTX_ALL)?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: kind, pszSpec: files }])?;
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | if save.is_some() { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST })?;
            if let Some(n) = save {
                d.SetFileName(&HSTRING::from(n))?;
                d.SetDefaultExtension(if n.ends_with(".html") { w!("html") } else { w!("openperiph") })?;
            }
            d.SetTitle(title)?;
            d.Show(Some(GetForegroundWindow()))?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().unwrap_or_default();
            CoTaskMemFree(Some(name.0 as _));
            Ok(path.into())
        };
        let r = pick().ok();
        if com {
            CoUninitialize();
        }
        r
    }
}
