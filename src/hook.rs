//! `crabwatch hook` — run by Claude Code for every hook event.
//! Reads the event JSON from stdin, keeps only what the overlay needs and fires it
//! at the overlay over localhost UDP. Never blocks, never prints, always exits 0,
//! so it cannot slow down or break a Claude Code session even if the overlay is off.

use crate::config::UDP_PORT;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::net::UdpSocket;

pub fn run() {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return;
    }
    let Ok(v) = serde_json::from_str::<Value>(&input) else { return };
    let compact = compact(&v);
    if let Ok(bytes) = serde_json::to_vec(&compact) {
        if let Ok(sock) = UdpSocket::bind("127.0.0.1:0") {
            let _ = sock.send_to(&bytes, ("127.0.0.1", UDP_PORT));
        }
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
        for key in ["todos", "items"] {
            if let Some(arr) = ti.get(key).and_then(Value::as_array) {
                let arr = &arr[..arr.len().min(30)];
                let statuses: Vec<Value> = arr
                    .iter()
                    .map(|it| json!(it.get("status").and_then(Value::as_str).unwrap_or("pending")))
                    .collect();
                let texts: Vec<Value> = arr
                    .iter()
                    .map(|it| {
                        let c = s(it, "content").or_else(|| s(it, "subject")).or_else(|| s(it, "activeForm"));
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
    let path = [g("file_path"), g("notebook_path"), g("path")].into_iter().find(|p| !p.is_empty()).unwrap_or("");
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
        _ if tool.starts_with("mcp__") => {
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
