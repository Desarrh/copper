//! Téléchargement, vérification, installation par utilisateur, raccourcis, registre.
//!
//! Tout va dans `%LOCALAPPDATA%\Programs\Copper\<App>\` (sans droits admin). `COPPER_SANDBOX=<dossier>`
//! redirige tout pour les tests : fichiers sous `<dossier>`, registre sous `HKCU\Software\CopperSandbox`.

use crate::apps::{App, SUITE, SUITE_REPO, setup_name};
use socle::tr;
use crate::distant::{Echec, Remote};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicU32;

pub struct Places {
    pub root: PathBuf,
    pub menu: PathBuf,
    pub uninstall_key: String,
    pub run_key: String,
}

pub fn places() -> Places {
    if let Some(sb) = std::env::var_os("COPPER_SANDBOX").map(PathBuf::from) {
        return Places {
            root: sb.join("Programs").join(SUITE),
            menu: sb.join("Menu").join(SUITE),
            uninstall_key: format!(r"Software\{SUITE}Sandbox\Uninstall\{SUITE}"),
            run_key: format!(r"Software\{SUITE}Sandbox\Run"),
        };
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    Places {
        root: env("LOCALAPPDATA").join("Programs").join(SUITE),
        menu: env("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs").join(SUITE),
        uninstall_key: format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{SUITE}"),
        run_key: r"Software\Microsoft\Windows\CurrentVersion\Run".into(),
    }
}

impl Places {
    pub fn exe(&self, app: &App) -> PathBuf {
        self.root.join(app.dir).join(app.asset)
    }
    /// Exe d'une installation d'avant le renommage (`Programs\Copper\Centre\Centre.exe`), s'il est là.
    pub fn old_exe(&self, app: &App) -> Option<PathBuf> {
        app.old.map(|(d, a)| self.root.join(d).join(a)).filter(|p| p.exists())
    }
    /// Dernières versions vues sur GitHub.
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache.json")
    }
    pub fn setup(&self) -> PathBuf {
        self.root.join(setup_name())
    }
}

pub fn sha256_file(p: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).ok()?;
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// ---------------------------------------------------------------------------------------------
// Installation
// ---------------------------------------------------------------------------------------------

/// Première installation d'une appli : télécharge, met en place, crée le raccourci et règle le
/// démarrage avec Windows. Une appli déjà là passe par [`crate::maj::mettre_a_jour`].
pub fn install_app(pl: &Places, app: &App, r: &Remote, autostart: bool, progress: &AtomicU32) -> Result<(), Echec> {
    let dest = pl.exe(app);
    std::fs::create_dir_all(pl.root.join(app.dir)).map_err(|e| e.to_string())?;
    let _verrou = crate::contrat::verrou(&dest).ok_or_else(|| tr!("une autre mise à jour est en cours").to_string())?;
    let tmp = crate::distant::telecharger(r, &dest, progress)?;
    crate::win::renommer(&tmp, &dest).map_err(|e| tr!("impossible d'installer : {e}", e = e))?;
    finir(pl, app, autostart);
    Ok(())
}

/// Raccourci et démarrage avec Windows d'une appli en place.
pub fn finir(pl: &Places, app: &App, autostart: bool) {
    let _ = shortcut(&pl.menu.join(format!("{}.lnk", app.name)), &pl.exe(app), app.desc);
    if let Some((name, arg)) = app.run {
        set_autostart(pl, name, arg, &pl.exe(app), autostart);
    }
}

/// Démarrage avec Windows : même valeur `Run` que celle qu'écrit l'appli elle-même.
pub fn set_autostart(pl: &Places, name: &str, arg: &str, exe: &Path, on: bool) {
    if on {
        reg_set(&pl.run_key, name, &format!("\"{}\" {arg}", exe.display()));
    } else {
        reg_delete_value(&pl.run_key, name);
    }
}

/// Installation sous l'ancien nom (`Centre\Centre.exe`) : le dossier et l'exe prennent le nouveau nom ;
/// l'ancienne version marche encore ainsi si sa mise à jour échoue ensuite. Un dossier qui ne se renomme pas
/// contient une appli encore ouverte : on demande de la fermer.
pub fn migrate_old(pl: &Places, app: &App) -> Result<(), String> {
    let Some((od, oa)) = app.old else { return Ok(()) };
    let (odir, dir) = (pl.root.join(od), pl.root.join(app.dir));
    if !odir.is_dir() || od.eq_ignore_ascii_case(app.dir) {
        return Ok(());
    }
    if !dir.exists() {
        std::fs::rename(&odir, &dir).map_err(|_| tr!("fermez {a} puis relancez l'installation", a = app.name))?;
    } else {
        let _ = std::fs::remove_dir_all(&odir);
    }
    let (old, exe) = (dir.join(oa), pl.exe(app));
    if old.exists() && !exe.exists() {
        std::fs::rename(&old, &exe).map_err(|e| e.to_string())?;
    }
    finir(pl, app, autostart_on(pl, app));
    Ok(())
}

/// Anciennes versions laissées par une mise à jour (celles encore lancées restent).
pub fn clean_old(exe: &Path) {
    // version à l'essai (mise à jour faite par l'appli) : son `.old` sert à revenir en arrière
    if crate::contrat::a_cote(exe, "essai").exists() {
        return;
    }
    let Some(dir) = exe.parent() else { return };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.contains(".exe.old") || n.contains(".copper-old") || n.ends_with(".download") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Le démarrage avec Windows de cette appli est-il réglé (par Suite ou par l'appli) ?
pub fn autostart_on(pl: &Places, app: &App) -> bool {
    app.run.is_some_and(|(name, _)| reg_get(&pl.run_key, name).is_some())
}

/// Copie l'installateur dans le dossier (il sert à mettre à jour et à désinstaller) et inscrit
/// Copper dans « Applications installées ».
pub fn register(pl: &Places) -> Result<(), String> {
    std::fs::create_dir_all(&pl.root).map_err(|e| e.to_string())?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let setup = pl.setup();
    // jamais une version plus ancienne par-dessus (vieil installateur resté dans Téléchargements)
    if !same_file(&me, &setup) && crate::win::version(&setup) < crate::distant::version(env!("CARGO_PKG_VERSION")) {
        let _ = std::fs::remove_file(setup.with_extension("exe.old"));
        if setup.exists() {
            let _ = std::fs::rename(&setup, setup.with_extension("exe.old"));
        }
        std::fs::copy(&me, &setup).map_err(|e| e.to_string())?;
    }
    let _ = shortcut(&pl.menu.join(format!("{SUITE}.lnk")), &setup, "Installer ou mettre à jour les applis");
    let size_kb = dir_size(&pl.root) / 1024;
    let k = pl.uninstall_key.as_str();
    let s = setup.display();
    reg_set(k, "DisplayName", SUITE);
    reg_set(k, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    reg_set(k, "Publisher", "Desarrh");
    reg_set(k, "DisplayIcon", &format!("{s},0"));
    reg_set(k, "InstallLocation", &pl.root.display().to_string());
    reg_set(k, "UninstallString", &format!("\"{s}\" --uninstall"));
    reg_set(k, "QuietUninstallString", &format!("\"{s}\" --uninstall --quiet"));
    reg_set(k, "ModifyPath", &format!("\"{s}\""));
    reg_set(k, "URLInfoAbout", &format!("https://github.com/Desarrh/{SUITE_REPO}"));
    reg_set_dword(k, "EstimatedSize", size_kb.min(u32::MAX as u64) as u32);
    reg_set_dword(k, "NoRepair", 1);
    Ok(())
}

pub fn installed(pl: &Places) -> bool {
    crate::apps::APPS.iter().any(|a| pl.exe(a).exists() || pl.old_exe(a).is_some())
}

/// Tout enlever sauf les réglages des applis (`%APPDATA%\<App>`). Renvoie ce qui n'a pas pu
/// être supprimé (appli encore ouverte).
pub fn uninstall(pl: &Places) -> Vec<String> {
    let mut left = Vec::new();
    let root_s = pl.root.display().to_string().to_lowercase();
    for app in crate::apps::APPS {
        if let Some((name, _)) = app.run {
            // Seulement une entrée qui pointe dans notre dossier (pas une copie portable ailleurs).
            if reg_get(&pl.run_key, name).is_some_and(|v| v.to_lowercase().contains(&root_s)) {
                reg_delete_value(&pl.run_key, name);
            }
        }
        for d in std::iter::once(app.dir).chain(app.old.map(|(d, _)| d)) {
            let dir = pl.root.join(d);
            if dir.exists() && std::fs::remove_dir_all(&dir).is_err() && !left.iter().any(|n| n == app.name) {
                left.push(app.name.to_string());
            }
        }
    }
    // seulement nos raccourcis : une appli que Copper ne gère plus (Recap) garde le sien
    for a in crate::apps::APPS {
        let _ = std::fs::remove_file(pl.menu.join(format!("{}.lnk", a.name)));
    }
    let _ = std::fs::remove_file(pl.menu.join(format!("{SUITE}.lnk")));
    let _ = std::fs::remove_dir(&pl.menu);
    let _ = std::fs::remove_file(pl.setup());
    let _ = std::fs::remove_file(pl.setup().with_extension("exe.old"));
    clean_old(&pl.setup());
    let _ = std::fs::remove_file(pl.cache());
    let _ = std::fs::remove_dir(&pl.root);
    if left.is_empty() {
        reg_delete_tree(&pl.uninstall_key);
    }
    left
}

/// Lancé depuis le dossier installé : on se copie dans %TEMP% et on relance la copie, pour
/// pouvoir supprimer le dossier (Windows ne supprime pas un exe en cours).
pub fn relaunch_from_temp(pl: &Places) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    if !me.starts_with(&pl.root) {
        return false;
    }
    let tmp = std::env::temp_dir().join(format!("{SUITE}-uninstall-{}.exe", std::process::id()));
    if std::fs::copy(&me, &tmp).is_err() {
        return false;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    Command::new(&tmp).args(args).spawn().is_ok()
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn dir_size(d: &Path) -> u64 {
    std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            _ => 0,
        })
        .sum()
}

// ---------------------------------------------------------------------------------------------
// Raccourci du menu Démarrer
// ---------------------------------------------------------------------------------------------

fn shortcut(lnk: &Path, target: &Path, desc: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    use windows::core::{HSTRING, Interface};
    if let Some(p) = lnk.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        if let Some(d) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?;
        }
        link.SetDescription(&HSTRING::from(tr!(desc)))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
    }
}

// ---------------------------------------------------------------------------------------------
// Registre (HKCU seulement)
// ---------------------------------------------------------------------------------------------

use windows_sys::Win32::System::Registry::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn with_key(key: &str, f: impl FnOnce(HKEY)) {
    let mut h = std::ptr::null_mut();
    let k = wide(key);
    if unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut h, std::ptr::null_mut()) } == 0 {
        f(h);
        unsafe { RegCloseKey(h) };
    }
}

fn reg_set(key: &str, name: &str, val: &str) {
    let (n, v) = (wide(name), wide(val));
    with_key(key, |h| unsafe {
        RegSetValueExW(h, n.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
    });
}

fn reg_set_dword(key: &str, name: &str, val: u32) {
    let n = wide(name);
    with_key(key, |h| unsafe {
        RegSetValueExW(h, n.as_ptr(), 0, REG_DWORD, &val as *const u32 as *const u8, 4);
    });
}

pub fn reg_get(key: &str, name: &str) -> Option<String> {
    let (k, n) = (wide(key), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    if r != 0 {
        return None;
    }
    buf.truncate((len as usize / 2).saturating_sub(1));
    Some(String::from_utf16_lossy(&buf))
}

fn reg_delete_value(key: &str, name: &str) {
    let (k, n) = (wide(key), wide(name));
    let mut h = std::ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, KEY_SET_VALUE, &mut h) } == 0 {
        unsafe {
            RegDeleteValueW(h, n.as_ptr());
            RegCloseKey(h);
        }
    }
}

fn reg_delete_tree(key: &str) {
    let k = wide(key);
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) };
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, k.as_ptr()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancienne_installation_deplacee() {
        let base = std::env::temp_dir().join(format!("copper-migr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pl = Places { root: base.join("Copper"), menu: base.join("Menu"), uninstall_key: String::new(), run_key: r"Software\CopperTest".into() };
        let app = crate::apps::APPS.iter().find(|a| a.dir == "Control").unwrap();
        std::fs::create_dir_all(pl.root.join("Centre")).unwrap();
        std::fs::write(pl.root.join("Centre").join("Centre.exe"), b"MZold").unwrap();
        assert!(pl.old_exe(app).is_some() && installed(&pl));
        migrate_old(&pl, app).unwrap();
        assert!(!pl.root.join("Centre").exists());
        assert_eq!(std::fs::read(pl.exe(app)).unwrap(), b"MZold");
        assert!(pl.old_exe(app).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}
