//! Ce que Windows sait du matériel : journaux, disques, écrans et USB. Presque tout est de la lecture seule.

use super::win::{devices, err, reg_keys, reg_text, reg_values, system_dir};
use super::Local;
use crate::ecran::{self, Screen};
use crate::sante::{Blame, Drive, DriveKind, DriverInfo};
use crate::usb::{Device, Hub, Speed};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::IO::DeviceIoControl;

type Res<T> = std::result::Result<T, String>;

pub fn local(unix: u64) -> Local {
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = (unix + 11_644_473_600).saturating_mul(10_000_000);
    let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&f, &mut u);
        let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    Local { year: l.wYear as u32, month: l.wMonth as u32, day: l.wDay as u32, hour: l.wHour as u32, minute: l.wMinute as u32 }
}

/// Évènements d'un journal de Windows, en XML, du plus récent au plus ancien.
pub fn events(log: &str, query: &str, max: usize) -> Vec<String> {
    use windows::Win32::System::EventLog::*;
    let mut v = vec![];
    unsafe {
        let q = match EvtQuery(None, &HSTRING::from(log), &HSTRING::from(query), EvtQueryChannelPath.0 | EvtQueryReverseDirection.0) {
            Ok(q) => q,
            Err(_) => return v,
        };
        let mut b = vec![0u16; 16_384];
        while v.len() < max {
            let (mut h, mut n) = ([0isize; 32], 0u32);
            if EvtNext(q, &mut h, 4000, 0, &mut n).is_err() || n == 0 {
                break;
            }
            for e in &h[..n as usize] {
                let e = EVT_HANDLE(*e);
                let (mut used, mut props) = (0u32, 0u32);
                let mut r = EvtRender(None, e, EvtRenderEventXml.0, (b.len() * 2) as u32, Some(b.as_mut_ptr().cast()), &mut used, &mut props);
                if r.is_err() && used as usize > b.len() * 2 && used < 1 << 20 {
                    b.resize(used as usize / 2 + 1, 0);
                    r = EvtRender(None, e, EvtRenderEventXml.0, (b.len() * 2) as u32, Some(b.as_mut_ptr().cast()), &mut used, &mut props);
                }
                if r.is_ok() {
                    v.push(String::from_utf16_lossy(&b[..used as usize / 2]).trim_end_matches('\0').to_string());
                }
                let _ = EvtClose(e);
            }
        }
        let _ = EvtClose(q);
    }
    v
}

// ------------------------------------------------- Rapports d'écran bleu

/// Notes de la lecture complète. Dans cette partie du registre, seul un administrateur écrit.
const DUMPS: &str = r"SOFTWARE\OpenPeriph\Plantages";
const DISKS: &str = r"SOFTWARE\OpenPeriph\Disques";

type Dump = (String, u64, u32, Option<Blame>);

fn dump_files() -> Vec<std::path::PathBuf> {
    let dir = system_dir().parent().map(|w| w.join("Minidump")).unwrap_or_default();
    let mut l: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("dmp"))).collect();
    l.sort_by_key(|e| std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok()));
    l.into_iter().take(20).map(|e| e.path()).collect()
}

fn dumps_read() -> Vec<Dump> {
    dump_files()
        .into_iter()
        .filter_map(|p| {
            if std::fs::metadata(&p).ok()?.len() > 64 << 20 {
                return None;
            }
            let (at, code, _, blame) = crate::sante::read_dump(&std::fs::read(&p).ok()?)?;
            Some((p.file_name()?.to_string_lossy().to_lowercase(), at, code, blame))
        })
        .collect()
}

/// Rapports lisibles par cet utilisateur, et ceux de la dernière lecture complète.
pub fn dumps() -> Vec<Dump> {
    let mut v = dumps_read();
    for (name, t) in reg_values(HKEY_LOCAL_MACHINE, DUMPS) {
        if v.iter().any(|d| d.0 == name) {
            continue;
        }
        let mut p = t.splitn(4, '|');
        let (Some(at), Some(code)) = (p.next().and_then(|x| x.parse().ok()), p.next().and_then(|x| x.parse().ok())) else { continue };
        let sure = p.next() == Some("1");
        let file = p.next().unwrap_or("").to_string();
        v.push((name, at, code, (!file.is_empty()).then_some(Blame { file, sure })));
    }
    v
}

/// Existe-t-il des rapports que cet utilisateur ne peut pas lire ?
pub fn hidden_dumps() -> bool {
    dump_files().iter().any(|p| std::fs::File::open(p).is_err()) || std::fs::read_dir(system_dir().parent().map(|w| w.join("Minidump")).unwrap_or_default()).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

fn reg_write(key: &str, list: &[(String, String)]) -> bool {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, &HSTRING::from(key));
        let mut k = HKEY::default();
        if RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).is_err() {
            return false;
        }
        let ok = list.iter().all(|(n, t)| {
            let b: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            RegSetValueExW(k, &HSTRING::from(n.as_str()), None, REG_SZ, Some(&b)).is_ok()
        });
        let _ = RegCloseKey(k);
        ok
    }
}

/// Lecture complète, dans la copie lancée en administrateur : lit les rapports et les disques, puis note le résultat.
pub fn health_save() -> bool {
    let d: Vec<(String, String)> = dumps_read()
        .into_iter()
        .map(|(n, at, code, b)| {
            let (sure, file) = b.map_or((0, String::new()), |b| (b.sure as u8, b.file));
            (n, format!("{at}|{code}|{sure}|{file}"))
        })
        .collect();
    let now = crate::sante::now();
    let k: Vec<(String, String)> = (0..32)
        .filter_map(|i| {
            let h = open_drive(i, GENERIC_READ.0 | GENERIC_WRITE.0)?;
            let d = drive_card(i, &h)?;
            let (kind, page) = nvme_page(&h).map(|p| ('n', p)).or_else(|| ata_page(&h).map(|p| ('a', p)))?;
            let hex: String = page.iter().map(|b| format!("{b:02x}")).collect();
            Some((drive_id(&d), format!("{now}|{kind}|{hex}")))
        })
        .collect();
    reg_write(DUMPS, &d) & reg_write(DISKS, &k)
}

/// Renseignements sur des fichiers de pilotes, et l'appareil qui s'en sert.
pub fn driver_files(files: &[String]) -> Vec<DriverInfo> {
    let services = r"SYSTEM\CurrentControlSet\Services";
    let win = system_dir().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let mut found: HashMap<&str, (String, std::path::PathBuf)> = HashMap::new();
    for s in reg_keys(HKEY_LOCAL_MACHINE, services) {
        let Some(p) = reg_text(HKEY_LOCAL_MACHINE, &format!(r"{services}\{s}"), "ImagePath") else { continue };
        let low = p.to_lowercase();
        let Some(f) = files.iter().find(|f| low.rsplit('\\').next() == Some(f.as_str())) else { continue };
        let path = low.trim_start_matches(r"\??\").replace(r"\systemroot\", &format!(r"{}\", win.display()));
        let path = if path.starts_with("system32") { win.join(path) } else { path.into() };
        found.insert(f, (s, path));
    }
    let all = devices();
    files
        .iter()
        .map(|f| {
            let (service, path) = found.remove(f.as_str()).unwrap_or_else(|| (String::new(), system_dir().join("drivers").join(f)));
            let dev = all.iter().find(|d| !service.is_empty() && d.service.eq_ignore_ascii_case(&service));
            let [company, about, version] = version_info(&path);
            DriverInfo {
                file: f.clone(),
                company,
                about,
                version,
                device: dev.map(|d| d.name.clone()).unwrap_or_default(),
                inst: dev.map(|d| d.inst.clone()).unwrap_or_default(),
                since: std::fs::metadata(&path).ok().and_then(|m| m.created().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()),
            }
        })
        .collect()
}

/// Éditeur, description et version d'un fichier.
fn version_info(p: &std::path::Path) -> [String; 3] {
    let mut out: [String; 3] = Default::default();
    let f = HSTRING::from(p.as_os_str());
    unsafe {
        let n = GetFileVersionInfoSizeW(&f, None);
        if n == 0 {
            return out;
        }
        let mut b = vec![0u8; n as usize];
        if GetFileVersionInfoW(&f, None, n, b.as_mut_ptr().cast()).is_err() {
            return out;
        }
        let ask = |k: &str| {
            let (mut q, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
            (VerQueryValueW(b.as_ptr().cast(), &HSTRING::from(k), &mut q, &mut len).as_bool() && len > 0 && !q.is_null()).then_some((q, len))
        };
        let Some((q, 4..)) = ask(r"\VarFileInfo\Translation") else { return out };
        let t = std::slice::from_raw_parts(q as *const u16, 2);
        for (o, k) in out.iter_mut().zip(["CompanyName", "FileDescription", "FileVersion"]) {
            if let Some((q, len)) = ask(&format!(r"\StringFileInfo\{:04x}{:04x}\{k}", t[0], t[1])) {
                *o = String::from_utf16_lossy(std::slice::from_raw_parts(q as *const u16, len as usize)).trim_end_matches('\0').trim().to_string();
            }
        }
    }
    out
}

// ---------------------------------------------------------------- Disques

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open(path: &str, access: u32) -> Option<Handle> {
    unsafe { CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Handle)
}

/// Pose une question à un pilote. Retourne ce qu'il a répondu.
fn ask(h: &Handle, code: u32, input: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; size.max(input.len())];
    b[..input.len()].copy_from_slice(input);
    let mut n = 0;
    let i = b.clone();
    unsafe { DeviceIoControl(h.0, code, (!i.is_empty()).then_some(i.as_ptr().cast()), i.len().min(input.len().max(size)) as u32, Some(b.as_mut_ptr().cast()), b.len() as u32, Some(&mut n), None) }.ok()?;
    b.truncate(n as usize);
    Some(b)
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()))
}

const QUERY: u32 = windows::Win32::System::Ioctl::IOCTL_STORAGE_QUERY_PROPERTY;

/// Question sur une propriété du disque (numéro officiel de Microsoft).
fn property(h: &Handle, id: u32, size: usize) -> Option<Vec<u8>> {
    let mut q = vec![0u8; 12];
    q[..4].copy_from_slice(&id.to_le_bytes());
    ask(h, QUERY, &q, size)
}

fn open_drive(i: u32, access: u32) -> Option<Handle> {
    open(&format!(r"\\.\PhysicalDrive{i}"), access)
}

/// Nom, numéro de série, sorte et taille.
fn drive_card(i: u32, h: &Handle) -> Option<Drive> {
    let b = property(h, 0, 1024)?;
    let text = |o: usize| {
        let at = u32_at(&b, o) as usize;
        if at == 0 || at >= b.len() {
            return String::new();
        }
        String::from_utf8_lossy(b[at..].split(|c| *c == 0).next().unwrap_or(&[])).trim().to_string()
    };
    let (vendor, product, serial, bus) = (text(12), text(16), text(24), u32_at(&b, 28));
    // Pénalité de déplacement : seul un disque à plateaux en a une.
    let spins = property(h, 7, 12).filter(|b| b.len() >= 9).map(|b| b[8] != 0);
    let kind = match (bus, spins) {
        (17, _) => DriveKind::Nvme,
        (7, _) => DriveKind::Usb,
        (_, Some(true)) => DriveKind::Hdd,
        (_, Some(false)) => DriveKind::Ssd,
        _ => DriveKind::Autre,
    };
    let size = ask(h, windows::Win32::System::Ioctl::IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], 256).filter(|b| b.len() >= 32).map_or(0, |b| u64::from_le_bytes(b[24..32].try_into().unwrap()));
    let name = if vendor.is_empty() || matches!(vendor.as_str(), "NVMe" | "ATA") { product } else { format!("{vendor} {product}") };
    Some(Drive { index: i, name: name.split_whitespace().collect::<Vec<_>>().join(" "), serial, kind, size, ..Default::default() })
}

/// Nom d'un disque dans les notes : un nom de valeur du registre ne peut pas être vide.
fn drive_id(d: &Drive) -> String {
    format!("{} {}", d.name, d.serial).chars().take(200).collect()
}

/// Page de santé d'un SSD NVMe.
fn nvme_page(h: &Handle) -> Option<Vec<u8>> {
    // STORAGE_PROPERTY_QUERY, puis STORAGE_PROTOCOL_SPECIFIC_DATA : NVMe (3), journal (2), page 2.
    let mut q = vec![0u8; 8 + 40 + 512];
    for (o, v) in [(0usize, 50u32), (8, 3), (12, 2), (16, 2), (24, 40), (28, 512)] {
        q[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    let b = ask(h, QUERY, &q, q.len())?;
    let p = b.get(48..560)?;
    p.iter().any(|x| *x != 0).then(|| p.to_vec())
}

/// Page SMART d'un disque SATA, par la question « vas-tu tomber en panne ? ». Le premier octet garde sa réponse.
fn ata_page(h: &Handle) -> Option<Vec<u8>> {
    let b = ask(h, windows::Win32::System::Ioctl::IOCTL_STORAGE_PREDICT_FAILURE, &[], 516)?;
    let failing = u32_at(&b, 0) != 0;
    let p = b.get(4..516)?;
    (failing || p.iter().any(|x| *x != 0)).then(|| std::iter::once(failing as u8).chain(p.iter().copied()).collect())
}

fn apply(d: &mut Drive, kind: char, page: &[u8]) {
    if kind == 'n' {
        d.nvme(page);
    } else if let Some((f, p)) = page.split_first() {
        d.ata(p);
        d.failing |= *f != 0;
        d.read |= d.failing;
    }
}

/// Tous les disques. Beaucoup donnent leurs relevés sans administrateur ; sinon, ceux de la dernière lecture complète servent.
pub fn drives() -> Vec<Drive> {
    let kept = reg_values(HKEY_LOCAL_MACHINE, DISKS);
    let mut v: Vec<Drive> = vec![];
    for i in 0..32 {
        let Some(h) = open_drive(i, 0) else { continue };
        let Some(mut d) = drive_card(i, &h) else { continue };
        if let Some(p) = nvme_page(&h) {
            apply(&mut d, 'n', &p);
        } else if let Some(p) = ata_page(&h) {
            apply(&mut d, 'a', &p);
        } else if let Some((_, t)) = kept.iter().find(|k| k.0 == drive_id(&d)) {
            let mut p = t.split('|').skip(1);
            let kind = p.next().and_then(|k| k.chars().next()).unwrap_or('a');
            let h = p.next().unwrap_or("");
            let page: Vec<u8> = (0..h.len() / 2).filter_map(|i| u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
            apply(&mut d, kind, &page);
        }
        d.needs_admin = !d.read && d.kind != DriveKind::Usb;
        if d.temp.is_none() {
            // STORAGE_TEMPERATURE_DATA_DESCRIPTOR : le premier capteur est à l'octet 26.
            d.temp = property(&h, 52, 256).filter(|b| b.len() >= 28).map(|b| i16::from_le_bytes([b[26], b[27]]) as i32).filter(|t| (5..110).contains(t));
        }
        v.push(d);
    }
    for l in 'A'..='Z' {
        let Some(h) = open(&format!(r"\\.\{l}:"), 0) else { continue };
        let Some(b) = ask(&h, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], 512) else { continue };
        for k in 0..u32_at(&b, 0).min(8) as usize {
            let n = u32_at(&b, 8 + k * 24);
            if let Some(d) = v.iter_mut().find(|d| d.index == n) {
                d.letters.push(format!("{l}:"));
            }
        }
    }
    // Un lecteur de cartes vide a une taille nulle.
    v.retain(|d| d.size > 0);
    v
}

// ----------------------------------------------------------------- Écrans

fn wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// Écrans branchés : poignée, nom pour Windows, écran principal.
fn monitors() -> Vec<(HMONITOR, String, bool)> {
    unsafe extern "system" fn one(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<(HMONITOR, String, bool)>) };
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, &mut i.monitorInfo) }.as_bool() {
            v.push((m, wide(&i.szDevice), i.monitorInfo.dwFlags & 1 != 0));
        }
        true.into()
    }
    let mut v: Vec<(HMONITOR, String, bool)> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(one), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Vrai nom de chaque écran, tel qu'il se présente (« LG ULTRAGEAR »).
fn monitor_names() -> HashMap<String, String> {
    let mut out = HashMap::new();
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_err() {
            return out;
        }
        let (mut p, mut m) = (vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, p.as_mut_ptr(), &mut nm, m.as_mut_ptr(), None).is_err() {
            return out;
        }
        for p in &p[..np as usize] {
            let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            s.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of_val(&s) as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id };
            let mut t = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            t.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of_val(&t) as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id };
            if DisplayConfigGetDeviceInfo(&mut s.header) == 0 && DisplayConfigGetDeviceInfo(&mut t.header) == 0 {
                let n = wide(&t.monitorFriendlyDeviceName).trim().to_string();
                if !n.is_empty() {
                    out.entry(wide(&s.viewGdiDeviceName)).or_insert(n);
                }
            }
        }
    }
    out
}

/// Ouvre la ligne de commande de l'écran le temps d'une action.
fn with_monitor<T>(m: HMONITOR, f: impl FnOnce(HANDLE) -> T) -> Option<T> {
    unsafe {
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut l = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut l).ok()?;
        let r = l.first().map(|p| f(p.hPhysicalMonitor));
        let _ = DestroyPhysicalMonitors(&l);
        r
    }
}

fn vcp(h: HANDLE, code: u8) -> Option<(u32, u32)> {
    // Le câble DDC est lent et bruité : une question sans réponse est posée une deuxième fois.
    for k in 0..2 {
        if k > 0 {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let (mut v, mut max) = (0, 0);
        if unsafe { GetVCPFeatureAndVCPFeatureReply(h, code, None, &mut v, Some(&mut max)) } != 0 {
            return Some((v, max));
        }
    }
    None
}

fn capabilities(h: HANDLE) -> String {
    unsafe {
        let mut n = 0;
        if GetCapabilitiesStringLength(h, &mut n) == 0 || n == 0 || n > 16_384 {
            return String::new();
        }
        let mut b = vec![0u8; n as usize];
        if CapabilitiesRequestAndCapabilitiesReply(h, &mut b) == 0 {
            return String::new();
        }
        String::from_utf8_lossy(&b).trim_end_matches('\0').to_string()
    }
}

fn mode(id: &str, i: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsW(&HSTRING::from(id), i, &mut d) }.as_bool().then_some(d)
}

pub fn screens() -> Vec<Screen> {
    let names = monitor_names();
    let mut v = vec![];
    for (m, id, primary) in monitors() {
        let now = mode(&id, ENUM_CURRENT_SETTINGS).unwrap_or_default();
        let mut rates: Vec<u32> = (0..2000)
            .map_while(|i| mode(&id, ENUM_DISPLAY_SETTINGS_MODE(i)))
            .filter(|d| (d.dmPelsWidth, d.dmPelsHeight, d.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel) && d.dmDisplayFrequency > 1)
            .map(|d| d.dmDisplayFrequency)
            .collect();
        rates.sort();
        rates.dedup();
        let mut s = Screen { name: names.get(&id).cloned().unwrap_or_default(), id, primary, width: now.dmPelsWidth, height: now.dmPelsHeight, hz: now.dmDisplayFrequency, rates, ..Default::default() };
        with_monitor(m, |h| {
            let good = |x: Option<(u32, u32)>| x.filter(|v| v.1 > 0 && v.0 <= v.1);
            s.light = good(vcp(h, ecran::LIGHT));
            // Un écran muet à la première question ne répondra pas aux autres.
            if s.light.is_none() {
                return;
            }
            s.contrast = good(vcp(h, ecran::CONTRAST));
            s.volume = good(vcp(h, ecran::VOLUME));
            s.input = vcp(h, ecran::INPUT).map(|v| v.0 as u8);
            s.inputs = ecran::inputs(&capabilities(h));
        });
        if s.name.is_empty() {
            s.name = if s.primary { "Écran principal".into() } else { format!("Écran {}", v.len() + 1) };
        }
        v.push(s);
    }
    // Deux écrans du même modèle se distinguent par un numéro.
    for i in 0..v.len() {
        let n = v[..i].iter().filter(|x: &&Screen| x.name == v[i].name || x.name.starts_with(&format!("{} (", v[i].name))).count();
        if n > 0 {
            v[i].name = format!("{} ({})", v[i].name, n + 1);
        }
    }
    v.sort_by_key(|s| !s.primary);
    v
}

pub fn screen_set(id: &str, code: u8, value: u32) -> Res<()> {
    if !matches!(code, ecran::LIGHT | ecran::CONTRAST | ecran::VOLUME | ecran::INPUT) {
        return Err("commande interdite".into());
    }
    let m = monitors().into_iter().find(|m| m.1 == id).ok_or("écran débranché")?.0;
    let ok = with_monitor(m, |h| {
        (0..2).any(|k| {
            if k > 0 {
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
            unsafe { SetVCPFeature(h, code, value) != 0 }
        })
    });
    // La norme demande une courte pause entre deux ordres.
    std::thread::sleep(std::time::Duration::from_millis(50));
    if ok == Some(true) { Ok(()) } else { Err("l'écran n'a pas répondu".into()) }
}

/// Change la fréquence d'affichage, sans toucher à la définition.
pub fn screen_rate(id: &str, hz: u32) -> Res<()> {
    let mut d = mode(id, ENUM_CURRENT_SETTINGS).ok_or("écran débranché")?;
    d.dmDisplayFrequency = hz;
    d.dmFields = DM_DISPLAYFREQUENCY | DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL;
    let name = HSTRING::from(id);
    unsafe {
        for f in [CDS_TEST, CDS_UPDATEREGISTRY] {
            let r = ChangeDisplaySettingsExW(&name, Some(&d), None, f, None);
            if r != DISP_CHANGE_SUCCESSFUL {
                return Err(format!("code {}", r.0));
            }
        }
    }
    Ok(())
}

// -------------------------------------------------------------------- USB

/// Concentrateurs présents : chemin et clé de pilote.
fn hubs() -> Vec<(String, String, String)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::*;
    use windows::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_HUB;
    let mut v = vec![];
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_USB_HUB), None, None, DIGCF_DEVICEINTERFACE | DIGCF_PRESENT) else { return v };
        for i in 0..256 {
            let mut f = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVINTERFACE_USB_HUB, i, &mut f).is_err() {
                break;
            }
            let mut b = vec![0u32; 1024];
            let p = b.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*p).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(set, &f, Some(p), (b.len() * 4) as u32, None, Some(&mut d)).is_err() {
                continue;
            }
            let path = PCWSTR(std::ptr::addr_of!((*p).DevicePath).cast()).to_string().unwrap_or_default();
            let text = |k: &DEVPROPKEY| {
                let (mut kind, mut b) = (DEVPROPTYPE(0), vec![0u8; 1024]);
                let _ = SetupDiGetDevicePropertyW(set, &d, k, &mut kind, Some(&mut b), None, 0);
                wide(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
            };
            v.push((path, text(&DEVPKEY_Device_Driver), text(&DEVPKEY_Device_FriendlyName)));
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    v
}

fn class_text(c: &str) -> &str {
    match c {
        "Keyboard" => "Clavier",
        "Mouse" => "Souris",
        "MEDIA" | "AudioEndpoint" => "Audio",
        "Camera" | "Image" => "Caméra",
        "DiskDrive" | "USBSTOR" => "Disque",
        "Bluetooth" => "Bluetooth",
        "Net" => "Réseau",
        "Printer" | "USBPrint" => "Imprimante",
        "HIDClass" => "Commande",
        "WPD" => "Téléphone",
        "Ports" => "Port série",
        _ => "",
    }
}

/// Tout ce qui est branché en USB, concentrateur par concentrateur.
pub fn usb_tree() -> Vec<Hub> {
    use windows::Win32::Devices::Usb::*;
    let all = devices();
    let mut out: Vec<Hub> = vec![];
    for (path, key, name) in hubs() {
        let Some(h) = open(&path, GENERIC_WRITE.0) else { continue };
        // USB_NODE_INFORMATION, sans espace entre les champs : ports à l'octet 6, alimentation à l'octet 75.
        let Some(info) = ask(&h, IOCTL_USB_GET_NODE_INFORMATION, &[0; 4], 76).filter(|b| b.len() > 6) else { continue };
        let mut hub = Hub { key, name, ports: info[6] as u32, bus_powered: info.get(75).is_some_and(|b| *b != 0), devices: vec![] };
        for port in 1..=hub.ports.min(64) {
            // USB_NODE_CONNECTION_INFORMATION_EX : 35 octets, puis les canaux.
            let Some(c) = ask(&h, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, &port.to_le_bytes(), 35 + 30 * 11).filter(|b| b.len() >= 35) else { continue };
            if u32_at(&c, 31) == 0 {
                continue;
            }
            let (vid, pid) = (u16::from_le_bytes([c[12], c[13]]), u16::from_le_bytes([c[14], c[15]]));
            let mut speed = match c[23] {
                0 => Speed::Lente,
                1 => Speed::Pleine,
                2 => Speed::Haute,
                _ => Speed::Super,
            };
            let mut can = speed;
            let mut q = [0u8; 16];
            for (o, v) in [(0usize, port), (4, 16), (8, 4)] {
                q[o..o + 4].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(b) = ask(&h, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2, &q, 16).filter(|b| b.len() >= 16) {
                let f = u32_at(&b, 12);
                if f & 1 != 0 {
                    speed = speed.max(Speed::Super);
                }
                if f & 4 != 0 {
                    speed = Speed::SuperPlus;
                }
                if f & 2 != 0 {
                    can = Speed::Super;
                }
                if f & 8 != 0 {
                    can = Speed::SuperPlus;
                }
                can = can.max(speed);
            }
            // Courant demandé, lu dans la fiche de configuration.
            let mut r = vec![0u8; 12 + 9];
            r[..4].copy_from_slice(&port.to_le_bytes());
            r[4..12].copy_from_slice(&[0x80, 6, 0, 2, 0, 0, 9, 0]);
            let ma = ask(&h, IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION, &r, 21).filter(|b| b.len() >= 21 && b[13] == 2).map_or(0, |b| b[20] as u32 * if speed >= Speed::Super { 8 } else { 2 });
            let key = ask(&h, IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME, &port.to_le_bytes(), 1024).filter(|b| b.len() > 10).map(|b| wide(&b[8..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())).unwrap_or_default();
            let me = all.iter().find(|d| !key.is_empty() && d.key.eq_ignore_ascii_case(&key));
            let name = me.map(|d| usb_name(d)).unwrap_or_default();
            // Un appareil composé cache sa vraie nature dans ses morceaux.
            let tag = format!("VID_{vid:04X}&PID_{pid:04X}");
            let class = all.iter().filter(|d| d.ids.first().is_some_and(|i| i.to_ascii_uppercase().contains(&tag))).map(|d| class_text(&d.class)).min_by_key(|c| ["Audio", "Caméra", "Clavier", "Souris", "Disque", "Bluetooth", "Réseau", "Imprimante", "Téléphone", "Port série", "Commande"].iter().position(|x| x == c).unwrap_or(99)).unwrap_or("");
            let hubby = c[24] != 0;
            hub.devices.push(Device { port, vid, pid, name, class: if hubby { "Concentrateur".into() } else { class.into() }, speed, can, ma, problem: me.map_or(0, |d| d.problem), key, hub: hubby });
        }
        out.push(hub);
    }
    out
}

fn usb_name(d: &crate::pilotes::Found) -> String {
    if d.own_name.is_empty() {
        return d.name.clone();
    }
    // « Arctis 5 » seul ne dit pas la marque ; le fabricant l'ajoute s'il est connu.
    d.own_name.trim().to_string()
}

/// Nom de chaque appareil USB présent, d'après son identifiant.
pub fn usb_names() -> HashMap<String, String> {
    devices()
        .iter()
        .filter(|d| d.inst.to_ascii_uppercase().starts_with(r"USB\VID_") && !d.inst.to_ascii_uppercase().contains("&MI_"))
        .filter_map(|d| Some((crate::usb::id_of(&d.inst)?, usb_name(d))))
        .collect()
}

type OnUsb = Box<dyn Fn(String, bool) + Send>;

/// Suit les branchements. Windows appelle depuis un de ses fils : le nôtre fait le travail.
pub fn usb_changes(run: &dyn Fn() -> bool, hit: OnUsb) {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_DEVICE;
    type Tx = std::sync::mpsc::Sender<(String, bool)>;
    unsafe extern "system" fn on(_: HCMNOTIFICATION, ctx: *const c_void, a: CM_NOTIFY_ACTION, e: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
        let plugged = match a {
            CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => true,
            CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => false,
            _ => return 0,
        };
        unsafe {
            let p = PCWSTR(std::ptr::addr_of!((*e).u.DeviceInterface.SymbolicLink).cast());
            let _ = (*(ctx as *const std::sync::Mutex<Tx>)).lock().map(|t| t.send((p.to_string().unwrap_or_default(), plugged)));
        }
        0
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Box::new(std::sync::Mutex::new(tx));
    unsafe {
        let mut f = CM_NOTIFY_FILTER { cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, ..Default::default() };
        f.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_USB_DEVICE;
        let mut h = HCMNOTIFICATION::default();
        if CM_Register_Notification(&f, Some(&*tx as *const _ as *const c_void), Some(on), &mut h) != CR_SUCCESS {
            return;
        }
        while run() {
            if let Ok((p, on)) = rx.recv_timeout(std::time::Duration::from_millis(400)) {
                hit(p, on);
            }
        }
        // Attend la fin d'un appel en cours avant de libérer ce qu'il utilise.
        let _ = CM_Unregister_Notification(h);
    }
}

const USB_GROUP: GUID = GUID::from_u128(0x2a737441_1930_4402_8d77_b2bebba308a3);
const USB_SLEEP: GUID = GUID::from_u128(0x48e6b7a6_50f5_4782_a5d4_53bb8f07e226);

fn scheme<T>(f: impl FnOnce(*const GUID) -> T) -> Option<T> {
    use windows::Win32::System::Power::PowerGetActiveScheme;
    unsafe {
        let mut g = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut g).is_err() || g.is_null() {
            return None;
        }
        let r = f(g);
        let _ = LocalFree(Some(HLOCAL(g.cast())));
        Some(r)
    }
}

/// Windows peut-il endormir les ports USB, sur secteur ?
pub fn usb_eco() -> Option<bool> {
    use windows::Win32::System::Power::PowerReadACValueIndex;
    scheme(|g| {
        let mut v = 0;
        unsafe { PowerReadACValueIndex(None, Some(g), Some(&USB_GROUP), Some(&USB_SLEEP), &mut v) }.is_ok().then_some(v != 0)
    })?
}

pub fn set_usb_eco(on: bool) -> Res<()> {
    use windows::Win32::System::Power::{PowerSetActiveScheme, PowerWriteACValueIndex};
    scheme(|g| unsafe {
        PowerWriteACValueIndex(None, g, Some(&USB_GROUP), Some(&USB_SLEEP), on as u32).ok().map_err(err)?;
        PowerSetActiveScheme(None, Some(g)).ok().map_err(err)
    })
    .unwrap_or_else(|| Err("aucun mode d'alimentation actif".into()))
}

// ----------------------------------------------------------------- Ménage

/// Taille et nombre d'éléments de la corbeille, tous disques confondus.
pub fn bin_size() -> (u64, u64) {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    match unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut i) } {
        Ok(()) => (i.i64Size.max(0) as u64, i.i64NumItems.max(0) as u64),
        Err(_) => (0, 0),
    }
}

pub fn bin_empty() -> Res<()> {
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.map_err(err)
}

/// Programmes installés, comme dans « Applications installées ».
pub fn installed() -> Vec<crate::menage::Installed> {
    let mut v: Vec<crate::menage::Installed> = vec![];
    for (root, key) in [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        for k in reg_keys(root, key) {
            let l = reg_values(root, &format!(r"{key}\{k}"));
            let get = |n: &str| l.iter().find(|x| x.0.eq_ignore_ascii_case(n)).map(|x| x.1.trim().to_string()).unwrap_or_default();
            let i = crate::menage::Installed { name: get("DisplayName"), publisher: get("Publisher"), version: get("DisplayVersion"), uninstall: get("UninstallString") };
            if !i.name.is_empty() && !v.iter().any(|x| x.name == i.name) {
                v.push(i);
            }
        }
    }
    v
}

/// Met des dossiers à la corbeille. Windows demande un administrateur s'il en faut un.
pub fn recycle(list: &[std::path::PathBuf]) -> Res<()> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE, FOFX_SHOWELEVATIONPROMPT, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING};
    let list = list.to_vec();
    // L'explorateur veut son propre fil.
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let r = (|| {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE | FOFX_SHOWELEVATIONPROMPT)?;
            for p in &list {
                let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)?;
                op.DeleteItem(&i, None)?;
            }
            op.PerformOperations()?;
            Ok(op.GetAnyOperationsAborted()?.as_bool())
        })();
        if com {
            CoUninitialize();
        }
        match r {
            Ok(false) => Ok(()),
            Ok(true) => Err("l'opération a été annulée".to_string()),
            Err(e) => Err(err(e)),
        }
    })
    .join()
    .unwrap_or_else(|_| Err("arrêt inattendu".into()))
}

/// Ouvre le désinstallateur d'un programme, tel qu'il s'est inscrit dans Windows.
pub fn uninstall(line: &str) -> Res<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (exe, args) = crate::menage::split_line(line).ok_or("désinstallateur introuvable")?;
    let r = unsafe { ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(exe), &HSTRING::from(args), None, SW_SHOWNORMAL) };
    // Un code de 32 ou moins est un échec ; 5 : l'utilisateur a refusé.
    if r.0 as usize > 32 { Ok(()) } else { Err(format!("code {}", r.0 as usize)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Journaux, disques, écrans, USB et registre sur un vrai Windows.
    #[test]
    #[ignore]
    fn vrai_materiel() {
        let l = local(crate::sante::now());
        println!("heure locale : {l:?}");
        assert!(l.year >= 2026 && (1..=12).contains(&l.month));
        // Le journal répond, et la vraie forme XML se lit.
        let x = events("System", "*[System[(EventID=6005 or EventID=6013 or EventID=7036 or EventID=7045 or EventID=12)]]", 5);
        println!("journal : {} évènement(s), {:?}", x.len(), x.first().and_then(|x| crate::sante::Event::parse(x)));
        assert!(!x.is_empty() && x.iter().all(|x| crate::sante::Event::parse(x).is_some_and(|e| e.at > 1_600_000_000)));
        println!("webcams : {:?}", crate::platform::Media::new().cameras());
        // Les vraies questions de la page Santé.
        let h = crate::sante::look();
        println!("plantages : {:?}\nlogiciels : {:?}\nmatériel : {:?}\nrapports cachés : {}", h.crashes, h.apps, h.hardware, h.more);
        println!("disques : {:#?}", h.drives);
        assert!(h.drives.iter().any(|d| d.letters.iter().any(|l| l == "C:") && d.size > 1 << 30));
        // Ce Windows d'essai est administrateur : la lecture complète écrit ses notes, puis on les efface.
        assert!(health_save());
        println!("notes : {:?}", reg_values(HKEY_LOCAL_MACHINE, DISKS).iter().map(|v| (v.0.clone(), v.1.len())).collect::<Vec<_>>());
        unsafe {
            let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\OpenPeriph"));
        }
        let d = driver_files(&["ntfs.sys".into(), "disk.sys".into(), "absent.sys".into()]);
        println!("pilotes : {d:?}");
        assert!(d[0].company.contains("Microsoft") && !d[0].version.is_empty() && d[2].company.is_empty());
        let s = screens();
        println!("écrans : {s:?}");
        assert!(s.iter().all(|s| s.width > 0 && !s.name.is_empty()));
        if let Some(s) = s.first() {
            println!("même fréquence : {:?} ; commande interdite : {:?}", screen_rate(&s.id, s.hz), screen_set(&s.id, 0xD6, 4));
        }
        println!("USB : {:?}\nnoms : {:?}", usb_tree(), usb_names());
        let eco = usb_eco();
        println!("économie USB : {eco:?}");
        if let Some(e) = eco {
            set_usb_eco(!e).unwrap();
            assert_eq!(usb_eco(), Some(!e));
            set_usb_eco(e).unwrap();
        }
        let l = installed();
        println!("installés : {} dont {:?} ; corbeille : {:?}", l.len(), l.first(), bin_size());
        assert!(l.len() > 5);
        let sh = crate::state::Shared::new(Default::default());
        crate::menage::start(sh.clone(), None);
        crate::menage::read_traces(sh.clone());
        for _ in 0..600 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let s = sh.lock();
            if s.clean.busy.is_none() && s.clean.traces.is_some() {
                println!("ménage : {:?}\nmarques : {:?}", s.clean.junk, s.clean.traces);
                break;
            }
        }
        // Un vrai dossier d'essai part à la corbeille.
        let d = std::env::temp_dir().join("openperiph-corbeille");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "essai").unwrap();
        println!("corbeille : {:?}, dossier encore là : {}, {:?}", recycle(&[d.clone()]), d.exists(), bin_size());
        assert!(!d.exists());
        let n = std::cell::Cell::new(3);
        usb_changes(&|| n.replace(n.get() - 1) > 0, Box::new(|_, _| {}));
    }
}
