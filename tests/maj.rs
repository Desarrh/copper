//! `--update-all` et `--check` de bout en bout, dans un dossier à part avec de fausses applis et de
//! fausses releases : `cargo test --release --features fausse`. Rien ne touche la vraie installation.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const COPPER: &str = env!("CARGO_BIN_EXE_copper");
const FAUSSE: &str = env!("CARGO_BIN_EXE_fausse");

/// Copie de `exe` qui se dit en version 0.`v`.0 (ressource Windows) et dont la taille dépend de `v`.
fn en_version(exe: &str, v: u16) -> Vec<u8> {
    let mut b = std::fs::read(exe).unwrap();
    let i = b.windows(4).position(|w| w == [0xBD, 0x04, 0xEF, 0xFE]).expect("pas de ressource de version");
    for base in [i + 8, i + 16] {
        b[base..base + 8].copy_from_slice(&[v as u8, (v >> 8) as u8, 0, 0, 0, 0, 0, 0]);
    }
    b.extend(std::iter::repeat_n(0, v as usize));
    b
}

fn sha(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}

struct Banc {
    d: PathBuf,
    enfants: Vec<Child>,
}

impl Drop for Banc {
    fn drop(&mut self) {
        for e in &mut self.enfants {
            let _ = e.kill();
        }
    }
}

impl Banc {
    fn new(nom: &str) -> Banc {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{nom}-{}", std::process::id()));
        std::fs::create_dir_all(d.join("source")).unwrap();
        std::fs::create_dir_all(d.join(r"Programs\Copper")).unwrap();
        let b = Banc { d, enfants: Vec::new() };
        b.publier("copper", "Copper-setup.exe", 0, b"MZ");
        b
    }
    fn exe(&self, app: &str) -> PathBuf {
        self.d.join(r"Programs\Copper").join(app).join(format!("{app}.exe"))
    }
    fn setup(&self) -> PathBuf {
        self.d.join(r"Programs\Copper\Copper-setup.exe")
    }
    fn installer(&self, app: &str, v: u16, conf: &str) {
        std::fs::create_dir_all(self.exe(app).parent().unwrap()).unwrap();
        std::fs::write(self.exe(app), en_version(FAUSSE, v)).unwrap();
        std::fs::write(self.exe(app).with_extension("conf"), conf).unwrap();
    }
    fn publier(&self, depot: &str, asset: &str, v: u16, octets: &[u8]) {
        let j = json!({ "tag_name": format!("v0.{v}.0"), "assets": [{ "name": asset, "size": octets.len(), "digest": format!("sha256:{}", sha(octets)),
            "browser_download_url": format!("https://github.com/Desarrh/{depot}/releases/download/v0.{v}.0/{asset}") }] });
        std::fs::write(self.d.join("source").join(format!("{depot}.json")), j.to_string()).unwrap();
        std::fs::write(self.d.join("source").join(format!("{depot}.bin")), octets).unwrap();
    }
    fn publier_app(&self, app: &str, v: u16) {
        self.publier(&app.to_lowercase(), &format!("{app}.exe"), v, &en_version(FAUSSE, v));
    }
    /// Installée en 2, publiée en 3.
    fn en_retard(&self, app: &str, conf: &str) {
        self.installer(app, 2, conf);
        self.publier_app(app, 3);
    }
    fn lancer(&mut self, app: &str, args: &[&str]) -> u32 {
        let avant = self.journal(app).len();
        let e = Command::new(self.exe(app)).args(args).env("COPPER_SANDBOX", &self.d).spawn().unwrap();
        let pid = e.id();
        self.enfants.push(e);
        let fin = Instant::now() + Duration::from_secs(10);
        while self.journal(app).len() == avant && Instant::now() < fin {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300)); // évènement et fenêtre créés
        pid
    }
    fn vit(&mut self, pid: u32) -> bool {
        self.enfants.iter_mut().find(|e| e.id() == pid).is_some_and(|e| e.try_wait().unwrap().is_none())
    }
    /// (quoi, version, arguments) de chaque démarrage et fermeture.
    fn journal(&self, app: &str) -> Vec<(String, u16, String)> {
        let base = std::fs::metadata(FAUSSE).unwrap().len();
        let t = std::fs::read_to_string(self.exe(app).with_extension("journal")).unwrap_or_default();
        t.lines()
            .map(|l| {
                let c: Vec<&str> = l.splitn(4, '|').collect();
                (c[0].to_string(), (c[1].parse::<u64>().unwrap() - base) as u16, c[3].to_string())
            })
            .collect()
    }
    fn copper_de(&self, exe: &Path, args: &[&str]) -> (i32, Value) {
        let o = Command::new(exe).args(args).env("COPPER_SANDBOX", &self.d).env("COPPER_SOURCE", self.d.join("source")).stderr(Stdio::inherit()).output().unwrap();
        (o.status.code().unwrap(), serde_json::from_slice(&o.stdout).unwrap_or(Value::Null))
    }
    fn copper(&self, args: &[&str]) -> (i32, Value) {
        self.copper_de(Path::new(COPPER), args)
    }
    fn tout(&self) -> (i32, Value) {
        self.copper(&["--update-all", "--quiet", "--json"])
    }
    fn version(&self, app: &str) -> u16 {
        (std::fs::metadata(self.exe(app)).unwrap().len() - std::fs::metadata(FAUSSE).unwrap().len()) as u16
    }
}

fn de<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["apps"].as_array().unwrap().iter().find(|a| a["id"] == id).unwrap_or(&Value::Null)
}

fn debut(v: u16, args: &str) -> (String, u16, String) {
    ("debut".into(), v, args.into())
}

#[test]
fn chacune_selon_son_etat() {
    let mut b = Banc::new("etats");
    for (app, conf) in [("Files", "ecoute"), ("Clip", "ecoute"), ("Tasks", "ecoute"), ("Launcher", "ecoute occupe"), ("Viewer", "ecoute")] {
        b.en_retard(app, conf);
    }
    b.installer("Lookout", 3, "");
    b.publier_app("Lookout", 3);
    b.publier_app("Control", 3); // jamais installée
    // Ultimate : pas d'écoute, nom d'exe à part
    let ultimate = b.d.join(r"Programs\Copper\Ultimate\Ultimate-portable.exe");
    std::fs::create_dir_all(ultimate.parent().unwrap()).unwrap();
    std::fs::write(&ultimate, en_version(FAUSSE, 2)).unwrap();
    b.publier("ultimate", "Ultimate-portable.exe", 3, &en_version(FAUSSE, 3));
    // le téléchargement de Viewer ne correspond pas à l'empreinte
    std::fs::write(b.d.join(r"source\viewer.bin"), b"MZ abime").unwrap();

    let files = b.lancer("Files", &["D:\\dossier"]);
    b.lancer("Files", &["--synchro"]);
    let clip = b.lancer("Clip", &["--demarrage"]);
    let launcher = b.lancer("Launcher", &["--fond"]);
    let viewer = b.lancer("Viewer", &[]);
    let ult = Command::new(&ultimate).env("COPPER_SANDBOX", &b.d).spawn().unwrap();
    let ult_pid = ult.id();
    b.enfants.push(ult);
    std::thread::sleep(Duration::from_millis(500));

    let (code, v) = b.tout();
    assert_eq!(code, 1, "{v:#}");
    for (id, r) in [("files", "updated"), ("clip", "updated"), ("tasks", "updated"), ("lookout", "current"), ("launcher", "postponed"), ("viewer", "failed"), ("ultimate", "ready")] {
        assert_eq!(de(&v, id)["result"], r, "{id} {v:#}");
    }
    assert_eq!(de(&v, "launcher")["reason"], "busy");
    assert_eq!((&de(&v, "files")["from"], &de(&v, "files")["to"]), (&json!("0.2.0"), &json!("0.3.0")));
    assert_eq!(de(&v, "control"), &Value::Null, "jamais installée d'elle-même");
    assert!(!b.exe("Control").exists());

    // rouvertes comme elles étaient
    assert!(!b.vit(files) && !b.vit(clip));
    let mut j = b.journal("Files");
    let mut relances = j.split_off(j.len() - 2);
    relances.sort();
    assert_eq!(relances, [debut(3, "--synchro"), debut(3, "D:\\dossier")]);
    assert_eq!(b.journal("Clip").last().unwrap(), &debut(3, "--demarrage"));
    // fermée avant : mise à jour, pas lancée
    assert_eq!((b.version("Tasks"), b.journal("Tasks").len()), (3, 0));
    // occupée, en échec, ou sans écoute : jamais fermée
    assert!(b.vit(launcher) && b.vit(viewer) && b.vit(ult_pid));
    assert_eq!((b.version("Launcher"), b.version("Viewer")), (2, 2));
    assert_eq!(std::fs::read(&ultimate).unwrap().len(), en_version(FAUSSE, 3).len());
    // rien ne traîne
    let restes: Vec<_> = std::fs::read_dir(b.exe("Files").parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).filter(|n| !["Files.exe", "Files.conf", "Files.journal"].iter().any(|x| n == x)).collect();
    assert!(restes.is_empty(), "{restes:?}");
    assert!(b.setup().exists() && b.d.join(r"Menu\Copper\Copper.lnk").exists());
}

#[test]
fn version_qui_plante_retiree() {
    let mut b = Banc::new("plante");
    let taille = std::fs::metadata(FAUSSE).unwrap().len() + 3;
    b.en_retard("Clip", &format!("ecoute plante={taille}"));
    b.lancer("Clip", &["--demarrage"]);
    let (code, v) = b.tout();
    assert_eq!((code, &de(&v, "clip")["result"]), (1, &json!("failed")), "{v:#}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((b.version("Clip"), b.journal("Clip").last().unwrap()), (2, &debut(2, "--demarrage")), "l'ancienne tourne de nouveau");
    let (code, v) = b.tout();
    assert_eq!((code, &de(&v, "clip")["reason"]), (3, &json!("refused")), "pas réessayée");
    assert_eq!(b.copper(&["--check", "--json"]).0, 0, "ni annoncée");
    b.publier_app("Clip", 4);
    assert_eq!(b.tout().0, 0);
    assert_eq!(b.journal("Clip").last().unwrap(), &debut(4, "--demarrage"), "la suivante, si");
}

#[test]
fn refuse_de_se_fermer() {
    let mut b = Banc::new("tetu");
    b.en_retard("Files", "ecoute tetu");
    let pid = b.lancer("Files", &[]);
    let (code, v) = b.tout();
    assert_eq!((code, &de(&v, "files")["reason"]), (3, &json!("not-closed")));
    assert!(b.vit(pid) && b.version("Files") == 2);
}

#[test]
fn verrous() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Banc::new("verrous");
    b.en_retard("Files", "");
    b.en_retard("Clip", "");
    let tenir = |p: PathBuf| std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).custom_flags(0x0400_0000).open(p).unwrap();
    let v = tenir(b.d.join(r"Programs\Copper\Files\Files.exe.verrou"));
    let (code, r) = b.tout();
    assert_eq!((code, &de(&r, "files")["reason"], &de(&r, "clip")["result"]), (3, &json!("locked"), &json!("updated")));
    drop(v);
    let v = tenir(b.d.join(r"Programs\Copper\copper.verrou"));
    assert_eq!(b.tout().0, 4);
    drop(v);
    assert_eq!((b.tout().0, b.version("Files")), (0, 3));
}

#[test]
fn appli_mise_a_jour_toute_seule() {
    let mut b = Banc::new("seule");
    b.en_retard("Clip", "ecoute");
    b.lancer("Clip", &["--demarrage"]);
    // ce que fait socle::update : l'ancien exe renommé pendant qu'il tourne, le nouveau à sa place
    std::fs::rename(b.exe("Clip"), b.d.join(r"Programs\Copper\Clip\Clip.exe.old")).unwrap();
    std::fs::write(b.exe("Clip"), en_version(FAUSSE, 3)).unwrap();
    let (code, v) = b.copper(&["--check", "--json"]);
    assert_eq!((code, &de(&v, "clip")["installed"], &de(&v, "clip")["update"]), (0, &json!("0.3.0"), &json!(false)));
    assert_eq!(b.tout().0, 0);
    assert_eq!(b.journal("Clip").last().unwrap(), &debut(3, "--demarrage"), "l'ancienne laisse la place");
}

#[test]
fn reprise_choisie_par_l_appli() {
    let mut b = Banc::new("reprise");
    b.en_retard("Viewer", "ecoute");
    std::fs::write(b.exe("Viewer").with_extension("reprise-voulue"), "\"D:\\photo 2.png\"\n").unwrap();
    b.lancer("Viewer", &["D:\\photo1.png"]);
    assert_eq!(b.tout().0, 0);
    assert_eq!(b.journal("Viewer").last().unwrap(), &debut(3, "D:\\photo 2.png"));
}

#[test]
fn verification_en_cache() {
    let b = Banc::new("cache");
    assert_eq!(b.copper(&["--check", "--json"]).0, 5, "rien d'installé");
    assert_eq!(b.tout().0, 5);
    b.installer("Files", 2, "");
    std::fs::remove_file(b.d.join(r"source\copper.json")).unwrap();
    assert_eq!(b.copper(&["--check", "--json"]).0, 2, "hors ligne, rien en cache");
    assert_eq!(b.tout().0, 2);
    b.publier_app("Files", 3);
    let (code, v) = b.copper(&["--check", "--json"]);
    assert_eq!((code, &v["updates"], &de(&v, "files")["available"]), (10, &json!(1), &json!("0.3.0")));
    b.publier_app("Files", 4);
    assert_eq!(de(&b.copper(&["--check", "--json"]).1, "files")["available"], "0.3.0", "réponse gardée");
    assert_eq!(de(&b.copper(&["--check", "--json", "--refresh"]).1, "files")["available"], "0.4.0");
    std::fs::remove_file(b.d.join(r"source\files.json")).unwrap();
    let (code, v) = b.copper(&["--check", "--json", "--refresh"]);
    assert_eq!((code, &v["stale"]), (10, &json!(true)));
}

#[test]
fn copper_ouvert_a_la_main() {
    let b = Banc::new("main");
    b.installer("Files", 3, "");
    b.publier_app("Files", 3);
    std::fs::write(b.setup(), en_version(COPPER, 1)).unwrap();
    b.publier("copper", "Copper-setup.exe", 901, &en_version(COPPER, 901));
    let png = b.d.join("fenetre.png");
    let st = Command::new(b.setup()).env("COPPER_SANDBOX", &b.d).env("COPPER_SOURCE", b.d.join("source")).env("SOCLE_TEST", "1").env("COPPER_CAPTURE", &png).status().unwrap();
    assert!(st.success());
    // le nouveau Copper ouvre la fenêtre à la place de l'ancien
    let fin = Instant::now() + Duration::from_secs(20);
    while !png.exists() && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(png.exists());
    assert_eq!(std::fs::read(b.setup()).unwrap().len(), en_version(COPPER, 901).len());
}

#[test]
fn copper_d_abord() {
    let b = Banc::new("copper");
    b.en_retard("Files", "");
    std::fs::write(b.setup(), en_version(COPPER, 1)).unwrap();
    // un nouveau Copper qui ne marche pas est refusé, les applis avancent quand même
    b.publier("copper", "Copper-setup.exe", 900, &en_version(FAUSSE, 900));
    let (code, v) = b.copper_de(&b.setup(), &["--update-all", "--quiet", "--json"]);
    assert_eq!((code, &de(&v, "copper")["result"], &de(&v, "files")["result"]), (1, &json!("failed"), &json!("updated")), "{v:#}");
    assert_eq!(std::fs::read(b.setup()).unwrap().len(), en_version(COPPER, 1).len());
    // un bon prend la place et finit le travail
    b.publier_app("Files", 4);
    b.publier("copper", "Copper-setup.exe", 901, &en_version(COPPER, 901));
    let (code, v) = b.copper_de(&b.setup(), &["--update-all", "--quiet", "--json"]);
    assert_eq!((code, &de(&v, "copper")["result"], &de(&v, "files")["result"]), (0, &json!("updated"), &json!("updated")), "{v:#}");
    assert_eq!(std::fs::read(b.setup()).unwrap().len(), en_version(COPPER, 901).len());
    // un vieil installateur lancé d'ailleurs ne prend pas sa place
    assert_eq!(b.tout().0, 0);
    assert_eq!(std::fs::read(b.setup()).unwrap().len(), en_version(COPPER, 901).len());
}

/// Captures hors écran de la fenêtre, à regarder : `-- --ignored captures`, dans `demo/run/maj`.
#[test]
#[ignore]
fn captures() {
    let sortie = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"demo\run\maj");
    std::fs::create_dir_all(&sortie).unwrap();
    for langue in ["fr", "en"] {
        for cas in ["bilan", "ok", "cours", "rien"] {
            let mut b = Banc::new(&format!("cap-{langue}-{cas}"));
            for (app, v) in [("Control", 13), ("Files", 16), ("Launcher", 11), ("Clip", 11), ("Tasks", 9), ("Lookout", 7), ("Viewer", 12)] {
                let retard = match cas {
                    "bilan" => app != "Tasks",
                    "rien" => false,
                    _ => app == "Files" || app == "Clip",
                };
                b.installer(app, v - retard as u16, if app == "Viewer" { "ecoute occupe" } else { "ecoute" });
                b.publier_app(app, v);
            }
            if cas == "bilan" {
                b.lancer("Viewer", &[]);
                std::fs::write(b.exe("Lookout").with_extension("conf"), "").unwrap();
                b.lancer("Lookout", &[]);
                std::fs::write(b.d.join(r"source\launcher.bin"), b"MZ").unwrap();
            }
            let png = sortie.join(format!("{cas}-{langue}.png"));
            let mut c = Command::new(COPPER);
            c.args(["--update-all", "--lang", langue]).env("COPPER_SANDBOX", &b.d).env("COPPER_SOURCE", b.d.join("source")).env("SOCLE_TEST", "1").env("COPPER_CAPTURE", &png);
            if cas == "cours" {
                c.env("COPPER_ETAPE", "1");
            }
            c.status().unwrap();
            assert!(png.exists());
        }
    }
}
