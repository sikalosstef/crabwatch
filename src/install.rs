//! Installing = copy the exe to %LOCALAPPDATA%\crabwatch and register an async
//! command hook for each Claude Code event in ~/.claude/settings.json.
//! Existing settings are preserved; a backup is written before any change.

use serde_json::{json, Map, Value};
use std::path::PathBuf;

/// Events the overlay listens to. Tool events get matcher "*".
const EVENTS: [(&str, bool); 15] = [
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
];

const MARKER: &str = "crabwatch";

pub fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("crabwatch")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("crabwatch.exe")
}

fn settings_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".claude").join("settings.json")
}

fn hook_command(exe: &std::path::Path) -> String {
    let p = exe.display().to_string().replace('\\', "/");
    if p.contains(' ') {
        format!("\"{}\" hook", p)
    } else {
        format!("{} hook", p)
    }
}

fn read_settings() -> Result<Value, String> {
    let path = settings_path();
    match std::fs::read_to_string(&path) {
        Ok(s) if s.trim().is_empty() => Ok(json!({})),
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{} is not valid JSON ({e}); not touching it.", path.display())),
        Err(_) => Ok(json!({})),
    }
}

fn write_settings(v: &Value) -> Result<(), String> {
    let path = settings_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = path.with_file_name(format!("settings.json.crabwatch-backup-{stamp}"));
        std::fs::copy(&path, &backup).map_err(|e| format!("backup failed: {e}"))?;
    }
    let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(&path, s).map_err(|e| e.to_string())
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

pub fn hooks_installed() -> bool {
    read_settings()
        .ok()
        .and_then(|v| v.get("hooks").cloned())
        .map(|h| h.to_string().contains(MARKER))
        .unwrap_or(false)
}

pub fn install() -> Result<String, String> {
    // 1. copy the exe somewhere stable (the build folder gets locked/rebuilt)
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

    // 2. merge hooks
    let mut v = read_settings()?;
    let obj = v.as_object_mut().ok_or("settings.json is not a JSON object")?;
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" in settings.json is not an object")?;
    strip(hooks);
    let cmd = hook_command(&target);
    for (event, tool) in EVENTS {
        let handler = json!({ "type": "command", "command": cmd, "async": true, "timeout": 10 });
        let mut group = json!({ "hooks": [handler] });
        if tool {
            group["matcher"] = json!("*");
        }
        let arr = hooks.entry(event).or_insert_with(|| json!([]));
        if let Some(a) = arr.as_array_mut() {
            a.push(group);
        }
    }
    write_settings(&v)?;
    Ok(format!(
        "Installed.\n  exe:   {}\n  hooks: {} events in {}\nNew Claude Code sessions will report to the overlay.",
        target.display(),
        EVENTS.len(),
        settings_path().display()
    ))
}

pub fn uninstall() -> Result<String, String> {
    let mut v = read_settings()?;
    if let Some(hooks) = v.get_mut("hooks").and_then(Value::as_object_mut) {
        strip(hooks);
        if hooks.is_empty() {
            v.as_object_mut().map(|o| o.remove("hooks"));
        }
        write_settings(&v)?;
    }
    if let Ok(exe) = std::env::current_exe() {
        crate::win::set_autostart(false, &exe);
    }
    Ok(format!("Removed crabwatch hooks from {}.", settings_path().display()))
}
