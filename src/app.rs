//! Fenêtre de l'installateur : une ligne par appli, puis Installer / Mettre à jour.

use crate::apps::{APPS, App, SUITE};
use crate::distant::{Cache, Echec, Remote};
use crate::install::{self, Places};
use crate::maj::{self, Etat, Suivi};
use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Ui, vec2};
use socle::theme::Palette;
use socle::tr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub enum Status {
    Checking,
    Error(Echec),
    New(Remote),
    Update(Remote),
    UpToDate(Remote),
}

pub struct Row {
    pub checked: bool,
    pub autostart: bool,
    pub status: Status,
}

#[derive(Clone, PartialEq)]
pub enum Phase {
    Choose,
    Working,
    Done(Vec<String>),
    ConfirmUninstall,
    Uninstalled(Vec<String>),
}

pub struct Shared {
    pub rows: Vec<Row>,
    pub phase: Phase,
    /// Appli en cours d'installation.
    pub current: Option<usize>,
}

pub struct Ui_ {
    pub sh: Arc<Mutex<Shared>>,
    pub progress: Arc<AtomicU32>,
    pub pl: Arc<Places>,
    icons: Vec<egui::TextureHandle>,
    logo: egui::TextureHandle,
    lang: usize,
    pal: Palette,
    pub quit: bool,
    /// `--update-all` : avancement à montrer à la place de la liste à cocher.
    pub maj: Option<Arc<Mutex<Suivi>>>,
    /// Fin du travail, pour fermer la fenêtre toute seule.
    fini: Option<std::time::Instant>,
}

fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    let img = image::load_from_memory(png).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let (w, h) = img.dimensions();
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

/// Lance la vérification de chaque appli (une requête GitHub et une empreinte locale par fil).
pub fn check_all(sh: &Arc<Mutex<Shared>>, pl: &Arc<Places>, ctx: &egui::Context) {
    let cache = Cache::ouvrir(pl);
    for (i, app) in APPS.iter().enumerate() {
        let (sh, pl, ctx, cache) = (sh.clone(), pl.clone(), ctx.clone(), cache.clone());
        std::thread::spawn(move || {
            let st = status(&pl, &cache, app);
            cache.enregistrer();
            if let Ok(mut s) = sh.lock() {
                s.rows[i].status = st;
            }
            ctx.request_repaint();
        });
    }
}

pub fn status(pl: &Places, cache: &Cache, app: &App) -> Status {
    let r = match cache.fetch(app) {
        Ok(r) => r,
        Err(e) => return Status::Error(e),
    };
    let exe = pl.exe(app);
    if !exe.exists() {
        // installée sous l'ancien nom : mise à jour (et déplacement)
        return if pl.old_exe(app).is_some() { Status::Update(r) } else { Status::New(r) };
    }
    match (&r.sha256, install::sha256_file(&exe)) {
        (Some(want), Some(got)) if *want == got => Status::UpToDate(r),
        _ if crate::win::version(&exe) > crate::distant::version(&r.tag) => Status::UpToDate(r),
        _ => Status::Update(r),
    }
}

pub fn new_shared(pl: &Places) -> Shared {
    // rouvert plus tard : les applis jamais installées ne sont pas cochées d'office
    let premiere = !install::installed(pl);
    let la = |a: &App| pl.exe(a).exists() || pl.old_exe(a).is_some();
    let rows = APPS.iter().map(|a| Row { checked: premiere || la(a), autostart: install::autostart_on(pl, a), status: Status::Checking }).collect();
    Shared { rows, phase: Phase::Choose, current: None }
}

/// Applis à installer ou mettre à jour.
pub fn todo(rows: &[Row]) -> Vec<(usize, Remote)> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| r.checked)
        .filter_map(|(i, r)| match &r.status {
            Status::New(x) | Status::Update(x) => Some((i, x.clone())),
            _ => None,
        })
        .collect()
}

/// Installe sur un fil ; les erreurs s'affichent à la fin. Aussi utilisé sans fenêtre (`--auto`).
pub fn run_install(sh: Arc<Mutex<Shared>>, pl: Arc<Places>, progress: Arc<AtomicU32>, ctx: Option<egui::Context>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let (list, autos): (Vec<_>, Vec<bool>) = {
            let Ok(mut s) = sh.lock() else { return };
            s.phase = Phase::Working;
            (todo(&s.rows), s.rows.iter().map(|r| r.autostart).collect())
        };
        let mut errors = Vec::new();
        let _ = std::fs::create_dir_all(&pl.root);
        let seul = crate::contrat::verrou(&pl.root.join("copper"));
        if seul.is_none() {
            errors.push(tr!("une autre mise à jour est en cours").to_string());
        }
        for (i, r) in if seul.is_some() { list } else { Vec::new() } {
            if let Ok(mut s) = sh.lock() {
                s.current = Some(i);
            }
            progress.store(0, Ordering::Relaxed);
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let d2 = done.clone();
            // Rafraîchit la barre pendant le téléchargement.
            if let Some(c) = ctx.clone() {
                std::thread::spawn(move || {
                    while !d2.load(Ordering::Relaxed) {
                        c.request_repaint();
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                });
            }
            let app = &APPS[i];
            let res = if pl.exe(app).exists() || pl.old_exe(app).is_some() {
                let etat = maj::mettre_a_jour(&pl, app, &r.tag, &|| Ok(r.clone()), true, &progress, &|_| {});
                match (&etat, etat.detail()) {
                    (Etat::Faite | Etat::AJour | Etat::Prete, d) => {
                        install::finir(&pl, app, autos[i]);
                        errors.extend(d.map(|d| format!("{} : {d}", app.name)));
                        Ok(())
                    }
                    (Etat::Echec(e), _) => Err(e.clone()),
                    (_, d) => Err(d.unwrap_or_default().into()),
                }
            } else {
                install::install_app(&pl, app, &r, autos[i], &progress)
            };
            done.store(true, Ordering::Relaxed);
            match res {
                Ok(()) => {
                    if let Ok(mut s) = sh.lock() {
                        s.rows[i].status = Status::UpToDate(r);
                    }
                }
                Err(e) => errors.push(format!("{} : {e}", APPS[i].name)),
            }
        }
        // Le démarrage avec Windows d'une appli déjà à jour se règle aussi.
        if let Ok(s) = sh.lock() {
            for (i, row) in s.rows.iter().enumerate() {
                if let (Some((name, arg)), Status::UpToDate(_), true) = (APPS[i].run, &row.status, row.checked) {
                    install::set_autostart(&pl, name, arg, &pl.exe(&APPS[i]), row.autostart);
                }
            }
        }
        if install::installed(&pl) {
            if let Err(e) = install::register(&pl) {
                errors.push(format!("{SUITE} : {e}"));
            }
        }
        if let Ok(mut s) = sh.lock() {
            s.current = None;
            s.phase = Phase::Done(errors);
        }
        if let Some(c) = ctx {
            c.request_repaint();
        }
    })
}

pub fn size_text(bytes: u64) -> String {
    let mo = bytes as f64 / 1_000_000.0;
    let s = format!("{mo:.1}");
    if socle::i18n::current() == "fr" { format!("{} Mo", s.replace('.', ",")) } else { format!("{s} MB") }
}

impl Ui_ {
    pub fn new(ctx: &egui::Context, sh: Arc<Mutex<Shared>>, pl: Arc<Places>) -> Self {
        socle::theme::install_fonts(ctx);
        let pal = socle::theme::palette(socle::theme::system_dark(ctx));
        socle::theme::apply(ctx, &pal);
        let icons = APPS.iter().map(|a| texture(ctx, a.dir, a.icon)).collect();
        let logo = texture(ctx, "suite", include_bytes!("../assets/icon64.png"));
        let lang = usize::from(socle::i18n::current() != "fr");
        Ui_ { sh, progress: Arc::new(AtomicU32::new(0)), pl, icons, logo, lang, pal, quit: false, maj: None, fini: None }
    }

    pub fn ready(&self) -> bool {
        if let Some(m) = &self.maj {
            // captures : le bilan, ou l'étape demandée
            let etape = std::env::var_os("COPPER_ETAPE").is_some();
            return m.lock().is_ok_and(|s| s.code.is_some() || (etape && self.progress.load(Ordering::Relaxed) > 300 && s.lignes.iter().any(|l| l.etat == Etat::Telechargement)));
        }
        self.sh.lock().map(|s| s.rows.iter().all(|r| !matches!(r.status, Status::Checking))).unwrap_or(true)
    }

    pub fn draw(&mut self, ctx: &mut Ui) {
        if let Some(m) = self.maj.clone() {
            return self.draw_maj(ctx, &m);
        }
        let p = self.pal;
        egui::Panel::top("haut").resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(p.chrome).inner_margin(egui::Margin::symmetric(18, 14))).show(ctx, |ui| self.header(ui));
        let phase = self.sh.lock().map(|s| s.phase.clone()).unwrap_or(Phase::Choose);
        egui::Panel::bottom("bas").resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(p.chrome).inner_margin(egui::Margin::symmetric(18, 12))).show(ctx, |ui| self.footer(ui, &phase));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(10, 8))).show(ctx, |ui| match &phase {
            Phase::ConfirmUninstall | Phase::Uninstalled(_) => self.uninstall_body(ui, &phase),
            _ => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.rows(ui, &phase));
            }
        });
    }

    /// « Tout mettre à jour » : une ligne par appli installée, aucun clic. Se ferme seule, sauf s'il
    /// reste quelque chose à lire.
    fn draw_maj(&mut self, ctx: &mut Ui, m: &Mutex<Suivi>) {
        let p = self.pal;
        let Ok(s) = m.lock() else { return };
        let details: Vec<Option<String>> = s.lignes.iter().map(|l| l.etat.detail()).collect();
        let a_lire = details.iter().any(Option::is_some) || s.code.is_some_and(|c| c != maj::OK);
        let faites = s.lignes.iter().skip(1).filter(|l| matches!(l.etat, Etat::Faite | Etat::Prete)).count();
        let titre = match s.code {
            None => tr!("Mise à jour des applis…").to_string(),
            Some(maj::RIEN) => tr!("Aucune appli installée par Copper").into(),
            Some(maj::DEJA) => tr!("Une autre mise à jour est en cours").into(),
            Some(maj::HORS_LIGNE) if !s.lignes.iter().any(|l| matches!(&l.etat, Etat::Echec(e) if e.page.is_some())) => tr!("GitHub injoignable").into(),
            Some(maj::OK) if faites == 0 => tr!("Tout est à jour").into(),
            Some(_) if faites == 0 => tr!("Rien n'a été mis à jour").into(),
            Some(_) => tr!("{n} appli mise à jour|{n} applis mises à jour", n = faites),
        };
        if s.code.is_some() && !a_lire {
            let reste = std::time::Duration::from_secs(4).saturating_sub(self.fini.get_or_insert_with(std::time::Instant::now).elapsed());
            self.quit |= reste.is_zero();
            ctx.ctx().request_repaint_after(reste);
        }
        egui::Panel::top("haut").resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(p.chrome).inner_margin(egui::Margin::symmetric(16, 12))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(32.0, 32.0)));
                ui.add_space(4.0);
                ui.label(RichText::new(titre).size(17.0).color(p.text));
                if s.code.is_some() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new(tr!("Fermer")).size(13.5)).corner_radius(8).min_size(vec2(84.0, 30.0))).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            self.quit = true;
                        }
                    });
                }
            });
        });
        let frac = self.progress.load(Ordering::Relaxed) as f32 / 1000.0;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(10, 8))).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, (l, detail)) in s.lignes.iter().zip(&details).enumerate() {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), if detail.is_some() { 52.0 } else { 38.0 }), Sense::hover());
                    if i % 2 == 1 {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), p.soft.gamma_multiply(0.5));
                    }
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
                    let ui = &mut child;
                    let icone = APPS.iter().position(|a| a.repo == l.app.repo).map_or(&self.logo, |k| &self.icons[k]);
                    ui.add(egui::Image::new(icone).fit_to_exact_size(vec2(24.0, 24.0)));
                    ui.add_space(2.0);
                    let de = l.de.map(crate::distant::texte).unwrap_or_default();
                    let vers = l.vers.clone().filter(|v| *v != de && !matches!(l.etat, Etat::Attente | Etat::AJour));
                    ui.vertical(|ui| {
                        ui.add_space(if detail.is_some() { 3.0 } else { 5.0 });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(l.app.name).size(14.0).color(p.text));
                            ui.label(RichText::new(vers.map_or(de.clone(), |v| format!("{de} → {v}"))).size(12.0).color(p.muted));
                        });
                        if let Some(d) = detail {
                            let g = socle::ui::trunc(ui, d, egui::FontId::proportional(12.0), p.muted, ui.available_width());
                            match &l.etat {
                                Etat::Echec(Echec { page: Some(page), .. }) => ui.hyperlink_to(g, page).on_hover_text(page),
                                _ => ui.label(g).on_hover_text(d),
                            };
                        }
                    });
                    let (mot, c) = match &l.etat {
                        Etat::Attente => (if s.code.is_some() { "" } else { tr!("en attente") }, p.muted),
                        Etat::Telechargement => {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(egui::ProgressBar::new(frac).desired_width(110.0).desired_height(8.0).fill(p.accent));
                            });
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                            continue;
                        }
                        Etat::Fermeture => (tr!("fermeture…"), p.accent),
                        Etat::Remplacement => (tr!("installation…"), p.accent),
                        Etat::AJour => (tr!("à jour"), p.muted),
                        Etat::Faite => (tr!("mise à jour"), p.add),
                        Etat::Prete => (tr!("prête"), p.add),
                        Etat::Reportee(_) => (tr!("reportée"), p.live),
                        Etat::Echec(_) => (tr!("échec"), p.del),
                    };
                    let place = rect.shrink2(vec2(10.0, 0.0));
                    ui.painter().text(egui::pos2(place.right(), rect.top() + 19.0), egui::Align2::RIGHT_CENTER, mot, egui::FontId::proportional(13.0), c);
                }
            });
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        let p = self.pal;
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(40.0, 40.0)));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(SUITE).size(20.0).color(p.text));
                ui.label(RichText::new(tr!("Installer ou mettre à jour les applis")).size(12.5).color(p.muted));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if socle::ui::segmented(ui, &p, &mut self.lang, &[(None, "FR"), (None, "EN")]) {
                    socle::i18n::set(if self.lang == 0 { "fr" } else { "en" });
                }
            });
        });
    }

    fn rows(&mut self, ui: &mut Ui, phase: &Phase) {
        let p = self.pal;
        let busy = *phase == Phase::Working;
        let frac = self.progress.load(Ordering::Relaxed) as f32 / 1000.0;
        let Ok(mut s) = self.sh.lock() else { return };
        let current = s.current;
        for (i, app) in APPS.iter().enumerate() {
            let row = &mut s.rows[i];
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 6.0))).layout(Layout::left_to_right(Align::Center)));
            let ui = &mut child;
            if i % 2 == 1 {
                ui.painter().rect_filled(rect, CornerRadius::same(8), p.soft.gamma_multiply(0.5));
            }
            ui.add_enabled_ui(!busy, |ui| ui.checkbox(&mut row.checked, ""));
            ui.add(egui::Image::new(&self.icons[i]).fit_to_exact_size(vec2(32.0, 32.0)));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(RichText::new(app.name).size(14.5).color(p.text));
                ui.label(RichText::new(tr!(app.desc)).size(12.0).color(p.muted));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (txt, col) = match &row.status {
                    Status::Checking => (tr!("vérification…").to_string(), p.muted),
                    Status::Error(e) if e.page.is_some() => (tr!("en attente").to_string(), p.muted),
                    Status::Error(_) => (tr!("hors ligne").to_string(), p.del),
                    Status::New(r) if r.size == 0 => (r.tag.clone(), p.text),
                    Status::New(r) => (format!("{} · {}", size_text(r.size), r.tag), p.text),
                    Status::Update(r) => (tr!("mise à jour {v}", v = r.tag), p.accent),
                    Status::UpToDate(r) => (tr!("à jour ({v})", v = r.tag), p.add),
                };
                if busy && current == Some(i) {
                    ui.add(egui::ProgressBar::new(frac).desired_width(120.0).desired_height(8.0).fill(p.accent));
                } else {
                    ui.label(RichText::new(txt).size(12.5).color(col));
                }
                if app.run.is_some() {
                    ui.add_space(8.0);
                    ui.add_enabled_ui(!busy, |ui| ui.checkbox(&mut row.autostart, RichText::new(tr!("Démarrer avec Windows")).size(12.0).color(p.muted)));
                }
            });
        }
    }

    fn footer(&mut self, ui: &mut Ui, phase: &Phase) {
        let p = self.pal;
        ui.horizontal(|ui| match phase {
            Phase::Choose | Phase::Working => {
                let (n, total, ready, offline, limite) = {
                    let s = self.sh.lock();
                    let rows = s.as_ref().map(|s| &s.rows[..]).unwrap_or(&[]);
                    let t = todo(rows);
                    (t.len(), t.iter().map(|(_, r)| r.size).sum::<u64>(), rows.iter().all(|r| !matches!(r.status, Status::Checking)), rows.iter().any(|r| matches!(r.status, Status::Error(_))), rows.iter().find_map(|r| matches!(&r.status, Status::Error(e) if e.page.is_some()).then(|| r.status.clone())))
                };
                ui.vertical(|ui| {
                    ui.label(RichText::new(format!(r"%LOCALAPPDATA%\Programs\{SUITE}")).size(12.0).color(p.muted).family(egui::FontFamily::Monospace));
                    match &limite {
                        Some(Status::Error(Echec { texte, page: Some(page) })) => ui.hyperlink_to(RichText::new(texte).size(12.0), page).on_hover_text(page),
                        _ => ui.label(RichText::new(tr!("Sans droits admin · vos réglages sont gardés")).size(12.0).color(p.muted)),
                    };
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let busy = *phase == Phase::Working;
                    let label = if busy {
                        tr!("Installation…").to_string()
                    } else if n == 0 && ready && limite.is_some() {
                        tr!("Réessayez plus tard").to_string()
                    } else if n == 0 && ready && offline {
                        tr!("Hors ligne, réessayez plus tard").to_string()
                    } else if n == 0 && ready {
                        tr!("Tout est à jour").to_string()
                    } else {
                        tr!("Installer ({n}) · {t}", n = n, t = size_text(total))
                    };
                    let b = egui::Button::new(RichText::new(label).size(14.0).color(p.on_accent)).fill(p.accent).corner_radius(8).min_size(vec2(190.0, 36.0));
                    if ui.add_enabled(!busy && n > 0, b).clicked() {
                        run_install(self.sh.clone(), self.pl.clone(), self.progress.clone(), Some(ui.ctx().clone()));
                    }
                    if !busy && install::installed(&self.pl) && ui.add(egui::Button::new(RichText::new(tr!("Désinstaller…")).size(13.0).color(p.muted)).frame(false)).clicked() {
                        if let Ok(mut s) = self.sh.lock() {
                            s.phase = Phase::ConfirmUninstall;
                        }
                    }
                });
            }
            Phase::Done(errors) => {
                if errors.is_empty() {
                    ui.label(RichText::new(tr!("Terminé. Les applis sont dans le menu Démarrer, dossier {s}.", s = SUITE)).size(13.5).color(p.add));
                } else {
                    ui.vertical(|ui| {
                        for e in errors {
                            ui.label(RichText::new(e).size(12.5).color(p.del));
                        }
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(tr!("Fermer")).size(14.0)).corner_radius(8).min_size(vec2(110.0, 36.0))).clicked() {
                        self.quit = true;
                    }
                });
            }
            Phase::ConfirmUninstall => {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new(tr!("Désinstaller")).size(14.0).color(Color32::WHITE)).fill(p.del).corner_radius(8).min_size(vec2(150.0, 36.0));
                    if ui.add(b).clicked() {
                        let left = install::uninstall(&self.pl);
                        if let Ok(mut s) = self.sh.lock() {
                            s.phase = Phase::Uninstalled(left);
                        }
                    }
                    if ui.add(egui::Button::new(RichText::new(tr!("Retour")).size(14.0)).corner_radius(8).min_size(vec2(110.0, 36.0))).clicked() {
                        if let Ok(mut s) = self.sh.lock() {
                            s.phase = Phase::Choose;
                        }
                    }
                });
            }
            Phase::Uninstalled(_) => {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(tr!("Fermer")).size(14.0)).corner_radius(8).min_size(vec2(110.0, 36.0))).clicked() {
                        self.quit = true;
                    }
                });
            }
        });
    }

    fn uninstall_body(&mut self, ui: &mut Ui, phase: &Phase) {
        let p = self.pal;
        ui.add_space(40.0);
        ui.vertical_centered(|ui| match phase {
            Phase::Uninstalled(left) if left.is_empty() => {
                ui.label(RichText::new(tr!("{s} est désinstallée.", s = SUITE)).size(17.0).color(p.text));
                ui.label(RichText::new(tr!("Les réglages des applis sont gardés dans %APPDATA%.")).size(13.0).color(p.muted));
            }
            Phase::Uninstalled(left) => {
                ui.label(RichText::new(tr!("Fermez ces applis puis relancez la désinstallation :")).size(15.0).color(p.del));
                ui.label(RichText::new(left.join(", ")).size(14.0).color(p.text));
            }
            _ => {
                ui.label(RichText::new(tr!("Désinstaller toutes les applis de la suite ?")).size(17.0).color(p.text));
                ui.add_space(6.0);
                ui.label(RichText::new(tr!("Les exe, raccourcis et démarrages avec Windows sont retirés. Les réglages et données des applis sont gardés.")).size(13.0).color(p.muted));
            }
        });
    }
}
