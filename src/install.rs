//! Installing = copy the exe to ~/.crabwatch and register an observer hook
//! for each lifecycle event of every supported coding agent that is present:
//!   Claude Code  ~/.claude/settings.json   (crab)
//!   Codex CLI    ~/.codex/hooks.json       (octopus)
//!   Gemini CLI   ~/.gemini/settings.json   (cat)
//! Existing settings are preserved; a backup is written before any change.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const MARKER: &str = "crabwatch";

pub fn install_dir() -> PathBuf {
    crate::config::dir()
}

pub fn installed_exe() -> PathBuf {
    install_dir().join(crate::platform::EXE_NAME)
}

fn home() -> PathBuf {
    crate::platform::home()
}

/// One coding agent we can hook into.
struct Agent {
    name: &'static str,
    /// argument after `crabwatch hook` ("" for Claude Code)
    src: &'static str,
    /// config folder that must exist for us to install (None = always)
    needs_dir: Option<&'static str>,
    file: &'static [&'static str],
    /// (event, is a tool event)
    events: &'static [(&'static str, bool)],
    /// matcher for tool events (None = leave out, matches everything)
    tool_matcher: Option<&'static str>,
}

const CLAUDE: Agent = Agent {
    name: "Claude Code",
    src: "",
    needs_dir: None,
    file: &[".claude", "settings.json"],
    events: &[
        ("SessionStart", false),
        ("SessionEnd", false),
        ("UserPromptSubmit", false),
        ("PreToolUse", true),
        ("PostToolUse", true),
        ("PostToolUseFailure", true),
        ("PermissionRequest", true),
        ("Notification", false),
        ("Stop", false),
        ("StopFailure", false),
        ("SubagentStart", false),
        ("SubagentStop", false),
        ("PreCompact", false),
        ("TaskCreated", false),
        ("TaskCompleted", false),
    ],
    tool_matcher: Some("*"),
};

const CODEX: Agent = Agent {
    name: "Codex CLI (ChatGPT)",
    src: "codex",
    needs_dir: Some(".codex"),
    file: &[".codex", "hooks.json"],
    events: &[
        ("SessionStart", false),
        ("SessionEnd", false),
        ("UserPromptSubmit", false),
        ("PreToolUse", true),
        ("PostToolUse", true),
        ("PermissionRequest", true),
        ("PreCompact", false),
        ("PostCompact", false),
        ("SubagentStart", false),
        ("SubagentStop", false),
        ("Stop", false),
        ("Interrupt", false),
    ],
    tool_matcher: None,
};

const GEMINI: Agent = Agent {
    name: "Gemini CLI",
    src: "gemini",
    needs_dir: Some(".gemini"),
    file: &[".gemini", "settings.json"],
    events: &[
        ("SessionStart", false),
        ("SessionEnd", false),
        ("BeforeAgent", false),
        ("AfterAgent", false),
        ("BeforeTool", true),
        ("AfterTool", true),
        ("PreCompress", false),
        ("Notification", false),
    ],
    tool_matcher: Some("*"),
};

const AGENTS: [Agent; 3] = [CLAUDE, CODEX, GEMINI];

impl Agent {
    fn path(&self) -> PathBuf {
        self.file.iter().fold(home(), |p, s| p.join(s))
    }
    fn present(&self) -> bool {
        self.needs_dir.map(|d| home().join(d).is_dir()).unwrap_or(true)
    }
    fn command(&self, exe: &Path) -> String {
        let mut c = exe_cmd(exe, "hook");
        if !self.src.is_empty() {
            c = format!("{c} {}", self.src);
        }
        c
    }
    fn handler(&self, cmd: &str) -> Value {
        match self.src {
            // Gemini hooks are synchronous (we answer in milliseconds); timeout is in ms.
            "gemini" => json!({ "type": "command", "command": cmd, "name": "crabwatch", "timeout": 5000 }),
            _ => json!({ "type": "command", "command": cmd, "async": true, "timeout": 10 }),
        }
    }
}

fn exe_cmd(exe: &Path, arg: &str) -> String {
    let p = exe.display().to_string().replace('\\', "/");
    if p.contains(' ') {
        format!("\"{p}\" {arg}")
    } else {
        format!("{p} {arg}")
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(s) if s.trim().is_empty() => Ok(json!({})),
        Ok(s) => serde_json::from_str(s.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{} is not valid JSON ({e}); not touching it.", path.display())),
        Err(_) => Ok(json!({})),
    }
}

fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let backup = path.with_file_name(format!("{name}.crabwatch-backup-{stamp}"));
        std::fs::copy(path, &backup).map_err(|e| format!("backup failed: {e}"))?;
    }
    let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(path, s).map_err(|e| e.to_string())
}

/// Remove our handlers from every event; drop groups/events that become empty.
fn strip(hooks: &mut Map<String, Value>) {
    for (_, groups) in hooks.iter_mut() {
        if let Some(arr) = groups.as_array_mut() {
            for g in arr.iter_mut() {
                if let Some(hs) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                    hs.retain(|h| !h.get("command").and_then(Value::as_str).unwrap_or("").contains(MARKER));
                }
            }
            arr.retain(|g| g.get("hooks").and_then(Value::as_array).map(|h| !h.is_empty()).unwrap_or(true));
        }
    }
    hooks.retain(|_, g| g.as_array().map(|a| !a.is_empty()).unwrap_or(true));
}

pub struct AgentStatus {
    pub name: &'static str,
    pub mascot: &'static str,
    /// the folder whose presence means the agent is installed, e.g. "~/.codex"
    pub dir: String,
    pub present: bool,
    pub installed: bool,
}

/// Per agent: is it on this PC, and are our hooks in its config?
pub fn statuses() -> Vec<AgentStatus> {
    AGENTS
        .iter()
        .map(|a| {
            let installed = read_json(&a.path())
                .ok()
                .and_then(|v| v.get("hooks").cloned())
                .map(|h| h.to_string().contains(MARKER))
                .unwrap_or(false);
            AgentStatus {
                name: a.name,
                mascot: match a.src {
                    "codex" => "octopus",
                    "gemini" => "cat",
                    _ => "crab",
                },
                dir: format!("~/{}", a.needs_dir.unwrap_or(a.file[0])),
                present: a.present(),
                installed,
            }
        })
        .collect()
}

pub fn hooks_installed() -> bool {
    read_json(&CLAUDE.path())
        .ok()
        .and_then(|v| v.get("hooks").cloned())
        .map(|h| h.to_string().contains(MARKER))
        .unwrap_or(false)
}

fn install_agent(a: &Agent, exe: &Path) -> Result<(), String> {
    let path = a.path();
    let mut v = read_json(&path)?;
    let obj = v.as_object_mut().ok_or_else(|| format!("{} is not a JSON object", path.display()))?;
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or_else(|| format!("\"hooks\" in {} is not an object", path.display()))?;
    strip(hooks);
    let cmd = a.command(exe);
    for (event, tool) in a.events {
        let mut group = json!({ "hooks": [a.handler(&cmd)] });
        if *tool {
            if let Some(m) = a.tool_matcher {
                group["matcher"] = json!(m);
            }
        }
        let arr = hooks.entry(*event).or_insert_with(|| json!([]));
        if let Some(arr) = arr.as_array_mut() {
            arr.push(group);
        }
    }

    if a.src.is_empty() {
        // Claude Code's status line carries 5-hour / weekly usage (terminal Claude Code).
        // If the user already has one, ours runs it and prints its output instead.
        let ours = exe_cmd(exe, "statusline");
        let existing = obj.get("statusLine").and_then(|s| s.get("command")).and_then(Value::as_str).unwrap_or("");
        if !existing.is_empty() && !existing.contains(MARKER) {
            let mut cfg = crate::config::Config::load();
            cfg.chain_statusline = existing.to_string();
            cfg.save();
        }
        let mut sl = obj.get("statusLine").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        sl["type"] = json!("command");
        sl["command"] = json!(ours);
        obj.insert("statusLine".into(), sl);
    }
    write_json(&path, &v)
}

fn uninstall_agent(a: &Agent) -> Result<bool, String> {
    let path = a.path();
    if !path.exists() {
        return Ok(false);
    }
    let mut v = read_json(&path)?;
    let before = v.to_string();
    if let Some(hooks) = v.get_mut("hooks").and_then(Value::as_object_mut) {
        strip(hooks);
        if hooks.is_empty() {
            v.as_object_mut().map(|o| o.remove("hooks"));
        }
    }
    if a.src.is_empty() {
        let ours = v.get("statusLine").and_then(|s| s.get("command")).and_then(Value::as_str).unwrap_or("").contains(MARKER);
        if ours {
            let mut cfg = crate::config::Config::load();
            if let Some(o) = v.as_object_mut() {
                if cfg.chain_statusline.trim().is_empty() {
                    o.remove("statusLine");
                } else {
                    o["statusLine"]["command"] = json!(cfg.chain_statusline);
                }
            }
            cfg.chain_statusline.clear();
            cfg.save();
        }
    }
    if v.to_string() != before {
        write_json(&path, &v)?;
        return Ok(true);
    }
    Ok(false)
}

pub fn install() -> Result<String, String> {
    // 1. copy the exe somewhere stable (the build/download folder may change)
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = installed_exe();
    std::fs::create_dir_all(install_dir()).map_err(|e| e.to_string())?;
    let same = me.canonicalize().ok() == target.canonicalize().ok();
    if !same {
        if target.exists() {
            // A running copy can't be overwritten, but it can be renamed away.
            let old = target.with_extension("old.exe");
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(&target, &old);
        }
        std::fs::copy(&me, &target).map_err(|e| format!("copy to {} failed: {e}", target.display()))?;
    }

    // 2. hooks for every agent that is installed on this machine
    let mut lines = Vec::new();
    for a in &AGENTS {
        if !a.present() {
            continue;
        }
        install_agent(a, &target)?;
        lines.push(format!("  {:<12} {} events in {}", a.name, a.events.len(), a.path().display()));
    }

    let mut cfg = crate::config::Config::load();
    cfg.asked_install = true;
    cfg.start_with_windows = true;
    cfg.save();
    crate::platform::set_autostart(true, &target);

    let mut msg = format!("Installed to {}\n{}\n", target.display(), lines.join("\n"));
    msg += "Restart open sessions so they load the hooks.";
    if CODEX.present() {
        msg += "\nCodex: approve the new hooks once with /hooks inside Codex.";
    }
    Ok(msg)
}

pub fn uninstall() -> Result<String, String> {
    let mut removed = Vec::new();
    for a in &AGENTS {
        if uninstall_agent(a)? {
            removed.push(a.name);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        crate::platform::set_autostart(false, &exe);
    }
    Ok(if removed.is_empty() {
        "No crabwatch hooks were installed.".into()
    } else {
        format!("Removed crabwatch hooks from {}.", removed.join(", "))
    })
}
