//! Côté appli du contrat « Tout mettre à jour » de Copper. À copier tel quel (dépendance :
//! `windows-sys` avec `Win32_Foundation`, `Win32_Security`, `Win32_System_Threading`).
//!
//! Tout est propre à la session Windows et au processus : rien ne reste après un plantage.
//! - `Local\Copper.Quitter.<pid>` : évènement que Copper déclenche pour demander la fermeture ;
//! - `Local\Copper.Occupe.<pid>` : existe tant que l'appli ne doit pas être fermée ;
//! - `<exe>.verrou` : ouvert sans partage par celui, appli ou Copper, qui remplace l'exe ;
//! - `<exe>.reprise` (facultatif) : arguments avec lesquels relancer l'appli.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, WaitForSingleObject};

fn large(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// `<exe>.<suffixe>`
pub fn a_cote(exe: &Path, suffixe: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".");
    s.push(suffixe);
    s.into()
}

/// Au démarrage : appelle `quitter` (sur un autre fil) quand Copper demande la fermeture. L'appli
/// enregistre ce qui doit l'être et se termine en moins de 15 s, sans question. Si elle a un
/// travail non enregistré, elle ne fait rien : Copper reporte sa mise à jour.
/// Sans cet appel, Copper ne ferme jamais l'appli : la nouvelle version sert à l'ouverture suivante.
pub fn ecouter(quitter: impl Fn() + Send + 'static) {
    let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, large(&format!(r"Local\Copper.Quitter.{}", std::process::id())).as_ptr()) } as isize;
    if h != 0 {
        std::thread::spawn(move || {
            while unsafe { WaitForSingleObject(h as HANDLE, INFINITE) } == 0 {
                quitter();
            }
        });
    }
}

/// À garder pendant une opération en cours ou tant qu'un travail n'est pas enregistré.
pub struct Occupe(isize);

impl Occupe {
    pub fn nouveau() -> Self {
        Occupe(unsafe { CreateMutexW(std::ptr::null(), 0, large(&format!(r"Local\Copper.Occupe.{}", std::process::id())).as_ptr()) } as isize)
    }
}

impl Drop for Occupe {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { CloseHandle(self.0 as HANDLE) };
        }
    }
}

/// Droit d'écrire `exe`, à garder du début du téléchargement à la fin du remplacement. `None` :
/// quelqu'un d'autre le remplace. Le fichier disparaît avec le verrou, même après un plantage.
pub fn verrou(exe: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const SUPPRIMER_A_LA_FERMETURE: u32 = 0x0400_0000;
    std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).custom_flags(SUPPRIMER_A_LA_FERMETURE).open(a_cote(exe, "verrou")).ok()
}

/// Copper installé et capable de tout mettre à jour (marqueur `CopperCli` de l'exe, absent avant
/// la 0.3.0). Lit l'exe : à appeler une fois, hors du fil de l'interface.
pub fn copper() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\Copper\Copper-setup.exe");
    let marque: Vec<u8> = "CopperCli".encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::read(&p).ok()?.windows(marque.len()).any(|w| w == marque).then_some(p)
}

/// Le bouton « Tout mettre à jour ». `langue` : `"fr"` ou `"en"`.
pub fn tout_mettre_a_jour(copper: &Path, langue: &str) -> std::io::Result<()> {
    std::process::Command::new(copper).args(["--update-all", "--lang", langue]).spawn().map(|_| ())
}
