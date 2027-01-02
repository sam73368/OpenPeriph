//! Logiciels qui commandent les mêmes appareils, et leur fermeture à la demande.
//!
//! Seuls les programmes de cette liste peuvent être fermés. Rien n'est désinstallé, ni
//! désactivé : ils reviennent quand l'utilisateur les rouvre, ou au prochain démarrage.

use crate::platform::{self, Kill};
use crate::state::{Shared, State};
use std::time::Duration;

pub struct App {
    pub name: &'static str,
    /// Leur présence signale un conflit.
    detect: &'static [&'static str],
    /// Fermés avec, sinon ils relancent les premiers.
    also: &'static [&'static str],
    /// Tout ce qui tourne depuis ce dossier fait partie du logiciel.
    folder: &'static str,
    /// Fabricants (USB) des appareils qu'il commande ; vide : toutes les marques.
    vendors: &'static [u16],
}

const fn app(name: &'static str, detect: &'static [&'static str], also: &'static [&'static str], folder: &'static str, vendors: &'static [u16]) -> App {
    App { name, detect, also, folder, vendors }
}

pub const APPS: [App; 17] = [
    app("SteelSeries GG", &["steelseriesgg.exe", "steelseriesengine.exe", "steelseriesengine3.exe"], &["steelseriesggclient.exe"], "\\steelseries\\gg\\", &[0x1038]),
    app("Logitech G HUB", &["lghub.exe", "lghub_agent.exe"], &["lghub_system_tray.exe"], "", &[0x046D]),
    app(
        "Razer Synapse",
        &["razer synapse 3.exe", "razer synapse service.exe", "razerappengine.exe"],
        &["razer synapse service process.exe", "razer central.exe", "razercentralservice.exe"],
        "",
        &[0x1532],
    ),
    app("OpenRGB", &["openrgb.exe"], &[], "", &[]),
    app("SignalRGB", &["signalrgb.exe"], &["signalrgblauncher.exe"], "", &[]),
    app("RGB Fusion", &["rgbfusion.exe", "selledv2.exe"], &[], "", &[0x048D, 0x10DE]),
    app("Gigabyte Control Center", &["gigabytecontrolcenter.exe"], &[], "", &[0x048D, 0x10DE]),
    app("Corsair iCUE", &["icue.exe"], &[], "", &[0x1B1C]),
    app("ASUS Armoury Crate", &["armourycrate.exe"], &[], "", &[0x0B05, 0x10DE]),
    app("HyperX NGENUITY", &["ngenuity2.exe"], &[], "", &[0x0951, 0x03F0]),
    app("Cooler Master MasterPlus", &["masterplusapp.exe"], &[], "", &[0x2516]),
    app("Roccat Swarm", &["roccat_swarm.exe"], &[], "", &[0x1E7D, 0x10F5]),
    // Même but qu'OpenPeriph, mêmes appareils.
    app("OpenMouse", &["openmouse.exe"], &[], "", &[]),
    // Ils prennent la manette pour eux.
    app("DS4Windows", &["ds4windows.exe"], &[], "", &[0x054C]),
    app("DSX", &["dsx.exe", "dualsensex.exe"], &[], "", &[0x054C]),
    app("DualSenseY", &["dualsensey.exe"], &[], "", &[0x054C]),
    app("ZerkSense5", &["zerksense5.exe"], &[], "", &[0x054C]),
];

impl App {
    /// Un logiciel de manette ?
    pub fn pad(&self) -> bool {
        self.vendors == [crate::manette::SONY]
    }
    /// `exe` et `path` en minuscules.
    fn owns(&self, exe: &str, path: &str) -> bool {
        self.detect.contains(&exe) || self.also.contains(&exe) || (!self.folder.is_empty() && path.contains(self.folder))
    }
}

/// Indices dans `APPS` des logiciels ouverts, d'après les noms des programmes.
pub fn found(open: &[String]) -> Vec<usize> {
    (0..APPS.len()).filter(|i| APPS[*i].detect.iter().any(|d| open.iter().any(|o| o == d))).collect()
}

/// Parmi les logiciels ouverts, ceux qui commandent aussi cet appareil (« 1038:161c »).
pub fn blocking(open: &[usize], key: &str) -> Vec<usize> {
    let vid = key.get(..4).and_then(|v| u16::from_str_radix(v, 16).ok()).unwrap_or(0);
    open.iter().copied().filter(|i| APPS.get(*i).is_some_and(|a| a.vendors.is_empty() || a.vendors.contains(&vid))).collect()
}

/// « A », « A et B », « A, B et C ».
pub fn names(ids: &[usize]) -> String {
    let v: Vec<&str> = ids.iter().filter_map(|i| APPS.get(*i)).map(|a| a.name).collect();
    match v.split_last() {
        None => String::new(),
        Some((l, [])) => l.to_string(),
        Some((l, rest)) => format!("{} et {l}", rest.join(", ")),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Closing {
    Running(Vec<usize>),
    /// `left` : encore ouverts. `denied` : Windows a refusé, il faut un administrateur.
    Done { closed: Vec<usize>, left: Vec<usize>, denied: bool },
    /// L'utilisateur a répondu non à Windows, ou la demande a échoué.
    Refused(Vec<usize>, String),
}

/// Ferme les logiciels demandés. Retourne ceux qui restent, et si c'est faute de droits.
/// `admin` : aussi arrêter les services, ce que Windows n'accepte que d'un administrateur.
fn close(ids: &[usize], admin: bool) -> (Vec<usize>, bool) {
    let mut denied = false;
    // Trois passages : un programme peut en relancer un autre en mourant.
    for pass in 0..3 {
        let mut again = false;
        denied = false;
        for p in platform::process_list() {
            if !ids.iter().filter_map(|i| APPS.get(*i)).any(|a| a.owns(&p.exe, &p.path)) {
                continue;
            }
            again = true;
            if admin && pass == 0 {
                platform::stop_service(p.pid);
            }
            denied |= platform::kill(p.pid, &p.exe) == Kill::Denied;
        }
        if !again {
            break;
        }
        std::thread::sleep(Duration::from_millis(700));
    }
    let now = found(&platform::processes());
    (ids.iter().copied().filter(|i| now.contains(i)).collect(), denied)
}

/// Ferme en arrière-plan et range le résultat dans l'état. `admin` ouvre la demande de Windows.
pub fn start(shared: &Shared, s: &mut State, ids: Vec<usize>, admin: bool) {
    s.closing = Some(Closing::Running(ids.clone()));
    let shared = shared.clone();
    std::thread::spawn(move || {
        let result = if admin {
            let list: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
            platform::run_as_admin(&format!("--fermer {}", list.join(","))).map(|_| {
                let now = found(&platform::processes());
                (ids.iter().copied().filter(|i| now.contains(i)).collect::<Vec<_>>(), false)
            })
        } else {
            Ok(close(&ids, false))
        };
        let open = found(&platform::processes());
        let mut s = shared.lock();
        s.conflicts = open;
        s.closing = Some(match result {
            Ok((left, denied)) => {
                let closed: Vec<usize> = ids.into_iter().filter(|i| !left.contains(i)).collect();
                if !closed.is_empty() {
                    s.note(format!("Fermé : {}", names(&closed)));
                    // Les appareils viennent d'être libérés : on les rouvre et on renvoie les couleurs.
                    s.want_rescan = true;
                }
                if !left.is_empty() {
                    s.note(format!("Encore ouvert : {}", names(&left)));
                }
                Closing::Done { closed, left, denied }
            }
            Err(e) => Closing::Refused(ids, e),
        });
    });
}

/// Partie lancée en administrateur : `openperiph.exe --fermer 0,2`. Seuls des numéros de
/// la liste ci-dessus sont acceptés.
pub fn admin_main(list: &str) {
    let ids: Vec<usize> = list.split(',').filter_map(|x| x.parse().ok()).filter(|i| *i < APPS.len()).collect();
    close(&ids, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnait_seulement_la_liste() {
        let open = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(found(&open(&["explorer.exe", "lghub_agent.exe", "steelseriesgg.exe"])), [0, 1]);
        assert!(found(&open(&["explorer.exe", "discord.exe", "openperiph.exe", "lghub_updater.exe"])).is_empty());
        let any = |exe: &str, path: &str| APPS.iter().any(|a| a.owns(exe, path));
        // Sonar et les autres modules de GG n'ont pas de nom stable, mais un dossier.
        assert!(any("steelseriessonar.exe", "c:\\program files\\steelseries\\gg\\apps\\sonar\\steelseriessonar.exe"));
        for e in ["explorer.exe", "svchost.exe", "csrss.exe", "openperiph.exe", "lghub_updater.exe", "steam.exe", ""] {
            assert!(!any(e, "c:\\windows\\explorer.exe") && !any(e, ""), "{e}");
        }
        for a in &APPS {
            for e in a.detect.iter().chain(a.also) {
                assert!(e.ends_with(".exe") && *e == e.to_lowercase(), "{e}");
            }
        }
    }

    #[test]
    fn sait_qui_gene_quoi() {
        let all: Vec<usize> = (0..APPS.len()).collect();
        assert_eq!(names(&blocking(&all, "1038:161c")), "SteelSeries GG, OpenRGB, SignalRGB et OpenMouse");
        assert_eq!(names(&blocking(&[0, 1, 2, 5], "1532:0c01")), "Razer Synapse");
        assert_eq!(names(&blocking(&[0, 1, 2, 5], "048d:8297")), "RGB Fusion");
        assert!(blocking(&[], "x").is_empty());
    }

    #[test]
    fn ecrit_les_noms() {
        assert_eq!(names(&[]), "");
        assert_eq!(names(&[1]), "Logitech G HUB");
        assert_eq!(names(&[0, 1, 2]), "SteelSeries GG, Logitech G HUB et Razer Synapse");
        assert_eq!(names(&[99]), "");
    }
}
