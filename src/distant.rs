//! Ce qui vient de GitHub : dernière version de chaque appli, téléchargement vérifié, cache.
//!
//! Sans l'API de GitHub, limitée à 60 requêtes par heure et par adresse IP : la dernière version se
//! lit dans la redirection de `/releases/latest`, l'empreinte dans le `SHA256SUMS` de cette version.
//! L'API ne sert que si ce fichier manque ou ne cite pas l'exe. Même méthode que `socle::update`.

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
    /// GitHub n'a pas répondu, voici pourquoi : c'est la dernière réponse gardée.
    pub perimee: Option<Echec>,
}

const NO_WINDOW: u32 = 0x0800_0000;

fn maintenant() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Ce qui n'a pas marché, avec la page à ouvrir quand elle peut servir.
#[derive(Clone, Debug, PartialEq)]
pub struct Echec {
    pub texte: String,
    /// Seulement quand GitHub limite les requêtes : la version se télécharge encore à la main.
    pub page: Option<String>,
}

impl From<String> for Echec {
    fn from(texte: String) -> Self {
        Echec { texte, page: None }
    }
}

impl From<&str> for Echec {
    fn from(texte: &str) -> Self {
        texte.to_string().into()
    }
}

impl std::fmt::Display for Echec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texte)?;
        self.page.iter().try_for_each(|p| write!(f, " ({p})"))
    }
}

/// Adresses du site et de l'API. Tests seulement (`COPPER_SANDBOX`) : `COPPER_SOURCE`, un serveur de
/// ce PC, remplace les deux.
fn bases() -> (String, String) {
    let test = std::env::var_os("COPPER_SANDBOX").and_then(|_| std::env::var("COPPER_SOURCE").ok()).filter(|s| s.starts_with("http://127.0.0.1:"));
    match test {
        Some(s) => (s.clone(), format!("{s}/api")),
        None => ("https://github.com".into(), "https://api.github.com".into()),
    }
}

/// `curl.exe` de Windows par son chemin complet, HTTPS seulement, sans fenêtre.
fn curl() -> Command {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut c = Command::new(root.join("System32").join("curl.exe"));
    let proto = if bases().0.starts_with("https") { "=https" } else { "=http" };
    c.args(["--proto", proto, "--proto-redir", proto, "-sL", "--connect-timeout", "15", "-H", "User-Agent: copper-setup"]);
    use std::os::windows::process::CommandExt;
    c.creation_flags(NO_WINDOW);
    c
}

/// Réponse de GitHub, en-têtes des redirections compris.
struct Reponse {
    statut: u16,
    entetes: Vec<(String, String)>,
    corps: Vec<u8>,
}

impl Reponse {
    /// Sortie de `curl -i -L` : un bloc d'en-têtes par réponse, puis le corps de la dernière.
    fn lire(mut b: &[u8]) -> Reponse {
        let mut r = Reponse { statut: 0, entetes: Vec::new(), corps: Vec::new() };
        while b.starts_with(b"HTTP/")
            && let Some(fin) = b.windows(4).position(|f| f == b"\r\n\r\n")
        {
            let bloc = String::from_utf8_lossy(&b[..fin]).into_owned();
            let mut lignes = bloc.lines();
            r.statut = lignes.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).unwrap_or(0);
            r.entetes.extend(lignes.filter_map(|l| l.split_once(':')).map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_string())));
            b = &b[fin + 4..];
        }
        r.corps = b.to_vec();
        r
    }

    fn entetes(&self, nom: &str) -> impl DoubleEndedIterator<Item = &str> {
        self.entetes.iter().filter(move |(n, _)| n == nom).map(|(_, v)| v.as_str())
    }

    fn nombre(&self, nom: &str) -> Option<u64> {
        self.entetes(nom).next_back().and_then(|v| v.parse().ok())
    }

    /// Limite de requêtes atteinte : minutes à attendre (une heure au plus, et si la réponse ne le
    /// dit pas).
    fn limite(&self) -> Option<u64> {
        let attente = self.nombre("retry-after");
        if self.statut != 429 && !(self.statut == 403 && (attente.is_some() || self.nombre("x-ratelimit-remaining") == Some(0))) {
            return None;
        }
        let secondes = attente.or_else(|| self.nombre("x-ratelimit-reset").map(|t| t.saturating_sub(maintenant()))).unwrap_or(3600);
        Some(secondes.div_ceil(60).clamp(1, 60))
    }

    /// Pourquoi cette réponse ne convient pas (`None` si elle convient). Jamais le message de
    /// GitHub : il peut contenir l'adresse IP.
    fn refus(&self, page: &str) -> Option<Echec> {
        if let Some(n) = self.limite() {
            return Some(Echec { texte: tr!("GitHub limite les recherches, réessayez dans {n} min", n = n), page: Some(page.to_string()) });
        }
        match self.statut {
            200..=299 => None,
            404 => Some(tr!("aucune release").into()),
            _ => Some(tr!("GitHub a répondu par une erreur").into()),
        }
    }
}

/// Une requête. `Err` : GitHub injoignable ; une réponse d'erreur est une réponse.
fn demander(url: &str, sans_corps: bool) -> Result<Reponse, Echec> {
    let mut c = curl();
    c.args(["--max-time", "20"]).args(if sans_corps { &["-I"][..] } else { &["-i", "--max-filesize", "5000000"] });
    // Jeton facultatif, pour l'API seulement (scripts).
    if let Ok(t) = std::env::var("COPPER_GITHUB_TOKEN").map(|t| t.trim().to_string())
        && url.starts_with(&format!("{}/repos/", bases().1))
    {
        c.args(["-H", &format!("Authorization: Bearer {t}")]);
    }
    let out = c.args(["--", url]).output().map_err(|e| tr!("curl introuvable : {e}", e = e))?;
    let r = Reponse::lire(&out.stdout);
    // une page qui n'arrive pas après la redirection ne gêne pas : l'adresse a suffi
    if out.status.success() || (sans_corps && r.statut != 0) { Ok(r) } else { Err(tr!("GitHub injoignable, vérifiez votre connexion").into()) }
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

fn lire_tag(app: &App) -> Result<String, Echec> {
    let (web, _) = bases();
    let derniere = format!("{web}/Desarrh/{}/releases/latest", app.repo);
    let r = demander(&derniere, true)?;
    // dernière redirection : un dépôt renommé en ajoute une avant
    let tag = r.entetes("location").rev().filter(|l| sure(l)).find_map(|l| l.split_once("/releases/tag/")).and_then(|(_, t)| tag_sain(t));
    tag.ok_or_else(|| r.refus(&derniere).unwrap_or_else(|| tr!("aucune release").into()))
}

/// Adresse, empreinte et taille de l'exe d'une version.
fn lire_release(app: &App, tag: &str) -> Result<Remote, Echec> {
    let (web, api) = bases();
    let depot = format!("{web}/Desarrh/{}/releases", app.repo);
    let page = format!("{depot}/tag/{tag}");
    let url = format!("{depot}/download/{tag}/{}", app.asset);
    for nom in ["SHA256SUMS", "SHA256SUMS.txt"] {
        let r = demander(&format!("{depot}/download/{tag}/{nom}"), false)?;
        if r.limite().is_some() {
            return Err(r.refus(&page).unwrap_or_else(|| "".into()));
        }
        if r.statut == 200
            && let Some(sha) = sums_lookup(&String::from_utf8_lossy(&r.corps), app.asset)
        {
            // pour l'avancement seulement : elle peut manquer
            let size = demander(&url, true).ok().filter(|r| r.statut == 200).and_then(|r| r.nombre("content-length")).unwrap_or(0);
            return Ok(Remote { tag: tag.into(), url, sha256: Some(sha), size });
        }
    }
    let r = demander(&format!("{api}/repos/Desarrh/{}/releases/tags/{tag}", app.repo), false)?;
    match r.refus(&page) {
        Some(e) => Err(e),
        None => parse(app, &r.corps).map_err(Echec::from),
    }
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
    pub fn derniere(&self, app: &App, age: Duration) -> Result<Derniere, Echec> {
        let e = self.entree(app);
        let gardee = e["tag"].as_str().and_then(tag_sain).map(|tag| Derniere { tag, vue: e["seen"].as_u64().unwrap_or(0), perimee: None });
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
                Ok(Derniere { tag, vue: t, perimee: None })
            }
            Err(err) => gardee.map(|d| Derniere { perimee: Some(err.clone()), ..d }).ok_or(err),
        }
    }

    /// Adresse, taille et empreinte de cette version.
    pub fn release(&self, app: &App, tag: &str) -> Result<Remote, Echec> {
        let mut e = self.entree(app);
        let r = &e["release"];
        if let (true, Some(url), Some(sha)) = (e["tag"] == tag, r["url"].as_str().filter(|u| sure(u)), r["sha256"].as_str().and_then(hex64)) {
            return Ok(Remote { tag: tag.into(), url: url.into(), sha256: Some(sha), size: r["size"].as_u64().unwrap_or(0) });
        }
        let r = lire_release(app, tag)?;
        if r.sha256.is_some() && e["tag"] == tag {
            e["release"] = json!({ "url": r.url, "sha256": r.sha256, "size": r.size });
            self.noter(app, e);
        }
        Ok(r)
    }

    /// Dernière release, adresse et empreinte comprises.
    pub fn fetch(&self, app: &App) -> Result<Remote, Echec> {
        let d = self.derniere(app, Duration::ZERO)?;
        match d.perimee {
            Some(e) => Err(e),
            None => self.release(app, &d.tag),
        }
    }
}

fn sure(url: &str) -> bool {
    url.starts_with(&format!("{}/Desarrh/", bases().0))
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
    // l'API n'est lue que si SHA256SUMS n'a rien dit : reste son propre champ
    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).and_then(hex64);
    Ok(Remote { tag, url, sha256, size: a["size"].as_u64().unwrap_or(0) })
}

/// Ligne `<empreinte>  <fichier>` (ou `*<fichier>`) d'un SHA256SUMS.
fn sums_lookup(txt: &str, name: &str) -> Option<String> {
    txt.trim_start_matches('\u{feff}').lines().find_map(|l| {
        let (h, f) = l.trim().split_once(char::is_whitespace)?;
        f.trim().trim_start_matches('*').eq_ignore_ascii_case(name).then(|| hex64(h)).flatten()
    })
}

/// Télécharge à côté de `exe` et vérifie l'empreinte. `progress` reçoit les millièmes reçus.
pub fn telecharger(r: &Remote, exe: &Path, progress: &AtomicU32) -> Result<PathBuf, Echec> {
    let tmp = crate::contrat::a_cote(exe, "download");
    progress.store(0, Ordering::Relaxed);
    let res = recevoir(r, &tmp, progress).and_then(|_| verifier(r, &tmp).map_err(Echec::from));
    progress.store(1000, Ordering::Relaxed);
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map(|_| tmp)
}

fn recevoir(r: &Remote, tmp: &Path, progress: &AtomicU32) -> Result<(), Echec> {
    let entetes = tmp.with_extension("entetes");
    let lus = || Reponse::lire(&std::fs::read(&entetes).unwrap_or_default());
    // abandonne après 30 s sans rien recevoir, pas au bout d'une durée fixe
    let mut child = curl().args(["--fail", "--speed-limit", "200", "--speed-time", "30", "-D"]).arg(&entetes).arg("-o").arg(tmp).arg("--").arg(&r.url).spawn().map_err(|e| tr!("curl introuvable : {e}", e = e))?;
    let mut total = r.size;
    let res = loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => break Ok(()),
            Ok(Some(_)) => {
                let page = r.url.rsplit_once('/').map_or(String::new(), |(d, _)| d.replace("/releases/download/", "/releases/tag/"));
                break Err(lus().refus(&page).filter(|e| e.page.is_some()).unwrap_or_else(|| tr!("téléchargement échoué").into()));
            }
            Ok(None) => {}
            Err(e) => break Err(e.to_string().into()),
        }
        let n = std::fs::metadata(tmp).map(|m| m.len()).unwrap_or(0);
        if n > 0 && total == 0 {
            total = lus().nombre("content-length").unwrap_or(0);
        }
        progress.store((n * 1000).checked_div(total).unwrap_or(0).min(1000) as u32, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(80));
    };
    let _ = std::fs::remove_file(&entetes);
    res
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
    fn limite_de_github() {
        let lire = |s: &str| Reponse::lire(s.replace('\n', "\r\n").as_bytes());
        assert_eq!(lire("HTTP/1.1 429 x\nRetry-After: 61\n\nton IP").limite(), Some(2));
        assert_eq!(lire("HTTP/2 403\nx-ratelimit-remaining: 0\n\n").limite(), Some(60));
        assert_eq!(lire(&format!("HTTP/2 403\nx-ratelimit-remaining: 0\nx-ratelimit-reset: {}\n\n", maintenant() + 600)).limite(), Some(10));
        assert_eq!(lire("HTTP/2 403\nx-ratelimit-remaining: 12\n\n").limite(), None);
        // mandataire, redirection, puis réponse : seule la dernière compte
        let r = lire("HTTP/1.1 200 Connection established\n\nHTTP/2 302\nlocation: https://x\n\nHTTP/2 200\ncontent-length: 5\n\ncorps");
        assert_eq!((r.statut, r.limite(), r.nombre("content-length"), &r.corps[..]), (200, None, Some(5), &b"corps"[..]));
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
