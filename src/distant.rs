//! Ce qui vient de GitHub : dernière version de chaque appli, téléchargement vérifié, cache.
//!
//! L'API GitHub sans compte accepte 60 requêtes par heure. La dernière version se lit donc dans la
//! redirection de `/releases/latest`, qui ne compte pas ; l'API ne sert qu'à l'empreinte d'une
//! version nouvelle, gardée ensuite dans `cache.json`.

use crate::apps::App;
use crate::install::Places;
use serde_json::{Value, json};
use socle::tr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub tag: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: u64,
}

/// Dernière version connue d'une appli.
#[derive(Clone, Debug, PartialEq)]
pub struct Derniere {
    pub tag: String,
    /// Quand elle a été lue (secondes Unix).
    pub vue: u64,
    /// GitHub n'a pas répondu : c'est la dernière réponse gardée.
    pub perimee: bool,
}

const NO_WINDOW: u32 = 0x0800_0000;

fn maintenant() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Tests seulement (`COPPER_SANDBOX`) : `<dossier>\<dépôt>.json` à la place de l'API,
/// `<dossier>\<dépôt>.bin` à la place du téléchargement.
fn factice() -> Option<PathBuf> {
    std::env::var_os("COPPER_SANDBOX")?;
    std::env::var_os("COPPER_SOURCE").map(PathBuf::from)
}

/// `curl.exe` de Windows par son chemin complet, HTTPS seulement, sans fenêtre.
fn curl() -> Command {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut c = Command::new(root.join("System32").join("curl.exe"));
    c.args(["--proto", "=https", "--proto-redir", "=https", "-sL", "--fail", "--connect-timeout", "15", "-H", "User-Agent: copper-setup"]);
    use std::os::windows::process::CommandExt;
    c.creation_flags(NO_WINDOW);
    c
}

fn injoignable() -> String {
    tr!("GitHub injoignable (connexion ou limite de requêtes)").into()
}

fn sortie(c: &mut Command) -> Result<Vec<u8>, String> {
    let out = c.output().map_err(|e| tr!("curl introuvable : {e}", e = e))?;
    if out.status.success() { Ok(out.stdout) } else { Err(injoignable()) }
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut c = curl();
    // Jeton facultatif, pour lever la limite (scripts).
    if let Ok(t) = std::env::var("COPPER_GITHUB_TOKEN") {
        c.args(["-H", &format!("Authorization: Bearer {}", t.trim())]);
    }
    sortie(c.args(["--max-time", "20", "-H", "Accept: application/vnd.github+json", "--", url]))
}

/// Un tag entre dans une adresse et dans un fichier : caractères simples seulement.
fn tag_sain(t: &str) -> Option<String> {
    (!t.is_empty() && t.len() < 40 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))).then(|| t.to_string())
}

/// `v0.16.0` → (0, 16, 0).
pub fn version(tag: &str) -> Option<(u32, u32, u32)> {
    let mut it = tag.trim_start_matches('v').split(['.', '-', '+']).map(|x| x.parse().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

pub fn texte(v: (u32, u32, u32)) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

fn lire_tag(app: &App) -> Result<String, String> {
    let tag = if let Some(d) = factice() {
        let v: Value = std::fs::read(d.join(format!("{}.json", app.repo))).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(injoignable)?;
        v["tag_name"].as_str().unwrap_or_default().to_string()
    } else {
        let url = format!("https://github.com/Desarrh/{}/releases/latest", app.repo);
        let fin = sortie(curl().args(["--max-time", "20", "-I", "-o", "NUL", "-w", "%{url_effective}", "--", &url]))?;
        String::from_utf8_lossy(&fin).rsplit_once("/releases/tag/").map(|(_, t)| t.trim().to_string()).unwrap_or_default()
    };
    tag_sain(&tag).ok_or_else(|| tr!("aucune release").into())
}

// ---------------------------------------------------------------------------------------------
// Cache
// ---------------------------------------------------------------------------------------------

/// `cache.json`. Ne dit jamais quelle version est installée : cela se lit dans l'exe.
pub struct Cache {
    fichier: PathBuf,
    v: Mutex<Value>,
}

impl Cache {
    pub fn ouvrir(pl: &Places) -> Arc<Cache> {
        let fichier = pl.cache();
        let v = std::fs::read(&fichier).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
        Arc::new(Cache { fichier, v: Mutex::new(v) })
    }

    fn entree(&self, app: &App) -> Value {
        self.v.lock().map(|v| v[app.repo].clone()).unwrap_or_default()
    }

    fn noter(&self, app: &App, e: Value) {
        if let Ok(mut v) = self.v.lock() {
            v[app.repo] = e;
        }
    }

    /// Rien n'est écrit tant que Copper n'est pas installé.
    pub fn enregistrer(&self) {
        if let (Ok(v), true) = (self.v.lock(), self.fichier.parent().is_some_and(Path::is_dir)) {
            let tmp = self.fichier.with_extension(format!("{}.tmp", std::process::id()));
            if std::fs::write(&tmp, v.to_string()).is_err() || std::fs::rename(&tmp, &self.fichier).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    /// Dernière version publiée ; une réponse de moins de `age` évite la requête.
    pub fn derniere(&self, app: &App, age: Duration) -> Result<Derniere, String> {
        let e = self.entree(app);
        let gardee = e["tag"].as_str().and_then(tag_sain).map(|tag| Derniere { tag, vue: e["seen"].as_u64().unwrap_or(0), perimee: false });
        let t = maintenant();
        if let Some(d) = gardee.clone().filter(|d| d.vue <= t && t - d.vue < age.as_secs()) {
            return Ok(d);
        }
        match lire_tag(app) {
            Ok(tag) => {
                let mut n = json!({ "tag": tag, "seen": t });
                if e["tag"] == tag.as_str() {
                    n["release"] = e["release"].clone();
                }
                self.noter(app, n);
                Ok(Derniere { tag, vue: t, perimee: false })
            }
            Err(err) => gardee.map(|d| Derniere { perimee: true, ..d }).ok_or(err),
        }
    }

    /// Adresse, taille et empreinte de cette version.
    pub fn release(&self, app: &App, tag: &str) -> Result<Remote, String> {
        let mut e = self.entree(app);
        let r = &e["release"];
        if let (true, Some(url), Some(sha)) = (e["tag"] == tag, r["url"].as_str().filter(|u| sure(u)), r["sha256"].as_str().and_then(hex64)) {
            return Ok(Remote { tag: tag.into(), url: url.into(), sha256: Some(sha), size: r["size"].as_u64().unwrap_or(0) });
        }
        let json = match factice() {
            Some(d) => std::fs::read(d.join(format!("{}.json", app.repo))).map_err(|_| injoignable())?,
            None => get(&format!("https://api.github.com/repos/Desarrh/{}/releases/tags/{tag}", app.repo))?,
        };
        let r = parse(app, &json)?;
        if r.sha256.is_some() && e["tag"] == tag {
            e["release"] = json!({ "url": r.url, "sha256": r.sha256, "size": r.size });
            self.noter(app, e);
        }
        Ok(r)
    }

    /// Dernière release, adresse et empreinte comprises.
    pub fn fetch(&self, app: &App) -> Result<Remote, String> {
        let d = self.derniere(app, Duration::ZERO)?;
        if d.perimee { Err(injoignable()) } else { self.release(app, &d.tag) }
    }
}

fn sure(url: &str) -> bool {
    url.starts_with("https://github.com/Desarrh/")
}

fn hex64(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

fn parse(app: &App, json: &[u8]) -> Result<Remote, String> {
    let v: Value = serde_json::from_slice(json).map_err(|_| tr!("réponse GitHub illisible").to_string())?;
    let tag = v["tag_name"].as_str().and_then(tag_sain).ok_or_else(|| tr!("aucune release").to_string())?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let named = |n: &str| assets.iter().find(|a| a["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(n)));
    let a = named(app.asset).ok_or_else(|| tr!("{f} absent de la release", f = app.asset))?;
    let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
    if !sure(&url) {
        return Err(tr!("adresse de téléchargement refusée : {url}", url = url));
    }
    let mut sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).and_then(hex64);
    if sha256.is_none() {
        if let Some(sums) = named("SHA256SUMS").or_else(|| named("SHA256SUMS.txt")).and_then(|s| s["browser_download_url"].as_str()).filter(|u| sure(u)) {
            let txt = get(sums).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            sha256 = sums_lookup(&txt, app.asset);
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

/// Télécharge à côté de `exe` et vérifie l'empreinte. `progress` reçoit les millièmes reçus.
pub fn telecharger(r: &Remote, exe: &Path, progress: &AtomicU32) -> Result<PathBuf, String> {
    let tmp = crate::contrat::a_cote(exe, "download");
    progress.store(0, Ordering::Relaxed);
    let res = recevoir(r, &tmp, progress).and_then(|_| verifier(r, &tmp));
    progress.store(1000, Ordering::Relaxed);
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map(|_| tmp)
}

fn recevoir(r: &Remote, tmp: &Path, progress: &AtomicU32) -> Result<(), String> {
    let echoue = || tr!("téléchargement échoué").to_string();
    if let Some(d) = factice() {
        if std::env::var_os("COPPER_ETAPE").is_some() {
            // capture du téléchargement en cours
            progress.store(430, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(2));
        }
        let depot = r.url.split('/').nth(4).unwrap_or_default();
        return std::fs::copy(d.join(format!("{depot}.bin")), tmp).map(|_| ()).map_err(|_| echoue());
    }
    // abandonne après 30 s sans rien recevoir, pas au bout d'une durée fixe
    let mut child = curl().args(["--speed-limit", "200", "--speed-time", "30", "-o"]).arg(tmp).arg("--").arg(&r.url).spawn().map_err(|e| tr!("curl introuvable : {e}", e = e))?;
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            return if st.success() { Ok(()) } else { Err(echoue()) };
        }
        if r.size > 0 {
            let n = std::fs::metadata(tmp).map(|m| m.len()).unwrap_or(0);
            progress.store((n * 1000 / r.size).min(1000) as u32, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn verifier(r: &Remote, tmp: &Path) -> Result<(), String> {
    let want = r.sha256.as_ref().ok_or_else(|| tr!("release sans empreinte SHA-256").to_string())?;
    if crate::install::sha256_file(tmp).as_ref() != Some(want) {
        return Err(tr!("fichier reçu différent de la release (SHA-256)").into());
    }
    let mut head = [0u8; 2];
    if std::fs::File::open(tmp).and_then(|mut f| f.read_exact(&mut head)).is_err() || &head != b"MZ" {
        return Err(tr!("le fichier téléchargé n'est pas un exe Windows").into());
    }
    Ok(())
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
    fn versions_et_tags() {
        assert_eq!(version("v0.16.0"), Some((0, 16, 0)));
        assert_eq!(version("1.2"), Some((1, 2, 0)));
        assert_eq!(version("latest"), None);
        assert!(tag_sain("v1.2.3").is_some() && tag_sain("../x").is_none() && tag_sain("").is_none());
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
