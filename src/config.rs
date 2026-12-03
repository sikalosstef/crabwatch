//! Persistent settings shared by the overlay, the tray menu and the settings window.
//! Stored as JSON in %APPDATA%\crabwatch\config.json; the overlay polls the file's
//! modification time, so any writer (settings window, tray menu) applies live.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

pub const UDP_PORT: u16 = 47811;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
    pub fn label(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top left",
            Corner::TopRight => "Top right",
            Corner::BottomLeft => "Bottom left",
            Corner::BottomRight => "Bottom right",
        }
    }
    pub fn is_right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }
    pub fn is_bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Index into the monitor list (0 = primary).
    pub monitor: usize,
    pub corner: Corner,
    pub layout: Layout,
    /// Distance from the corner, in screen pixels.
    pub margin_x: i32,
    pub margin_y: i32,
    /// Keep clear of the taskbar (use the monitor's work area).
    pub avoid_taskbar: bool,
    /// Pixel-art scale in half steps, 1.0..=6.0 (e.g. 2.5).
    pub scale: f32,
    /// UI text size as % of a crab pixel, 30..=100.
    pub text_size: u32,
    /// Opacity of the whole overlay, 10..=100 %.
    pub opacity: u32,
    /// Opacity of the dark card behind each crab, 0..=100 %.
    pub background: u32,
    /// Mouse clicks pass through the overlay.
    pub click_through: bool,
    pub animations: bool,
    /// Animation frame rate, 2..=15.
    pub fps: u32,
    pub show_subagents: bool,
    pub show_labels: bool,
    pub show_timer: bool,
    /// Hide a finished session after this many minutes (0 = keep).
    pub hide_done_after_min: u32,
    /// Hide finished subagents after this many seconds.
    pub hide_subagent_after_s: u32,
    /// Hide a session's crabs once nothing has happened for this many seconds
    /// (idle / done); they come back on the next event. 0 = always show.
    pub hide_idle_after_s: u32,
    /// Show what problem each agent is working on (scrolls if long).
    pub show_task: bool,
    /// Show what the current tool touches (file, command, query) next to the status.
    pub show_detail: bool,
    /// Maximum crabs drawn at once.
    pub max_crabs: u32,
    /// Show a sleeping crab when nothing is running.
    pub show_when_empty: bool,
    pub start_with_windows: bool,
    pub demo: bool,
    pub hidden: bool,
    /// The first-run "install hooks?" question has been asked.
    pub asked_install: bool,
    /// Show the 5-hour usage meter (and the weekly one past `weekly_over`).
    pub show_usage: bool,
    /// Show the weekly limit once it is above this %, 0..=100.
    pub weekly_over: u32,
    /// The user's own status-line command, run by ours so theirs keeps working.
    pub chain_statusline: String,
    /// Hooks start the overlay when a session starts and it isn't running.
    pub auto_launch: bool,
    /// Set by tray -> Quit: don't relaunch on every prompt, only on the next session.
    pub user_quit: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            monitor: 0,
            corner: Corner::BottomRight,
            layout: Layout::Horizontal,
            margin_x: 16,
            margin_y: 16,
            avoid_taskbar: true,
            scale: 3.0,
            text_size: 60,
            opacity: 100,
            background: 55,
            click_through: true,
            animations: true,
            fps: 8,
            show_subagents: true,
            show_labels: true,
            show_timer: true,
            hide_done_after_min: 20,
            hide_subagent_after_s: 20,
            hide_idle_after_s: 20,
            show_task: true,
            show_detail: true,
            max_crabs: 10,
            show_when_empty: false,
            start_with_windows: false,
            demo: false,
            hidden: false,
            asked_install: false,
            show_usage: true,
            weekly_over: 75,
            chain_statusline: String::new(),
            auto_launch: true,
            user_quit: false,
        }
    }
}

impl Config {
    pub fn clamp(mut self) -> Self {
        self.scale = ((self.scale * 2.0).round() / 2.0).clamp(1.0, 6.0);
        if !self.scale.is_finite() {
            self.scale = 3.0;
        }
        self.text_size = self.text_size.clamp(30, 100);
        self.opacity = self.opacity.clamp(10, 100);
        self.background = self.background.min(100);
        self.fps = self.fps.clamp(2, 15);
        self.max_crabs = self.max_crabs.clamp(1, 40);
        self.hide_idle_after_s = self.hide_idle_after_s.min(3600);
        self.weekly_over = self.weekly_over.min(100);
        self.margin_x = self.margin_x.clamp(-2000, 4000);
        self.margin_y = self.margin_y.clamp(-2000, 4000);
        self
    }

    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
            .clamp()
    }

    pub fn save(&self) {
        let p = path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            // Write then rename so the overlay never reads a half-written file.
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }
}

/// Everything lives in %USERPROFILE%\.crabwatch (exe, settings, state). Not AppData:
/// programs started from Store-packaged apps (like the Claude desktop app) get their
/// AppData writes silently redirected into that app's private storage, so a copy
/// installed from inside it would be invisible to Windows and to other programs.
pub fn dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let d = home.join(".crabwatch");
    migrate_once(&d);
    d
}

/// Bring settings over from the old %APPDATA%\crabwatch location.
fn migrate_once(new: &std::path::Path) {
    if new.join("config.json").exists() {
        return;
    }
    let Some(old) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("crabwatch")) else { return };
    if !old.join("config.json").exists() {
        return;
    }
    let _ = std::fs::create_dir_all(new);
    for f in ["config.json", "sessions.json", "usage.json"] {
        let _ = std::fs::copy(old.join(f), new.join(f));
    }
}

pub fn path() -> PathBuf {
    dir().join("config.json")
}

pub fn mtime() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}
