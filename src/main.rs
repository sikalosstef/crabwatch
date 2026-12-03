#![windows_subsystem = "windows"]
//! Crabwatch: pixel-art status overlay for Claude Code, Codex CLI and Gemini CLI
//! (Windows, macOS, Linux).
//!
//!   crabwatch              run the overlay (tray icon + always-on-top crabs)
//!   crabwatch settings     open the settings window
//!   crabwatch install      copy to ~/.crabwatch and add hooks for every agent found
//!   crabwatch uninstall    remove the hooks
//!   crabwatch hook         (called by Claude Code) forward one hook event
//!   crabwatch simulate     send a fake session to the overlay for testing
//!   crabwatch preview F    render every pose to a PNG

mod config;
mod hook;
mod install;
#[cfg(windows)]
mod overlay;
#[cfg(not(windows))]
#[path = "overlay_egui.rs"]
mod overlay;
mod platform;
mod render;
mod settings_ui;
mod state;
#[cfg(windows)]
mod win;

use serde_json::json;
use std::time::Duration;

/// GUI-subsystem exe on Windows: reattach to the terminal so install/preview can print.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hook") => hook::run(args.get(1).map(String::as_str).unwrap_or("")),
        Some("statusline") => hook::statusline(),
        Some("settings") => settings_ui::run(),
        Some("install") => {
            attach_console();
            match install::install() {
                Ok(m) => println!("{m}"),
                Err(e) => {
                    eprintln!("crabwatch install failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("uninstall") => {
            attach_console();
            match install::uninstall() {
                Ok(m) => println!("{m}"),
                Err(e) => {
                    eprintln!("crabwatch uninstall failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("simulate") => simulate(),
        Some("make-icon") => {
            // Developer tool: regenerate assets/crabwatch.ico (+ a PNG for the README).
            attach_console();
            let out = args.get(1).cloned().unwrap_or_else(|| "assets/crabwatch.ico".into());
            let sizes = [16, 24, 32, 48, 64, 128, 256];
            // 256 px as PNG, smaller sizes as classic 32-bit bitmaps (what every Windows
            // component can read).
            let images: Vec<(i32, Vec<u8>)> = sizes
                .iter()
                .map(|&s| {
                    let cv = render::app_icon(s);
                    (s, if s >= 256 { png_rgba(&cv) } else { ico_dib(&cv) })
                })
                .collect();
            let _ = std::fs::write(&out, ico(&images));
            let _ = std::fs::write(std::path::Path::new(&out).with_extension("png"), png_rgba(&render::app_icon(256)));
            println!("wrote {out}");
        }
        Some("preview") => {
            attach_console();
            let out = args.get(1).cloned().unwrap_or_else(|| "crabwatch-preview.png".into());
            let t: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.3);
            preview(&out, t);
            println!("wrote {out}");
        }
        _ => overlay::run(),
    }
}

/// Send one fake hook payload through the real hook pipeline (compact + UDP).
fn send(raw: serde_json::Value) {
    let c = hook::compact(&raw);
    if let Ok(sock) = std::net::UdpSocket::bind("127.0.0.1:0") {
        let _ = sock.send_to(&serde_json::to_vec(&c).unwrap(), ("127.0.0.1", config::UDP_PORT));
    }
}

fn simulate() {
    let ev = |sid: &str, cwd: &str, e: &str, extra: serde_json::Value| {
        let mut v = json!({ "hook_event_name": e, "session_id": sid, "cwd": cwd });
        if let (Some(o), Some(x)) = (v.as_object_mut(), extra.as_object()) {
            for (k, val) in x {
                o.insert(k.clone(), val.clone());
            }
        }
        send(v);
    };
    let pre = |sid: &str, cwd: &str, tool: &str, input: serde_json::Value, agent: Option<(&str, &str)>| {
        let mut x = json!({ "tool_name": tool, "tool_input": input });
        if let Some((id, t)) = agent {
            x["agent_id"] = json!(id);
            x["agent_type"] = json!(t);
        }
        ev(sid, cwd, "PreToolUse", x.clone());
        x
    };
    let wait = |s: f32| std::thread::sleep(Duration::from_secs_f32(s));
    let (a, acwd) = ("sim-a", "C:\\Users\\you\\Projects\\rocket-sim");
    let (b, bcwd) = ("sim-b", "C:\\Users\\you\\Projects\\weather-app");
    let (c, ccwd) = ("sim-c", "C:\\Users\\you\\Projects\\website");

    ev(a, acwd, "SessionStart", json!({"source": "startup"}));
    ev(b, bcwd, "SessionStart", json!({"source": "startup"}));
    wait(1.5);
    ev(a, acwd, "UserPromptSubmit", json!({"prompt": "fix the nozzle solver"}));
    ev(b, bcwd, "UserPromptSubmit", json!({"prompt": "add a 5-day forecast"}));
    wait(2.0);
    let plan = json!({"items": [
        {"content": "a", "status": "in_progress"}, {"content": "b", "status": "pending"},
        {"content": "c", "status": "pending"}, {"content": "d", "status": "pending"}, {"content": "e", "status": "pending"}]});
    pre(a, acwd, "mcp__ccd_turn__update_plan", plan.clone(), None);
    ev(a, acwd, "PostToolUse", json!({"tool_name": "mcp__ccd_turn__update_plan", "tool_input": plan}));
    pre(b, bcwd, "Bash", json!({"command": "cargo run"}), None);
    wait(2.5);
    pre(a, acwd, "Read", json!({"file_path": "x"}), None);
    wait(3.0);
    pre(a, acwd, "Agent", json!({"description": "survey injectors", "subagent_type": "Explore"}), None);
    ev(a, acwd, "SubagentStart", json!({"agent_id": "sub1", "agent_type": "Explore"}));
    ev(a, acwd, "SubagentStart", json!({"agent_id": "sub2", "agent_type": "general-purpose"}));
    wait(1.5);
    pre(a, acwd, "WebSearch", json!({"query": "pintle injector"}), Some(("sub1", "Explore")));
    pre(a, acwd, "Grep", json!({"pattern": "thrust"}), Some(("sub2", "general-purpose")));
    ev(c, ccwd, "SessionStart", json!({"source": "startup"}));
    ev(c, ccwd, "UserPromptSubmit", json!({"prompt": "redesign"}));
    wait(3.0);
    let adv = json!({"advance": true});
    pre(a, acwd, "mcp__ccd_turn__update_plan", adv.clone(), None);
    ev(a, acwd, "PostToolUse", json!({"tool_name": "mcp__ccd_turn__update_plan", "tool_input": adv}));
    pre(a, acwd, "Edit", json!({"file_path": "x"}), None);
    pre(c, ccwd, "AskUserQuestion", json!({}), None);
    ev(b, bcwd, "StopFailure", json!({"error": "rate_limit", "last_assistant_message": "API Error: Rate limit reached"}));
    wait(3.0);
    pre(a, acwd, "Bash", json!({"command": "pytest"}), Some(("sub2", "general-purpose")));
    ev(a, acwd, "SubagentStop", json!({"agent_id": "sub1", "agent_type": "Explore"}));
    ev(a, acwd, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf build"}}));
    wait(4.0);
    ev(a, acwd, "PostToolUse", json!({"tool_name": "Bash"}));
    ev(c, ccwd, "PostToolUse", json!({"tool_name": "AskUserQuestion"}));
    pre(c, ccwd, "mcp__Claude_Browser__navigate", json!({}), None);
    for _ in 0..3 {
        pre(a, acwd, "mcp__ccd_turn__update_plan", adv.clone(), None);
        ev(a, acwd, "PostToolUse", json!({"tool_name": "mcp__ccd_turn__update_plan", "tool_input": adv}));
        pre(a, acwd, "Write", json!({}), None);
        wait(2.0);
    }
    ev(a, acwd, "SubagentStop", json!({"agent_id": "sub2", "agent_type": "general-purpose"}));
    ev(a, acwd, "PreCompact", json!({"trigger": "auto"}));
    wait(3.0);
    pre(a, acwd, "mcp__ccd_turn__update_plan", adv.clone(), None);
    ev(a, acwd, "PostToolUse", json!({"tool_name": "mcp__ccd_turn__update_plan", "tool_input": adv}));
    ev(a, acwd, "Stop", json!({}));
    wait(2.0);
    ev(c, ccwd, "Stop", json!({}));
    wait(15.0);
    for s in [a, b, c] {
        ev(s, "", "SessionEnd", json!({"reason": "other"}));
    }
}

fn preview(out: &str, t: f32) {
    let mut cfg = config::Config::load();
    cfg.layout = config::Layout::Horizontal;
    cfg.max_crabs = 40;
    cfg.background = 55;
    if let Some(s) = std::env::var("CRAB_SCALE").ok().and_then(|s| s.parse().ok()) {
        cfg.scale = s;
    }
    let cfg = cfg.clamp();
    let mut views = state::demo_views(t);
    if let Some(m) = std::env::var("CRAB_MASCOT").ok().and_then(|s| s.parse::<u8>().ok()) {
        for v in &mut views {
            v.mascot = m;
        }
    }
    let now = state::now_unix();
    let usage = state::Usage {
        five: Some(state::Window { used: 62.0, resets_at: now + 7800 }),
        week: Some(state::Window { used: 81.0, resets_at: now + 3 * 86400 }),
    };
    let hover = std::env::var("CRAB_HOVER").ok().and_then(|s| s.parse::<usize>().ok());
    let cv = render::scene(&cfg, &views, &usage, t, true, hover);
    let mut px = vec![0u32; (cv.w * cv.h) as usize];
    cv.to_premul(&mut px);
    // composite on the reference's beige so it is easy to judge
    let bg = [0xEA, 0xE4, 0xCF];
    let (w, h) = (cv.w as u32, cv.h as u32);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in px {
        let a = (p >> 24) & 255;
        for (i, shift) in [16, 8, 0].iter().enumerate() {
            let c = (p >> shift) & 255;
            rgb.push((c + bg[i] * (255 - a) / 255) as u8);
        }
    }
    let _ = std::fs::write(out, png(w, h, &rgb));
}

/// Canvas (straight-alpha ARGB) -> RGBA PNG.
fn png_rgba(cv: &render::Canvas) -> Vec<u8> {
    let rgba: Vec<u8> = cv.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
    png_raw(cv.w as u32, cv.h as u32, &rgba, 4)
}

/// One ICO entry as a 32-bit BGRA DIB (bottom-up, double height, empty AND mask).
fn ico_dib(cv: &render::Canvas) -> Vec<u8> {
    let (w, h) = (cv.w as u32, cv.h as u32);
    let mask_row = w.div_ceil(32) * 4;
    let mut out = Vec::new();
    for v in [40u32, w, h * 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    for v in [0u32, w * h * 4 + mask_row * h, 0, 0, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in (0..h).rev() {
        for x in 0..w {
            let p = cv.px[(y * w + x) as usize];
            out.extend_from_slice(&[p as u8, (p >> 8) as u8, (p >> 16) as u8, (p >> 24) as u8]);
        }
    }
    out.extend(std::iter::repeat(0u8).take((mask_row * h) as usize));
    out
}

/// ICO file; entries are PNG (256 px) or DIB data.
fn ico(images: &[(i32, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in images {
        let d = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[d, d, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}

/// Minimal PNG encoder (stored/uncompressed deflate) for previews.
fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    png_raw(w, h, rgb, 3)
}

fn png_raw(w: u32, h: u32, rgb: &[u8], bpp: usize) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let mut raw = Vec::new();
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgb[y * w as usize * bpp..(y + 1) * w as usize * bpp]);
    }
    let mut z = vec![0x78, 0x01];
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(c) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, if bpp == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}
