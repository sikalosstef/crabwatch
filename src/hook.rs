//! `crabwatch hook` — run by Claude Code for every hook event.
//! Reads the event JSON from stdin, keeps only what the overlay needs and fires it
//! at the overlay over localhost UDP. Never blocks, never prints, always exits 0,
//! so it cannot slow down or break a Claude Code session even if the overlay is off.

use crate::config::UDP_PORT;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::net::UdpSocket;

/// `src`: "" (Claude Code), "codex" or "gemini".
pub fn run(src: &str) {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    if let Ok(mut v) = serde_json::from_str::<Value>(&input) {
        normalize(&mut v, src);
        let mut c = compact(&v);
        if !src.is_empty() {
            c["src"] = json!(src);
        }
        if let Ok(bytes) = serde_json::to_vec(&c) {
            if let Ok(sock) = UdpSocket::bind("127.0.0.1:0") {
                let _ = sock.send_to(&bytes, ("127.0.0.1", UDP_PORT));
            }
        }
        let event = c.get("e").and_then(Value::as_str).unwrap_or("");
        maybe_launch_overlay(event);
    }
    // Gemini CLI parses hook stdout as JSON; an empty object means "carry on".
    if src == "gemini" {
        println!("{{}}");
    }
}

/// Start the overlay if it isn't running: always when a session starts, and on a new
/// prompt unless the user quit it from the tray. This also covers machines where the
/// Windows autostart entry can't be written (e.g. installed from a sandboxed app).
fn maybe_launch_overlay(event: &str) {
    if event != "SessionStart" && event != "UserPromptSubmit" {
        return;
    }
    let cfg = crate::config::Config::load();
    let wanted = match event {
        "SessionStart" => cfg.auto_launch,
        "UserPromptSubmit" => cfg.auto_launch && !cfg.user_quit,
        _ => false,
    };
    if !wanted {
        return;
    }
    // The overlay holds this port; if we can bind it, nothing is listening.
    if UdpSocket::bind(("127.0.0.1", UDP_PORT)).is_err() {
        return;
    }
    let installed = crate::install::installed_exe();
    let exe = if installed.exists() { installed } else { std::env::current_exe().unwrap_or(installed) };
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let spawn = |flags: u32| {
        Command::new(&exe)
            .creation_flags(flags)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    // Leave the agent's job object if allowed, so the overlay outlives the hook.
    if spawn(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB).is_err() {
        let _ = spawn(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
}

/// Map Codex / Gemini events and tool names onto Claude Code's, so the rest of
/// Crabwatch only has to understand one vocabulary.
fn normalize(v: &mut Value, src: &str) {
    let Some(o) = v.as_object_mut() else { return };
    let ev = o.get("hook_event_name").and_then(Value::as_str).unwrap_or("").to_string();
    if src == "gemini" {
        let nt = o.get("notification_type").and_then(Value::as_str).unwrap_or("");
        let e = match ev.as_str() {
            "BeforeTool" => "PreToolUse",
            "AfterTool" => "PostToolUse",
            "BeforeAgent" => "UserPromptSubmit",
            "AfterAgent" => "Stop",
            "PreCompress" => "PreCompact",
            "Notification" if nt == "ToolPermission" => "PermissionRequest",
            other => other,
        }
        .to_string();
        o.insert("hook_event_name".into(), json!(e));
    }
    let tool = o.get("tool_name").and_then(Value::as_str).unwrap_or("").to_string();
    if tool.is_empty() {
        return;
    }
    let mapped = match tool.as_str() {
        // Gemini CLI
        "read_file" | "read_many_files" => "Read",
        "list_directory" => "LS",
        "glob" => "Glob",
        "grep_search" | "search_file_content" => "Grep",
        "write_file" => "Write",
        "replace" => "Edit",
        "run_shell_command" => "Bash",
        "google_web_search" => "WebSearch",
        "web_fetch" => "WebFetch",
        "ask_user" => "AskUserQuestion",
        "write_todos" => "TodoWrite",
        "enter_plan_mode" => "EnterPlanMode",
        "exit_plan_mode" => "ExitPlanMode",
        // Codex CLI
        "shell" | "exec_command" | "local_shell" | "unified_exec" | "container.exec" => "Bash",
        "apply_patch" => "Edit",
        "web_search" => "WebSearch",
        "view_image" => "Read",
        other => other,
    }
    .to_string();
    o.insert("tool_name".into(), json!(mapped));
    if let Some(ti) = o.get_mut("tool_input") {
        // Codex runs commands as argv arrays: ["bash", "-lc", "cargo test"].
        if let Some(arr) = ti.get("command").and_then(Value::as_array) {
            let parts: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
            let joined = match parts.as_slice() {
                [sh, flag, rest] if flag.starts_with('-') && (sh.contains("sh") || sh.contains("pwsh") || sh.contains("powershell")) => rest.to_string(),
                _ => parts.join(" "),
            };
            ti["command"] = json!(joined);
        }
        // apply_patch: pull the first file name out of the patch text.
        if tool == "apply_patch" {
            let text = ti
                .as_str()
                .or_else(|| ti.get("input").and_then(Value::as_str))
                .or_else(|| ti.get("patch").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            let file = text.lines().find_map(|l| {
                ["*** Update File: ", "*** Add File: ", "*** Delete File: "].iter().find_map(|p| l.strip_prefix(p))
            });
            if let Some(f) = file {
                if ti.is_object() {
                    ti["file_path"] = json!(f.trim());
                } else {
                    *ti = json!({ "file_path": f.trim() });
                }
            }
        }
        // Gemini's read_file uses absolute_path.
        if ti.get("file_path").is_none() {
            if let Some(p) = ti.get("absolute_path").cloned() {
                ti["file_path"] = p;
            }
        }
    }
}

/// `crabwatch statusline` — Claude Code's status-line command. Its stdin JSON carries
/// the 5-hour / 7-day rate-limit usage (claude.ai subscribers), which hooks don't.
/// Forward that to the overlay, then print a status line: the user's previous
/// status-line command if they had one (we chain to it), otherwise a short summary.
pub fn statusline() {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let v = serde_json::from_str::<Value>(&input).unwrap_or(Value::Null);
    let rl = v.get("rate_limits");
    let win = |k: &str| {
        let w = rl.and_then(|r| r.get(k))?;
        Some((w.get("used_percentage")?.as_f64()?, w.get("resets_at").and_then(Value::as_u64).unwrap_or(0)))
    };
    let (five, week) = (win("five_hour"), win("seven_day"));
    if five.is_some() || week.is_some() {
        let mut m = Map::new();
        m.insert("e".into(), json!("Usage"));
        m.insert("sid".into(), json!(s(&v, "session_id").unwrap_or("-")));
        if let Some((u, r)) = five {
            m.insert("u5".into(), json!(u));
            m.insert("r5".into(), json!(r));
        }
        if let Some((u, r)) = week {
            m.insert("u7".into(), json!(u));
            m.insert("r7".into(), json!(r));
        }
        if let Ok(bytes) = serde_json::to_vec(&Value::Object(m)) {
            if let Ok(sock) = UdpSocket::bind("127.0.0.1:0") {
                let _ = sock.send_to(&bytes, ("127.0.0.1", UDP_PORT));
            }
        }
    }

    let chain = crate::config::Config::load().chain_statusline;
    if !chain.trim().is_empty() {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(mut child) = Command::new("cmd")
            .arg("/C")
            .raw_arg(&chain)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            if let Some(mut si) = child.stdin.take() {
                let _ = si.write_all(input.as_bytes());
            }
            if let Ok(out) = child.wait_with_output() {
                let _ = std::io::stdout().write_all(&out.stdout);
            }
        }
        return;
    }
    let mut parts = Vec::new();
    if let Some((u, r)) = five {
        parts.push(format!("5h {:.0}% (resets in {})", u, until(r)));
    }
    if let Some((u, r)) = week {
        parts.push(format!("week {:.0}% (resets in {})", u, until(r)));
    }
    if !parts.is_empty() {
        println!("{}", parts.join(" | "));
    }
}

/// "2h10m" / "45m" / "3d4h" until a unix-seconds time.
pub fn until(reset: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let s = reset.saturating_sub(now);
    let (d, h, m) = (s / 86400, (s / 3600) % 24, (s / 60) % 60);
    if d > 0 {
        format!("{d}d{h}h")
    } else if h > 0 {
        format!("{h}h{m:02}m")
    } else {
        format!("{m}m")
    }
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

fn trunc(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Reduce a hook payload to a small event (well under the UDP datagram limit).
pub fn compact(v: &Value) -> Value {
    let mut m = Map::new();
    let mut put = |k: &str, val: Option<&str>, max: usize| {
        if let Some(x) = val {
            if !x.is_empty() {
                m.insert(k.into(), Value::String(trunc(x, max)));
            }
        }
    };
    put("e", s(v, "hook_event_name"), 40);
    put("sid", s(v, "session_id"), 80);
    put("aid", s(v, "agent_id"), 80);
    put("atype", s(v, "agent_type"), 40);
    put("cwd", s(v, "cwd"), 260);
    put("title", s(v, "session_title"), 60);
    put("tool", s(v, "tool_name"), 80);
    put("tuid", s(v, "tool_use_id"), 80);
    put("nt", s(v, "notification_type"), 40);
    put("err", s(v, "error"), 40);
    put("msg", s(v, "message").or_else(|| s(v, "last_assistant_message")), 120);
    put("task", s(v, "task_id"), 80);
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        m.insert("ts".into(), json!(d.as_millis() as u64));
    }

    // What the user asked for: first line of the prompt, whitespace collapsed.
    if let Some(p) = s(v, "prompt") {
        let one = one_line(p);
        if !one.is_empty() {
            m.insert("prompt".into(), json!(trunc(&one, 110)));
        }
    }
    // Task subject from TaskCreated / TaskCompleted events.
    if let Some(x) = s(v, "task_subject").or_else(|| s(v, "subject")) {
        m.insert("subj".into(), json!(trunc(&one_line(x), 80)));
    }

    if let Some(ti) = v.get("tool_input") {
        let tool = s(v, "tool_name").unwrap_or("");
        let (det, hint) = describe(tool, ti);
        if !det.is_empty() {
            m.insert("det".into(), json!(trunc(&det, 60)));
        }
        if !hint.is_empty() {
            m.insert("hint".into(), json!(trunc(&hint, 300)));
        }
        let mut t = Map::new();
        // Task-list tools: statuses plus the text of each step.
        for key in ["todos", "items", "plan"] {
            if let Some(arr) = ti.get(key).and_then(Value::as_array) {
                let arr = &arr[..arr.len().min(30)];
                let statuses: Vec<Value> = arr
                    .iter()
                    .map(|it| json!(it.get("status").and_then(Value::as_str).unwrap_or("pending")))
                    .collect();
                let texts: Vec<Value> = arr
                    .iter()
                    .map(|it| {
                        let c = s(it, "content")
                            .or_else(|| s(it, "step"))
                            .or_else(|| s(it, "description"))
                            .or_else(|| s(it, "subject"))
                            .or_else(|| s(it, "activeForm"));
                        json!(trunc(&one_line(c.unwrap_or("")), 60))
                    })
                    .collect();
                t.insert("list".into(), Value::Array(statuses));
                t.insert("texts".into(), Value::Array(texts));
            }
        }
        if let Some(x) = s(ti, "subject") {
            t.insert("subject".into(), json!(trunc(&one_line(x), 60)));
        }
        for key in ["advance", "start", "done", "status", "taskId", "task_id"] {
            if let Some(x) = ti.get(key) {
                t.insert(key.into(), x.clone());
            }
        }
        // Agent/Task tool: what the subagent is for.
        for key in ["description", "subagent_type"] {
            if let Some(x) = ti.get(key).and_then(Value::as_str) {
                t.insert(key.into(), json!(trunc(&one_line(x), 60)));
            }
        }
        if !t.is_empty() {
            m.insert("ti".into(), Value::Object(t));
        }
    }
    Value::Object(m)
}

fn one_line(x: &str) -> String {
    let first = x.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    first.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn base_name(p: &str) -> &str {
    let p = p.trim_end_matches(['\\', '/']);
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}

fn host(url: &str) -> &str {
    let u = url.split("://").nth(1).unwrap_or(url);
    let h = u.split('/').next().unwrap_or(u);
    h.strip_prefix("www.").unwrap_or(h)
}

/// (detail shown under the crab, lowercase hint used to pick the pose).
fn describe(tool: &str, ti: &Value) -> (String, String) {
    let g = |k: &str| s(ti, k).unwrap_or("");
    let path = [g("file_path"), g("notebook_path"), g("absolute_path"), g("path"), g("dir_path")]
        .into_iter()
        .find(|p| !p.is_empty())
        .unwrap_or("");
    let cmd = g("command");
    let url = g("url");
    let skill = g("skill");
    let hint = [cmd, path, url, skill, g("subagent_type"), g("pattern")]
        .iter()
        .filter(|x| !x.is_empty())
        .map(|x| trunc(x, 160))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let short_tool = tool.rsplit("__").next().unwrap_or(tool);
    let det = match tool {
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "NotebookRead" => base_name(path).to_string(),
        "Glob" | "Grep" => g("pattern").to_string(),
        "Bash" | "PowerShell" => {
            if !g("description").is_empty() {
                g("description").to_string()
            } else {
                one_line(cmd)
            }
        }
        "WebSearch" => g("query").to_string(),
        "WebFetch" => host(url).to_string(),
        "Agent" | "Task" => g("description").to_string(),
        "Skill" => skill.rsplit(':').next().unwrap_or(skill).to_string(),
        "AskUserQuestion" => ti
            .get("questions")
            .and_then(|q| q.get(0))
            .and_then(|q| s(q, "header").or_else(|| s(q, "question")))
            .unwrap_or("")
            .to_string(),
        _ if tool.starts_with("mcp_") => {
            let what = short_tool.replace('_', " ");
            let arg = [g("query"), g("url"), g("name"), g("title"), g("path"), g("file_path")]
                .into_iter()
                .find(|x| !x.is_empty())
                .map(|x| if x.contains("://") { host(x).to_string() } else { base_name(x).to_string() })
                .unwrap_or_default();
            if arg.is_empty() {
                what
            } else {
                format!("{what} {arg}")
            }
        }
        _ => String::new(),
    };
    (one_line(&det), hint)
}
