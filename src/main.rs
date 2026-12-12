#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Copper : installe et met à jour les applis Desarrh, par utilisateur, sans droits admin.
//!
//! - sans argument : fenêtre (une case par appli, Installer) ; relancé = mise à jour ;
//! - `--uninstall` : désinstallation (inscrite dans « Applications installées »), `--quiet` sans fenêtre ;
//! - `--auto` : installe ou met à jour toutes les applis, sans fenêtre ;
//! - tests : `COPPER_SANDBOX=<dossier>` (fichiers et registre à part), `COPPER_CAPTURE=<png>` avec
//!   `SOCLE_TEST=1` (fenêtre invisible capturée puis fermée).

mod app;
mod apps;
mod install;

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
    frames: u32,
    next: Option<Instant>,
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
        if ui.quit {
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
        let mut attrs = Window::default_attributes()
            .with_title(apps::SUITE)
            .with_inner_size(LogicalSize::new(760.0, 716.0))
            .with_min_inner_size(LogicalSize::new(620.0, 420.0))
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
            app::check_all(&sh, &pl, &self.ctx);
            self.ui = Some(app::Ui_::new(&self.ctx, sh, pl));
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
    std::thread::scope(|s| {
        for (i, a) in apps::APPS.iter().enumerate() {
            let (sh, pl) = (&sh, &pl);
            s.spawn(move || {
                let st = app::status(pl, a);
                if let Ok(mut g) = sh.lock() {
                    g.rows[i].status = st;
                }
            });
        }
    });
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
    if let Ok(l) = std::env::var("COPPER_LANG") {
        socle::i18n::set(&l);
    }
    let pl = Arc::new(install::places());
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
    let Ok(event_loop) = EventLoop::<Instant>::with_user_event().build() else { return };
    let ctx = egui::Context::default();
    let proxy = event_loop.create_proxy();
    ctx.set_request_repaint_callback(move |info| {
        let _ = proxy.send_event(Instant::now() + info.delay);
    });
    let mut runner = Runner { ctx, gfx: None, ui: None, start: Some((Arc::new(Mutex::new(shared)), pl)), frames: 0, next: None };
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
