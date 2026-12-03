//! The always-on-top overlay window + tray icon.
//!
//! One layered, topmost, no-activate popup window drawn with UpdateLayeredWindow
//! (per-pixel alpha, no GPU), plus a hidden window that owns the tray icon and timer.

use crate::config::{self, Config, Corner, Layout};
use crate::render;
use crate::state::{self, Activity, State};
use crate::win::{self, wide, Dib, Monitor};
use std::cell::RefCell;
use std::net::UdpSocket;
use std::process::Child;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::time::{Instant, SystemTime};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;

// menu command ids
const ID_MONITOR: usize = 1000;
const ID_CORNER: usize = 1100;
const ID_OPACITY: usize = 1200;
const ID_SCALE: usize = 1300;
const ID_BG: usize = 1400;
const ID_LAYOUT_H: usize = 1500;
const ID_LAYOUT_V: usize = 1501;
const ID_CLICK: usize = 1600;
const ID_ANIM: usize = 1601;
const ID_SUBS: usize = 1602;
const ID_LABELS: usize = 1603;
const ID_TIMER: usize = 1604;
const ID_DEMO: usize = 1605;
const ID_HIDE: usize = 1606;
const ID_AUTOSTART: usize = 1607;
const ID_TASKBAR: usize = 1608;
const ID_SETTINGS: usize = 1700;
const ID_RESET: usize = 1701;
const ID_QUIT: usize = 1702;

const ID_TEXT: usize = 1800;
const ID_TASK: usize = 1609;
const ID_DETAIL: usize = 1610;
const ID_QUIET: usize = 1900;
const ID_USAGE: usize = 1611;
const ID_AUTOLAUNCH: usize = 1612;
const QUIET: [u32; 6] = [0, 10, 20, 60, 300, 900];
const OPACITIES: [u32; 8] = [100, 90, 80, 70, 60, 50, 40, 30];
const SCALES: [f32; 10] = [1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 6.0];
const TEXT_SIZES: [u32; 5] = [40, 50, 60, 75, 100];
const BACKGROUNDS: [u32; 5] = [0, 25, 50, 75, 100];

struct Drag {
    cursor: POINT,
    win: POINT,
    moved: bool,
}

struct App {
    overlay: HWND,
    host: HWND,
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    state: State,
    sock: UdpSocket,
    start: Instant,
    dib: Option<Dib>,
    pos: POINT,
    size: SIZE,
    drag: Option<Drag>,
    drag_pos: Option<POINT>,
    icon: HICON,
    msg_taskbar_created: u32,
    monitors: Vec<Monitor>,
    last_slow: Instant,
    shown: bool,
    tip: String,
    timer_ms: u32,
    settings_child: Option<Child>,
    autostart_applied: Option<bool>,
    /// Card rectangles from the last frame (window-relative px) and the hovered creature.
    hits: Vec<(i32, i32, i32, i32, usize)>,
    hover: Option<usize>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

// ---------------------------------------------------------------- tray thread + watchdog
//
// Shell_NotifyIconW is a synchronous call into Explorer; if Explorer's tray is busy it can
// block for a long time, which froze the whole overlay once. So tray updates go through
// their own thread, and a watchdog restarts the overlay if the UI thread stops ticking.

struct TrayMsg(u32, NOTIFYICONDATAW);
// SAFETY: NOTIFYICONDATAW only carries window/icon handles, which are valid on any thread.
unsafe impl Send for TrayMsg {}

static TRAY_TX: std::sync::OnceLock<std::sync::mpsc::Sender<TrayMsg>> = std::sync::OnceLock::new();
static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
static STAGE: AtomicU8 = AtomicU8::new(0);
const STAGES: [&str; 8] = ["between ticks (timer not firing)", "udp", "config", "prune", "save", "tray-tip", "topmost", "render"];

fn clock_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn stage(s: u8) {
    STAGE.store(s, Ordering::Relaxed);
}

fn start_tray_thread() {
    let (tx, rx) = std::sync::mpsc::channel::<TrayMsg>();
    let _ = TRAY_TX.set(tx);
    std::thread::spawn(move || {
        for TrayMsg(op, nid) in rx {
            unsafe {
                Shell_NotifyIconW(op, &nid);
            }
        }
    });
}

fn start_watchdog() {
    LAST_TICK_MS.store(clock_ms(), Ordering::Relaxed);
    std::thread::spawn(|| {
        let mut strikes = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let idle = clock_ms().saturating_sub(LAST_TICK_MS.load(Ordering::Relaxed));
            // Two stale checks in a row, so waking from sleep doesn't trigger it.
            strikes = if idle > 30_000 { strikes + 1 } else { 0 };
            if strikes >= 2 {
                let st = STAGES.get(STAGE.load(Ordering::Relaxed) as usize).copied().unwrap_or("?");
                let line = format!(
                    "{} overlay stuck for {} s at stage '{}', restarting\n",
                    crate::state::now_unix(),
                    idle / 1000,
                    st
                );
                let p = config::dir().join("watchdog.log");
                let old = std::fs::read_to_string(&p).unwrap_or_default();
                let keep: String = old.lines().rev().take(50).collect::<Vec<_>>().into_iter().rev().map(|l| format!("{l}\n")).collect();
                let _ = std::fs::write(&p, keep + &line);
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--wait-port").spawn();
                }
                std::process::exit(3);
            }
        }
    });
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

/// First launch on a new machine: offer to install the Claude Code hooks (once).
fn first_run() {
    let mut cfg = Config::load();
    if cfg.asked_install || crate::install::hooks_installed() {
        return;
    }
    let ask = "Crabwatch shows what your Claude Code sessions are doing.\n\n\
               To do that it adds small hooks to ~/.claude/settings.json (a backup is made first) \
               and copies itself to %USERPROFILE%\\.crabwatch. It will also start with Windows.\n\n\
               Install now? You can do it later from the tray icon: Settings > Claude Code.";
    let yes = unsafe {
        MessageBoxW(null_mut(), wide(ask).as_ptr(), wide("Crabwatch setup").as_ptr(), MB_YESNO | MB_ICONQUESTION)
            == IDYES
    };
    cfg.asked_install = true;
    if yes {
        let msg = match crate::install::install() {
            Ok(_) => {
                cfg.start_with_windows = true;
                "Installed. Restart any open Claude Code sessions; crabs appear while they work.\n\n\
                 Right-click the crab in the tray for options."
                    .to_string()
            }
            Err(e) => format!("Install failed: {e}"),
        };
        unsafe {
            MessageBoxW(null_mut(), wide(&msg).as_ptr(), wide("Crabwatch").as_ptr(), MB_OK | MB_ICONINFORMATION);
        }
    }
    cfg.save();
}

pub fn run() {
    // Single instance: the UDP port doubles as a lock. A second launch just pokes the first.
    // After a watchdog restart (--wait-port) the old process may still hold it for a moment.
    let wait = std::env::args().any(|a| a == "--wait-port");
    let mut bound = UdpSocket::bind(("127.0.0.1", config::UDP_PORT));
    if wait {
        for _ in 0..60 {
            if bound.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
            bound = UdpSocket::bind(("127.0.0.1", config::UDP_PORT));
        }
    }
    let sock = match bound {
        Ok(s) => s,
        Err(_) => {
            if let Ok(s) = UdpSocket::bind("127.0.0.1:0") {
                let _ = s.send_to(br#"{"cmd":"show"}"#, ("127.0.0.1", config::UDP_PORT));
            }
            return;
        }
    };
    let _ = sock.set_nonblocking(true);
    first_run();
    let mut c = Config::load();
    if c.user_quit {
        c.user_quit = false;
        c.save();
    }

    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(null());
        let class = wide("CrabwatchOverlay");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);

        let title = wide("Crabwatch");
        let overlay = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );

        let cfg = Config::load();
        let icon = make_icon();
        let app = App {
            overlay,
            host,
            cfg: cfg.clone(),
            cfg_mtime: config::mtime(),
            state: State::load(),
            sock,
            start: Instant::now(),
            dib: None,
            pos: POINT { x: 0, y: 0 },
            size: SIZE { cx: 0, cy: 0 },
            drag: None,
            drag_pos: None,
            icon,
            msg_taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            monitors: win::monitors(),
            last_slow: Instant::now(),
            shown: false,
            tip: String::new(),
            timer_ms: 0,
            settings_child: None,
            autostart_applied: None,
            hits: Vec::new(),
            hover: None,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        start_tray_thread();
        win::dark_menus(host);
        with_app(|app| {
            app.tray(NIM_ADD);
            app.apply_config();
            app.tick();
        });
        start_watchdog();

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with_app(|app| {
            app.state.save();
            // remove the icon directly (the tray thread may not get to run before exit)
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = app.host;
            nid.uID = 1;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        });
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = match msg {
        WM_TIMER => with_app(|a| a.tick()).map(|_| 0),
        WM_TRAY => {
            let ev = (lp & 0xFFFF) as u32;
            match ev {
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    show_menu();
                    Some(0)
                }
                WM_LBUTTONUP => with_app(|a| a.open_settings()).map(|_| 0),
                _ => Some(0),
            }
        }
        WM_LBUTTONDOWN => with_app(|a| {
            let mut c = POINT { x: 0, y: 0 };
            GetCursorPos(&mut c);
            a.drag = Some(Drag { cursor: c, win: a.pos, moved: false });
            SetCapture(a.overlay);
        })
        .map(|_| 0),
        WM_MOUSEMOVE => with_app(|a| {
            if let Some(d) = &mut a.drag {
                let mut c = POINT { x: 0, y: 0 };
                GetCursorPos(&mut c);
                let (dx, dy) = (c.x - d.cursor.x, c.y - d.cursor.y);
                if dx.abs() + dy.abs() > 3 {
                    d.moved = true;
                }
                if d.moved {
                    a.drag_pos = Some(POINT { x: d.win.x + dx, y: d.win.y + dy });
                    a.present(true);
                }
            }
        })
        .map(|_| 0),
        WM_LBUTTONUP => with_app(|a| {
            ReleaseCapture();
            if let Some(d) = a.drag.take() {
                if d.moved {
                    a.snap_to_corner();
                }
            }
        })
        .map(|_| 0),
        WM_LBUTTONDBLCLK => with_app(|a| a.open_settings()).map(|_| 0),
        WM_RBUTTONUP => {
            show_menu();
            Some(0)
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => with_app(|a| a.monitors = win::monitors()).map(|_| 0),
        WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as LRESULT),
        WM_DESTROY => None,
        _ => {
            let tb = with_app(|a| a.msg_taskbar_created).unwrap_or(0);
            if tb != 0 && msg == tb {
                with_app(|a| a.tray(NIM_ADD));
                Some(0)
            } else {
                None
            }
        }
    };
    match handled {
        Some(r) => r,
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl App {
    fn tick(&mut self) {
        let now = Instant::now();
        LAST_TICK_MS.store(clock_ms(), Ordering::Relaxed);
        stage(1);
        // 1. drain hook events
        let mut buf = [0u8; 65536];
        while let Ok((n, _)) = self.sock.recv_from(&mut buf) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) {
                if v.get("cmd").and_then(|c| c.as_str()) == Some("quit") {
                    self.cfg.user_quit = true;
                    self.cfg.save();
                    unsafe { PostQuitMessage(0) };
                    continue;
                }
                if v.get("cmd").and_then(|c| c.as_str()) == Some("show") {
                    self.cfg.hidden = false;
                    self.cfg.save();
                    self.cfg_mtime = config::mtime();
                    continue;
                }
                self.state.handle(&v, now);
            }
        }
        // 2. slow housekeeping (once a second)
        if now.duration_since(self.last_slow).as_millis() >= 1000 {
            self.last_slow = now;
            stage(2);
            let m = config::mtime();
            if m != self.cfg_mtime {
                self.cfg_mtime = m;
                self.cfg = Config::load();
                self.apply_config();
            }
            stage(3);
            if self.state.prune(&self.cfg, now) {
                self.state.dirty = true;
            }
            stage(4);
            if self.state.dirty {
                self.state.dirty = false;
                self.state.save();
            }
            stage(5);
            self.update_tip();
            if self.monitors.is_empty() {
                self.monitors = win::monitors();
            }
            stage(6);
            unsafe {
                // Re-assert z-order so fullscreen/borderless apps don't bury us.
                SetWindowPos(
                    self.overlay,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
            if let Some(c) = &mut self.settings_child {
                if !matches!(c.try_wait(), Ok(None)) {
                    self.settings_child = None;
                }
            }
        }
        stage(7);
        self.update_hover();
        self.present(false);
        stage(0);
        // Slow the frame rate when nothing is moving much.
        let busy = self.cfg.demo
            || self.state.sessions.iter().any(|s| {
                s.main.activity != Activity::Idle && s.main.activity != Activity::Done
                    || s.subs.iter().any(|a| a.activity.is_working())
                    || (s.main.activity == Activity::Done && now.duration_since(s.main.since).as_secs() < 8)
            });
        let busy = busy || self.hover.is_some();
        let fps = if !self.cfg.animations { 1 } else if busy { self.cfg.fps } else { self.cfg.fps.min(4) };
        self.set_timer(1000 / fps.max(1));
    }

    /// Which creature the mouse is over. Polled from the cursor position, so it works
    /// even when the overlay is click-through and receives no mouse messages.
    fn update_hover(&mut self) {
        if !self.shown || self.drag.is_some() {
            self.hover = None;
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
        }
        let (rx, ry) = (pt.x - self.pos.x, pt.y - self.pos.y);
        self.hover = self
            .hits
            .iter()
            .find(|h| rx >= h.0 && ry >= h.1 && rx < h.0 + h.2 && ry < h.1 + h.3)
            .map(|h| h.4);
    }

    fn set_timer(&mut self, ms: u32) {
        if ms != self.timer_ms {
            self.timer_ms = ms;
            unsafe {
                SetTimer(self.host, TIMER_ID, ms, None);
            }
        }
    }

    fn present(&mut self, force_pos: bool) {
        let _ = force_pos;
        let now = Instant::now();
        let t = now.duration_since(self.start).as_secs_f32();
        let views = if self.cfg.demo { state::demo_views(t) } else { self.state.views(&self.cfg, now) };
        let visible = !self.cfg.hidden && (!views.is_empty() || self.cfg.show_when_empty);
        unsafe {
            if !visible {
                if self.shown {
                    ShowWindow(self.overlay, SW_HIDE);
                    self.shown = false;
                }
                return;
            }
        }
        let hover = self.hover.filter(|i| *i < views.len());
        let cv = render::scene(&self.cfg, &views, &self.state.usage, t, true, hover);
        self.hits = cv.hits.clone();
        let (w, h) = (cv.w, cv.h);
        if self.dib.as_ref().map(|d| (d.w, d.h)) != Some((w, h)) {
            self.dib = Dib::new(w, h);
        }
        let pos = self.drag_pos.unwrap_or_else(|| self.anchor(w, h));
        let Some(dib) = self.dib.as_mut() else { return };
        cv.to_premul(dib.pixels());

        self.pos = pos;
        self.size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (self.cfg.opacity * 255 / 100) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let screen = GetDC(null_mut());
            let src = POINT { x: 0, y: 0 };
            UpdateLayeredWindow(self.overlay, screen, &pos, &self.size, dib.dc, &src, 0, &blend, ULW_ALPHA);
            ReleaseDC(null_mut(), screen);
            if !self.shown {
                ShowWindow(self.overlay, SW_SHOWNOACTIVATE);
                SetWindowPos(self.overlay, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.shown = true;
            }
        }
    }

    fn monitor(&self) -> Option<&Monitor> {
        self.monitors.get(self.cfg.monitor).or_else(|| self.monitors.first())
    }

    fn anchor(&self, w: i32, h: i32) -> POINT {
        let Some(m) = self.monitor() else { return POINT { x: 0, y: 0 } };
        let r = if self.cfg.avoid_taskbar { m.work } else { m.rect };
        let c = self.cfg.corner;
        let x = if c.is_right() { r.right - self.cfg.margin_x - w } else { r.left + self.cfg.margin_x };
        let y = if c.is_bottom() { r.bottom - self.cfg.margin_y - h } else { r.top + self.cfg.margin_y };
        POINT { x, y }
    }

    /// After a drag: pick the monitor + nearest corner and store the offset from it.
    fn snap_to_corner(&mut self) {
        let Some(p) = self.drag_pos.take() else { return };
        self.monitors = win::monitors();
        let (w, h) = (self.size.cx, self.size.cy);
        let center = POINT { x: p.x + w / 2, y: p.y + h / 2 };
        let idx = self
            .monitors
            .iter()
            .position(|m| {
                center.x >= m.rect.left && center.x < m.rect.right && center.y >= m.rect.top && center.y < m.rect.bottom
            })
            .unwrap_or(0);
        let Some(m) = self.monitors.get(idx) else { return };
        let r = if self.cfg.avoid_taskbar { m.work } else { m.rect };
        let right = center.x > (r.left + r.right) / 2;
        let bottom = center.y > (r.top + r.bottom) / 2;
        self.cfg.monitor = idx;
        self.cfg.corner = match (right, bottom) {
            (false, false) => Corner::TopLeft,
            (true, false) => Corner::TopRight,
            (false, true) => Corner::BottomLeft,
            (true, true) => Corner::BottomRight,
        };
        self.cfg.margin_x = if right { r.right - (p.x + w) } else { p.x - r.left };
        self.cfg.margin_y = if bottom { r.bottom - (p.y + h) } else { p.y - r.top };
        self.save();
    }

    fn save(&mut self) {
        self.cfg = self.cfg.clone().clamp();
        self.cfg.save();
        self.cfg_mtime = config::mtime();
        self.apply_config();
    }

    fn apply_config(&mut self) {
        unsafe {
            let mut ex = GetWindowLongPtrW(self.overlay, GWL_EXSTYLE) as u32;
            if self.cfg.click_through {
                ex |= WS_EX_TRANSPARENT;
            } else {
                ex &= !WS_EX_TRANSPARENT;
            }
            SetWindowLongPtrW(self.overlay, GWL_EXSTYLE, ex as isize);
        }
        if self.autostart_applied != Some(self.cfg.start_with_windows) {
            let installed = crate::install::installed_exe();
            let exe = if installed.exists() { Ok(installed) } else { std::env::current_exe() };
            if let Ok(exe) = exe {
                win::set_autostart(self.cfg.start_with_windows, &exe);
            }
            self.autostart_applied = Some(self.cfg.start_with_windows);
        }
        self.monitors = win::monitors();
        self.timer_ms = 0;
        self.set_timer(1000 / self.cfg.fps.max(1));
    }

    fn tray(&mut self, op: u32) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.host;
            nid.uID = 1;
            nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY;
            nid.hIcon = self.icon;
            let tip = if self.tip.is_empty() { "Crabwatch".to_string() } else { self.tip.clone() };
            for (i, c) in tip.encode_utf16().take(127).enumerate() {
                nid.szTip[i] = c;
            }
            match TRAY_TX.get() {
                Some(tx) => {
                    let _ = tx.send(TrayMsg(op, nid));
                }
                None => {
                    Shell_NotifyIconW(op, &nid);
                }
            }
        }
    }

    fn update_tip(&mut self) {
        let mut working = 0;
        let mut waiting = 0;
        let mut done = 0;
        let mut limit = false;
        for s in &self.state.sessions {
            for a in std::iter::once(&s.main).chain(s.subs.iter()) {
                match a.activity {
                    Activity::Asking | Activity::Permission => waiting += 1,
                    Activity::Done => done += 1,
                    Activity::Limit => limit = true,
                    x if x.is_working() => working += 1,
                    _ => {}
                }
            }
        }
        let mut tip = format!("Crabwatch - {} working", working);
        if waiting > 0 {
            tip += &format!(", {} waiting for you", waiting);
        }
        if done > 0 {
            tip += &format!(", {} done", done);
        }
        if limit {
            tip += ", LIMIT REACHED";
        }
        if tip != self.tip {
            self.tip = tip;
            self.tray(NIM_MODIFY);
        }
    }

    fn open_settings(&mut self) {
        if self.settings_child.is_some() {
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            self.settings_child = std::process::Command::new(exe).arg("settings").spawn().ok();
        }
    }

    fn command(&mut self, id: usize) {
        let c = &mut self.cfg;
        match id {
            ID_MONITOR..=1099 => {
                c.monitor = id - ID_MONITOR;
                self.drag_pos = None;
            }
            ID_CORNER..=1103 => c.corner = Corner::ALL[id - ID_CORNER],
            ID_OPACITY..=1299 => c.opacity = OPACITIES[(id - ID_OPACITY).min(OPACITIES.len() - 1)],
            ID_SCALE..=1399 => c.scale = SCALES[(id - ID_SCALE).min(SCALES.len() - 1)],
            ID_TEXT..=1899 => c.text_size = TEXT_SIZES[(id - ID_TEXT).min(TEXT_SIZES.len() - 1)],
            ID_BG..=1499 => c.background = BACKGROUNDS[(id - ID_BG).min(BACKGROUNDS.len() - 1)],
            ID_LAYOUT_H => c.layout = Layout::Horizontal,
            ID_LAYOUT_V => c.layout = Layout::Vertical,
            ID_CLICK => c.click_through = !c.click_through,
            ID_ANIM => c.animations = !c.animations,
            ID_SUBS => c.show_subagents = !c.show_subagents,
            ID_LABELS => c.show_labels = !c.show_labels,
            ID_TIMER => c.show_timer = !c.show_timer,
            ID_TASK => c.show_task = !c.show_task,
            ID_DETAIL => c.show_detail = !c.show_detail,
            ID_QUIET..=1999 => c.hide_idle_after_s = QUIET[(id - ID_QUIET).min(QUIET.len() - 1)],
            ID_DEMO => c.demo = !c.demo,
            ID_HIDE => c.hidden = !c.hidden,
            ID_AUTOSTART => c.start_with_windows = !c.start_with_windows,
            ID_TASKBAR => c.avoid_taskbar = !c.avoid_taskbar,
            ID_RESET => {
                let keep = c.clone();
                *c = Config { start_with_windows: keep.start_with_windows, ..Config::default() };
            }
            ID_SETTINGS => {
                self.open_settings();
                return;
            }
            ID_QUIT => unsafe {
                // Stay closed until the next session starts (hooks relaunch it then).
                c.user_quit = true;
                c.save();
                PostQuitMessage(0);
                return;
            },
            ID_USAGE => c.show_usage = !c.show_usage,
            ID_AUTOLAUNCH => c.auto_launch = !c.auto_launch,
            _ => return,
        }
        self.save();
    }

    fn build_menu(&self) -> HMENU {
        unsafe {
            let m = CreatePopupMenu();
            let add = |menu: HMENU, id: usize, text: &str, checked: bool| {
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                AppendMenuW(menu, flags, id, wide(text).as_ptr());
            };
            let sub = |parent: HMENU, text: &str| -> HMENU {
                let s = CreatePopupMenu();
                AppendMenuW(parent, MF_POPUP, s as usize, wide(text).as_ptr());
                s
            };
            let sep = |menu: HMENU| {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            };
            let plain = |menu: HMENU, id: usize, text: &str| {
                AppendMenuW(menu, MF_STRING, id, wide(text).as_ptr());
            };
            let c = &self.cfg;

            // header: name, version and what's going on
            let status = self.tip.strip_prefix("Crabwatch - ").unwrap_or(&self.tip);
            let head = format!("Crabwatch {}   \u{00B7}   {}", env!("CARGO_PKG_VERSION"), status);
            AppendMenuW(m, MF_STRING | MF_GRAYED, 0, wide(&head).as_ptr());
            sep(m);
            plain(m, ID_HIDE, if c.hidden { "Show overlay" } else { "Hide overlay" });
            plain(m, ID_SETTINGS, "Settings\u{2026}");
            sep(m);

            // Position
            let pos = sub(m, "Position");
            let mon = sub(pos, "Screen");
            for (i, mo) in self.monitors.iter().enumerate() {
                add(mon, ID_MONITOR + i, &mo.label(i), c.monitor == i);
            }
            let cor = sub(pos, "Corner");
            for (i, k) in Corner::ALL.iter().enumerate() {
                add(cor, ID_CORNER + i, k.label(), c.corner == *k);
            }
            sep(pos);
            add(pos, ID_LAYOUT_H, "Side by side", c.layout == Layout::Horizontal);
            add(pos, ID_LAYOUT_V, "Stacked", c.layout == Layout::Vertical);
            sep(pos);
            add(pos, ID_TASKBAR, "Keep above the taskbar", c.avoid_taskbar);

            // Appearance
            let look = sub(m, "Appearance");
            let sc = sub(look, "Size");
            for (i, s) in SCALES.iter().enumerate() {
                add(sc, ID_SCALE + i, &format!("{s}\u{00D7}"), (c.scale - s).abs() < 0.01);
            }
            let ts = sub(look, "Text size");
            for (i, t) in TEXT_SIZES.iter().enumerate() {
                let label = match *t {
                    40 => "Tiny",
                    50 => "Small",
                    60 => "Medium",
                    75 => "Large",
                    _ => "Huge",
                };
                add(ts, ID_TEXT + i, label, c.text_size == *t);
            }
            let op = sub(look, "Opacity");
            for (i, o) in OPACITIES.iter().enumerate() {
                add(op, ID_OPACITY + i, &format!("{o}%"), c.opacity == *o);
            }
            let bg = sub(look, "Card background");
            for (i, b) in BACKGROUNDS.iter().enumerate() {
                let label = if *b == 0 { "None".to_string() } else { format!("{b}%") };
                add(bg, ID_BG + i, &label, c.background == *b);
            }
            sep(look);
            add(look, ID_ANIM, "Animations", c.animations);
            add(look, ID_DEMO, "Preview every pose", c.demo);

            // Show
            let show = sub(m, "Show");
            add(show, ID_LABELS, "Name && status", c.show_labels);
            add(show, ID_DETAIL, "File / command", c.show_detail);
            add(show, ID_TASK, "Current task", c.show_task);
            add(show, ID_TIMER, "Timer && progress", c.show_timer);
            add(show, ID_SUBS, "Subagents", c.show_subagents);
            add(show, ID_USAGE, "Usage limits", c.show_usage);

            // Behaviour
            let beh = sub(m, "Behaviour");
            let q = sub(beh, "Hide when idle");
            for (i, s) in QUIET.iter().enumerate() {
                let label = match *s {
                    0 => "Never".to_string(),
                    s if s < 60 => format!("After {s} s"),
                    s => format!("After {} min", s / 60),
                };
                add(q, ID_QUIET + i, &label, c.hide_idle_after_s == *s);
            }
            add(beh, ID_CLICK, "Click-through", c.click_through);
            sep(beh);
            add(beh, ID_AUTOSTART, "Start with Windows", c.start_with_windows);
            add(beh, ID_AUTOLAUNCH, "Start with AI sessions", c.auto_launch);
            sep(beh);
            plain(beh, ID_RESET, "Reset to defaults");

            sep(m);
            plain(m, ID_QUIT, "Quit");
            m
        }
    }
}

/// Show the tray/right-click menu. The App borrow is released while the menu's
/// modal loop runs (it dispatches WM_TIMER back into wndproc).
fn show_menu() {
    let Some((menu, host)) = with_app(|a| {
        a.monitors = win::monitors();
        (a.build_menu(), a.host)
    }) else {
        return;
    };
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(host);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, host, null());
        PostMessageW(host, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if cmd > 0 {
            with_app(|a| a.command(cmd as usize));
        }
    }
}

fn make_icon() -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let cv = render::icon(size);
        let Some(mut dib) = Dib::new(size, size) else { return null_mut() };
        cv.to_premul(dib.pixels());
        let mask_bytes = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, mask_bytes.as_ptr() as *const _);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: dib.bmp };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        icon
    }
}
