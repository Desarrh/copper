//! Les applis de la suite : dépôt GitHub, asset .exe de la release, démarrage avec Windows.

/// Nom de la suite (dossier d'installation, menu Démarrer, registre, fenêtre) : un renommage = ces deux lignes.
pub const SUITE: &str = "Suite";
/// Dépôt GitHub de la suite (`Desarrh/<SUITE_REPO>`).
pub const SUITE_REPO: &str = "suite";

/// Installateur publié et copié dans le dossier : `<SUITE>-setup.exe`.
pub fn setup_name() -> String {
    format!("{SUITE}-setup.exe")
}

/// Noms affichés : champ `name` de la table ci-dessous (un seul endroit).
pub struct App {
    /// Dossier d'installation et nom du raccourci : `Programs\Suite\<dir>\`.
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
    pub icon: &'static [u8],
}

pub const APPS: &[App] = &[
    App {
        dir: "Centre",
        name: "Centre",
        repo: "centre",
        asset: "Centre.exe",
        desc: "Réglages du PC en un panneau : écran, son, micro, LED, HUD",
        run: Some(("Centre", "--demarrage")),
        icon: include_bytes!("../assets/apps/centre.png"),
    },
    App {
        dir: "Explorateur",
        name: "Explorateur",
        repo: "explorateur",
        asset: "Explorateur.exe",
        desc: "Explorateur de fichiers rapide, changements visibles en direct",
        run: None,
        icon: include_bytes!("../assets/apps/explorateur.png"),
    },
    App {
        dir: "Lanceur",
        name: "Lanceur",
        repo: "lanceur",
        asset: "Lanceur.exe",
        desc: "Barre de lancement au clavier (Alt+Espace) : applis, fichiers, calculs",
        run: Some(("Lanceur", "--fond")),
        icon: include_bytes!("../assets/apps/lanceur.png"),
    },
    App {
        dir: "Memoire",
        name: "Mémoire",
        repo: "memoire",
        asset: "Memoire.exe",
        desc: "Historique du presse-papiers sur des mois, captures d'écran, OCR",
        run: Some(("Memoire", "--demarrage")),
        icon: include_bytes!("../assets/apps/memoire.png"),
    },
    App {
        dir: "Bilan",
        name: "Bilan",
        repo: "bilan",
        asset: "Bilan.exe",
        desc: "Bilan de la semaine : sport, jeu, dev, en une page",
        run: None,
        icon: include_bytes!("../assets/apps/bilan.png"),
    },
    App {
        dir: "Taches",
        name: "Tâches",
        repo: "taches",
        asset: "Taches.exe",
        desc: "Liste de tâches locale, saisie naturelle, pomodoro",
        run: Some(("Taches", "--demarrage")),
        icon: include_bytes!("../assets/apps/taches.png"),
    },
    App {
        dir: "Vigie",
        name: "Vigie",
        repo: "vigie",
        asset: "Vigie.exe",
        desc: "Gestionnaire des tâches léger avec chasseur de RAM fantôme",
        run: None,
        icon: include_bytes!("../assets/apps/vigie.png"),
    },
    App {
        dir: "Lecteur",
        name: "Lecteur universel",
        repo: "lecteur-universel",
        asset: "lecteur-universel.exe",
        desc: "Ouvre et convertit images, audio, vidéo, PDF, Word, texte",
        run: None,
        icon: include_bytes!("../assets/apps/lecteur.png"),
    },
    App {
        dir: "Tube",
        name: "Tube",
        repo: "tube",
        asset: "Tube.exe",
        desc: "Client YouTube natif connecté à votre compte (Python 3 requis)",
        run: None,
        icon: include_bytes!("../assets/apps/tube.png"),
    },
    App {
        dir: "Ultimate",
        name: "Ultimate",
        repo: "ultimate",
        asset: "Ultimate-portable.exe",
        desc: "Bibliothèque de jeux : Steam, Epic, GOG et .exe",
        run: None,
        icon: include_bytes!("../assets/apps/ultimate.png"),
    },
];
