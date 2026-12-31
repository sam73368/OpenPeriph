//! Santé du PC : pourquoi il a planté, et dans quel état sont ses disques.
//! Tout est lu dans ce que Windows et les disques ont déjà noté. Rien n'est envoyé.

use crate::platform;
use crate::state::Shared;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering::Relaxed;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    Inconnu,
    Bon,
    Attention,
    Danger,
}

// ------------------------------------------------------------------ Dates

/// Secondes depuis 1970 d'une date « 2026-12-30T18:05:09.123Z ».
pub fn unix(iso: &str) -> Option<u64> {
    let n = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?).ok()
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub const MONTHS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

/// « aujourd'hui à 14 h 05 », « hier à 9 h 30 », « le 3 décembre à 22 h 10 ».
pub fn when_text(at: u64) -> String {
    let (l, today, before) = (platform::local(at), platform::local(now()), platform::local(now().saturating_sub(86_400)));
    let day = |x: &platform::Local| (x.year, x.month, x.day);
    let d = if day(&l) == day(&today) {
        "aujourd'hui".to_string()
    } else if day(&l) == day(&before) {
        "hier".into()
    } else {
        let y = if l.year == today.year { String::new() } else { format!(" {}", l.year) };
        format!("le {}{} {}{y}", l.day, if l.day == 1 { "er" } else { "" }, MONTHS[(l.month as usize).clamp(1, 12) - 1])
    };
    format!("{d} à {} h {:02}", l.hour, l.minute)
}

// ------------------------------------------------------- Journaux de Windows

/// Un évènement du journal de Windows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Event {
    pub provider: String,
    pub id: u32,
    pub at: u64,
    pub data: Vec<(String, String)>,
}

impl Event {
    /// Lit la forme XML que donne Windows, toujours la même.
    pub fn parse(xml: &str) -> Option<Event> {
        let attr = |tag: &str, name: &str| {
            let t = &xml[xml.find(tag)?..];
            let t = &t[..t.find('>')?];
            let t = &t[t.find(&format!("{name}="))? + name.len() + 1..];
            let q = t.chars().next()?;
            Some(plain(t[1..].split(q).next()?))
        };
        let id = {
            let t = &xml[xml.find("<EventID")?..];
            t[t.find('>')? + 1..].split('<').next()?.trim().parse().ok()?
        };
        let mut data = vec![];
        let mut rest = xml;
        while let Some(i) = rest.find("<Data") {
            rest = &rest[i + 5..];
            let Some(end) = rest.find('>') else { break };
            let head = &rest[..end];
            // « <DataSource> » n'est pas une donnée.
            if head.starts_with(|c: char| c.is_alphanumeric()) {
                continue;
            }
            let name = head.split(['\'', '"']).nth(1).unwrap_or("").to_string();
            rest = &rest[end + 1..];
            if head.ends_with('/') {
                data.push((name, String::new()));
                continue;
            }
            let Some(close) = rest.find("</Data>") else { break };
            data.push((name, plain(&rest[..close])));
            rest = &rest[close + 7..];
        }
        Some(Event { provider: attr("<Provider", "Name")?, id, at: unix(&attr("<TimeCreated", "SystemTime")?)?, data })
    }
    fn get(&self, name: &str) -> &str {
        self.data.iter().find(|d| d.0 == name).map_or("", |d| d.1.as_str())
    }
    fn nth(&self, i: usize) -> &str {
        self.data.get(i).map_or("", |d| d.1.as_str())
    }
}

fn plain(t: &str) -> String {
    t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn number(t: &str) -> Option<u64> {
    let t = t.trim();
    match t.strip_prefix("0x").or(t.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => t.parse().ok(),
    }
}

// ----------------------------------------------------------------- Plantages

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Écran bleu, avec son code et ses quatre détails.
    Bleu { code: u32, args: [u64; 4] },
    /// Le bouton d'alimentation a été tenu : le PC ne répondait plus.
    Fige,
    /// Le courant ou le PC s'est coupé sans rien noter.
    Coupure,
    /// Le pilote d'affichage a cessé de répondre, puis il est reparti.
    Affichage,
}

/// Fichier en cause. `sure` : l'adresse de la faute est dedans ; sinon, il était seulement en train de travailler.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Blame {
    pub file: String,
    pub sure: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Crash {
    pub at: u64,
    pub kind: Kind,
    pub blame: Option<Blame>,
    /// Nom du rapport écrit par Windows (« 123026-9000-01.dmp »).
    pub dump: String,
}

/// Un logiciel qui s'est fermé ou figé tout seul.
#[derive(Debug, Clone, PartialEq)]
pub struct AppCrash {
    pub name: String,
    pub count: u32,
    pub last: u64,
    /// Fichier où l'erreur s'est produite.
    pub module: String,
}

/// Ce que Windows sait du fichier d'un pilote.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DriverInfo {
    pub file: String,
    pub company: String,
    pub about: String,
    pub version: String,
    /// Appareil qui s'en sert, et son identifiant pour revenir au pilote d'avant.
    pub device: String,
    pub inst: String,
    /// Date d'installation du fichier.
    pub since: Option<u64>,
}

impl DriverInfo {
    pub fn name(&self) -> &str {
        [&self.device, &self.about, &self.file].into_iter().find(|t| !t.is_empty()).map_or("", |t| t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suspect {
    Pilote,
    Memoire,
    Disque,
    Processeur,
    Affichage,
    Windows,
}

/// Nom officiel d'un écran bleu, ce qu'il veut dire, et où chercher.
pub fn explain(code: u32) -> (&'static str, &'static str, Suspect) {
    use Suspect::*;
    match short_code(code) {
        0x0A => ("IRQL_NOT_LESS_OR_EQUAL", "Un pilote a lu ou écrit au mauvais endroit de la mémoire.", Pilote),
        0x19 => ("BAD_POOL_HEADER", "La mémoire de Windows a été abîmée, souvent par un pilote.", Pilote),
        0x1A => ("MEMORY_MANAGEMENT", "La mémoire vive a renvoyé n'importe quoi.", Memoire),
        0x1E => ("KMODE_EXCEPTION_NOT_HANDLED", "Un pilote a fait une erreur que Windows n'a pas pu rattraper.", Pilote),
        0x24 => ("NTFS_FILE_SYSTEM", "Windows n'a pas pu lire correctement un disque.", Disque),
        0x3B => ("SYSTEM_SERVICE_EXCEPTION", "Un pilote ou un service de Windows a fait une erreur.", Pilote),
        0x4E => ("PFN_LIST_CORRUPT", "La liste des pages de mémoire est abîmée : barrette ou pilote.", Memoire),
        0x50 => ("PAGE_FAULT_IN_NONPAGED_AREA", "Windows a cherché une donnée absente de la mémoire : barrette ou pilote.", Memoire),
        0x7A => ("KERNEL_DATA_INPAGE_ERROR", "Windows n'a pas réussi à relire une donnée sur le disque.", Disque),
        0x7B => ("INACCESSIBLE_BOOT_DEVICE", "Windows ne trouvait plus son disque au démarrage.", Disque),
        0x7E | 0x8E => ("SYSTEM_THREAD_EXCEPTION_NOT_HANDLED", "Un pilote a fait une erreur que Windows n'a pas pu rattraper.", Pilote),
        0x7F => ("UNEXPECTED_KERNEL_MODE_TRAP", "Le processeur a signalé une erreur : mémoire, surcadençage ou pilote.", Memoire),
        0x9F => ("DRIVER_POWER_STATE_FAILURE", "Un pilote n'a pas suivi la mise en veille ou le réveil.", Pilote),
        0xA0 => ("INTERNAL_POWER_ERROR", "Un problème pendant la mise en veille ou le réveil.", Pilote),
        0xBE => ("ATTEMPTED_WRITE_TO_READONLY_MEMORY", "Un pilote a essayé d'écrire là où c'est interdit.", Pilote),
        0xC2 => ("BAD_POOL_CALLER", "Un pilote a mal utilisé la mémoire.", Pilote),
        0xC4 | 0xC9 | 0xE6 => ("DRIVER_VERIFIER_DETECTED_VIOLATION", "Le vérificateur de Windows a pris un pilote en faute.", Pilote),
        0xC5 => ("DRIVER_CORRUPTED_EXPOOL", "Un pilote a abîmé la mémoire de Windows.", Pilote),
        0xCE => ("DRIVER_UNLOADED_WITHOUT_CANCELLING_PENDING_OPERATIONS", "Un pilote s'est fermé sans finir son travail.", Pilote),
        0xD1 => ("DRIVER_IRQL_NOT_LESS_OR_EQUAL", "Un pilote a lu ou écrit au mauvais endroit de la mémoire.", Pilote),
        0xEF => ("CRITICAL_PROCESS_DIED", "Un programme vital de Windows s'est arrêté : fichiers abîmés ou disque.", Disque),
        0xF4 => ("CRITICAL_OBJECT_TERMINATION", "Un programme vital de Windows s'est arrêté, souvent à cause du disque.", Disque),
        0xFC => ("ATTEMPTED_EXECUTE_OF_NOEXECUTE_MEMORY", "Un pilote a essayé d'exécuter une zone interdite.", Pilote),
        0xFE => ("BUGCODE_USB_DRIVER", "Un problème avec l'USB : appareil, câble ou pilote.", Pilote),
        0x101 => ("CLOCK_WATCHDOG_TIMEOUT", "Un cœur du processeur a cessé de répondre : surcadençage, BIOS ou processeur.", Processeur),
        0x109 => ("CRITICAL_STRUCTURE_CORRUPTION", "Le cœur de Windows a été modifié : pilote ou barrette de mémoire.", Memoire),
        0x116 | 0x117 | 0x119 | 0x141 | 0x113 | 0xEA => ("VIDEO_TDR_FAILURE", "La carte graphique ou son pilote a cessé de répondre.", Affichage),
        0x124 => ("WHEA_UNCORRECTABLE_ERROR", "Le matériel a signalé une erreur grave : processeur, surcadençage, chaleur ou alimentation.", Processeur),
        0x133 => ("DPC_WATCHDOG_VIOLATION", "Un pilote a bloqué le PC trop longtemps, souvent celui d'un disque ou du réseau.", Pilote),
        0x139 => ("KERNEL_SECURITY_CHECK_FAILURE", "La mémoire de Windows a été abîmée : pilote ou barrette.", Pilote),
        0x13A => ("KERNEL_MODE_HEAP_CORRUPTION", "Un pilote a abîmé la mémoire de Windows.", Pilote),
        0x144 => ("BUGCODE_USB3_DRIVER", "Un problème avec l'USB 3 : appareil, câble ou pilote.", Pilote),
        0x154 => ("UNEXPECTED_STORE_EXCEPTION", "Windows n'a pas pu relire sa mémoire : disque ou barrette.", Disque),
        0x15E..=0x15F => ("CONNECTED_STANDBY_WATCHDOG", "Un pilote a bloqué la veille du PC.", Pilote),
        0x1CA => ("SYNTHETIC_WATCHDOG_TIMEOUT", "Le PC entier a cessé de répondre.", Processeur),
        0x1E2 | 0xE2 => ("MANUALLY_INITIATED_CRASH", "Plantage demandé volontairement.", Windows),
        _ => ("", "Windows a rencontré une erreur qu'il ne pouvait pas rattraper.", Windows),
    }
}

/// Windows met un « 1 » devant certains codes ; le sens ne change pas.
fn short_code(c: u32) -> u32 {
    if c >> 28 == 1 { c & 0x0FFF_FFFF } else { c }
}

/// Fichiers de Windows lui-même : les montrer du doigt n'aide personne.
fn core(file: &str) -> bool {
    const CORE: [&str; 44] = [
        "ntoskrnl.exe", "ntkrnlmp.exe", "hal.dll", "kd.dll", "kdcom.dll", "ci.dll", "cng.sys", "clfs.sys", "tm.sys", "fltmgr.sys", "ntfs.sys", "wdf01000.sys", "wdfldr.sys", "wpprecorder.sys", "acpi.sys", "pci.sys", "pshed.dll",
        "dxgkrnl.sys", "dxgmms1.sys", "dxgmms2.sys", "watchdog.sys", "win32k.sys", "win32kbase.sys", "win32kfull.sys", "win32ksgd.sys", "ndis.sys", "netio.sys", "tcpip.sys", "fwpkclnt.sys", "afd.sys", "storport.sys", "ks.sys", "portcls.sys", "partmgr.sys", "volmgr.sys", "classpnp.sys",
        "usbxhci.sys", "ucx01000.sys", "usbhub3.sys", "usbccgp.sys", "hidclass.sys", "ksecdd.sys", "werkernel.sys", "intelppm.sys",
    ];
    CORE.contains(&file)
}

/// Lit un petit rapport d'écran bleu (64 bits) et cherche le pilote en cause.
pub fn read_dump(d: &[u8]) -> Option<(u64, u32, [u64; 4], Option<Blame>)> {
    let u32_at = |o: usize| Some(u32::from_le_bytes(d.get(o..o.checked_add(4)?)?.try_into().ok()?));
    let u64_at = |o: usize| Some(u64::from_le_bytes(d.get(o..o.checked_add(8)?)?.try_into().ok()?));
    if d.get(..8)? != b"PAGEDU64" {
        return None;
    }
    let code = u32_at(0x38)?;
    let args = [u64_at(0x40)?, u64_at(0x48)?, u64_at(0x50)?, u64_at(0x58)?];
    let at = (u64_at(0xFA8)? / 10_000_000).saturating_sub(11_644_473_600);
    // Seuls les petits rapports ont la liste des pilotes à cet endroit.
    if u32_at(0xF98)? != 4 {
        return Some((at, code, args, None));
    }
    let t = |i: usize| u32_at(0x2000 + i * 4).map(|x| x as usize);
    let (stack, size, list, count) = (t(10)?, t(11)?, t(12)?, t(13)?.min(2000));
    let mut all = vec![];
    for i in 0..count {
        let e = list + i * 0x90;
        let name = u32_at(e)? as usize;
        let n = (u32_at(name)? as usize).min(300);
        let w: Vec<u16> = d.get(name + 4..name + 4 + n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let name = String::from_utf16_lossy(&w).trim_end_matches('\0').rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
        all.push((u64_at(e + 0x38)?, u32_at(e + 0x48)? as u64, name));
    }
    let owner = |a: u64| all.iter().find(|m| a >= m.0 && a < m.0.saturating_add(m.1)).map(|m| m.2.clone()).filter(|n| !core(n));
    // Selon le code, l'un des détails est l'adresse de la faute.
    let place = match short_code(code) {
        0x1E | 0x3B | 0x7E | 0x8E | 0x116 | 0x117 | 0x141 | 0xFC => Some(args[1]),
        0x50 => Some(args[2]),
        0x0A | 0xD1 | 0xCE => Some(args[3]),
        _ => None,
    };
    let rip = u64_at(0x348 + 0xF8);
    let blame = place.into_iter().chain(rip).find_map(owner).map(|file| Blame { file, sure: true }).or_else(|| {
        let s = d.get(stack..stack.checked_add(size)?.min(d.len()))?;
        s.chunks_exact(8).filter_map(|c| owner(u64::from_le_bytes(c.try_into().ok()?))).next().map(|file| Blame { file, sure: false })
    });
    Some((at, code, args, blame))
}

/// Premier nom de pilote cité dans un texte de Windows.
fn sys_in(t: &str) -> Option<String> {
    t.split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))).find_map(|w| {
        let low = w.to_ascii_lowercase();
        let end = low.find(".sys")?;
        // « IMAGE_nvlddmkm.sys » : le nom vient après le dernier mot en majuscules.
        let head = &w[..end];
        let start = head.find("IMAGE_").map_or_else(|| head.rfind('!').map_or(0, |i| i + 1), |i| i + 6);
        Some(format!("{}.sys", low.get(start..end)?)).filter(|n| n.len() > 5 && !core(n))
    })
}

/// Retrouve les plantages dans les évènements lus.
pub fn crashes(events: &[Event], dumps: &[(String, u64, u32, Option<Blame>)]) -> Vec<Crash> {
    let mut v: Vec<Crash> = vec![];
    for e in events {
        match (e.provider.as_str(), e.id) {
            ("Microsoft-Windows-WER-SystemErrorReporting" | "BugCheck", 1001) => {
                // « 0x0000001a (0x…, 0x…, 0x…, 0x…) »
                let t = e.nth(0);
                let mut n = t.split(['(', ')', ',', ' ']).filter_map(number);
                let Some(code) = n.next() else { continue };
                let mut args = [0; 4];
                args.iter_mut().zip(n).for_each(|(a, x)| *a = x);
                v.push(Crash { at: e.at, kind: Kind::Bleu { code: code as u32, args }, blame: None, dump: e.nth(1).rsplit('\\').next().unwrap_or("").to_lowercase() });
            }
            ("Microsoft-Windows-Kernel-Power", 41) => {
                let code = number(e.get("BugcheckCode")).unwrap_or(0) as u32;
                let arg = |i: usize| number(e.get(&format!("BugcheckParameter{i}"))).unwrap_or(0);
                let held = number(e.get("PowerButtonTimestamp")).is_some_and(|t| t != 0) || e.get("LongPowerButtonPressDetected").eq_ignore_ascii_case("true");
                let kind = if code != 0 { Kind::Bleu { code, args: [arg(1), arg(2), arg(3), arg(4)] } } else if held { Kind::Fige } else { Kind::Coupure };
                v.push(Crash { at: e.at, kind, blame: None, dump: String::new() });
            }
            ("Display", 4101) => {
                let f = e.data.iter().map(|d| d.1.trim().to_lowercase()).find(|t| !t.is_empty() && !t.contains(' '));
                v.push(Crash { at: e.at, kind: Kind::Affichage, blame: f.map(|f| Blame { file: if f.ends_with(".sys") { f } else { f + ".sys" }, sure: true }), dump: String::new() });
            }
            _ => {}
        }
    }
    v.sort_by_key(|c| std::cmp::Reverse(c.at));
    // Le même écran bleu est souvent noté deux fois au redémarrage : la version la plus complète reste.
    let mut out: Vec<Crash> = vec![];
    for c in v {
        let twin = out.iter_mut().find(|o| {
            let near = o.at.abs_diff(c.at) < 600;
            near && match (&o.kind, &c.kind) {
                (Kind::Bleu { code: a, .. }, Kind::Bleu { code: b, .. }) => short_code(*a) == short_code(*b),
                (Kind::Affichage, Kind::Affichage) => true,
                _ => false,
            }
        });
        match twin {
            Some(o) if o.dump.is_empty() && !c.dump.is_empty() => *o = c,
            Some(_) => {}
            None => out.push(c),
        }
    }
    // Ce que Microsoft a répondu cite souvent le pilote.
    for e in events.iter().filter(|e| e.provider == "Windows Error Reporting" && e.id == 1001) {
        let all: Vec<&str> = e.data.iter().map(|d| d.1.as_str()).collect();
        if !all.iter().any(|t| *t == "BlueScreen") {
            continue;
        }
        let Some(file) = all.iter().find_map(|t| sys_in(t)) else { continue };
        let codes: Vec<u32> = all.iter().filter_map(|t| u32::from_str_radix(t, 16).ok()).collect();
        if let Some(c) = out.iter_mut().find(|c| c.blame.is_none() && e.at + 120 >= c.at && e.at < c.at + 3 * 86_400 && matches!(c.kind, Kind::Bleu { code, .. } if codes.iter().any(|x| short_code(*x) == short_code(code)))) {
            c.blame = Some(Blame { file, sure: true });
        }
    }
    // Le rapport lui-même a le dernier mot.
    for (name, at, code, blame) in dumps {
        let hit = out.iter_mut().find(|c| matches!(c.kind, Kind::Bleu { code: k, .. } if short_code(k) == short_code(*code)) && (c.dump == *name || c.at >= *at && c.at - at < 1800));
        if let (Some(c), Some(b)) = (hit, blame) {
            c.blame = Some(b.clone());
        }
    }
    out
}

/// Logiciels qui plantent, du plus fréquent au plus rare.
pub fn app_crashes(events: &[Event]) -> Vec<AppCrash> {
    let mut v: Vec<AppCrash> = vec![];
    for e in events.iter().filter(|e| matches!((e.provider.as_str(), e.id), ("Application Error", 1000) | ("Application Hang", 1002))) {
        let name = e.nth(0).trim();
        if name.is_empty() {
            continue;
        }
        let module = if e.id == 1000 { e.nth(3).trim().to_lowercase() } else { String::new() };
        match v.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) {
            Some(a) => {
                a.count += 1;
                if e.at > a.last {
                    (a.last, a.module) = (e.at, module);
                }
            }
            None => v.push(AppCrash { name: name.into(), count: 1, last: e.at, module }),
        }
    }
    v.sort_by_key(|a| (std::cmp::Reverse(a.count), std::cmp::Reverse(a.last)));
    v
}

/// « 1 touche », « 3 touches ».
pub fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n > 1 { more } else { one })
}

/// Erreurs que le matériel a signalées à Windows : nombre et explication.
pub fn hardware(events: &[Event]) -> Vec<String> {
    let count = |ids: &[u32]| events.iter().filter(|e| e.provider == "Microsoft-Windows-WHEA-Logger" && ids.contains(&e.id)).count();
    [
        (count(&[18, 20, 1]), "erreur grave du processeur ou de la carte mère", "erreurs graves du processeur ou de la carte mère", "Retire tout surcadençage et surveille la température."),
        (count(&[46]), "erreur grave de mémoire vive", "erreurs graves de mémoire vive", "Teste les barrettes une par une."),
        (count(&[17]), "erreur corrigée sur le bus PCI Express", "erreurs corrigées sur le bus PCI Express", "Vérifie que la carte graphique et le SSD sont bien enfoncés."),
        (count(&[19]), "erreur corrigée par le processeur", "erreurs corrigées par le processeur", "Souvent un surcadençage ou une tension trop juste."),
        (count(&[47]), "erreur corrigée de mémoire vive", "erreurs corrigées de mémoire vive", "Une barrette commence peut-être à faiblir."),
    ]
    .into_iter()
    .filter(|x| x.0 > 0)
    .map(|(n, one, more, tip)| format!("{}. {tip}", many(n, one, more)))
    .collect()
}

/// Le constat en une phrase, et ce qu'on peut faire.
pub fn verdict(list: &[Crash], infos: &[DriverInfo]) -> (Level, String, String) {
    let blue: Vec<&Crash> = list.iter().filter(|c| matches!(c.kind, Kind::Bleu { .. })).collect();
    let info = |f: &str| infos.iter().find(|i| i.file == f);
    // Le même pilote revient : c'est lui.
    let mut files: Vec<(&str, usize, bool)> = vec![];
    for b in list.iter().filter_map(|c| c.blame.as_ref()) {
        match files.iter_mut().find(|f| f.0 == b.file) {
            Some(f) => (f.1, f.2) = (f.1 + 1, f.2 || b.sure),
            None => files.push((&b.file, 1, b.sure)),
        }
    }
    files.sort_by_key(|f| (std::cmp::Reverse(f.2), std::cmp::Reverse(f.1)));
    if let Some((f, n, sure)) = files.first() {
        let name = info(f).map_or(*f, |i| i.name());
        let who = if name == *f { f.to_string() } else { format!("{name} ({f})") };
        let t = match (sure, n) {
            (true, 1) => format!("Le pilote en cause : {who}"),
            (true, n) => format!("Le même pilote revient {n} fois : {who}"),
            (false, _) => format!("Un pilote à surveiller : {who}"),
        };
        let more = if *sure { "Cherche une version plus récente dans Pilotes. Si les plantages ont commencé après une mise à jour, remets l'ancien." } else { "Il travaillait au moment du plantage, sans preuve que ce soit lui. Mets-le à jour ; si ça continue, regarde la mémoire et les disques." };
        return (Level::Danger, t, more.into());
    }
    let mut sus: Vec<(Suspect, usize)> = vec![];
    for c in &blue {
        let Kind::Bleu { code, .. } = c.kind else { continue };
        let s = explain(code).2;
        match sus.iter_mut().find(|x| x.0 == s) {
            Some(x) => x.1 += 1,
            None => sus.push((s, 1)),
        }
    }
    sus.sort_by_key(|x| std::cmp::Reverse(x.1));
    if let Some((s, _)) = sus.first() {
        let n = blue.len();
        let t = if n == 1 { "Un écran bleu ce mois-ci".to_string() } else { format!("{n} écrans bleus ce mois-ci") };
        return (Level::Danger, t, advice(*s).into());
    }
    let n = |k: Kind| list.iter().filter(|c| c.kind == k).count();
    match (n(Kind::Fige), n(Kind::Coupure)) {
        (0, 0) => (Level::Bon, "Aucun plantage ces 30 derniers jours".into(), "Windows n'a noté ni écran bleu, ni arrêt brutal.".into()),
        (f, c) if f >= c => (Level::Attention, if f == 1 { "Le PC s'est figé une fois".into() } else { format!("Le PC s'est figé {f} fois") }, "Il ne répondait plus et tu as tenu le bouton d'alimentation. Souvent : la carte graphique, la mémoire ou un disque.".into()),
        (_, c) => (Level::Attention, if c == 1 { "Un arrêt brutal".into() } else { format!("{c} arrêts brutaux") }, "Le PC s'est coupé sans prévenir : panne de courant, prise débranchée, bouton redémarrer, surchauffe ou bloc d'alimentation.".into()),
    }
}

pub fn advice(s: Suspect) -> &'static str {
    match s {
        Suspect::Pilote => "Sans doute un pilote. Mets-les à jour dans Pilotes, et fais la lecture complète pour savoir lequel.",
        Suspect::Memoire => "Sans doute la mémoire vive. Lance le test de mémoire de Windows, et retire le profil XMP ou EXPO dans le BIOS s'il est activé.",
        Suspect::Disque => "Sans doute un disque. Regarde son état ci-dessous et sauvegarde tes fichiers importants.",
        Suspect::Processeur => "Sans doute le processeur, la chaleur ou l'alimentation. Retire tout surcadençage et vérifie le refroidissement.",
        Suspect::Affichage => "Sans doute la carte graphique ou son pilote. Mets-le à jour, ou remets l'ancien si c'est récent.",
        Suspect::Windows => "La cause n'est pas claire. La lecture complète des rapports peut en dire plus.",
    }
}

// ------------------------------------------------------------------- Disques

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum DriveKind {
    Nvme,
    Ssd,
    Hdd,
    Usb,
    #[default]
    Autre,
}

impl DriveKind {
    pub fn name(self) -> &'static str {
        match self {
            DriveKind::Nvme => "SSD NVMe",
            DriveKind::Ssd => "SSD",
            DriveKind::Hdd => "Disque dur",
            DriveKind::Usb => "Disque USB",
            DriveKind::Autre => "Disque",
        }
    }
}

/// Un disque et ce qu'il raconte de lui-même.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drive {
    pub index: u32,
    pub name: String,
    pub serial: String,
    pub kind: DriveKind,
    pub size: u64,
    pub letters: Vec<String>,
    /// Le disque a donné ses relevés, ou pourquoi ils manquent.
    pub read: bool,
    pub needs_admin: bool,
    pub temp: Option<i32>,
    /// Part de la durée de vie déjà consommée, en %.
    pub wear: Option<u32>,
    pub hours: Option<u64>,
    pub written: Option<u64>,
    /// Le disque annonce lui-même sa panne.
    pub failing: bool,
    /// Secteurs remplacés, en attente et perdus.
    pub replaced: u64,
    pub pending: u64,
    pub lost: u64,
    /// Erreurs de transmission : presque toujours le câble.
    pub cable: u64,
    /// SSD NVMe : réserve sous le minimum, erreurs de lecture.
    pub spare_low: bool,
    pub media: u64,
    /// Erreurs notées par Windows depuis 30 jours.
    pub logged: u32,
}

impl Drive {
    /// Relevés d'un SSD NVMe (page 2, 512 octets).
    pub fn nvme(&mut self, b: &[u8]) {
        if b.len() < 512 || b[..200].iter().all(|x| *x == 0) {
            return;
        }
        let big = |o: usize| u128::from_le_bytes(b[o..o + 16].try_into().unwrap()).min(u64::MAX as u128) as u64;
        self.read = true;
        let k = u16::from_le_bytes([b[1], b[2]]) as i32;
        self.temp = (250..=400).contains(&k).then_some(k - 273);
        self.failing = b[0] & 0b1100 != 0;
        self.spare_low = b[0] & 1 != 0 || b[3] < b[4];
        self.wear = Some(b[5] as u32);
        // Une unité vaut mille blocs de 512 octets.
        self.written = Some(big(48).saturating_mul(512_000));
        self.hours = Some(big(128));
        self.media = big(160);
    }
    /// Relevés SMART d'un disque SATA (512 octets).
    pub fn ata(&mut self, b: &[u8]) {
        if b.len() < 362 {
            return;
        }
        let mut any = false;
        let ssd = self.kind == DriveKind::Ssd;
        for a in b[2..362].chunks_exact(12).filter(|a| a[0] != 0) {
            any = true;
            let raw = u64::from_le_bytes([a[5], a[6], a[7], a[8], a[9], a[10], 0, 0]);
            let low = raw & 0xFFFF_FFFF;
            match a[0] {
                5 => self.replaced = low,
                9 => self.hours = (low < 200_000).then_some(low),
                194 => self.temp = (5..100).contains(&a[5]).then_some(a[5] as i32),
                190 if self.temp.is_none() => self.temp = (5..100).contains(&a[5]).then_some(a[5] as i32),
                197 => self.pending = low,
                198 => self.lost = low,
                199 => self.cable = low,
                // Durée de vie restante : le numéro change avec la marque.
                231 | 177 | 233 | 202 if ssd && self.wear.is_none() && (1..=100).contains(&a[3]) => self.wear = Some(100 - a[3] as u32),
                241 if ssd && raw > 0 && raw < 1 << 42 => self.written = Some(raw.saturating_mul(512)),
                _ => {}
            }
        }
        self.read |= any;
    }
    pub fn verdict(&self) -> (Level, String) {
        let hot = match self.kind {
            DriveKind::Hdd => 55,
            _ => 70,
        };
        let many = |n: u64, one: &str, more: &str| if n == 1 { one.to_string() } else { format!("{n} {more}") };
        if self.failing {
            return (Level::Danger, "Le disque annonce lui-même une panne. Copie tes fichiers maintenant et remplace-le.".into());
        }
        if self.spare_low {
            return (Level::Danger, "Le SSD n'a presque plus de cellules de rechange. Copie tes fichiers et prévois un remplacement.".into());
        }
        if self.pending + self.lost > 0 {
            return (Level::Danger, format!("{} : des fichiers peuvent devenir illisibles. Copie ce qui compte.", many(self.pending.max(self.lost), "1 secteur ne se lit plus", "secteurs ne se lisent plus")));
        }
        if self.replaced > 50 {
            return (Level::Danger, format!("{} secteurs abîmés déjà remplacés. Le disque s'use vite : copie tes fichiers.", self.replaced));
        }
        if self.media > 0 {
            return (Level::Attention, format!("{} de lecture depuis sa mise en service. Garde une copie de tes fichiers.", many(self.media, "1 erreur", "erreurs")));
        }
        if self.replaced > 0 {
            return (Level::Attention, format!("{}. Ce n'est pas grave si le nombre ne bouge plus.", many(self.replaced, "1 secteur abîmé a été remplacé", "secteurs abîmés ont été remplacés")));
        }
        if self.wear.is_some_and(|w| w >= 90) {
            return (Level::Attention, "Le SSD arrive au bout de la durée de vie prévue par son fabricant. Il marche encore, mais prévois la suite.".into());
        }
        if self.logged >= 3 {
            return (Level::Attention, format!("Windows a noté {} erreurs avec ce disque en 30 jours. Vérifie son branchement.", self.logged));
        }
        if self.temp.is_some_and(|t| t >= hot) {
            return (Level::Attention, format!("Il est chaud ({} °C). Dégage-le ou améliore l'aération.", self.temp.unwrap_or(0)));
        }
        if self.cable > 200 {
            return (Level::Attention, "Beaucoup d'erreurs de transmission : change le câble SATA.".into());
        }
        if self.read {
            return (Level::Bon, "En bonne santé.".into());
        }
        (Level::Inconnu, if self.needs_admin { "Ses relevés demandent la lecture complète.".into() } else { "Ce disque ne donne pas ses relevés.".into() })
    }
}

/// Erreurs de disque notées par Windows, par numéro de disque.
pub fn disk_errors(events: &[Event]) -> Vec<u32> {
    events
        .iter()
        .filter(|e| e.provider.eq_ignore_ascii_case("disk") && matches!(e.id, 7 | 11 | 51 | 52 | 153 | 154))
        .filter_map(|e| {
            let t = e.data.iter().find_map(|d| d.1.split("Harddisk").nth(1))?;
            t.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
        })
        .collect()
}

// --------------------------------------------------------------- État et fils

/// État de la page Santé.
#[derive(Default)]
pub struct Health {
    pub ready: bool,
    pub busy: bool,
    pub crashes: Vec<Crash>,
    pub apps: Vec<AppCrash>,
    pub hardware: Vec<String>,
    pub drivers: Vec<DriverInfo>,
    pub drives: Vec<Drive>,
    pub error: Option<String>,
    /// Des rapports existent, réservés aux administrateurs.
    pub more: bool,
    /// Message pour le bureau : un plantage récent ou un disque qui faiblit.
    pub warn: Option<String>,
}

/// Réglages gardés entre deux lancements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub warn: bool,
    /// Dernier plantage déjà montré.
    pub crash: u64,
    /// Disques déjà signalés : numéro de série et constat.
    pub drives: Vec<String>,
}

impl Default for Kept {
    fn default() -> Self {
        Self { warn: true, crash: 0, drives: vec![] }
    }
}

impl Kept {
    pub fn fix(&mut self) {
        self.drives.truncate(40);
    }
}

fn mark(d: &Drive) -> String {
    format!("{} {:?}", if d.serial.is_empty() { &d.name } else { &d.serial }, d.verdict().0)
}

/// Relit tout, hors de l'interface.
pub fn read(shared: &Shared) {
    let demo = {
        let mut s = shared.lock();
        if s.health.busy {
            return;
        }
        s.health.busy = true;
        s.demo
    };
    let h = if demo { sample() } else { look() };
    let copies = if demo { crate::pilotes::demo_copies() } else { platform::driver_copies() };
    let mut s = shared.lock();
    s.hub.copies = copies;
    let warn = s.health.warn.take();
    s.health = Health { warn, ready: true, ..h };
}

pub fn look() -> Health {
    let month = 30 * 86_400_000u64;
    let time = format!("TimeCreated[timediff(@SystemTime) &lt;= {month}]").replace("&lt;", "<");
    let ask = |log: &str, ids: &[(&str, &[u32])]| -> Vec<Event> {
        let any: Vec<String> = ids
            .iter()
            .map(|(p, i)| format!("(Provider[@Name='{p}'] and ({}))", i.iter().map(|n| format!("EventID={n}")).collect::<Vec<_>>().join(" or ")))
            .collect();
        platform::events(log, &format!("*[System[({}) and {time}]]", any.join(" or ")), 400).iter().filter_map(|x| Event::parse(x)).collect()
    };
    let sys = ask(
        "System",
        &[
            ("Microsoft-Windows-WER-SystemErrorReporting", &[1001]),
            ("BugCheck", &[1001]),
            ("Microsoft-Windows-Kernel-Power", &[41]),
            ("Display", &[4101]),
        ],
    );
    let wear = ask("System", &[("Microsoft-Windows-WHEA-Logger", &[1, 17, 18, 19, 20, 46, 47]), ("disk", &[7, 11, 51, 52, 153, 154])]);
    let apps = ask("Application", &[("Application Error", &[1000]), ("Application Hang", &[1002])]);
    let reports = ask("Application", &[("Windows Error Reporting", &[1001])]);
    let all: Vec<Event> = sys.into_iter().chain(reports.into_iter().filter(|e| e.data.iter().any(|d| d.1 == "BlueScreen"))).collect();
    let crashes = crashes(&all, &platform::dumps());
    let mut files: Vec<String> = crashes.iter().filter_map(|c| c.blame.as_ref().map(|b| b.file.clone())).collect();
    files.sort();
    files.dedup();
    let drivers = if files.is_empty() { vec![] } else { platform::driver_files(&files) };
    let logged = disk_errors(&wear);
    let mut drives = platform::drives();
    for d in &mut drives {
        d.logged = logged.iter().filter(|i| **i == d.index).count() as u32;
    }
    Health { crashes, apps: app_crashes(&apps), hardware: hardware(&wear), drivers, drives, more: platform::hidden_dumps(), ..Default::default() }
}

/// Lecture complète, dans la copie lancée en administrateur.
pub fn read_all(shared: Shared) {
    if shared.lock().health.busy {
        return;
    }
    std::thread::spawn(move || {
        let demo = shared.lock().demo;
        let r = if demo { Ok(Some(0)) } else { platform::run_as_admin_for("--sante", 60_000) };
        shared.lock().health.error = match r {
            Ok(Some(0)) => None,
            Ok(_) => Some("La lecture complète n'a pas abouti.".into()),
            Err(e) => Some(format!("Lecture complète impossible : {e}.")),
        };
        let e = shared.lock().health.error.clone();
        read(&shared);
        shared.lock().health.error = e;
    });
}

/// Regarde de temps en temps si un disque faiblit ou si le PC a planté.
pub fn watch(shared: Shared) {
    let mut wait = 25;
    loop {
        for _ in 0..wait * 2 {
            if shared.flags.quit.load(Relaxed) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        wait = 6 * 3600;
        let (on, demo) = {
            let s = shared.lock();
            (s.cfg.health.warn, s.demo)
        };
        if !on || demo {
            continue;
        }
        read(&shared);
        let mut s = shared.lock();
        news(&mut s);
    }
}

/// Prépare le message du bureau, une seule fois par nouvelle.
fn news(s: &mut crate::state::State) {
    let mut text = None;
    let last = s.health.crashes.iter().filter(|c| c.kind != Kind::Affichage).map(|c| c.at).max().unwrap_or(0);
    if last > s.cfg.health.crash {
        // Au tout premier regard, seul un plantage récent compte.
        if now().saturating_sub(last) < 2 * 86_400 {
            text = Some(format!("Ton PC a planté {}. OpenPeriph a cherché pourquoi.", when_text(last)));
        }
        s.cfg.health.crash = last;
    }
    let bad: Vec<(String, String, Level)> = s.health.drives.iter().filter(|d| d.verdict().0 >= Level::Attention).map(|d| (mark(d), d.name.clone(), d.verdict().0)).collect();
    for (m, name, level) in bad {
        if !s.cfg.health.drives.contains(&m) {
            if level == Level::Danger {
                text = Some(format!("Le disque {name} montre des signes de panne. Copie tes fichiers importants."));
                crate::alerts::fire(s, crate::alerts::When::Disque, format!("Disque {name} à surveiller"), None);
            }
            s.cfg.health.drives.push(m);
        }
    }
    if text.is_some() {
        s.health.warn = text;
        s.touch();
    }
}

/// Exemple complet, pour la démonstration.
fn sample() -> Health {
    let day = 86_400;
    let t = now();
    let blue = |ago: u64, code: u32, f: Option<(&str, bool)>| Crash { at: t - ago, kind: Kind::Bleu { code, args: [0; 4] }, blame: f.map(|f| Blame { file: f.0.into(), sure: f.1 }), dump: "demo.dmp".into() };
    Health {
        crashes: vec![
            blue(day + 3 * 3600, 0x116, Some(("nvlddmkm.sys", true))),
            Crash { at: t - 3 * day, kind: Kind::Affichage, blame: Some(Blame { file: "nvlddmkm.sys".into(), sure: true }), dump: String::new() },
            Crash { at: t - 12 * day, kind: Kind::Coupure, blame: None, dump: String::new() },
        ],
        apps: vec![AppCrash { name: "Discord.exe".into(), count: 4, last: t - 5 * 3600, module: "ntdll.dll".into() }, AppCrash { name: "explorer.exe".into(), count: 1, last: t - 9 * day, module: String::new() }],
        hardware: vec![],
        drivers: vec![DriverInfo { file: "nvlddmkm.sys".into(), company: "NVIDIA Corporation".into(), about: "NVIDIA Windows Kernel Mode Driver".into(), version: "32.0.15.9144".into(), device: "NVIDIA GeForce RTX 4070".into(), inst: "x".into(), since: Some(t - 4 * day) }],
        drives: vec![
            Drive { index: 0, name: "Samsung SSD 990 PRO 1TB".into(), serial: "A".into(), kind: DriveKind::Nvme, size: 1_000_204_886_016, letters: vec!["C:".into()], read: true, temp: Some(43), wear: Some(4), hours: Some(3120), written: Some(18_400_000_000_000), ..Default::default() },
            Drive { index: 1, name: "ST2000DM008".into(), serial: "B".into(), kind: DriveKind::Hdd, size: 2_000_398_934_016, letters: vec!["D:".into()], read: true, temp: Some(36), hours: Some(21_440), replaced: 8, ..Default::default() },
        ],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(provider: &str, id: u32, at: u64, data: &[(&str, &str)]) -> Event {
        Event { provider: provider.into(), id, at, data: data.iter().map(|d| (d.0.into(), d.1.into())).collect() }
    }

    #[test]
    fn lit_un_evenement() {
        let x = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-WER-SystemErrorReporting' Guid='{abce23e7}' EventSourceName='BugCheck'/><EventID Qualifiers='16384'>1001</EventID><TimeCreated SystemTime='2021-02-21T01:38:22.9877663Z'/></System><EventData><Data Name='param1'>0x0000007e (0xffffffffc0000005, 0xfffff8048b58334c, 0x1, 0x2)</Data><Data Name='param2'>C:\\WINDOWS\\Minidump\\A &amp; B.dmp</Data><Data/><Data Name=\"vide\"></Data></EventData></Event>";
        let e = Event::parse(x).unwrap();
        assert_eq!((e.provider.as_str(), e.id, e.at), ("Microsoft-Windows-WER-SystemErrorReporting", 1001, 1_613_871_502));
        assert_eq!(e.data.len(), 4);
        let c = crashes(&[e], &[]);
        assert_eq!(c[0].kind, Kind::Bleu { code: 0x7E, args: [0xffff_ffff_c000_0005, 0xffff_f804_8b58_334c, 1, 2] });
        assert_eq!(c[0].dump, "a & b.dmp");
        assert!(Event::parse("n'importe quoi").is_none() && Event::parse("<EventID>").is_none());
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2024-02-29T12:00:00Z"), Some(1_709_208_000));
    }

    #[test]
    fn retrouve_les_plantages_sans_doublon() {
        let t = 1_800_000_000;
        let e = [
            ev("Microsoft-Windows-Kernel-Power", 41, t, &[("BugcheckCode", "278"), ("BugcheckParameter1", "0x1"), ("PowerButtonTimestamp", "0")]),
            ev("BugCheck", 1001, t + 9, &[("", "0x00000116 (0x1, 0x2, 0x3, 0x4)"), ("", r"C:\WINDOWS\Minidump\x.dmp")]),
            ev("Microsoft-Windows-Kernel-Power", 41, t - 90_000, &[("BugcheckCode", "0"), ("PowerButtonTimestamp", "133")]),
            ev("Microsoft-Windows-Kernel-Power", 41, t - 190_000, &[("BugcheckCode", "0"), ("PowerButtonTimestamp", "0")]),
            ev("Display", 4101, t - 300_000, &[("", "nvlddmkm"), ("", "")]),
            ev("Windows Error Reporting", 1001, t + 60, &[("", "LKD_IMAGE_nvlddmkm.sys_X"), ("", "0"), ("", "BlueScreen"), ("", "116")]),
        ];
        let c = crashes(&e, &[]);
        assert_eq!(c.len(), 4);
        assert_eq!((c[0].dump.as_str(), c[0].blame.clone()), ("x.dmp", Some(Blame { file: "nvlddmkm.sys".into(), sure: true })));
        assert_eq!((&c[1].kind, &c[2].kind, &c[3].kind), (&Kind::Fige, &Kind::Coupure, &Kind::Affichage));
        let (l, t1, _) = verdict(&c, &[]);
        assert_eq!((l, t1.as_str()), (Level::Danger, "Le même pilote revient 2 fois : nvlddmkm.sys"));
        assert_eq!(verdict(&c[1..2], &[]).0, Level::Attention);
        assert_eq!(verdict(&[], &[]).0, Level::Bon);
        // Le rapport lu en administrateur remplace la supposition.
        let d = crashes(&e, &[("x.dmp".into(), t, 0x116, Some(Blame { file: "amdkmdag.sys".into(), sure: true }))]);
        assert_eq!(d[0].blame.as_ref().unwrap().file, "amdkmdag.sys");
    }

    /// Petit rapport fabriqué, à la forme des vrais.
    fn dump(code: u32, args: [u64; 4], rip: u64, stack: &[u64], mods: &[(u64, u32, &str)]) -> Vec<u8> {
        let mut d = vec![0u8; 0x8000];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        put(0, b"PAGEDU64");
        put(0x38, &code.to_le_bytes());
        args.iter().enumerate().for_each(|(i, a)| put(0x40 + i * 8, &a.to_le_bytes()));
        put(0x348 + 0xF8, &rip.to_le_bytes());
        put(0xF98, &4u32.to_le_bytes());
        put(0xFA8, &((1_613_871_502u64 + 11_644_473_600) * 10_000_000).to_le_bytes());
        for (i, v) in [(10usize, 0x3000u32), (11, stack.len() as u32 * 8), (12, 0x4000), (13, mods.len() as u32)] {
            put(0x2000 + i * 4, &v.to_le_bytes());
        }
        stack.iter().enumerate().for_each(|(i, a)| put(0x3000 + i * 8, &a.to_le_bytes()));
        for (i, (base, size, name)) in mods.iter().enumerate() {
            let (e, n) = (0x4000 + i * 0x90, 0x6000 + i * 0x100);
            put(e, &(n as u32).to_le_bytes());
            put(e + 0x38, &base.to_le_bytes());
            put(e + 0x48, &size.to_le_bytes());
            put(n, &(name.encode_utf16().count() as u32).to_le_bytes());
            name.encode_utf16().enumerate().for_each(|(j, c)| put(n + 4 + j * 2, &c.to_le_bytes()));
        }
        d
    }

    #[test]
    fn trouve_le_pilote_dans_un_rapport() {
        let k = 0xffff_f800_0000_0000u64;
        let mods = [(k, 0x10_0000, r"\SystemRoot\system32\ntoskrnl.exe"), (k + 0x20_0000, 0x1000, r"\SystemRoot\System32\drivers\AmdPpm.sys"), (k + 0x30_0000, 0x1000, r"\??\C:\Windows\npcap.sys")];
        let r = read_dump(&dump(0x1000_007E, [0, k + 0x20_0010, 0, 0], k, &[], &mods)).unwrap();
        assert_eq!((r.0, r.3), (1_613_871_502, Some(Blame { file: "amdppm.sys".into(), sure: true })));
        // Faute dans Windows : le premier pilote étranger de la pile est seulement soupçonné.
        let r = read_dump(&dump(0x139, [3, 0, 0, 0], k + 5, &[1, k + 8, k + 0x30_0008, k + 0x20_0000], &mods)).unwrap();
        assert_eq!(r.3, Some(Blame { file: "npcap.sys".into(), sure: false }));
        assert_eq!(read_dump(&dump(0x139, [0; 4], k + 5, &[k + 8], &mods)).unwrap().3, None);
        // Fichiers coupés ou abîmés : jamais de plantage d'OpenPeriph.
        let d = dump(0x7E, [0, k, 0, 0], k, &[k], &mods);
        for n in (0..d.len()).step_by(97) {
            read_dump(&d[..n]);
        }
        let mut bad = d.clone();
        bad[0x2000..0x2048].fill(0xFF);
        assert!(read_dump(&bad).is_none() && read_dump(b"MDMP").is_none());
        // Un vrai rapport, si on en a un sous la main.
        if let Some(f) = std::env::var_os("OPENPERIPH_RAPPORT") {
            println!("{:x?}", read_dump(&std::fs::read(f).unwrap()));
        }
    }

    #[test]
    fn juge_les_disques() {
        let mut b = [0u8; 512];
        b[1..3].copy_from_slice(&316u16.to_le_bytes());
        (b[3], b[4], b[5]) = (100, 10, 7);
        b[48..56].copy_from_slice(&2_000_000u64.to_le_bytes());
        b[128..136].copy_from_slice(&1234u64.to_le_bytes());
        let mut d = Drive { kind: DriveKind::Nvme, ..Default::default() };
        d.nvme(&b);
        assert_eq!((d.temp, d.wear, d.hours, d.written, d.verdict().0), (Some(43), Some(7), Some(1234), Some(1_024_000_000_000), Level::Bon));
        b[3] = 5;
        d.nvme(&b);
        assert_eq!(d.verdict().0, Level::Danger);
        d = Drive::default();
        d.nvme(&[0; 512]);
        assert_eq!((d.read, d.verdict().0), (false, Level::Inconnu), "un disque virtuel ne renvoie que des zéros");

        let mut s = [0u8; 512];
        for (i, (id, val, raw)) in [(5u8, 100u8, 8u64), (9, 90, 21_440), (194, 64, 0x0000_0012_0024), (197, 100, 0), (199, 200, 3)].into_iter().enumerate() {
            let o = 2 + i * 12;
            (s[o], s[o + 3]) = (id, val);
            s[o + 5..o + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
        }
        let mut d = Drive { kind: DriveKind::Hdd, ..Default::default() };
        d.ata(&s);
        assert_eq!((d.replaced, d.hours, d.temp, d.cable, d.wear), (8, Some(21_440), Some(36), 3, None));
        assert_eq!(d.verdict().0, Level::Attention);
        d.pending = 2;
        assert!(d.verdict().1.starts_with("2 secteurs"));
        assert_eq!(disk_errors(&[ev("disk", 153, 0, &[("", r"\Device\Harddisk1\DR1")]), ev("Disk", 7, 0, &[("", "")])]), [1]);
    }

    #[test]
    fn logiciels_et_materiel() {
        let e = [
            ev("Application Error", 1000, 10, &[("", "Discord.exe"), ("", "1"), ("", "2"), ("", "NTDLL.dll")]),
            ev("Application Hang", 1002, 20, &[("", "discord.exe")]),
            ev("Application Error", 1000, 5, &[("", "x.exe")]),
            ev("Microsoft-Windows-WHEA-Logger", 17, 5, &[]),
        ];
        let a = app_crashes(&e);
        assert_eq!((a.len(), a[0].count, a[0].last), (2, 2, 20));
        assert_eq!(hardware(&e), ["1 erreur corrigée sur le bus PCI Express. Vérifie que la carte graphique et le SSD sont bien enfoncés."]);
        assert_eq!(sys_in("AV_nvlddmkm!unknown_function"), None);
        assert_eq!(sys_in("0x9F_3_IMAGE_rtwlane.sys"), Some("rtwlane.sys".into()));
        assert_eq!(sys_in("ntoskrnl.exe, ntfs.sys"), None);
    }

    #[test]
    fn previent_une_seule_fois() {
        let mut s = crate::state::State::default();
        s.health.crashes = vec![Crash { at: now() - 3600, kind: Kind::Coupure, blame: None, dump: String::new() }];
        news(&mut s);
        assert!(s.health.warn.take().is_some());
        news(&mut s);
        assert!(s.health.warn.is_none());
        s.health.drives = vec![Drive { name: "X".into(), pending: 4, read: true, ..Default::default() }];
        news(&mut s);
        assert!(s.health.warn.take().unwrap().contains("X"));
        news(&mut s);
        assert!(s.health.warn.is_none());
    }
}
