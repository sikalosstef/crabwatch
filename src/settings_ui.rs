//! `crabwatch settings` â€” translucent settings window (separate process, so the
//! overlay itself never loads a GPU/UI stack). Every change is written to
//! config.json and the running overlay applies it within a second.

use crate::config::{Config, Corner, Layout};
use crate::install;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::time::Instant;

const TITLE: &str = "Crabwatch settings";
const ORANGE: Color32 = Color32::from_rgb(0xD9, 0x77, 0x57);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Position,
    Look,
    Behaviour,
    Claude,
}

struct SettingsApp {
    cfg: Config,
    saved: Config,
    last_save: Instant,
    tab: Tab,
    monitors: Vec<String>,
    backdrop_done: bool,
    hooks: bool,
    message: String,
}

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([440.0, 560.0])
            .with_min_inner_size([380.0, 420.0])
            .with_transparent(true)
            .with_icon(crab_icon()),
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = Color32::TRANSPARENT;
            visuals.window_fill = Color32::from_rgba_unmultiplied(24, 26, 32, 230);
            visuals.selection.bg_fill = ORANGE;
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ORANGE);
            visuals.slider_trailing_fill = true;
            cc.egui_ctx.set_visuals(visuals);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.item_spacing = Vec2::new(8.0, 8.0);
                s.spacing.slider_width = 200.0;
            });
            let cfg = Config::load();
            Ok(Box::new(SettingsApp {
                saved: cfg.clone(),
                cfg,
                last_save: Instant::now(),
                tab: Tab::Position,
                monitors: crate::platform::monitor_labels(),
                backdrop_done: false,
                hooks: install::hooks_installed(),
                message: String::new(),
            }))
        }),
    );
}

fn crab_icon() -> egui::IconData {
    let cv = crate::render::app_icon(64);
    let rgba = cv
        .px
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
        .collect();
    egui::IconData { rgba, width: 64, height: 64 }
}

#[cfg(not(windows))]
fn apply_backdrop() -> bool {
    true
}

/// Windows 11 acrylic backdrop + dark title bar behind the transparent egui surface.
#[cfg(windows)]
fn apply_backdrop() -> bool {
    use windows_sys::Win32::Graphics::Dwm::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), crate::win::wide(TITLE).as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const _ as _, 4);
        let backdrop: i32 = 3; // DWMSBT_TRANSIENTWINDOW (acrylic)
        DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE as u32, &backdrop as *const _ as _, 4);
        true
    }
}

impl eframe::App for SettingsApp {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.backdrop_done {
            self.backdrop_done = apply_backdrop();
        }
        let frame = egui::Frame::default()
            .fill(Color32::from_rgba_unmultiplied(16, 18, 24, 150))
            .inner_margin(16.0);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("CRABWATCH").strong().size(20.0).color(ORANGE));
                tip(ui, "Claude Code status overlay");
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (t, name) in [
                    (Tab::Position, "Position"),
                    (Tab::Look, "Look"),
                    (Tab::Behaviour, "Behaviour"),
                    (Tab::Claude, "Agents"),
                ] {
                    let sel = self.tab == t;
                    let text = RichText::new(name).size(15.0);
                    let text = if sel { text.color(Color32::WHITE).strong() } else { text };
                    if ui.add(egui::Button::new(text).selected(sel).corner_radius(6.0)).clicked() {
                        self.tab = t;
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::Position => self.position_tab(ui),
                Tab::Look => self.look_tab(ui),
                Tab::Behaviour => self.behaviour_tab(ui),
                Tab::Claude => self.claude_tab(ui),
            });
        });

        // Save (throttled) whenever something changed.
        self.cfg = self.cfg.clone().clamp();
        if self.cfg != self.saved && self.last_save.elapsed().as_millis() > 120 {
            self.cfg.save();
            self.saved = self.cfg.clone();
            self.last_save = Instant::now();
        }
        if self.cfg != self.saved {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.cfg != self.saved {
            self.cfg.save();
        }
    }
}

fn tip(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).italics().color(Color32::from_gray(175)));
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong().size(15.0).color(Color32::from_rgb(0xF2, 0xB8, 0x80)));
}

impl SettingsApp {
    fn position_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Screen");
        if ui.small_button("Refresh screens").clicked() {
            self.monitors = crate::platform::monitor_labels();
        }
        let current = self.monitors.get(self.cfg.monitor).cloned().unwrap_or_else(|| "Primary".into());
        egui::ComboBox::from_id_salt("monitor").width(260.0).selected_text(current).show_ui(ui, |ui| {
            for (i, m) in self.monitors.iter().enumerate() {
                ui.selectable_value(&mut self.cfg.monitor, i, m.as_str());
            }
        });

        section(ui, "Corner  (click a corner)");
        self.corner_picker(ui);
        ui.checkbox(&mut self.cfg.avoid_taskbar, "Stay above the taskbar");

        section(ui, "Offset from corner");
        ui.add(egui::Slider::new(&mut self.cfg.margin_x, 0..=600).text("horizontal px"));
        ui.add(egui::Slider::new(&mut self.cfg.margin_y, 0..=600).text("vertical px"));
        tip(ui, "Tip: turn off click-through and drag the crabs; they snap to the nearest corner.");

        section(ui, "Layout");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.cfg.layout, Layout::Horizontal, "Row");
            ui.radio_value(&mut self.cfg.layout, Layout::Vertical, "Column");
        });
    }

    fn corner_picker(&mut self, ui: &mut egui::Ui) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(220.0, 130.0), Sense::click());
        let p = ui.painter();
        let screen = rect.shrink(4.0);
        p.rect_filled(screen, CornerRadius::same(6), Color32::from_rgba_unmultiplied(40, 46, 58, 220));
        p.rect_stroke(screen, CornerRadius::same(6), Stroke::new(2.0, Color32::from_gray(140)), egui::StrokeKind::Inside);
        if self.cfg.avoid_taskbar {
            let tb = Rect::from_min_max(Pos2::new(screen.left(), screen.bottom() - 12.0), screen.max);
            p.rect_filled(tb, CornerRadius::same(4), Color32::from_rgba_unmultiplied(80, 88, 104, 200));
        }
        for c in Corner::ALL {
            let x = if c.is_right() { screen.right() - 46.0 } else { screen.left() + 8.0 };
            let bottom_edge = if self.cfg.avoid_taskbar { screen.bottom() - 14.0 } else { screen.bottom() };
            let y = if c.is_bottom() { bottom_edge - 22.0 } else { screen.top() + 8.0 };
            let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(38.0, 16.0));
            let sel = self.cfg.corner == c;
            let hovered = resp.hover_pos().map(|h| r.expand(14.0).contains(h)).unwrap_or(false);
            let fill = if sel {
                ORANGE
            } else if hovered {
                Color32::from_rgba_unmultiplied(217, 119, 87, 110)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 25)
            };
            p.rect_filled(r, CornerRadius::same(3), fill);
            if sel {
                // tiny crabs
                for i in 0..3 {
                    let cx = r.left() + 6.0 + i as f32 * 11.0;
                    p.rect_filled(
                        Rect::from_min_size(Pos2::new(cx, r.top() + 5.0), Vec2::new(8.0, 6.0)),
                        CornerRadius::ZERO,
                        Color32::from_rgb(0xFF, 0xE0, 0xD0),
                    );
                }
            }
            if resp.clicked() && hovered {
                self.cfg.corner = c;
            }
        }
    }

    fn look_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Transparency");
        ui.add(egui::Slider::new(&mut self.cfg.opacity, 10..=100).suffix("%").text("overlay opacity"));
        ui.add(egui::Slider::new(&mut self.cfg.background, 0..=100).suffix("%").text("card background"));

        section(ui, "Size");
        ui.add(egui::Slider::new(&mut self.cfg.scale, 1.0..=6.0).step_by(0.5).suffix("x").text("crab size"));
        ui.add(egui::Slider::new(&mut self.cfg.text_size, 30..=100).suffix("%").text("text size"));
        tip(ui, "Text size is relative to one crab pixel; 100% is the old (big) text.");

        section(ui, "Animation");
        ui.checkbox(&mut self.cfg.animations, "Animate crabs (off = static, lowest CPU)");
        ui.add_enabled(
            self.cfg.animations,
            egui::Slider::new(&mut self.cfg.fps, 2..=15).text("frames per second"),
        );

        section(ui, "Show");
        ui.checkbox(&mut self.cfg.show_labels, "Session name + status word");
        ui.checkbox(&mut self.cfg.show_detail, "What the tool is touching (file, command, search...)");
        ui.checkbox(&mut self.cfg.show_task, "What problem each agent is on (scrolls if long)");
        ui.checkbox(&mut self.cfg.show_timer, "Timer + task progress bar");
        ui.checkbox(&mut self.cfg.show_usage, "Claude usage limits (5-hour window)");
        ui.add_enabled(
            self.cfg.show_usage,
            egui::Slider::new(&mut self.cfg.weekly_over, 0..=100).suffix("%").text("also show the weekly limit above"),
        );
        ui.checkbox(&mut self.cfg.demo, "Demo: show every pose (preview the sprites)");
    }

    fn behaviour_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Mouse");
        ui.checkbox(&mut self.cfg.click_through, "Click-through (clicks go to the app underneath)");
        tip(ui, "When off: drag to move, double-click for settings, right-click for the menu.");

        section(ui, "Agents");
        ui.checkbox(&mut self.cfg.show_subagents, "Show subagents as coloured crabs");
        ui.add(egui::Slider::new(&mut self.cfg.max_crabs, 1..=30).text("max crabs on screen"));
        ui.add(egui::Slider::new(&mut self.cfg.hide_subagent_after_s, 0..=300).suffix(" s").text("hide finished subagents after"));
        ui.add(
            egui::Slider::new(&mut self.cfg.hide_idle_after_s, 0..=600)
                .suffix(" s")
                .text("hide crabs when nothing happens for (0 = never)"),
        );
        tip(ui, "Hidden crabs come back as soon as their session does something. Questions and limits always stay.");
        ui.add(egui::Slider::new(&mut self.cfg.hide_done_after_min, 0..=240).suffix(" min").text("forget finished sessions after (0 = never)"));
        ui.checkbox(&mut self.cfg.show_when_empty, "Show a sleeping crab when nothing is running");

        section(ui, "Windows");
        ui.checkbox(&mut self.cfg.start_with_windows, "Start with Windows");
        ui.checkbox(&mut self.cfg.auto_launch, "Start when a Claude / Codex / Gemini session starts");
        ui.checkbox(&mut self.cfg.hidden, "Hide overlay (tray icon stays)");
        if ui.button("Quit the overlay").clicked() {
            crate::platform::send_cmd("quit");
            self.message = "Overlay closed. It comes back with the next AI session.".into();
        }
        if ui.button("Reset everything to defaults").clicked() {
            self.cfg = Config { start_with_windows: self.cfg.start_with_windows, ..Config::default() };
        }
    }

    fn claude_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Agents");
        ui.label(
            "Each coding agent tells Crabwatch what it's doing through hooks in its own config \
             file. They only send a tiny local message and never block the agent.",
        );
        let green = Color32::from_rgb(0x6B, 0xE0, 0x7B);
        let orange = Color32::from_rgb(0xFF, 0xA0, 0x40);
        let grey = Color32::from_gray(150);
        egui::Grid::new("agents").num_columns(3).spacing([14.0, 6.0]).show(ui, |ui| {
            for a in install::statuses() {
                ui.label(RichText::new(a.name).strong());
                ui.label(RichText::new(a.mascot).color(Color32::from_gray(190)));
                let (txt, col) = match (a.present, a.installed) {
                    (_, true) => ("connected".to_string(), green),
                    (true, false) => ("found, not connected: press Install".to_string(), orange),
                    (false, false) => (format!("not on this PC (no {})", a.dir), grey),
                };
                ui.label(RichText::new(txt).color(col));
                ui.end_row();
            }
        });
        tip(
            ui,
            "ChatGPT's website and app can't be watched, only its coding agent, Codex CLI. \
             Installed Codex or Gemini CLI later? Press Install again to connect it.",
        );
        ui.horizontal(|ui| {
            if ui.button(if self.hooks { "Reinstall hooks" } else { "Install hooks" }).clicked() {
                self.message = install::install().unwrap_or_else(|e| format!("Failed: {e}"));
                self.hooks = install::hooks_installed();
            }
            if self.hooks && ui.button("Remove hooks").clicked() {
                self.message = install::uninstall().unwrap_or_else(|e| format!("Failed: {e}"));
                self.hooks = install::hooks_installed();
            }
        });
        tip(ui, "Hooks load when a session starts, so restart open sessions after installing.");

        section(ui, "Test");
        if ui.button("Send a fake session (60 s)").clicked() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("simulate").spawn();
                self.message = "Simulating: watch the overlay.".into();
            }
        }
        if !self.message.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(&self.message).monospace());
        }

        section(ui, "What the crabs mean");
        egui::Grid::new("legend").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            for (pose, what) in [
                ("Lightbulb", "thinking"),
                ("Paper + glasses", "reading / searching files"),
                ("Hard hat + wrench", "editing files"),
                ("Terminal", "running commands"),
                ("Spinning globe", "reading a web page"),
                ("Magnifying glass", "web search"),
                ("Browser window + pointer", "driving a browser"),
                ("Monitor + mouse", "computer use (clicking apps)"),
                ("Green spreadsheet", "Excel / sheets / CSV"),
                ("Spinning wireframe", "CAD / 3D (Fusion, Blender...)"),
                ("Branch graph", "git"),
                ("Gears", "building / installing"),
                ("Bubbling flask", "running tests"),
                ("Bar chart", "data, SQL, notebooks, markets"),
                ("Quill + page", "writing docs (md, docx, pdf...)"),
                ("Rainbow brush", "design / images"),
                ("Clipboard", "updating its task list"),
                ("Headphones", "delegating to subagents"),
                ("Lightning", "other tools (MCP)"),
                ("Yellow ? bubble", "asking you a question"),
                ("Orange ! bubble", "waiting for permission"),
                ("Purple spiral", "compacting context"),
                ("Check + confetti, then Zzz", "done"),
                ("Empty battery", "usage limit reached"),
                ("Fire", "error"),
            ] {
                ui.label(RichText::new(pose).strong());
                ui.label(what);
                ui.end_row();
            }
        });
    }
}
