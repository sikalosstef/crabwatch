//! macOS / Linux overlay: a transparent, borderless, always-on-top eframe window that
//! shows the same software-rendered canvas as the Windows overlay (render.rs), so every
//! creature, pose and panel looks identical on all three systems.
//!
//! Differences from Windows: there is no tray icon (open the settings with
//! `crabwatch settings`, or double-click the overlay when click-through is off), and the
//! hover panel needs click-through off, because a click-through window gets no mouse
//! position here. On Linux it runs through X11 / XWayland: pure Wayland doesn't let
//! apps place their windows or keep them on top.

use crate::config::{self, Config};
use crate::render;
use crate::state::{self, State};
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Vec2, ViewportCommand};
use std::net::UdpSocket;
use std::time::{Duration, Instant, SystemTime};

pub fn run() {
    // Single instance: the UDP port doubles as a lock.
    let sock = match UdpSocket::bind(("127.0.0.1", config::UDP_PORT)) {
        Ok(s) => s,
        Err(_) => {
            crate::platform::send_cmd("show");
            return;
        }
    };
    let _ = sock.set_nonblocking(true);

    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() {
        std::env::remove_var("WAYLAND_DISPLAY");
    }

    let mut cfg = Config::load();
    if cfg.user_quit {
        cfg.user_quit = false;
        cfg.save();
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Crabwatch")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_mouse_passthrough(cfg.click_through)
            .with_inner_size([64.0, 64.0]),
        ..Default::default()
    };
    let passthrough = cfg.click_through;
    let _ = eframe::run_native(
        "Crabwatch",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(Overlay {
                cfg_mtime: config::mtime(),
                cfg,
                state: State::load(),
                sock,
                start: Instant::now(),
                last_slow: Instant::now(),
                tex: None,
                size: Vec2::ZERO,
                pos: None,
                passthrough,
                hits: Vec::new(),
                autostart_applied: None,
            }))
        }),
    );
}

struct Overlay {
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    state: State,
    sock: UdpSocket,
    start: Instant,
    last_slow: Instant,
    tex: Option<TextureHandle>,
    size: Vec2,
    pos: Option<Pos2>,
    passthrough: bool,
    hits: Vec<(i32, i32, i32, i32, usize)>,
    autostart_applied: Option<bool>,
}

impl Overlay {
    fn receive(&mut self, ctx: &egui::Context, now: Instant) {
        let mut buf = [0u8; 65536];
        while let Ok((n, _)) = self.sock.recv_from(&mut buf) {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) else { continue };
            match v.get("cmd").and_then(|c| c.as_str()) {
                Some("quit") => {
                    self.cfg.user_quit = true;
                    self.cfg.save();
                    self.state.save();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                Some("show") => {
                    self.cfg.hidden = false;
                    self.cfg.save();
                    self.cfg_mtime = config::mtime();
                }
                _ => self.state.handle(&v, now),
            }
        }
    }

    fn housekeeping(&mut self, now: Instant) {
        if now.duration_since(self.last_slow) < Duration::from_secs(1) {
            return;
        }
        self.last_slow = now;
        let m = config::mtime();
        if m != self.cfg_mtime {
            self.cfg_mtime = m;
            self.cfg = Config::load();
        }
        if self.autostart_applied != Some(self.cfg.start_with_windows) {
            let installed = crate::install::installed_exe();
            if installed.exists() {
                crate::platform::set_autostart(self.cfg.start_with_windows, &installed);
            }
            self.autostart_applied = Some(self.cfg.start_with_windows);
        }
        if self.state.prune(&self.cfg, now) {
            self.state.dirty = true;
        }
        if self.state.dirty {
            self.state.dirty = false;
            self.state.save();
        }
    }

    /// Top-left of the window, in points, for the configured corner and margins.
    fn anchor(&self, ctx: &egui::Context, size: Vec2) -> Option<Pos2> {
        let screen = ctx.input(|i| i.viewport().monitor_size)?;
        let ppp = ctx.pixels_per_point();
        let (mx, my) = (self.cfg.margin_x as f32 / ppp, self.cfg.margin_y as f32 / ppp);
        // Keep clear of the macOS menu bar / Dock or a Linux panel.
        let (top, bottom) = if self.cfg.avoid_taskbar {
            if cfg!(target_os = "macos") {
                (28.0, 70.0)
            } else {
                (32.0, 32.0)
            }
        } else {
            (0.0, 0.0)
        };
        let c = self.cfg.corner;
        let x = if c.is_right() { screen.x - mx - size.x } else { mx };
        let y = if c.is_bottom() { screen.y - bottom - my - size.y } else { top + my };
        Some(Pos2::new(x.max(0.0), y.max(0.0)))
    }
}

impl eframe::App for Overlay {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        self.receive(ctx, now);
        self.housekeeping(now);

        if self.passthrough != self.cfg.click_through {
            self.passthrough = self.cfg.click_through;
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(self.passthrough));
        }

        let t = now.duration_since(self.start).as_secs_f32();
        let views = if self.cfg.demo { state::demo_views(t) } else { self.state.views(&self.cfg, now) };
        let visible = !self.cfg.hidden && (!views.is_empty() || self.cfg.show_when_empty);
        let ppp = ctx.pixels_per_point();

        let hover = if self.passthrough {
            None
        } else {
            ctx.input(|i| i.pointer.hover_pos()).and_then(|p| {
                let (x, y) = ((p.x * ppp) as i32, (p.y * ppp) as i32);
                self.hits.iter().find(|h| x >= h.0 && y >= h.1 && x < h.0 + h.2 && y < h.1 + h.3).map(|h| h.4)
            })
        };

        // Render (or a 1x1 transparent pixel when there's nothing to show).
        let (w, h, rgba) = if visible {
            let cv = render::scene(&self.cfg, &views, &self.state.usage, t, true, hover.filter(|i| *i < views.len()));
            self.hits = cv.hits.clone();
            let op = self.cfg.opacity as f32 / 100.0;
            let mut rgba = Vec::with_capacity(cv.px.len() * 4);
            for p in &cv.px {
                let a = (((p >> 24) & 255) as f32 * op) as u8;
                rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, a]);
            }
            (cv.w as usize, cv.h as usize, rgba)
        } else {
            self.hits.clear();
            (1, 1, vec![0u8; 4])
        };
        let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
        match &mut self.tex {
            Some(tex) => tex.set(img, TextureOptions::NEAREST),
            None => self.tex = Some(ctx.load_texture("crabwatch", img, TextureOptions::NEAREST)),
        }

        let size = Vec2::new(w as f32 / ppp, h as f32 / ppp);
        if size != self.size {
            self.size = size;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        if let Some(p) = self.anchor(ctx, size) {
            if self.pos != Some(p) {
                self.pos = Some(p);
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(p));
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::default()).show(ctx, |ui| {
            if let Some(tex) = &self.tex {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                ui.painter().image(tex.id(), Rect::from_min_size(Pos2::ZERO, size), uv, Color32::WHITE);
            }
        });

        if !self.passthrough && ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary)) {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("settings").spawn();
            }
        }

        let busy = self.cfg.demo || hover.is_some() || views.iter().any(|v| v.activity.is_working());
        let fps = if !self.cfg.animations { 1 } else if busy { self.cfg.fps } else { self.cfg.fps.min(4) };
        ctx.request_repaint_after(Duration::from_millis(1000 / fps.max(1) as u64));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.state.save();
    }
}
