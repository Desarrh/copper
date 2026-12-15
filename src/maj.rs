//! « Tout mettre à jour » : Copper d'abord, puis chaque appli installée, l'une après l'autre.
//!
//! Pour une appli : télécharger et vérifier, lui demander de se fermer, échanger les exe (deux
//! renommages), la rouvrir comme elle était. À la moindre erreur l'ancienne version reste ou revient.
//! Une appli qui n'écoute pas la demande de fermeture (versions d'avant le contrat, Ultimate) n'est
//! jamais fermée : l'exe en cours est renommé, la nouvelle version sert à l'ouverture suivante.

use crate::apps::{APPS, App, COPPER};
use crate::contrat::{a_cote, verrou};
use crate::distant::{self, Cache, Derniere, Echec, Remote};
use crate::install::{self, Places};
use crate::win::{self, Processus, Vue};
use serde_json::{Value, json};
use socle::tr;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;
use std::time::{Duration, Instant};

/// Ajouté à la relance : Copper vient de se mettre à jour lui-même.
pub const APRES_MAJ: &str = "--apres-maj";
/// Temps laissé à une appli pour enregistrer et se fermer.
const FERMETURE: Duration = Duration::from_secs(15);
/// Une nouvelle version qui plante dans ce délai est retirée.
const ESSAI: Duration = Duration::from_secs(4);
/// Âge d'une réponse de GitHub encore bonne pour `--check`.
const CACHE: Duration = Duration::from_secs(30 * 60);

// Codes de retour (contrat).
pub const OK: i32 = 0;
pub const ECHEC: i32 = 1;
pub const HORS_LIGNE: i32 = 2;
pub const REPORT: i32 = 3;
pub const DEJA: i32 = 4;
pub const RIEN: i32 = 5;
pub const DISPONIBLE: i32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raison {
    /// Travail non enregistré ou opération en cours, signalé par l'appli.
    Occupee,
    /// N'a pas fini de se fermer.
    PasFermee,
    /// L'appli est en train de se mettre à jour toute seule.
    Verrou,
    /// Cette version a déjà planté au démarrage sur ce PC.
    Refusee,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Etat {
    Attente,
    Telechargement,
    Fermeture,
    Remplacement,
    AJour,
    Faite,
    /// En place, servira à la prochaine ouverture de l'appli.
    Prete,
    Reportee(Raison),
    Echec(Echec),
}

impl Etat {
    /// Ce que l'utilisateur doit savoir, en plus du mot affiché.
    pub fn detail(&self) -> Option<String> {
        Some(match self {
            Etat::Prete => tr!("servira à la prochaine ouverture de l'appli").into(),
            Etat::Reportee(Raison::Occupee) => tr!("travail en cours ou non enregistré").into(),
            Etat::Reportee(Raison::PasFermee) => tr!("l'appli ne s'est pas fermée").into(),
            Etat::Reportee(Raison::Verrou) => tr!("une autre mise à jour est en cours").into(),
            Etat::Reportee(Raison::Refusee) => tr!("cette version ne démarrait pas, on attend la suivante").into(),
            // rien n'a été essayé : le message suffit
            Etat::Echec(e) if e.page.is_some() => e.texte.clone(),
            Etat::Echec(e) => tr!("ancienne version gardée : {e}", e = e.texte),
            _ => return None,
        })
    }
}

pub struct Ligne {
    pub app: &'static App,
    pub de: Option<(u32, u32, u32)>,
    pub vers: Option<String>,
    pub etat: Etat,
}

pub struct Suivi {
    pub lignes: Vec<Ligne>,
    pub code: Option<i32>,
}

/// Applis installées par Copper, dans l'ordre de la table.
fn installees(pl: &Places) -> Vec<&'static App> {
    APPS.iter().filter(|a| pl.exe(a).exists() || pl.old_exe(a).is_some()).collect()
}

fn version_installee(pl: &Places, app: &App) -> Option<(u32, u32, u32)> {
    let exe = pl.exe(app);
    win::version(&if exe.exists() { exe } else { pl.old_exe(app)? })
}

pub fn suivi(pl: &Places) -> Suivi {
    let ligne = |app, de| Ligne { app, de, vers: None, etat: Etat::Attente };
    let mut lignes = vec![ligne(&COPPER, win::version(&pl.setup()))];
    lignes.extend(installees(pl).into_iter().map(|a| ligne(a, version_installee(pl, a))));
    Suivi { lignes, code: None }
}

/// La version publiée est-elle plus récente que l'exe ? (exe illisible : oui, pour le réparer)
fn plus_recente(tag: &str, exe: Option<(u32, u32, u32)>) -> bool {
    distant::version(tag).is_some_and(|t| exe.is_none_or(|v| t > v))
}

fn refusee(exe: &Path, tag: &str) -> bool {
    std::fs::read_to_string(a_cote(exe, "refusee")).is_ok_and(|t| t.trim() == tag)
}

/// Tout mettre à jour. `bouge` est appelé à chaque changement. Rend le nouveau Copper à lancer à la
/// place de celui-ci, s'il vient de se remplacer.
pub fn tout(pl: &Places, sh: &Mutex<Suivi>, progress: &AtomicU32, apres_maj: bool, bouge: &dyn Fn()) -> bool {
    let finir = |code| {
        if let Ok(mut s) = sh.lock() {
            s.code = Some(code);
        }
        bouge();
        false
    };
    let poser = |i: usize, f: &dyn Fn(&mut Ligne)| {
        if let Ok(mut s) = sh.lock() {
            f(&mut s.lignes[i]);
        }
        bouge();
    };
    let apps: Vec<&'static App> = sh.lock().map(|s| s.lignes.iter().skip(1).map(|l| l.app).collect()).unwrap_or_default();
    if apps.is_empty() {
        return finir(RIEN);
    }
    // un seul Copper à la fois (le précédent peut être en train de finir)
    let Some(seul) = attendre_verrou(&pl.root.join("copper"), Duration::from_secs(if apres_maj { 10 } else { 0 })) else { return finir(DEJA) };
    let cache = Cache::ouvrir(pl);

    // 1. Copper
    if apres_maj {
        poser(0, &|l| l.etat = Etat::Faite);
    } else {
        match copper(pl, &cache, progress, &|e| poser(0, &|l| l.etat = e.clone())) {
            Ok(true) => {
                cache.enregistrer();
                drop(seul);
                return true;
            }
            Ok(false) => poser(0, &|l| l.etat = Etat::AJour),
            Err(e) => poser(0, &|l| l.etat = Etat::Echec(e.clone())),
        }
    }

    // 2. dernières versions, toutes à la fois
    let dernieres: Vec<Result<Derniere, Echec>> = std::thread::scope(|s| {
        let fils: Vec<_> = apps.iter().map(|a| s.spawn(|| cache.derniere(a, Duration::ZERO))).collect();
        fils.into_iter().map(|f| f.join().unwrap_or_else(|_| Err("?".into()))).collect()
    });
    let hors_ligne = dernieres.iter().all(|d| d.as_ref().map_or(true, |d| d.perimee.is_some()));

    // 3. les applis
    for (i, (app, d)) in apps.iter().zip(&dernieres).enumerate() {
        let i = i + 1;
        let etat = match d {
            Err(e) | Ok(Derniere { perimee: Some(e), .. }) => Etat::Echec(e.clone()),
            Ok(d) => {
                poser(i, &|l| l.vers = Some(d.tag.trim_start_matches('v').to_string()));
                mettre_a_jour(pl, app, &d.tag, &|| cache.release(app, &d.tag), false, progress, &|e| poser(i, &|l| l.etat = e.clone()))
            }
        };
        poser(i, &|l| l.etat = etat.clone());
    }
    cache.enregistrer();
    let _ = install::register(pl);

    let etats: Vec<Etat> = sh.lock().map(|s| s.lignes.iter().map(|l| l.etat.clone()).collect()).unwrap_or_default();
    finir(if hors_ligne {
        HORS_LIGNE
    } else if etats.iter().any(|e| matches!(e, Etat::Echec(_))) {
        ECHEC
    } else if etats.iter().any(|e| matches!(e, Etat::Reportee(_))) {
        REPORT
    } else {
        OK
    })
}

fn attendre_verrou(exe: &Path, d: Duration) -> Option<std::fs::File> {
    let fin = Instant::now() + d;
    loop {
        match verrou(exe) {
            None if Instant::now() < fin => std::thread::sleep(Duration::from_millis(100)),
            v => return v,
        }
    }
}

/// Copper installé, ouvert à la main : se met à jour avant de montrer la liste. Vrai : le relancer.
pub fn soi(pl: &Places) -> bool {
    let chez_soi = std::env::current_exe().ok().and_then(|m| m.canonicalize().ok()).is_some_and(|m| pl.setup().canonicalize().is_ok_and(|s| s == m));
    let Some(_seul) = chez_soi.then(|| verrou(&pl.root.join("copper"))).flatten() else { return false };
    let cache = Cache::ouvrir(pl);
    let r = copper(pl, &cache, &AtomicU32::new(0), &|_| {}).unwrap_or(false);
    cache.enregistrer();
    r
}

/// Met à jour Copper installé. Vrai : il vient d'être remplacé, le relancer.
fn copper(pl: &Places, cache: &Cache, progress: &AtomicU32, etape: &dyn Fn(Etat)) -> Result<bool, Echec> {
    let setup = pl.setup();
    let moi = distant::version(env!("CARGO_PKG_VERSION"));
    // lancé d'ailleurs (Téléchargements) : c'est cette version qu'on installe si elle est plus récente
    if win::version(&setup) < moi {
        install::register(pl)?;
    }
    let d = cache.derniere(&COPPER, Duration::ZERO)?;
    if d.perimee.is_some() || !plus_recente(&d.tag, win::version(&setup)) || refusee(&setup, &d.tag) {
        return Ok(false);
    }
    etape(Etat::Telechargement);
    install::clean_old(&setup);
    let r = cache.release(&COPPER, &d.tag)?;
    let tmp = distant::telecharger(&r, &setup, progress)?;
    etape(Etat::Remplacement);
    let ancien = win::mis_de_cote(&setup);
    let erreur = |e: std::io::Error| tr!("impossible de remplacer l'exe : {e}", e = e);
    win::renommer(&setup, &ancien).map_err(erreur)?;
    let res = win::renommer(&tmp, &setup).map_err(erreur).and_then(|_| {
        // le nouveau Copper doit au moins savoir dire sa version
        let ok = std::process::Command::new(&setup).arg("--version").output().is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"Copper "));
        ok.then_some(()).ok_or_else(|| tr!("la nouvelle version ne démarre pas").to_string())
    });
    if let Err(e) = res {
        let _ = std::fs::write(a_cote(&setup, "refusee"), &r.tag);
        let _ = std::fs::remove_file(&setup);
        let _ = win::renommer(&ancien, &setup);
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(true)
}

/// Met à jour une appli installée. `reparer` : remplace aussi un exe de même version (fichier abîmé).
pub fn mettre_a_jour(pl: &Places, app: &App, tag: &str, release: &dyn Fn() -> Result<Remote, Echec>, reparer: bool, progress: &AtomicU32, etape: &dyn Fn(Etat)) -> Etat {
    if let Err(e) = install::migrate_old(pl, app) {
        return Etat::Echec(e.into());
    }
    let exe = pl.exe(app);
    let Some(_verrou) = attendre_verrou(&exe, Duration::from_secs(10)) else { return Etat::Reportee(Raison::Verrou) };
    // relue sous le verrou : l'appli a pu se mettre à jour entre-temps
    let avant = win::version(&exe);
    if exe.exists() && !reparer && !plus_recente(tag, avant) {
        return rouvrir_perimes(&exe, app, etape);
    }
    if !reparer && refusee(&exe, tag) {
        return Etat::Reportee(Raison::Refusee);
    }
    if win::processus(&exe).iter().any(Processus::occupe) {
        return Etat::Reportee(Raison::Occupee);
    }
    etape(Etat::Telechargement);
    install::clean_old(&exe);
    let tmp = match release().and_then(|r| distant::telecharger(&r, &exe, progress)) {
        Ok(t) => t,
        Err(e) => return Etat::Echec(e),
    };
    let res = echanger(&exe, app, tag, &tmp, avant, etape);
    let _ = std::fs::remove_file(&tmp);
    res
}

/// L'exe est à jour, mais une version d'avant tourne peut-être encore : la rouvrir si elle le permet.
fn rouvrir_perimes(exe: &Path, app: &App, etape: &dyn Fn(Etat)) -> Etat {
    let procs = win::processus(exe);
    if !procs.iter().any(|p| p.perime) {
        return Etat::AJour;
    }
    if !procs.iter().all(|p| p.quitter(false)) {
        return Etat::Prete;
    }
    if procs.iter().any(Processus::occupe) {
        return Etat::Reportee(Raison::Occupee);
    }
    match fermer(exe, app, procs, etape) {
        Ok(a_rouvrir) => {
            rouvrir(exe, &a_rouvrir);
            Etat::Faite
        }
        Err(r) => Etat::Reportee(r),
    }
}

type ARouvrir = Vec<(String, Vue)>;

/// Demande la fermeture et l'attend. Si un processus reste, rouvre ceux qui s'étaient fermés.
fn fermer(exe: &Path, app: &App, procs: Vec<Processus>, etape: &dyn Fn(Etat)) -> Result<ARouvrir, Raison> {
    if procs.is_empty() {
        return Ok(Vec::new());
    }
    etape(Etat::Fermeture);
    let reprise = a_cote(exe, "reprise");
    let _ = std::fs::remove_file(&reprise);
    for p in &procs {
        p.quitter(true);
    }
    let fin = Instant::now() + FERMETURE;
    let (partis, restes): (Vec<_>, Vec<_>) = procs.into_iter().partition(|p| p.attendre(fin.saturating_duration_since(Instant::now())).is_some());
    let note = std::fs::read_to_string(&reprise).ok().and_then(|t| t.lines().next().map(str::to_string));
    let _ = std::fs::remove_file(&reprise);
    let v: ARouvrir = partis.iter().map(|p| comment_rouvrir(app, &p.args, p.vue, note.as_deref())).collect();
    if restes.is_empty() {
        return Ok(v);
    }
    let raison = if restes.iter().any(Processus::occupe) { Raison::Occupee } else { Raison::PasFermee };
    rouvrir(exe, &v);
    Err(raison)
}

/// Arguments et état d'ouverture qui rendent l'appli telle qu'elle était.
fn comment_rouvrir(app: &App, args: &str, vue: Vue, reprise: Option<&str>) -> (String, Vue) {
    if vue != Vue::Cachee {
        // une option ne se rejoue pas ; un fichier ou un dossier, si
        let args = if args.contains("--") { "" } else { args };
        return (reprise.unwrap_or(args).to_string(), vue);
    }
    if ["--synchro", "--partage"].iter().any(|f| args.split_whitespace().any(|a| a == *f)) {
        return (args.to_string(), vue);
    }
    match app.run {
        Some((_, a)) => (a.to_string(), vue),
        None => (reprise.unwrap_or_default().to_string(), Vue::Reduite),
    }
}

fn rouvrir(exe: &Path, v: &ARouvrir) -> Vec<Option<Processus>> {
    v.iter().map(|(a, vue)| win::lancer(exe, a, *vue).ok()).collect()
}

fn echanger(exe: &Path, app: &App, tag: &str, tmp: &Path, avant: Option<(u32, u32, u32)>, etape: &dyn Fn(Etat)) -> Etat {
    // l'état des applis a pu changer pendant le téléchargement
    let procs = win::processus(exe);
    if procs.iter().any(Processus::occupe) {
        return Etat::Reportee(Raison::Occupee);
    }
    let sur_place = !procs.iter().all(|p| p.quitter(false));
    let a_rouvrir = if sur_place {
        Vec::new()
    } else {
        match fermer(exe, app, procs, etape) {
            Ok(v) => v,
            Err(r) => return Etat::Reportee(r),
        }
    };
    etape(Etat::Remplacement);
    // une appli d'avant le verrou a pu se remplacer elle-même
    if win::version(exe) != avant {
        rouvrir(exe, &a_rouvrir);
        return Etat::AJour;
    }
    let ancien = win::mis_de_cote(exe);
    if exe.exists() {
        if let Err(e) = win::renommer(exe, &ancien) {
            rouvrir(exe, &a_rouvrir);
            return Etat::Echec(tr!("impossible de remplacer l'exe : {e}", e = e).into());
        }
    }
    if let Err(e) = win::renommer(tmp, exe) {
        let _ = win::renommer(&ancien, exe);
        rouvrir(exe, &a_rouvrir);
        return Etat::Echec(tr!("impossible de remplacer l'exe : {e}", e = e).into());
    }
    // le témoin d'essai d'une mise à jour faite par l'appli ne parle plus de cet exe
    let _ = std::fs::remove_file(a_cote(exe, "essai"));
    let _ = std::fs::remove_file(a_cote(exe, "refusee"));
    if sur_place {
        return Etat::Prete;
    }
    let lancees = rouvrir(exe, &a_rouvrir);
    let fin = Instant::now() + ESSAI;
    let tient = |p: &Option<Processus>| p.as_ref().is_some_and(|p| p.attendre(fin.saturating_duration_since(Instant::now())).is_none_or(|c| c == 0));
    let bon: Vec<bool> = lancees.iter().map(tient).collect();
    if bon.iter().all(|b| *b) {
        install::clean_old(exe);
        return Etat::Faite;
    }
    // plantée au démarrage : l'ancienne revient, et cette version n'est plus proposée
    if ancien.exists() && win::renommer(exe, tmp).is_ok() {
        if win::renommer(&ancien, exe).is_err() {
            let _ = win::renommer(tmp, exe);
        } else {
            let _ = std::fs::write(a_cote(exe, "refusee"), tag);
        }
    }
    let mortes: ARouvrir = a_rouvrir.into_iter().zip(bon).filter(|(_, b)| !b).map(|(a, _)| a).collect();
    rouvrir(exe, &mortes);
    Etat::Echec(tr!("la nouvelle version ne démarre pas").into())
}

// ---------------------------------------------------------------------------------------------
// Ce que lisent les applis et les scripts
// ---------------------------------------------------------------------------------------------

/// Bilan de `--update-all --json`.
pub fn bilan(s: &Suivi) -> Value {
    let lignes: Vec<Value> = s
        .lignes
        .iter()
        .map(|l| {
            let (result, reason) = match &l.etat {
                Etat::AJour => ("current", None),
                Etat::Faite => ("updated", None),
                Etat::Prete => ("ready", None),
                Etat::Reportee(r) => ("postponed", Some(match r {
                    Raison::Occupee => "busy",
                    Raison::PasFermee => "not-closed",
                    Raison::Verrou => "locked",
                    Raison::Refusee => "refused",
                })),
                Etat::Echec(e) => ("failed", Some(e.texte.as_str())),
                _ => ("skipped", None),
            };
            json!({ "id": l.app.repo, "name": l.app.name, "from": l.de.map(distant::texte), "to": l.vers, "result": result, "reason": reason })
        })
        .collect();
    json!({ "schema": 1, "code": s.code, "apps": lignes })
}

/// `--check` : versions installées (lues dans les exe) et disponibles (cache de 30 min), code de
/// retour, et la limite de GitHub si elle est atteinte.
pub fn etat(pl: &Places, forcer: bool) -> (Value, i32, Option<Echec>) {
    let apps = installees(pl);
    if apps.is_empty() {
        return (json!({ "schema": 1, "updates": 0, "checked_at": 0, "stale": false, "copper": null, "apps": [] }), RIEN, None);
    }
    let cache = Cache::ouvrir(pl);
    let age = if forcer { Duration::ZERO } else { CACHE };
    let toutes: Vec<&App> = std::iter::once(&COPPER).chain(apps).collect();
    let r: Vec<Result<Derniere, Echec>> = std::thread::scope(|s| {
        let fils: Vec<_> = toutes.iter().map(|a| s.spawn(|| cache.derniere(a, age))).collect();
        fils.into_iter().map(|f| f.join().unwrap_or_else(|_| Err("?".into()))).collect()
    });
    cache.enregistrer();
    let limite = r.iter().filter_map(|r| r.as_ref().map_or_else(Some, |d| d.perimee.as_ref())).find(|e| e.page.is_some()).cloned();
    let d: Vec<Option<Derniere>> = r.into_iter().map(Result::ok).collect();
    let lignes: Vec<Value> = toutes
        .iter()
        .zip(&d)
        .enumerate()
        .map(|(i, (a, d))| {
            let exe = if i == 0 { pl.setup() } else { pl.exe(a) };
            let v = if i == 0 { win::version(&exe) } else { version_installee(pl, a) };
            let update = d.as_ref().is_some_and(|d| plus_recente(&d.tag, v) && !refusee(&exe, &d.tag));
            json!({ "id": a.repo, "name": a.name, "installed": v.map(distant::texte), "available": d.as_ref().map(|d| d.tag.trim_start_matches('v')), "update": update })
        })
        .collect();
    // le compte annonce les applis ; Copper se met à jour sans qu'on en parle
    let n = lignes.iter().skip(1).filter(|l| l["update"] == true).count();
    let code = if n > 0 {
        DISPONIBLE
    } else if d.iter().skip(1).all(Option::is_none) {
        HORS_LIGNE
    } else {
        OK
    };
    let vues = || d.iter().flatten();
    let v = json!({
        "schema": 1,
        "updates": n,
        "checked_at": vues().map(|d| d.vue).min().unwrap_or(0),
        "stale": d.iter().any(|d| d.as_ref().is_none_or(|d| d.perimee.is_some())),
        "copper": lignes[0],
        "apps": lignes[1..],
    });
    (v, code, limite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plus_recente_ou_pas() {
        assert!(plus_recente("v0.16.0", Some((0, 15, 9))));
        assert!(!plus_recente("v0.16.0", Some((0, 16, 0))));
        assert!(!plus_recente("v0.16.0", Some((0, 17, 0))), "une version plus récente n'est jamais remplacée");
        assert!(plus_recente("v0.16.0", None), "exe illisible");
        assert!(!plus_recente("n'importe", Some((0, 1, 0))));
    }

    #[test]
    fn rouverte_comme_avant() {
        let app = |n: &str| APPS.iter().find(|a| a.name == n).unwrap();
        let r = |n: &str, a: &str, v, rep| comment_rouvrir(app(n), a, v, rep);
        // lancée cachée au démarrage, ouverte depuis : visible, sans l'option
        assert_eq!(r("Clip", "--demarrage", Vue::Visible, None), ("".into(), Vue::Visible));
        // lancée à la main, rangée depuis dans la zone de notification
        assert_eq!(r("Clip", "", Vue::Cachee, None), ("--demarrage".into(), Vue::Cachee));
        // une action ne se rejoue jamais
        assert_eq!(r("Launcher", "--action lock", Vue::Cachee, None), ("--fond".into(), Vue::Cachee));
        assert_eq!(r("Files", "--synchro", Vue::Cachee, None), ("--synchro".into(), Vue::Cachee));
        assert_eq!(r("Viewer", "\"D:\\a b.png\"", Vue::Reduite, None), ("\"D:\\a b.png\"".into(), Vue::Reduite));
        assert_eq!(r("Viewer", "a.png", Vue::Visible, Some("b.png")), ("b.png".into(), Vue::Visible));
    }
}
