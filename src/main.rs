#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Copper : installe et met à jour les applis Desarrh, par utilisateur, sans droits admin.
//!
//! - sans argument : fenêtre (une case par appli, Installer) ; relancé = mise à jour ;
//! - `--uninstall` : désinstallation (inscrite dans « Applications installées »), `--quiet` sans fenêtre ;
//! - `--auto` : installe ou met à jour toutes les applis, sans fenêtre ;
//! - `--update-all [--quiet] [--json]` : met à jour les applis installées, sans un clic (`maj.rs`) ;
//! - `--check [--json] [--refresh]` : versions installées et disponibles, sans fenêtre ;
//! - `--lang fr|en` : langue de la fenêtre ; `--version` ;
//! - tests : `COPPER_SANDBOX=<dossier>` (fichiers et registre à part), `COPPER_CAPTURE=<png>` avec
//!   `SOCLE_TEST=1` (fenêtre invisible capturée puis fermée).

mod app;
mod apps;
#[path = "../contrat/copper.rs"]
mod contrat;
mod distant;
mod install;
mod maj;
mod win;

use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

struct Gfx {
    window: Rc<Window>,
    egui: egui_winit::State,
    _context: softbuffer::Context<Rc<Window>>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    renderer: EguiSoftwareRender,
}

struct Runner {
    ctx: egui::Context,
    gfx: Option<Gfx>,
    ui: Option<app::Ui_>,
    start: Option<(Arc<Mutex<app::Shared>>, Arc<install::Places>)>,
    /// Copper vient de se remplacer : le nouveau ouvre sa propre fenêtre.
    releve: Arc<std::sync::atomic::AtomicBool>,
    frames: u32,
    next: Option<Instant>,
    vue: Option<Vue>,
}

impl Runner {
    fn paint(&mut self, el: &ActiveEventLoop) {
        let (Some(gfx), Some(ui)) = (self.gfx.as_mut(), self.ui.as_mut()) else { return };
        let size = gfx.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        let mut raw = gfx.egui.take_egui_input(&gfx.window);
        socle::testmode::prepare_input(&mut raw);
        let out = self.ctx.run_ui(raw, |root| ui.draw(root));
        gfx.egui.handle_platform_output(&gfx.window, out.platform_output);
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        if gfx.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = gfx.surface.buffer_mut() else { return };
        {
            let px: &mut [[u8; 4]] = bytemuck::cast_slice_mut(&mut buf[..]);
            let mut target = BufferMutRef::new(px, w.get() as usize, h.get() as usize);
            gfx.renderer.render(&mut target, &prims, &out.textures_delta, out.pixels_per_point);
        }
        let _ = buf.present();
        if let Some(f) = std::env::var_os("COPPER_CAPTURE").filter(|_| socle::testmode::enabled() && ui.ready()) {
            self.frames += 1;
            if self.frames > 3 {
                capture(&gfx.window, std::path::Path::new(&f));
                ui.quit = true;
            } else {
                gfx.window.request_redraw();
            }
        }
        if ui.quit || self.releve.load(std::sync::atomic::Ordering::Relaxed) {
            el.exit();
        }
    }
}

impl ApplicationHandler<Instant> for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let test = socle::testmode::enabled();
        let (taille, min) = match &self.vue {
            Some(v) => (LogicalSize::new(480.0, v.hauteur), LogicalSize::new(400.0, 160.0)),
            None => (LogicalSize::new(760.0, 662.0), LogicalSize::new(620.0, 420.0)),
        };
        let mut attrs = Window::default_attributes()
            .with_title(apps::SUITE)
            .with_inner_size(taille)
            .with_min_inner_size(min)
            .with_window_icon(window_icon());
        if test {
            attrs = attrs.with_visible(false).with_active(false);
        }
        let Ok(window) = el.create_window(attrs) else {
            el.exit();
            return;
        };
        let window = Rc::new(window);
        if test {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = window.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    socle::testmode::hide(w.hwnd.get());
                }
            }
        }
        let (Ok(context), egui) = (
            softbuffer::Context::new(window.clone()),
            egui_winit::State::new(self.ctx.clone(), egui::ViewportId::ROOT, &*window, Some(window.scale_factor() as f32), None, Some(8192)),
        ) else {
            el.exit();
            return;
        };
        let Ok(surface) = softbuffer::Surface::new(&context, window.clone()) else {
            el.exit();
            return;
        };
        if let Some((sh, pl)) = self.start.take() {
            if self.vue.is_none() {
                let (sh, pl, ctx, releve) = (sh.clone(), pl.clone(), self.ctx.clone(), self.releve.clone());
                std::thread::spawn(move || {
                    if !std::env::args().any(|a| a == maj::APRES_MAJ) && maj::soi(&pl) {
                        releve.store(true, std::sync::atomic::Ordering::Relaxed);
                        ctx.request_repaint();
                    } else {
                        app::check_all(&sh, &pl, &ctx);
                    }
                });
            }
            let mut ui = app::Ui_::new(&self.ctx, sh, pl);
            if let Some(v) = &self.vue {
                ui.maj = Some(v.suivi.clone());
                ui.progress = v.progress.clone();
            }
            self.ui = Some(ui);
        }
        window.request_redraw();
        self.gfx = Some(Gfx { window, egui, _context: context, surface, renderer: EguiSoftwareRender::new(ColorFieldOrder::Bgra) });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(gfx) = self.gfx.as_mut() else { return };
        let resp = gfx.egui.on_window_event(&gfx.window, &event);
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.paint(el),
            _ if resp.repaint => gfx.window.request_redraw(),
            _ => {}
        }
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, t: Instant) {
        if t <= Instant::now() {
            if let Some(g) = &self.gfx {
                g.window.request_redraw();
            }
        } else {
            self.next = Some(self.next.map_or(t, |n| n.min(t)));
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        match self.next {
            Some(t) if t <= Instant::now() => {
                self.next = None;
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
                el.set_control_flow(ControlFlow::Wait);
            }
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

fn capture(window: &Window, f: &std::path::Path) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = window.window_handle() else { return };
    let RawWindowHandle::Win32(w) = h.as_raw() else { return };
    if let Some((w, h, px)) = socle::testmode::capture(w.hwnd.get()) {
        let _ = image::save_buffer(f, &px, w, h, image::ColorType::Rgba8);
    }
}

fn window_icon() -> Option<winit::window::Icon> {
    let img = image::load_from_memory(include_bytes!("../assets/icon64.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    winit::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

const ANGLAIS: &str = include_str!("../lang/en.txt");

/// La sortie peut être fermée (lancé d'un raccourci) : pas une erreur.
fn sortir(s: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{s}");
}

/// Le travail tourne sur son fil et va au bout même si la fenêtre est fermée. Si Copper s'est
/// remplacé, le nouveau prend la suite et son code de retour est rendu.
fn tout_mettre_a_jour(pl: Arc<install::Places>, args: &[String]) -> i32 {
    let has = |a: &str| args.iter().any(|x| x == a);
    let sh = Arc::new(Mutex::new(maj::suivi(&pl)));
    let progress = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let ctx = (!has("--quiet")).then(egui::Context::default);
    let releve = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let travail = {
        let (pl, sh, progress, ctx, releve, apres) = (pl.clone(), sh.clone(), progress.clone(), ctx.clone(), releve.clone(), has(maj::APRES_MAJ));
        std::thread::spawn(move || {
            let r = maj::tout(&pl, &sh, &progress, apres, &|| {
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            });
            releve.store(r, std::sync::atomic::Ordering::Relaxed);
            if let Some(c) = &ctx {
                c.request_repaint();
            }
        })
    };
    if let Some(ctx) = ctx {
        let lignes = sh.lock().map(|s| s.lignes.len()).unwrap_or(1);
        let vue = Vue { suivi: sh.clone(), progress, hauteur: 96.0 + 44.0 * lignes as f32 };
        fenetre(ctx, app::new_shared(&pl), pl.clone(), Some(vue), releve.clone());
    }
    let _ = travail.join();
    if releve.load(std::sync::atomic::Ordering::Relaxed) {
        let st = std::process::Command::new(pl.setup()).args(&args[1..]).arg(maj::APRES_MAJ).status();
        return st.ok().and_then(|s| s.code()).unwrap_or(maj::ECHEC);
    }
    let Ok(s) = sh.lock() else { return maj::ECHEC };
    if has("--json") {
        sortir(&maj::bilan(&s).to_string());
    }
    s.code.unwrap_or(maj::ECHEC)
}

/// Fenêtre de `--update-all`.
struct Vue {
    suivi: Arc<Mutex<maj::Suivi>>,
    progress: Arc<std::sync::atomic::AtomicU32>,
    hauteur: f32,
}

/// Sans fenêtre : écrit ce qui se passe sur la sortie (redirigée par les tests).
fn headless(pl: Arc<install::Places>, uninstall: bool) {
    use std::io::Write;
    let mut out = std::io::stdout();
    if uninstall {
        let left = install::uninstall(&pl);
        let _ = writeln!(out, "uninstall: {}", if left.is_empty() { "ok".to_string() } else { format!("still open: {}", left.join(", ")) });
        return;
    }
    let sh = Arc::new(Mutex::new(app::new_shared(&pl)));
    if let Ok(mut s) = sh.lock() {
        s.rows.iter_mut().for_each(|r| r.checked = true);
    }
    let cache = distant::Cache::ouvrir(&pl);
    std::thread::scope(|s| {
        for (i, a) in apps::APPS.iter().enumerate() {
            let (sh, pl, cache) = (&sh, &pl, &cache);
            s.spawn(move || {
                let st = app::status(pl, cache, a);
                if let Ok(mut g) = sh.lock() {
                    g.rows[i].status = st;
                }
            });
        }
    });
    cache.enregistrer();
    let _ = app::run_install(sh.clone(), pl, Arc::new(Default::default()), None).join();
    if let Ok(s) = sh.lock() {
        for (a, r) in apps::APPS.iter().zip(&s.rows) {
            let st = match &r.status {
                app::Status::UpToDate(x) => format!("ok {}", x.tag),
                app::Status::Error(e) => format!("error: {e}"),
                _ => "not installed".into(),
            };
            let _ = writeln!(out, "{}: {st}", a.name);
        }
        if let app::Phase::Done(e) = &s.phase {
            for e in e {
                let _ = writeln!(out, "error: {e}");
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    socle::i18n::init(&[("en", ANGLAIS)], "fr");
    if socle::testmode::enabled() {
        socle::testmode::low_priority();
    }
    let langue = args.iter().position(|a| a == "--lang").and_then(|i| args.get(i + 1).cloned()).or_else(|| std::env::var("COPPER_LANG").ok());
    if let Some(l) = langue.filter(|l| l == "fr" || l == "en") {
        socle::i18n::set(&l);
    }
    if has("--version") {
        sortir(&format!("{} {}", apps::SUITE, env!("CARGO_PKG_VERSION")));
        return;
    }
    let pl = Arc::new(install::places());
    if has("--check") {
        let (v, code, limite) = maj::etat(&pl, has("--refresh"));
        if has("--json") {
            sortir(&v.to_string());
        } else {
            for l in v["apps"].as_array().into_iter().flatten() {
                sortir(&format!("{} {} -> {}", l["name"].as_str().unwrap_or(""), l["installed"].as_str().unwrap_or("?"), l["available"].as_str().unwrap_or("?")));
            }
            if let Some(e) = limite {
                sortir(&e.to_string());
            }
        }
        std::process::exit(code);
    }
    if has("--update-all") {
        std::process::exit(tout_mettre_a_jour(pl, &args));
    }
    let uninstall = has("--uninstall");
    if uninstall && install::relaunch_from_temp(&pl) {
        return;
    }
    if has("--auto") || (uninstall && has("--quiet")) {
        headless(pl, uninstall);
        return;
    }
    let mut shared = app::new_shared(&pl);
    if uninstall {
        shared.phase = app::Phase::ConfirmUninstall;
    }
    let releve = Arc::new(std::sync::atomic::AtomicBool::new(false));
    fenetre(egui::Context::default(), shared, pl.clone(), None, releve.clone());
    if releve.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = std::process::Command::new(pl.setup()).args(&args[1..]).arg(maj::APRES_MAJ).spawn();
    }
}

fn fenetre(ctx: egui::Context, shared: app::Shared, pl: Arc<install::Places>, vue: Option<Vue>, releve: Arc<std::sync::atomic::AtomicBool>) {
    let Ok(event_loop) = EventLoop::<Instant>::with_user_event().build() else { return };
    let proxy = event_loop.create_proxy();
    ctx.set_request_repaint_callback(move |info| {
        let _ = proxy.send_event(Instant::now() + info.delay);
    });
    let mut runner = Runner { ctx, gfx: None, ui: None, start: Some((Arc::new(Mutex::new(shared)), pl)), frames: 0, next: None, vue, releve };
    // l'état a pu changer avant que la fenêtre n'écoute
    runner.ctx.request_repaint();
    let _ = event_loop.run_app(&mut runner);
}

#[cfg(test)]
mod tests {
    #[test]
    fn anglais_complet() {
        socle::i18n::check(super::ANGLAIS).unwrap();
        let manque = socle::i18n::missing(std::path::Path::new("src"), super::ANGLAIS);
        assert!(manque.is_empty(), "textes sans anglais : {manque:#?}");
        let desc: Vec<&str> = crate::apps::APPS.iter().map(|a| a.desc).filter(|d| !super::ANGLAIS.lines().any(|l| l.starts_with(&format!("{d} = ")))).collect();
        assert!(desc.is_empty(), "descriptions sans anglais : {desc:#?}");
    }
}
