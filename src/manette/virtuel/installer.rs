//! Les deux outils libres dont la manette virtuelle se sert. Rien n'est téléchargé sans un clic :
//! le fichier vient de la page officielle sur GitHub, son empreinte et sa signature sont vérifiées,
//! puis son propre installateur s'ouvre et l'utilisateur décide.

use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outil {
    Usbip,
    HidHide,
}

impl Outil {
    pub fn name(self) -> &'static str {
        match self {
            Outil::Usbip => "usbip-win2",
            Outil::HidHide => "HidHide",
        }
    }
    pub fn depot(self) -> &'static str {
        match self {
            Outil::Usbip => "vadimgrn/usbip-win2",
            Outil::HidHide => "nefarius/HidHide",
        }
    }
    /// Nom attendu dans la signature de l'installateur, quand on le connaît.
    fn editeur(self) -> &'static str {
        match self {
            Outil::Usbip => "",
            Outil::HidHide => "Nefarius Software Solutions",
        }
    }
    /// Est-ce l'installateur Windows 64 bits ?
    fn fichier(self, n: &str) -> bool {
        let (a, b) = match self {
            Outil::Usbip => ("USBip-", "-x64.exe"),
            Outil::HidHide => ("HidHide_", "_x64.exe"),
        };
        n.strip_prefix(a).and_then(|n| n.strip_suffix(b)).is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Etape {
    #[default]
    Rien,
    Telecharge(Outil, f32),
    /// L'installateur est ouvert : la suite est chez lui.
    Ouvert(Outil),
    Erreur(Outil, String),
}

static ETAPE: Mutex<Etape> = Mutex::new(Etape::Rien);

pub fn etape() -> Etape {
    ETAPE.lock().unwrap().clone()
}

/// Télécharge, vérifie et ouvre l'installateur.
pub fn lancer(o: Outil) {
    {
        let mut e = ETAPE.lock().unwrap();
        if matches!(*e, Etape::Telecharge(..)) {
            return;
        }
        *e = Etape::Telecharge(o, 0.0);
    }
    std::thread::spawn(move || {
        let r = ouvrir(o);
        *ETAPE.lock().unwrap() = match r {
            Ok(()) => Etape::Ouvert(o),
            Err(e) => Etape::Erreur(o, e),
        };
    });
}

/// Télécharge et vérifie. Rend le chemin du fichier.
pub fn chercher(o: Outil) -> Result<std::path::PathBuf, String> {
    let (name, data, sure) = crate::update::tool(o.depot(), &|n| o.fichier(n), &|p| *ETAPE.lock().unwrap() = Etape::Telecharge(o, p))?;
    let dir = crate::config::Config::dir().join("outils");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let f = dir.join(name);
    std::fs::write(&f, data).map_err(|e| format!("impossible d'écrire l'installateur ({e})"))?;
    if !sure && o.editeur().is_empty() {
        return Err("GitHub n'a pas donné l'empreinte du fichier".into());
    }
    // Une signature que Windows reconnaît, et le bon éditeur quand on le connaît.
    crate::platform::signed_by(&f, o.editeur()).inspect_err(|_| {
        let _ = std::fs::remove_file(&f);
    })?;
    Ok(f)
}

fn ouvrir(o: Outil) -> Result<(), String> {
    crate::platform::launch(&chercher(o)?.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bon_fichier() {
        let u = |n| Outil::Usbip.fichier(n);
        assert!(u("USBip-0.9.7.8-x64.exe") && Outil::HidHide.fichier("HidHide_1.5.230_x64.exe"));
        assert!(!u("USBip-0.9.7.8-arm64.exe") && !u("USBip--x64.exe") && !u("USBip-0.9.7.8-x64-debug.exe") && !u("USBip-../a-x64.exe"));
    }
}
