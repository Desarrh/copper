//! Téléchargement, vérification, installation par utilisateur, raccourcis, registre.
//!
//! Tout va dans `%LOCALAPPDATA%\Programs\Suite\<App>\` (sans droits admin). `COPPER_SANDBOX=<dossier>`
//! redirige tout pour les tests : fichiers sous `<dossier>`, registre sous `HKCU\Software\SuiteSandbox`.

use crate::apps::{App, SUITE, SUITE_REPO, setup_name};
use socle::tr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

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
    pub fn setup(&self) -> PathBuf {
        self.root.join(setup_name())
    }
}

// ---------------------------------------------------------------------------------------------
// GitHub
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Remote {
    pub tag: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: u64,
}

const NO_WINDOW: u32 = 0x0800_0000;

/// `curl.exe` de Windows par son chemin complet, HTTPS seulement, sans fenêtre.
fn curl() -> Command {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut c = Command::new(root.join("System32").join("curl.exe"));
    c.args(["--proto", "=https", "--proto-redir", "=https", "-sL", "--fail", "-H", "User-Agent: copper-setup"]);
    use std::os::windows::process::CommandExt;
    c.creation_flags(NO_WINDOW);
    c
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut c = curl();
    // API GitHub sans compte : 60 requêtes par heure. Un jeton facultatif lève la limite (scripts, tests).
    if let Ok(t) = std::env::var("COPPER_GITHUB_TOKEN") {
        c.args(["-H", &format!("Authorization: Bearer {}", t.trim())]);
    }
    let out = c.args(["--max-time", "20", "-H", "Accept: application/vnd.github+json", "--", url]).output().map_err(|e| tr!("curl introuvable : {e}", e = e))?;
    if !out.status.success() {
        return Err(tr!("GitHub injoignable (connexion ou limite de requêtes)").into());
    }
    Ok(out.stdout)
}

fn hex64(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

/// Dernière release de l'appli : adresse de l'exe, taille, empreinte (champ `digest` de l'API,
/// sinon le fichier SHA256SUMS de la release s'il y en a un).
pub fn fetch(app: &App) -> Result<Remote, String> {
    let json = get(&format!("https://api.github.com/repos/Desarrh/{}/releases/latest", app.repo))?;
    parse(app, &json)
}

pub fn parse(app: &App, json: &[u8]) -> Result<Remote, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|_| tr!("réponse GitHub illisible").to_string())?;
    let tag = v["tag_name"].as_str().ok_or_else(|| tr!("aucune release").to_string())?.to_string();
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let named = |n: &str| assets.iter().find(|a| a["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(n)));
    let a = named(app.asset).ok_or_else(|| tr!("{f} absent de la release", f = app.asset))?;
    let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
    if !url.starts_with("https://github.com/") {
        return Err(tr!("adresse de téléchargement refusée : {url}", url = url));
    }
    let mut sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).and_then(hex64);
    if sha256.is_none() {
        if let Some(sums) = named("SHA256SUMS").or_else(|| named("SHA256SUMS.txt")).and_then(|s| s["browser_download_url"].as_str()) {
            if sums.starts_with("https://github.com/") {
                let txt = get(sums).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                sha256 = sums_lookup(&txt, app.asset);
            }
        }
    }
    Ok(Remote { tag, url, sha256, size: a["size"].as_u64().unwrap_or(0) })
}

/// Ligne `<empreinte>  <fichier>` (ou `*<fichier>`) d'un SHA256SUMS.
fn sums_lookup(txt: &str, name: &str) -> Option<String> {
    txt.lines().find_map(|l| {
        let (h, f) = l.trim().split_once(char::is_whitespace)?;
        f.trim().trim_start_matches('*').eq_ignore_ascii_case(name).then(|| hex64(h)).flatten()
    })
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

/// Télécharge l'exe, vérifie l'empreinte, le met en place (l'ancien est renommé : ça marche même
/// si l'appli tourne), crée le raccourci et règle le démarrage avec Windows.
/// `progress` reçoit les millièmes téléchargés.
pub fn install_app(pl: &Places, app: &App, r: &Remote, autostart: bool, progress: &AtomicU32) -> Result<(), String> {
    let dir = pl.root.join(app.dir);
    migrate_old(pl, app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    clean_old(&dir);
    let tmp = dir.join(format!("{}.download", app.asset));
    let mut child = curl().args(["--max-time", "900", "-o"]).arg(&tmp).arg("--").arg(&r.url).spawn().map_err(|e| tr!("curl introuvable : {e}", e = e))?;
    let ok = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st.success();
        }
        if r.size > 0 {
            let n = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
            progress.store((n * 1000 / r.size).min(1000) as u32, Ordering::Relaxed);
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    };
    progress.store(1000, Ordering::Relaxed);
    let fail = |e: String| {
        let _ = std::fs::remove_file(&tmp);
        Err(e)
    };
    if !ok {
        return fail(tr!("téléchargement échoué").into());
    }
    if let Some(want) = &r.sha256 {
        if sha256_file(&tmp).as_deref() != Some(want.as_str()) {
            return fail(tr!("empreinte SHA-256 différente : fichier corrompu ou modifié").into());
        }
    }
    let mut head = [0u8; 2];
    if std::fs::File::open(&tmp).and_then(|mut f| f.read_exact(&mut head)).is_err() || &head != b"MZ" {
        return fail(tr!("le fichier téléchargé n'est pas un exe Windows").into());
    }
    let dest = pl.exe(app);
    if dest.exists() {
        let old = (0..20).map(|i| dir.join(format!("{}.old{i}", app.asset))).find(|p| !p.exists()).ok_or("trop d'anciennes versions")?;
        if let Err(e) = std::fs::rename(&dest, &old) {
            return fail(tr!("impossible de remplacer l'exe : {e}", e = e));
        }
    }
    std::fs::rename(&tmp, &dest).map_err(|e| tr!("impossible d'installer : {e}", e = e))?;
    let _ = shortcut(&pl.menu.join(format!("{}.lnk", app.name)), &dest, app.desc);
    if let Some((name, arg)) = app.run {
        set_autostart(pl, name, arg, &dest, autostart);
    }
    Ok(())
}

/// Démarrage avec Windows : même valeur `Run` que celle qu'écrit l'appli elle-même.
pub fn set_autostart(pl: &Places, name: &str, arg: &str, exe: &Path, on: bool) {
    if on {
        reg_set(&pl.run_key, name, &format!("\"{}\" {arg}", exe.display()));
    } else {
        reg_delete_value(&pl.run_key, name);
    }
}

/// Installation sous l'ancien nom (`Centre\Centre.exe`) : le dossier devient le nouveau, l'ancien exe
/// est mis de côté (`.old`, supprimé à la mise à jour suivante). Un dossier qui ne se renomme pas
/// contient une appli encore ouverte : on demande de la fermer.
fn migrate_old(pl: &Places, app: &App) -> Result<(), String> {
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
    let old = dir.join(oa);
    if old.exists() {
        let to = (0..20).map(|i| dir.join(format!("{oa}.old{i}"))).find(|p| !p.exists()).ok_or("trop d'anciennes versions")?;
        std::fs::rename(&old, &to).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Anciennes versions laissées par une mise à jour (celles encore lancées restent).
fn clean_old(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.contains(".exe.old") || n.ends_with(".download") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Le démarrage avec Windows de cette appli est-il réglé (par Suite ou par l'appli) ?
pub fn autostart_on(pl: &Places, app: &App) -> bool {
    app.run.is_some_and(|(name, _)| reg_get(&pl.run_key, name).is_some())
}

/// Copie l'installateur dans le dossier (il sert à mettre à jour et à désinstaller) et inscrit
/// Suite dans « Applications installées ».
pub fn register(pl: &Places) -> Result<(), String> {
    std::fs::create_dir_all(&pl.root).map_err(|e| e.to_string())?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let setup = pl.setup();
    if !same_file(&me, &setup) {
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
    fn sums() {
        let h = "a".repeat(64);
        let txt = format!("{h}  Explorateur.exe\n{}  *Other.zip\n", "b".repeat(64));
        assert_eq!(sums_lookup(&txt, "explorateur.exe"), Some(h));
        assert_eq!(sums_lookup(&txt, "Other.zip"), Some("b".repeat(64)));
        assert_eq!(sums_lookup(&txt, "x.exe"), None);
    }

    #[test]
    fn ancienne_installation_deplacee() {
        let base = std::env::temp_dir().join(format!("copper-migr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pl = Places { root: base.join("Copper"), menu: base.join("Menu"), uninstall_key: String::new(), run_key: String::new() };
        let app = crate::apps::APPS.iter().find(|a| a.dir == "Control").unwrap();
        std::fs::create_dir_all(pl.root.join("Centre")).unwrap();
        std::fs::write(pl.root.join("Centre").join("Centre.exe"), b"MZold").unwrap();
        assert!(pl.old_exe(app).is_some() && installed(&pl));
        migrate_old(&pl, app).unwrap();
        assert!(!pl.root.join("Centre").exists());
        assert!(pl.root.join("Control").join("Centre.exe.old0").exists() && !pl.root.join("Control").join("Centre.exe").exists());
        assert!(pl.old_exe(app).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_release() {
        let app = &crate::apps::APPS[0];
        let j = format!(
            r#"{{"tag_name":"v1.2.3","assets":[{{"name":"Control.exe","size":10,"digest":"sha256:{}","browser_download_url":"https://github.com/Desarrh/control/releases/download/v1.2.3/Control.exe"}}]}}"#,
            "c".repeat(64)
        );
        let r = parse(app, j.as_bytes()).unwrap();
        assert_eq!((r.tag.as_str(), r.size, r.sha256.as_deref()), ("v1.2.3", 10, Some("c".repeat(64).as_str())));
        let bad = j.replace("https://github.com/", "https://evil.example/");
        assert!(parse(app, bad.as_bytes()).is_err());
    }
}
