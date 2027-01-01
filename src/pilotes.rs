//! Hub de pilotes : inventaire des appareils du PC et mises à jour officielles.
//!
//! La recherche interroge les fabricants et le catalogue Microsoft (voir sources.rs), en plus de
//! Windows Update. Rien n'est installé sans accord, et OpenPeriph n'écrit jamais lui-même le
//! micrologiciel d'un appareil.

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::BTreeMap;

pub type Date = (u16, u8, u8);

/// Un appareil tel que Windows le décrit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub name: String,
    /// Nom donné par l'appareil lui-même, plus précis pour l'USB.
    pub own_name: String,
    pub class: String,
    pub maker: String,
    pub provider: String,
    pub version: String,
    pub date: Option<Date>,
    pub ids: Vec<String>,
    /// Identifiants plus généraux, que Windows essaie ensuite.
    pub compat: Vec<String>,
    /// Celui par lequel le pilote actuel a été choisi.
    pub matching: String,
    /// Nom unique de cet appareil sur ce PC, et fichier de son pilote (« oem12.inf »).
    pub inst: String,
    pub inf: String,
    /// Clé et service de son pilote : relient l'appareil à l'arbre USB et aux fichiers.
    pub key: String,
    pub service: String,
    /// Numéro d'erreur du Gestionnaire de périphériques ; 0 = tout va bien.
    pub problem: u32,
}

/// D'où vient une proposition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    WindowsUpdate,
    /// Catalogue complet de Microsoft, plus large que Windows Update.
    Catalog,
    Nvidia,
    Amd,
    Intel,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::WindowsUpdate => "Windows Update",
            Source::Catalog => "Catalogue Microsoft",
            Source::Nvidia => "NVIDIA",
            Source::Amd => "AMD",
            Source::Intel => "Intel",
        }
    }
}

/// Comment obtenir le pilote.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Get {
    /// Installé par Windows, dans la copie d'OpenPeriph lancée en administrateur.
    #[default]
    Windows,
    /// Installateur du fabricant : téléchargé, vérifié, puis ouvert. `signer` doit l'avoir signé.
    Setup { url: String, sha1: Option<String>, signer: &'static str },
    /// Page officielle à ouvrir.
    Page(String),
}

/// Mise à jour proposée.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    pub id: String,
    pub revision: i32,
    pub title: String,
    pub maker: String,
    pub model: String,
    pub class: String,
    pub hardware: String,
    pub date: Option<Date>,
    pub size: u64,
    /// Licence à accepter avant l'installation.
    pub license: Option<String>,
    pub source: Source,
    pub get: Get,
    /// Version, telle que le fabricant l'écrit.
    pub version: String,
    /// Version en place, écrite de la même façon ; vide s'il n'y en a pas.
    pub have: String,
    /// Déjà comparée au pilote installé par la source elle-même.
    pub newer: bool,
    /// Prévu pour la puce, mais pas pour cette carte précise.
    pub generic: bool,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Device {
    pub name: String,
    pub group: Group,
    pub vendor: Option<&'static Vendor>,
    pub maker: String,
    pub provider: String,
    pub version: String,
    pub date: Option<Date>,
    pub firmware: Option<String>,
    pub ids: Vec<String>,
    pub problem: u32,
    /// Morceaux d'origine : un appareil USB en a souvent plusieurs, avec chacun son pilote.
    pub parts: Vec<Found>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Graphics,
    Network,
    Sound,
    Peripheral,
    Storage,
    Board,
    #[default]
    Other,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Graphics => "Cartes graphiques et écrans",
            Group::Network => "Réseau et Bluetooth",
            Group::Sound => "Son",
            Group::Peripheral => "Claviers, souris et autres périphériques",
            Group::Storage => "Stockage",
            Group::Board => "Carte mère et processeur",
            Group::Other => "Autres",
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Vendor {
    pub name: &'static str,
    /// Site officiel, pour y chercher un modèle précis.
    pub site: &'static str,
    /// Page officielle des pilotes, quand il y en a une pour tout le monde.
    pub page: &'static str,
    ids: &'static [u16],
}

const fn v(name: &'static str, site: &'static str, page: &'static str, ids: &'static [u16]) -> Vendor {
    Vendor { name, site, page, ids }
}

/// Fabricants reconnus par leur numéro PCI ou USB.
#[rustfmt::skip]
pub static VENDORS: &[Vendor] = &[
    v("NVIDIA", "nvidia.com", "https://www.nvidia.com/en-us/drivers/", &[0x10DE, 0x0955]),
    v("AMD", "amd.com", "https://www.amd.com/en/support/download/drivers.html", &[0x1002, 0x1022]),
    v("Intel", "intel.com", "https://www.intel.com/content/www/us/en/support/detect.html", &[0x8086, 0x8087]),
    v("Realtek", "realtek.com", "", &[0x10EC, 0x0BDA]),
    v("Broadcom", "broadcom.com", "https://www.broadcom.com/support/download-search", &[0x14E4, 0x0A5C]),
    v("Qualcomm", "qualcomm.com", "https://www.qualcomm.com/drivers", &[0x168C, 0x17CB, 0x0CF3, 0x1969, 0x05C6]),
    v("MediaTek", "mediatek.com", "", &[0x14C3, 0x0E8D]),
    v("Marvell", "marvell.com", "", &[0x11AB, 0x1B4B, 0x1D6A]),
    v("ASMedia", "asmedia.com.tw", "", &[0x1B21, 0x174C]),
    v("VIA", "viatech.com", "", &[0x1106]),
    v("Samsung", "samsung.com", "", &[0x144D, 0x04E8]),
    v("Western Digital", "westerndigital.com", "", &[0x15B7, 0x1058]),
    v("SK hynix", "skhynix.com", "", &[0x1C5C]),
    v("Micron", "micron.com", "", &[0x1344]),
    v("Crucial", "crucial.com", "", &[0xC0A9]),
    v("Kingston", "kingston.com", "", &[0x2646, 0x0951]),
    v("Seagate", "seagate.com", "", &[0x1BB1, 0x0BC2]),
    v("Creative", "creative.com", "", &[0x1102, 0x041E]),
    v("C-Media", "cmedia.com.tw", "", &[0x0D8C]),
    v("SteelSeries", "steelseries.com", "", &[0x1038]),
    v("Logitech", "logitech.com", "", &[0x046D]),
    v("Razer", "razer.com", "", &[0x1532]),
    v("Corsair", "corsair.com", "", &[0x1B1C]),
    v("HP et HyperX", "hp.com", "", &[0x03F0]),
    v("ASUS", "asus.com", "", &[0x0B05, 0x1043]),
    v("MSI", "msi.com", "", &[0x0DB0, 0x1462]),
    v("Gigabyte", "gigabyte.com", "", &[0x1044, 0x0414, 0x1458]),
    v("Cooler Master", "coolermaster.com", "", &[0x2516]),
    v("Roccat", "turtlebeach.com", "", &[0x1E7D]),
    v("Turtle Beach", "turtlebeach.com", "", &[0x10F5]),
    v("Keychron", "keychron.com", "", &[0x3434]),
    v("NZXT", "nzxt.com", "", &[0x1E71]),
    v("Elgato", "elgato.com", "", &[0x0FD9]),
    v("Microsoft", "microsoft.com", "", &[0x045E]),
    v("Sony", "sony.com", "", &[0x054C]),
    v("Wacom", "wacom.com", "", &[0x056A]),
    v("Focusrite", "focusrite.com", "", &[0x1235]),
    v("TP-Link", "tp-link.com", "", &[0x2357]),
    v("D-Link", "dlink.com", "", &[0x2001]),
    v("Dell", "dell.com", "", &[0x413C]),
    v("Lenovo", "lenovo.com", "", &[0x17EF]),
    v("Canon", "canon.com", "", &[0x04A9]),
    v("Epson", "epson.com", "", &[0x04B8]),
    v("Brother", "brother.com", "", &[0x04F9]),
    v("Apple", "apple.com", "", &[0x106B, 0x05AC]),
    v("Conexant et Synaptics", "synaptics.com", "", &[0x14F1, 0x0572, 0x06CB]),
    v("Behringer", "behringer.com", "", &[0x1397]),
    v("Steinberg et Yamaha", "yamaha.com", "", &[0x0499]),
    v("PreSonus", "presonus.com", "", &[0x194F]),
    v("Native Instruments", "native-instruments.com", "", &[0x17CC]),
    v("Roland", "roland.com", "", &[0x0582]),
    v("RØDE", "rode.com", "", &[0x19F7]),
    v("SanDisk", "sandisk.com", "", &[0x0781]),
    v("Solidigm", "solidigm.com", "", &[0x025E]),
    v("Phison", "phison.com", "", &[0x1987, 0x13FE]),
    v("Silicon Motion", "siliconmotion.com", "", &[0x126F, 0x090C]),
    v("JMicron", "jmicron.com", "", &[0x197B, 0x152D]),
    v("LSI (Broadcom)", "broadcom.com", "", &[0x1000]),
    v("ADATA", "adata.com", "", &[0x1CC1, 0x125F]),
    v("Kioxia", "kioxia.com", "", &[0x1E0F]),
    v("Toshiba", "toshiba.com", "", &[0x1179, 0x0930]),
    v("ASRock", "asrock.com", "", &[0x1849, 0x26CE]),
    v("EVGA", "evga.com", "", &[0x3842]),
    v("Biostar", "biostar.com.tw", "", &[0x1565]),
    v("Huion", "huion.com", "", &[0x256C]),
    v("XP-Pen", "xp-pen.com", "", &[0x28BD]),
    v("8BitDo", "8bitdo.com", "", &[0x2DC8]),
    v("Thrustmaster", "thrustmaster.com", "", &[0x044F]),
    v("Fanatec", "fanatec.com", "", &[0x0EB7]),
    v("MOZA", "mozaracing.com", "", &[0x346E]),
    v("Nintendo", "nintendo.com", "", &[0x057E]),
    v("Valve", "steampowered.com", "", &[0x28DE]),
    v("HORI", "hori.jp", "", &[0x0F0D]),
    v("Xerox", "xerox.com", "", &[0x0924]),
    v("Lexmark", "lexmark.com", "", &[0x043D]),
    v("Ricoh", "ricoh.com", "", &[0x05CA]),
    v("Kyocera", "kyoceradocumentsolutions.com", "", &[0x0482]),
    v("Zebra", "zebra.com", "", &[0x0A5F]),
    v("Acer", "acer.com", "", &[0x0502]),
    v("Framework", "frame.work", "", &[0x32AC]),
    v("Texas Instruments", "ti.com", "", &[0x104C, 0x0451]),
    v("STMicroelectronics", "st.com", "", &[0x104A, 0x0483]),
    v("Infineon", "infineon.com", "", &[0x058B, 0x04B4]),
    v("Analog Devices", "analog.com", "", &[0x11D4, 0x0456]),
    v("NXP", "nxp.com", "", &[0x1131, 0x1FC9, 0x15A2]),
    v("Microchip", "microchip.com", "", &[0x04D8, 0x1055, 0x0424, 0x03EB]),
    v("Renesas", "renesas.com", "", &[0x1912, 0x045B]),
    v("Bosch", "bosch-sensortec.com", "", &[0x108C]),
    v("FTDI", "ftdichip.com", "", &[0x0403]),
    v("Silicon Labs", "silabs.com", "", &[0x10C4]),
    v("WCH", "wch-ic.com", "", &[0x1A86, 0x4348]),
    v("Prolific", "prolific.com.tw", "", &[0x067B]),
    v("Espressif", "espressif.com", "", &[0x303A]),
    v("Arduino", "arduino.cc", "", &[0x2341]),
    v("Raspberry Pi", "raspberrypi.com", "", &[0x2E8A]),
    v("VMware", "vmware.com", "", &[0x15AD, 0x0E0F]),
    v("VirtualBox (Oracle)", "virtualbox.org", "", &[0x80EE]),
    v("Red Hat (VirtIO)", "fedoraproject.org", "", &[0x1AF4, 0x1B36]),
    v("Parallels", "parallels.com", "", &[0x1AB8, 0x203A]),
];

/// Marques dont tout le matériel est un périphérique, même s'il se présente comme une carte son.
const GEAR: [&str; 20] = [
    "SteelSeries", "Logitech", "Razer", "Corsair", "Roccat", "Turtle Beach", "Keychron", "Elgato", "Cooler Master", "HP et HyperX", "Wacom", "Huion", "XP-Pen", "8BitDo", "Thrustmaster",
    "Fanatec", "MOZA", "Nintendo", "HORI", "Sony",
];

/// Fabricant de la carte mère ou du PC, d'après le nom écrit dans le BIOS.
pub fn vendor_named(name: &str) -> Option<&'static Vendor> {
    let n = name.to_lowercase();
    let n = if n.contains("micro-star") { "msi".to_string() } else if n.contains("hewlett") || n.starts_with("hp") { "hp et hyperx".into() } else { n };
    VENDORS.iter().find(|v| { let w = v.name.to_lowercase(); n == w || n.starts_with(&format!("{w} ")) || n.starts_with(&format!("{w}te")) || n.starts_with(&format!("{w}k")) })
}

/// Recherche d'un modèle sur un site officiel, et là seulement.
pub fn site_search(v: &Vendor, model: &str) -> String {
    format!("https://duckduckgo.com/?q={}", encode(&format!("site:{} {model} driver firmware download", v.site)))
}

fn hex_after(id: &str, tag: &str) -> Option<u16> {
    let at = id.find(tag)? + tag.len();
    u16::from_str_radix(id.get(at..at + 4)?, 16).ok()
}

/// (fabricant, produit) d'un identifiant USB : « USB\VID_1038&PID_161C… ».
fn usb(id: &str) -> Option<(u16, u16)> {
    id.starts_with("USB\\").then(|| hex_after(id, "VID_").zip(hex_after(id, "PID_"))).flatten()
}

pub fn vendor_of(id: &str) -> Option<&'static Vendor> {
    let n = hex_after(id, "VEN_").or_else(|| hex_after(id, "VID_"))?;
    VENDORS.iter().find(|v| v.ids.contains(&n))
}

fn encode(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Device {
    /// Recherche du modèle sur le site du fabricant, et là seulement.
    pub fn search_url(&self) -> Option<String> {
        let v = self.vendor?;
        let model = self.name.strip_prefix(v.name).unwrap_or(&self.name).trim();
        Some(site_search(v, model))
    }

    /// Pilotes signés pour ce matériel dans le catalogue public de Microsoft.
    pub fn catalog_url(&self) -> Option<String> {
        let id = self.ids.first()?;
        // Sans la révision, le catalogue trouve toutes les versions du même matériel.
        let short: Vec<&str> = id.split('&').filter(|p| !p.starts_with("REV_") && !p.starts_with("SUBSYS_") && !p.starts_with("MI_")).collect();
        Some(format!("https://www.catalog.update.microsoft.com/Search.aspx?q={}", encode(&short.join("&"))))
    }
}

/// NVIDIA numérote ses pilotes 32.0.15.6094 dans Windows, et 560.94 partout ailleurs.
pub fn nice_version(v: &str, vendor: Option<&Vendor>) -> String {
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    match vendor {
        Some(x) if x.name == "NVIDIA" && v.split('.').count() == 4 && d.len() > 5 => {
            let e = &d[d.len() - 5..];
            format!("{}.{}", &e[..3], &e[3..])
        }
        _ => v.to_string(),
    }
}

/// Révision USB : « REV_0129 » se lit 1.29.
fn firmware(ids: &[String]) -> Option<String> {
    let r = ids.iter().find_map(|i| usb(i).and(i.split("REV_").nth(1))).and_then(|r| r.get(..4))?;
    (r != "0000" && r.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("{}.{}", r[..2].trim_start_matches('0').to_string().chars().next().map_or("0", |_| r[..2].trim_start_matches('0')), &r[2..]))
}

fn group(class: &str, id: &str) -> Group {
    match class.to_ascii_lowercase().as_str() {
        "display" | "monitor" => Group::Graphics,
        "net" | "bluetooth" | "modem" => Group::Network,
        "media" | "audioendpoint" | "audioprocessingobject" => Group::Sound,
        "diskdrive" | "scsiadapter" | "hdc" | "cdrom" | "mtd" => Group::Storage,
        "keyboard" | "mouse" | "hidclass" | "camera" | "image" | "printer" | "xnacomposite" => Group::Peripheral,
        "system" | "processor" | "firmware" | "computer" | "softwarecomponent" => Group::Board,
        "usb" if id.starts_with("PCI") => Group::Board,
        _ => Group::Other,
    }
}

/// Réunit les morceaux d'un même appareil USB, et laisse de côté ce qui n'est pas du matériel.
pub fn tidy(found: Vec<Found>) -> Vec<Device> {
    let mut usbs: BTreeMap<(u16, u16), Vec<Found>> = BTreeMap::new();
    let mut out = vec![];
    for mut f in found {
        f.ids.iter_mut().chain(&mut f.compat).for_each(|i| *i = i.to_uppercase());
        f.matching = f.matching.to_uppercase();
        let Some(id) = f.ids.first().cloned() else { continue };
        if let Some(k) = usb(&id) {
            usbs.entry(k).or_default().push(f);
        } else if ["PCI\\", "HDAUDIO\\"].iter().any(|p| id.starts_with(p)) || f.problem != 0 && !id.starts_with("ROOT") && !id.starts_with("SW") {
            let vendor = vendor_of(&id);
            let part = f.clone();
            let name = if f.name.is_empty() { "Appareil inconnu".to_string() } else { f.name };
            out.push(Device { name, group: group(&f.class, &id), vendor, maker: f.maker, provider: f.provider, version: f.version, date: f.date, firmware: None, ids: f.ids, problem: f.problem, parts: vec![part] });
        }
    }
    for (_, parts) in usbs {
        // Le pilote du fabricant est plus parlant que celui, générique, de Windows.
        let best = parts.iter().max_by_key(|f| (!f.provider.is_empty() && f.provider != "Microsoft", !f.own_name.is_empty())).cloned().unwrap_or_default();
        let vendor = parts[0].ids.first().and_then(|i| vendor_of(i));
        let own = parts.iter().map(|f| f.own_name.as_str()).find(|n| n.len() > 3).unwrap_or(&best.name).trim().to_string();
        let name = match vendor {
            Some(v) if !own.to_lowercase().contains(&v.name.to_lowercase()) => format!("{} {own}", v.name),
            _ => own,
        };
        let g = parts.iter().map(|f| group(&f.class, "USB")).find(|g| *g != Group::Other).unwrap_or(if vendor.is_some() { Group::Peripheral } else { Group::Other });
        let mut ids: Vec<String> = parts.iter().flat_map(|f| f.ids.clone()).collect();
        ids.dedup();
        out.push(Device {
            name,
            // Le casque ou le clavier d'une marque de périphériques reste avec les périphériques.
            group: if vendor.is_some_and(|v| GEAR.contains(&v.name)) { Group::Peripheral } else { g },
            vendor,
            maker: best.maker,
            provider: best.provider,
            version: best.version,
            date: best.date,
            firmware: firmware(&ids),
            ids,
            problem: parts.iter().map(|f| f.problem).max().unwrap_or(0),
            parts,
        });
    }
    out.sort_by(|a, b| (a.problem == 0, a.group, a.name.to_lowercase()).cmp(&(b.problem == 0, b.group, b.name.to_lowercase())));
    out
}

/// Appareil visé par une mise à jour.
pub fn target<'a>(o: &Offer, all: &'a [Device]) -> Option<&'a Device> {
    let h = o.hardware.to_uppercase();
    all.iter().find(|d| d.ids.contains(&h)).or_else(|| all.iter().find(|d| d.ids.iter().any(|i| i.starts_with(&h) && !h.is_empty())))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Advice {
    /// Répare un appareil sans pilote ou en erreur.
    Repairs,
    Newer,
    /// Windows la propose, mais le pilote installé est plus récent.
    Older,
    /// Micrologiciel ou BIOS : jamais depuis OpenPeriph.
    Firmware,
}

pub fn advice(o: &Offer, d: Option<&Device>) -> Advice {
    if o.class.to_ascii_lowercase().contains("firmware") || o.title.to_lowercase().contains("firmware") {
        return Advice::Firmware;
    }
    match d {
        Some(d) if d.problem != 0 => Advice::Repairs,
        _ if o.newer => Advice::Newer,
        // Les pilotes de base de Windows portent une date fixe de 2006.
        Some(d) if d.provider != "Microsoft" && d.date.zip(o.date).is_some_and(|(have, new)| new <= have) => Advice::Older,
        _ => Advice::Newer,
    }
}

/// Date de l'ancien monde COM : jours écoulés depuis le 30 décembre 1899.
pub fn ole_date(d: f64) -> Option<Date> {
    if !(1.0..200_000.0).contains(&d) {
        return None;
    }
    // Algorithme de Howard Hinnant, jours vers date civile.
    let z = d as i64 - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Some(((yoe + era * 400 + (m <= 2) as i64) as u16, m as u8, (doy - (153 * mp + 2) / 5 + 1) as u8))
}

pub fn date_text(d: Date) -> String {
    format!("{}{} {} {}", d.2, if d.2 == 1 { "er" } else { "" }, crate::sante::MONTHS[(d.1 as usize).clamp(1, 12) - 1], d.0)
}

/// Explication des erreurs les plus courantes du Gestionnaire de périphériques.
pub fn problem_text(n: u32) -> String {
    let t = match n {
        1 | 18 | 28 => "aucun pilote installé",
        10 => "l'appareil ne démarre pas",
        14 => "redémarre le PC pour finir l'installation",
        22 => "désactivé dans Windows",
        24 | 45 => "absent ou débranché",
        31 | 37 | 39 | 41 => "le pilote ne se charge pas",
        43 => "l'appareil signale une panne",
        48 | 52 => "pilote bloqué par Windows",
        _ => "problème signalé par Windows",
    };
    format!("{t} (code {n})")
}

/// Révision qui désigne un pilote du catalogue, à télécharger sans passer par Windows Update.
pub const CATALOG: i32 = -1;

/// Commande de l'installation, relue ensuite avec droits d'administrateur : « guid:révision », plus « :L » si la licence est acceptée.
pub fn command(o: &Offer) -> String {
    if o.source == Source::Catalog {
        return format!("{}:{CATALOG}", o.id);
    }
    format!("{}:{}{}", o.id, o.revision, if o.license.is_some() { ":L" } else { "" })
}

/// Relit la commande. Tout ce qui ne ressemble pas exactement à un identifiant est rejeté.
pub fn parse(list: &str) -> Vec<(String, i32, bool)> {
    list.split(',')
        .filter_map(|x| {
            let mut p = x.split(':');
            let id = p.next()?;
            let ok = id.len() == 36 && id.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
            let rev = p.next()?.parse().ok()?;
            let license = match p.next() {
                None => false,
                Some("L") => true,
                Some(_) => return None,
            };
            (ok && p.next().is_none()).then(|| (id.to_lowercase(), rev, license))
        })
        .collect()
}

/// Codes de fin de l'installation, faite par une copie d'OpenPeriph en administrateur.
pub const DONE: u32 = 0;
pub const DONE_RESTART: u32 = 3;
pub const PARTIAL: u32 = 4;
pub const NOT_FOUND: u32 = 10;
pub const DOWNLOAD_FAILED: u32 = 11;
pub const INSTALL_FAILED: u32 = 12;
/// Windows a comparé et préféré garder le pilote en place.
pub const KEPT: u32 = 13;
/// Ajouté si Windows n'a pas créé de point de restauration.
pub const NO_RESTORE: u32 = 100;

/// Résume plusieurs installations en un seul code.
pub fn combine(codes: &[u32]) -> u32 {
    let good = |c: &&u32| matches!(**c, DONE | DONE_RESTART | KEPT);
    let n = codes.iter().filter(good).count();
    if n == 0 {
        return codes.first().copied().unwrap_or(NOT_FOUND);
    }
    if n < codes.len() {
        return PARTIAL;
    }
    if codes.contains(&DONE_RESTART) { DONE_RESTART } else if codes.contains(&DONE) { DONE } else { KEPT }
}

/// Résultat à afficher : (réussi, redémarrage nécessaire, texte).
pub fn outcome(code: u32) -> (bool, bool, String) {
    let (c, note) = if (NO_RESTORE..NO_RESTORE + 50).contains(&code) { (code - NO_RESTORE, " Windows n'a pas créé de point de restauration ; le Gestionnaire de périphériques peut quand même revenir au pilote précédent.") } else { (code, "") };
    let (ok, again, t) = match c {
        DONE => (true, false, "Pilotes installés."),
        DONE_RESTART => (true, true, "Pilotes installés. Redémarre le PC pour finir."),
        PARTIAL => (false, true, "Une partie des pilotes est installée, une autre a échoué. Redémarre le PC, puis cherche à nouveau."),
        NOT_FOUND => (false, false, "Microsoft ne propose plus ces pilotes. Relance la recherche."),
        DOWNLOAD_FAILED => (false, false, "Le téléchargement a échoué. Rien n'a changé."),
        KEPT => (true, false, "Windows a comparé les deux et garde ton pilote actuel, qu'il juge mieux adapté."),
        INSTALL_FAILED => (false, false, "Windows a refusé l'installation. Le pilote précédent reste en place."),
        _ => (false, false, "L'installation s'est arrêtée avant la fin."),
    };
    (ok, again, format!("{t}{note}"))
}

// ------------------------------------------------------- Retour en arrière

/// Un pilote remplacé par une installation d'OpenPeriph.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Replaced {
    pub name: String,
    pub inst: String,
    /// Identifiant de matériel pour lequel le remettre.
    pub id: String,
    pub inf: String,
    pub provider: String,
    pub version: String,
    pub date: Option<Date>,
    /// Version installée à la place.
    pub new: String,
}

/// Une installation, et les pilotes qu'elle a remplacés.
#[derive(Debug, Clone, PartialEq)]
pub struct Copy {
    pub stamp: u64,
    pub list: Vec<Replaced>,
}

/// Nom de fichier de pilote sans surprise : « oem12.inf » ou « usbaudio2.inf ».
pub fn plain_inf(n: &str) -> bool {
    n.len() < 80 && n.to_ascii_lowercase().ends_with(".inf") && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) && !n.starts_with('.')
}

/// Compare l'inventaire d'avant et celui d'après.
pub fn replaced(before: &[Found], after: &[Found]) -> Vec<Replaced> {
    before
        .iter()
        .filter(|b| !b.inst.is_empty() && plain_inf(&b.inf) && !b.version.is_empty())
        .filter_map(|b| {
            let a = after.iter().find(|a| a.inst == b.inst)?;
            let id = b.ids.first().filter(|i| !i.contains('"'))?;
            ((&a.inf, &a.version) != (&b.inf, &b.version)).then(|| Replaced { name: b.name.clone(), inst: b.inst.clone(), id: id.clone(), inf: b.inf.to_lowercase(), provider: b.provider.clone(), version: b.version.clone(), date: b.date, new: a.version.clone() })
        })
        .collect()
}

/// Ce que la copie lancée en administrateur doit remettre.
#[derive(Debug, Clone, PartialEq)]
pub enum Back {
    /// Pilote gardé par OpenPeriph : installation, puis rang dans sa liste.
    Kept(u64, usize),
    /// Pilote gardé par Windows pour cet appareil.
    Windows(String),
}

impl Back {
    pub fn text(&self) -> String {
        match self {
            Back::Kept(s, i) => format!("copie:{s}:{i}"),
            // En chiffres : le nom d'un appareil contient des signes que la ligne de commande comprend mal.
            Back::Windows(i) => format!("windows:{}", i.bytes().map(|b| format!("{b:02x}")).collect::<String>()),
        }
    }
    pub fn parse(t: &str) -> Option<Self> {
        if let Some(h) = t.strip_prefix("windows:") {
            let b: Option<Vec<u8>> = (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect();
            return String::from_utf8(b?).ok().filter(|i| !i.is_empty() && i.len() < 400).map(Back::Windows);
        }
        let (s, i) = t.strip_prefix("copie:")?.split_once(':')?;
        Some(Back::Kept(s.parse().ok()?, i.parse().ok()?))
    }
}

/// Résultat d'un retour en arrière.
pub fn back_outcome(code: u32) -> (bool, bool, String) {
    let c = if (NO_RESTORE..NO_RESTORE + 50).contains(&code) { code - NO_RESTORE } else { code };
    let (ok, again, t) = match c {
        DONE => (true, false, "L'ancien pilote est remis."),
        DONE_RESTART => (true, true, "L'ancien pilote est remis. Redémarre le PC pour finir."),
        NOT_FOUND => (false, false, "Aucun ancien pilote n'a été gardé pour cet appareil. Rien n'a changé."),
        _ => (false, false, "Windows a refusé de remettre l'ancien pilote. Rien n'a changé."),
    };
    (ok, again, t.into())
}

#[derive(Default)]
pub struct Hub {
    pub devices: Vec<Device>,
    pub listed: bool,
    pub offers: Option<Vec<Offer>>,
    /// Ce qui se passe en ce moment.
    pub busy: Option<String>,
    /// Appareils comparés à une source : nom, et ce qui a été constaté.
    pub checked: Vec<(String, String)>,
    /// Sources qui n'ont pas répondu.
    pub failed: Vec<String>,
    /// Demande d'arrêt d'une recherche ou d'un téléchargement.
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub message: Option<(bool, String)>,
    pub restart: bool,
    /// Fabricant et modèle de la carte mère.
    pub board: (String, String),
    /// Pilotes remplacés, du plus récent au plus ancien.
    pub copies: Vec<Copy>,
}

/// Un ancien pilote fictif, pour le mode démo.
pub fn demo_copies() -> Vec<Copy> {
    vec![Copy { stamp: 1, list: vec![Replaced { name: "MediaTek Wi-Fi 6E MT7922".into(), inst: "x".into(), id: "x".into(), inf: "oem21.inf".into(), provider: "MediaTek, Inc.".into(), version: "3.3.0.908".into(), date: None, new: "3.4.0.1329".into() }] }]
}

/// Appareils fictifs du mode démo.
pub fn demo() -> (Vec<Found>, Vec<Offer>) {
    let f = |name: &str, class: &str, provider: &str, version: &str, date: Date, id: &str, problem: u32| Found {
        name: name.into(),
        own_name: if id.starts_with("USB") { name.into() } else { String::new() },
        class: class.into(),
        maker: provider.into(),
        provider: provider.into(),
        version: version.into(),
        date: Some(date),
        ids: vec![id.into()],
        problem,
        ..Default::default()
    };
    let devices = vec![
        f("NVIDIA GeForce RTX 4070", "Display", "NVIDIA", "32.0.15.6094", (2026, 8, 14), "PCI\\VEN_10DE&DEV_2484&SUBSYS_404C1458&REV_A1", 0),
        f("Realtek PCIe 2.5GbE Family Controller", "Net", "Realtek", "10.68.815.2023", (2023, 8, 15), "PCI\\VEN_10EC&DEV_8125&SUBSYS_E0001458&REV_05", 0),
        f("MediaTek Wi-Fi 6E MT7922", "Net", "MediaTek, Inc.", "3.4.0.1329", (2025, 8, 4), "PCI\\VEN_14C3&DEV_0616&SUBSYS_E0C614C3&REV_00", 0),
        f("Realtek High Definition Audio", "MEDIA", "Realtek", "6.0.9927.1", (2025, 11, 4), "HDAUDIO\\FUNC_01&VEN_10EC&DEV_1220&SUBSYS_1458A0C3", 0),
        f("AMD PSP 11.0 Device", "System", "Advanced Micro Devices", "5.43.0.0", (2026, 2, 3), "PCI\\VEN_1022&DEV_1649&SUBSYS_16491022&REV_00", 0),
        f("Contrôleur USB inconnu", "", "", "", (2006, 6, 21), "PCI\\VEN_1B21&DEV_2142&SUBSYS_87561043&REV_00", 28),
        f("SteelSeries Apex 5", "Keyboard", "Microsoft", "10.0.26100.1", (2006, 6, 21), "USB\\VID_1038&PID_161C&REV_0129&MI_00", 0),
        f("SteelSeries Arctis 5", "MEDIA", "Microsoft", "10.0.26100.1", (2006, 6, 21), "USB\\VID_1038&PID_12AA&REV_0119&MI_00", 0),
        f("G502 HERO Gaming Mouse", "Mouse", "Logitech", "2026.4.0.1", (2026, 4, 2), "USB\\VID_046D&PID_C08B&REV_2703&MI_00", 0),
        f("Razer Firefly V2", "Mouse", "Razer Inc", "6.2.9200.16545", (2024, 3, 12), "USB\\VID_1532&PID_0C04&REV_0200&MI_00", 0),
    ];
    let o = |n: u8, title: &str, maker: &str, class: &str, hw: &str, date: Date, size: u64| Offer {
        id: format!("{n:08x}-0000-4000-8000-000000000000"),
        revision: 1,
        title: title.into(),
        maker: maker.into(),
        class: class.into(),
        hardware: hw.into(),
        date: Some(date),
        size,
        ..Default::default()
    };
    let offers = vec![
        o(1, "ASMedia - USB - 1.16.67.1", "ASMedia", "USB", "PCI\\VEN_1B21&DEV_2142", (2025, 5, 20), 1_900_000),
        o(2, "Realtek Semiconductor Corp. - Net - 11.29.50.202", "Realtek", "Networking", "PCI\\VEN_10EC&DEV_8125", (2026, 2, 2), 2_800_000),
        o(3, "NVIDIA - Display - 32.0.15.6070", "NVIDIA", "Video", "PCI\\VEN_10DE&DEV_2484", (2026, 5, 2), 910_000_000),
        Offer {
            source: Source::Nvidia,
            get: Get::Setup { url: "https://fr.download.nvidia.com/demo.exe".into(), sha1: None, signer: "NVIDIA Corporation" },
            have: "560.94".into(),
            version: "621.47".into(),
            newer: true,
            notes: Some("https://www.nvidia.com/drivers/".into()),
            ..o(4, "NVIDIA GeForce Game Ready 621.47", "NVIDIA", "Video", "PCI\\VEN_10DE&DEV_2484", (2026, 12, 1), 1_116_000_000)
        },
        Offer {
            source: Source::Amd,
            get: Get::Page("https://www.amd.com/en/support/downloads/drivers.html/chipsets/am4/x570.html".into()),
            model: "Chipset AMD X570".into(),
            have: "8.05.04.516".into(),
            version: "8.11.26.148".into(),
            newer: true,
            ..o(5, "Pilotes du chipset AMD 8.11.26.148", "AMD", "System", "", (2026, 12, 3), 0)
        },
    ];
    (devices, offers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retour_en_arriere() {
        let f = |inst: &str, inf: &str, v: &str| Found { name: "Réseau".into(), inst: inst.into(), inf: inf.into(), version: v.into(), ids: vec!["PCI\\VEN_10EC&DEV_8125".into()], ..Default::default() };
        let before = [f("A", "oem4.inf", "1.0"), f("B", "usb.inf", "10.0"), f("C", "oem9.inf", "3"), f("D", "..\\x.inf", "1")];
        let after = [f("A", "oem12.inf", "2.0"), f("B", "usb.inf", "10.0"), f("D", "oem1.inf", "2")];
        let r = replaced(&before, &after);
        assert_eq!(r.len(), 1, "ni l'inchangé, ni le débranché, ni un nom suspect");
        assert_eq!((r[0].inf.as_str(), r[0].version.as_str(), r[0].new.as_str()), ("oem4.inf", "1.0", "2.0"));
        for b in [Back::Kept(1798700000, 2), Back::Windows("PCI\\VEN_10EC&DEV_8125\\4&\"é".into())] {
            assert!(b.text().bytes().all(|c| c.is_ascii_alphanumeric() || c == b':'));
            assert_eq!(Back::parse(&b.text()), Some(b));
        }
        assert!(["", "copie:x:1", "windows:", "windows:zz", "windows:4", "autre:1"].iter().all(|t| Back::parse(t).is_none()));
    }

    #[test]
    fn range_et_reconnait() {
        let (mut f, offers) = demo();
        // Deuxième morceau du même clavier, et un appareil purement logiciel.
        f.push(Found { name: "Périphérique USB composite".into(), class: "USB".into(), provider: "Microsoft".into(), ids: vec!["USB\\Vid_1038&Pid_161c&REV_0129".into()], ..Default::default() });
        f.push(Found { name: "Imprimante PDF".into(), ids: vec!["ROOT\\PRINT".into()], problem: 28, ..Default::default() });
        let d = tidy(f);
        assert_eq!(d.len(), 10);
        assert_eq!((d[0].problem, d[0].vendor.unwrap().name), (28, "ASMedia"), "les problèmes d'abord");
        let k = d.iter().find(|d| d.name == "SteelSeries Apex 5").unwrap();
        assert_eq!((k.group, k.firmware.as_deref(), k.ids.len()), (Group::Peripheral, Some("1.29"), 2));
        assert!(k.search_url().unwrap().contains("site%3Asteelseries%2Ecom%20Apex%205"));
        assert!(d.iter().any(|d| d.name == "Logitech G502 HERO Gaming Mouse" && d.firmware.as_deref() == Some("27.03")));
        let g = target(&offers[1], &d).unwrap();
        assert_eq!(g.name, "Realtek PCIe 2.5GbE Family Controller");
        assert_eq!(g.catalog_url().unwrap(), "https://www.catalog.update.microsoft.com/Search.aspx?q=PCI%5CVEN%5F10EC%26DEV%5F8125");
        assert_eq!(offers.iter().map(|o| advice(o, target(o, &d))).collect::<Vec<_>>(), [Advice::Repairs, Advice::Newer, Advice::Older, Advice::Newer, Advice::Newer]);
        assert_eq!(advice(&Offer { class: "Firmware".into(), ..Default::default() }, None), Advice::Firmware);
        assert_eq!(nice_version("32.0.15.6094", vendor_of("PCI\\VEN_10DE&DEV_2484")), "560.94");
    }

    #[test]
    fn commande_stricte() {
        let id = "0a1b2c3d-0000-4000-8000-0123456789ab";
        let o = Offer { id: id.into(), revision: 201, license: Some("texte".into()), ..Default::default() };
        assert_eq!(parse(&command(&o)), [(id.to_string(), 201, true)]);
        for bad in ["", "abc:1", &format!("{id}"), &format!("{id}:x"), &format!("{id}:1:Z"), &format!("{id}:1:L:2"), "0a1b2c3d-0000-4000-8000-0123456789a\":1"] {
            assert!(parse(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn dates_et_resultats() {
        assert_eq!(ole_date(45_658.0), Some((2025, 1, 1)));
        assert_eq!(ole_date(38_889.0), Some((2006, 6, 21)));
        assert_eq!(ole_date(0.0), None);
        assert_eq!((outcome(3).0, outcome(3).1, outcome(103).0), (true, true, true));
        assert_eq!([&[DONE, KEPT][..], &[KEPT], &[DONE, DONE_RESTART], &[DONE, INSTALL_FAILED], &[DOWNLOAD_FAILED], &[]].map(combine), [DONE, KEPT, DONE_RESTART, PARTIAL, DOWNLOAD_FAILED, NOT_FOUND]);
        assert!(outcome(103).2.contains("point de restauration") && !outcome(12).0 && !outcome(999).0);
    }

    #[test]
    fn fabricants_sans_doublon() {
        let mut all: Vec<u16> = VENDORS.iter().flat_map(|v| v.ids).copied().collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(n, all.len());
        for (n, v) in [("Gigabyte Technology Co., Ltd.", "Gigabyte"), ("ASUSTeK COMPUTER INC.", "ASUS"), ("Micro-Star International Co., Ltd.", "MSI"), ("ASRock", "ASRock"), ("Dell Inc.", "Dell"), ("LENOVO", "Lenovo")] {
            assert_eq!(vendor_named(n).map(|v| v.name), Some(v), "{n}");
        }
        assert_eq!(vendor_named("To be filled by O.E.M."), None);
        assert!(VENDORS.iter().all(|v| v.page.is_empty() || v.page.starts_with("https://") && v.page.contains(v.site)));
    }

    /// Sur un vrai Windows seulement : lit les appareils et interroge Windows Update, sans rien installer.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn vrai_windows() {
        let d = tidy(crate::platform::devices());
        for d in &d {
            println!("{:?} | {} | {:?} | {} | {} | {:?} | {:?} | {}", d.group, d.name, d.vendor.map(|v| v.name), d.provider, d.version, d.date, d.firmware, d.problem);
        }
        assert!(!d.is_empty());
        let pc = crate::platform::pc();
        println!("{pc:?}");
        assert!(pc.build > 10_000);
        // La vérification de signature accepte un vrai programme signé, et lui seul.
        let signed = std::path::Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe");
        if signed.exists() {
            assert_eq!(crate::platform::signed_by(signed, "Microsoft"), Ok(()));
            println!("{:?}", crate::platform::signed_by(signed, "NVIDIA Corporation").unwrap_err());
        }
        assert!(crate::platform::signed_by(&std::env::current_exe().unwrap(), "Microsoft").is_err());
        match crate::platform::driver_search() {
            Ok(o) => {
                println!("{} proposition(s)", o.len());
                for o in &o {
                    println!("{o:?} -> {:?}", advice(o, target(o, &d)));
                }
            }
            Err(e) => println!("recherche : {e}"),
        }
    }
}
