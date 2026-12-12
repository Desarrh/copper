//! Les applis de la suite : dépôt GitHub, asset .exe de la release, démarrage avec Windows.

/// Nom de la suite (dossier d'installation, menu Démarrer, registre, fenêtre) : un renommage = ces deux lignes.
pub const SUITE: &str = "Copper";
/// Dépôt GitHub de la suite (`Desarrh/<SUITE_REPO>`).
pub const SUITE_REPO: &str = "copper";

/// Installateur publié et copié dans le dossier : `<SUITE>-setup.exe`.
pub fn setup_name() -> String {
    format!("{SUITE}-setup.exe")
}

/// Noms affichés : champ `name` de la table ci-dessous (un seul endroit).
pub struct App {
    /// Dossier d'installation et nom du raccourci : `Programs\<SUITE>\<dir>\`.
    pub dir: &'static str,
    pub name: &'static str,
    /// `Desarrh/<repo>`
    pub repo: &'static str,
    /// Nom exact de l'asset .exe de la release (gardé tel quel : la mise à jour intégrée de
    /// chaque appli remplace son propre exe).
    pub asset: &'static str,
    /// Description en français (clé de traduction).
    pub desc: &'static str,
    /// Démarrage avec Windows (appli de la zone de notification) : nom de la valeur `Run` et
    /// argument, les mêmes que ceux qu'écrit l'appli elle-même.
    pub run: Option<(&'static str, &'static str)>,
    /// Installation d'avant le renommage : `Programs\Copper\<old_dir>\<old_asset>` (migrée vers le
    /// nouveau dossier à la prochaine installation).
    pub old: Option<(&'static str, &'static str)>,
    pub icon: &'static [u8],
}

pub const APPS: &[App] = &[
    App {
        dir: "Control",
        name: "Control",
        repo: "control",
        asset: "Control.exe",
        desc: "Réglages du PC en un panneau : écran, son, micro, LED, HUD",
        run: Some(("Centre", "--demarrage")),
        old: Some(("Centre", "Centre.exe")),
        icon: include_bytes!("../assets/apps/centre.png"),
    },
    App {
        dir: "Files",
        name: "Files",
        repo: "files",
        asset: "Files.exe",
        desc: "Explorateur de fichiers rapide, changements visibles en direct",
        run: None,
        old: Some(("Explorateur", "Explorateur.exe")),
        icon: include_bytes!("../assets/apps/explorateur.png"),
    },
    App {
        dir: "Launcher",
        name: "Launcher",
        repo: "launcher",
        asset: "Launcher.exe",
        desc: "Barre de lancement au clavier (Alt+Espace) : applis, fichiers, calculs",
        run: Some(("Lanceur", "--fond")),
        old: Some(("Lanceur", "Lanceur.exe")),
        icon: include_bytes!("../assets/apps/lanceur.png"),
    },
    App {
        dir: "Clip",
        name: "Clip",
        repo: "clip",
        asset: "Clip.exe",
        desc: "Historique du presse-papiers sur des mois, captures d'écran, OCR",
        run: Some(("Memoire", "--demarrage")),
        old: Some(("Memoire", "Memoire.exe")),
        icon: include_bytes!("../assets/apps/memoire.png"),
    },
    App {
        dir: "Recap",
        name: "Recap",
        repo: "recap",
        asset: "Recap.exe",
        desc: "Bilan de la semaine : sport, jeu, dev, en une page",
        run: None,
        old: Some(("Bilan", "Bilan.exe")),
        icon: include_bytes!("../assets/apps/bilan.png"),
    },
    App {
        dir: "Tasks",
        name: "Tasks",
        repo: "tasks",
        asset: "Tasks.exe",
        desc: "Liste de tâches locale, saisie naturelle, pomodoro",
        run: Some(("Taches", "--demarrage")),
        old: Some(("Taches", "Taches.exe")),
        icon: include_bytes!("../assets/apps/taches.png"),
    },
    App {
        dir: "Lookout",
        name: "Lookout",
        repo: "lookout",
        asset: "Lookout.exe",
        desc: "Gestionnaire des tâches léger avec chasseur de RAM fantôme",
        run: None,
        old: Some(("Vigie", "Vigie.exe")),
        icon: include_bytes!("../assets/apps/vigie.png"),
    },
    App {
        dir: "Viewer",
        name: "Viewer",
        repo: "viewer",
        asset: "Viewer.exe",
        desc: "Ouvre et convertit images, audio, vidéo, PDF, Word, texte",
        run: None,
        old: Some(("Lecteur", "lecteur-universel.exe")),
        icon: include_bytes!("../assets/apps/lecteur.png"),
    },
    App {
        dir: "Ultimate",
        name: "Ultimate",
        repo: "ultimate",
        asset: "Ultimate-portable.exe",
        desc: "Bibliothèque de jeux : Steam, Epic, GOG et .exe",
        run: None,
        old: None,
        icon: include_bytes!("../assets/apps/ultimate.png"),
    },
];
