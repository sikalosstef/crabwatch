//! Turns hook events into per-session / per-agent status.

use crate::config::Config;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activity {
    Idle,
    Thinking,
    Reading,
    Editing,
    Running,
    Web,
    Search,
    Browser,
    Computer,
    Sheet,
    Cad,
    Git,
    Build,
    Test,
    Data,
    Docs,
    Design,
    Planning,
    Delegating,
    Tooling,
    Asking,
    Permission,
    Compacting,
    Done,
    Limit,
    Error,
}

impl Activity {
    pub const ALL: [Activity; 26] = [
        Activity::Idle,
        Activity::Thinking,
        Activity::Reading,
        Activity::Editing,
        Activity::Running,
        Activity::Web,
        Activity::Search,
        Activity::Browser,
        Activity::Computer,
        Activity::Sheet,
        Activity::Cad,
        Activity::Git,
        Activity::Build,
        Activity::Test,
        Activity::Data,
        Activity::Docs,
        Activity::Design,
        Activity::Planning,
        Activity::Delegating,
        Activity::Tooling,
        Activity::Asking,
        Activity::Permission,
        Activity::Compacting,
        Activity::Done,
        Activity::Limit,
        Activity::Error,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Activity::Idle => "IDLE",
            Activity::Thinking => "THINK",
            Activity::Reading => "READ",
            Activity::Editing => "EDIT",
            Activity::Running => "RUN",
            Activity::Web => "WEB",
            Activity::Search => "SEARCH",
            Activity::Browser => "BROWSE",
            Activity::Computer => "CLICK",
            Activity::Sheet => "SHEETS",
            Activity::Cad => "CAD",
            Activity::Git => "GIT",
            Activity::Build => "BUILD",
            Activity::Test => "TEST",
            Activity::Data => "DATA",
            Activity::Docs => "WRITE",
            Activity::Design => "DESIGN",
            Activity::Planning => "PLAN",
            Activity::Delegating => "AGENTS",
            Activity::Tooling => "TOOL",
            Activity::Asking => "ASK ?",
            Activity::Permission => "ALLOW?",
            Activity::Compacting => "COMPACT",
            Activity::Done => "DONE",
            Activity::Limit => "LIMIT",
            Activity::Error => "ERROR",
        }
    }

    pub fn is_working(self) -> bool {
        !matches!(
            self,
            Activity::Idle | Activity::Done | Activity::Limit | Activity::Error | Activity::Asking | Activity::Permission
        )
    }

    /// Needs the user: flashes until resolved.
    pub fn needs_you(self) -> bool {
        matches!(self, Activity::Asking | Activity::Permission | Activity::Limit | Activity::Error)
    }

    #[cfg(test)]
    pub fn from_tool(tool: &str) -> Activity {
        Self::classify(tool, "")
    }

    /// Pick a pose from the tool name plus a lowercase hint (command, file path,
    /// URL, skill name) the hook extracted from the tool input.
    pub fn classify(tool: &str, hint: &str) -> Activity {
        let t = tool.to_ascii_lowercase();
        let has = |p: &str| t.contains(p);
        let any = |s: &str, keys: &[&str]| keys.iter().any(|k| s.contains(k));
        let words: Vec<&str> =
            hint.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).filter(|w| !w.is_empty()).collect();
        let word = |keys: &[&str]| words.iter().any(|w| keys.contains(w));

        // Fixed built-ins first.
        match tool {
            "Agent" | "Task" | "SendMessage" => return Activity::Delegating,
            "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "EnterPlanMode" => {
                return Activity::Planning
            }
            "AskUserQuestion" | "ExitPlanMode" => return Activity::Asking,
            "WebSearch" => return Activity::Search,
            "WebFetch" => return Activity::Web,
            _ => {}
        }
        if has("update_plan") || has("todo") {
            return Activity::Planning;
        }

        // Domain apps, by tool name (MCP servers) or by what the tool touches.
        const CAD: &[&str] = &["fusion", "blender", "cad", "onshape", "freecad", "solidworks", "openscad", "sketchup", "rhino", "inventor"];
        const CAD_EXT: &[&str] = &[".stl", ".step", ".stp", ".f3d", ".f3z", ".blend", ".scad", ".iges", ".3mf", ".fbx"];
        const SHEET: &[&str] = &["excel", "xlsx", "spreadsheet", "sheets", "airtable"];
        const SHEET_EXT: &[&str] = &[".xlsx", ".xlsm", ".xls", ".csv", ".tsv", ".ods", "openpyxl", "xlsx"];
        const DOCS: &[&str] = &["docx", "pptx", "pdf", "notion", "confluence", "docs", "artifact", "slides", "drive"];
        const DOCS_EXT: &[&str] = &[".md", ".docx", ".pptx", ".pdf", ".txt", ".tex", ".rst", "docx", "pptx", ":pdf"];
        const DATA: &[&str] = &["stock", "market", "earnings", "sql", "bigquery", "snowflake", "postgres", "amplitude", "analytics", "query", "dataset", "metrics", "data:"];
        const DESIGN: &[&str] = &["figma", "canva", "canvas", "design", "image", "paint", "svg", "photoshop"];
        let blob = format!("{t} {hint}");
        if any(&t, CAD) || any(hint, CAD_EXT) || any(hint, &["fusion", "blender"]) {
            return Activity::Cad;
        }
        if any(&t, SHEET) || any(hint, SHEET_EXT) {
            return Activity::Sheet;
        }
        if has("computer-use") || has("computer_use") {
            return Activity::Computer;
        }
        if has("browser") || has("chrome") || has("playwright") || has("puppeteer") {
            return Activity::Browser;
        }
        if t.starts_with("mcp_") || tool == "Skill" {
            if any(&blob, DESIGN) {
                return Activity::Design;
            }
            if any(&blob, DOCS) {
                return Activity::Docs;
            }
            if any(&blob, DATA) {
                return Activity::Data;
            }
            if has("search") && (has("web") || has("firecrawl") || has("exa") || has("brave") || has("tavily")) {
                return Activity::Search;
            }
            if has("firecrawl") || has("fetch") || has("scrape") || has("crawl") {
                return Activity::Web;
            }
            if has("git") {
                return Activity::Git;
            }
        }

        match tool {
            "Read" | "Glob" | "Grep" | "LS" | "NotebookRead" => {
                return if hint.contains(".ipynb") { Activity::Data } else { Activity::Reading }
            }
            "NotebookEdit" => return Activity::Data,
            "Edit" | "Write" | "MultiEdit" => {
                return if any(hint, DOCS_EXT) { Activity::Docs } else { Activity::Editing }
            }
            "Bash" | "PowerShell" | "BashOutput" | "KillShell" | "KillBash" | "Monitor" => {
                return if word(&["git", "gh"]) {
                    Activity::Git
                } else if word(&["test", "tests", "pytest", "jest", "vitest", "mocha", "ctest", "nextest", "unittest"]) {
                    Activity::Test
                } else if word(&[
                    "build", "make", "cmake", "msbuild", "ninja", "tsc", "webpack", "gcc", "g++", "clang", "rustc", "javac",
                    "compile", "install", "check", "clippy", "bundle", "maturin",
                ]) {
                    Activity::Build
                } else if word(&["curl", "wget", "invoke-webrequest", "iwr"]) {
                    Activity::Web
                } else if word(&["pandas", "numpy", "matplotlib", "jupyter", "sqlite3", "psql", "duckdb"]) {
                    Activity::Data
                } else {
                    Activity::Running
                };
            }
            _ => {}
        }

        if has("terminal") || has("run_in") || has("execute") || has("shell") {
            Activity::Running
        } else if has("read") || has("get_") || has("list") || has("search") || has("query") {
            Activity::Reading
        } else if has("write") || has("edit") || has("update") || has("create") || has("publish") {
            Activity::Editing
        } else {
            Activity::Tooling
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    Pending,
    Active,
    Done,
}

#[derive(Clone, Debug)]
pub struct Agent {
    pub id: String,
    pub label: String,
    pub activity: Activity,
    pub since: Instant,
    pub work_start: Option<Instant>,
    pub work_end: Option<Instant>,
    steps: Vec<Step>,
    step_texts: Vec<String>,
    /// What it was asked to do (prompt, or the subagent's description).
    pub goal: String,
    /// What the current tool call touches (file, command, query...).
    pub detail: String,
    pub color: usize,
    last_ts: u64,
    pub last_event: Instant,
}

impl Agent {
    fn new(id: &str, label: &str, color: usize, now: Instant) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            activity: Activity::Idle,
            since: now,
            work_start: None,
            work_end: None,
            steps: Vec::new(),
            step_texts: Vec::new(),
            goal: String::new(),
            detail: String::new(),
            color,
            last_ts: 0,
            last_event: now,
        }
    }

    /// The problem it is working on right now: the active task-list step if
    /// there is one, otherwise what it was asked.
    pub fn steps_view(&self) -> Vec<(u8, String)> {
        self.steps
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let code = match s {
                    Step::Pending => 0,
                    Step::Active => 1,
                    Step::Done => 2,
                };
                (code, self.step_texts.get(i).cloned().unwrap_or_default())
            })
            .collect()
    }

    pub fn task(&self) -> String {
        if let Some(i) = self.steps.iter().position(|s| *s == Step::Active) {
            if let Some(t) = self.step_texts.get(i).filter(|t| !t.is_empty()) {
                return t.clone();
            }
        }
        self.goal.clone()
    }

    fn set(&mut self, a: Activity, now: Instant) {
        if a.is_working() && (self.work_start.is_none() || self.work_end.is_some()) {
            self.work_start = Some(now);
            self.work_end = None;
        }
        if self.activity != a {
            self.activity = a;
            self.since = now;
        }
    }

    fn finish(&mut self, a: Activity, now: Instant) {
        self.activity = a;
        self.since = now;
        if self.work_start.is_some() && self.work_end.is_none() {
            self.work_end = Some(now);
        }
    }

    pub fn tasks(&self) -> (u32, u32) {
        let done = self.steps.iter().filter(|s| **s == Step::Done).count() as u32;
        (done, self.steps.len() as u32)
    }

    pub fn elapsed(&self, now: Instant) -> Option<Duration> {
        self.work_start.map(|s| self.work_end.unwrap_or(now).saturating_duration_since(s))
    }

    fn apply_task_input(&mut self, tool: &str, ti: &Value) {
        if let Some(list) = ti.get("list").and_then(Value::as_array) {
            self.steps = list
                .iter()
                .map(|s| match s.as_str().unwrap_or("") {
                    "completed" | "done" => Step::Done,
                    "in_progress" | "active" => Step::Active,
                    _ => Step::Pending,
                })
                .collect();
            self.step_texts = ti
                .get("texts")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
                .unwrap_or_default();
            return;
        }
        if tool == "TaskUpdate" {
            // Claude Code task ids are sequential per session ("1", "2", ...).
            let id = ti.get("taskId").or_else(|| ti.get("task_id"));
            let idx = id.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
            let st = ti.get("status").and_then(Value::as_str).unwrap_or("");
            if let Some(s) = idx.and_then(|i| self.steps.get_mut((i as usize).wrapping_sub(1))) {
                match st {
                    "in_progress" => *s = Step::Active,
                    "completed" => *s = Step::Done,
                    "pending" => *s = Step::Pending,
                    _ => {}
                }
            }
            return;
        }
        if !tool.contains("update_plan") {
            return;
        }
        // Desktop-app plan tool: {"advance":true} / {"done":[2],"start":4} (1-based).
        if ti.get("advance").and_then(Value::as_bool) == Some(true) {
            if let Some(i) = self.steps.iter().position(|s| *s == Step::Active) {
                self.steps[i] = Step::Done;
                if let Some(n) = self.steps.iter().skip(i + 1).position(|s| *s == Step::Pending) {
                    self.steps[i + 1 + n] = Step::Active;
                }
            }
        }
        if let Some(done) = ti.get("done").and_then(Value::as_array) {
            for d in done.iter().filter_map(Value::as_u64) {
                if let Some(s) = self.steps.get_mut((d as usize).wrapping_sub(1)) {
                    *s = Step::Done;
                }
            }
        }
        if let Some(st) = ti.get("start").and_then(Value::as_u64) {
            for s in self.steps.iter_mut() {
                if *s == Step::Active {
                    *s = Step::Pending;
                }
            }
            if let Some(s) = self.steps.get_mut((st as usize).wrapping_sub(1)) {
                *s = Step::Active;
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub main: Agent,
    pub subs: Vec<Agent>,
    pub last_event: Instant,
    next_color: usize,
    /// Which agent: "" (Claude Code), "codex", "gemini".
    pub src: String,
    /// Agent-tool calls not yet matched to a SubagentStart: (type, description).
    pending: Vec<(String, String)>,
}

impl Session {
    /// Nothing happening: main agent idle/finished, no subagent busy or waiting,
    /// and it has stayed that way for `after`. Waiting-for-you / limit states never
    /// count as quiet.
    pub fn is_quiet(&self, now: Instant, after: Duration) -> bool {
        // "Thinking" with no hook event for 15 min almost always means the turn was
        // interrupted (Esc sends no Stop event), so treat it as idle too.
        let calm = |a: &Agent| {
            matches!(a.activity, Activity::Idle | Activity::Done | Activity::Error)
                || (a.activity == Activity::Thinking && now.duration_since(a.last_event) > Duration::from_secs(900))
        };
        calm(&self.main)
            && self.subs.iter().all(|a| calm(a))
            && std::iter::once(&self.main).chain(self.subs.iter()).all(|a| now.duration_since(a.since) >= after)
    }
}

/// One rate-limit window from the status line: % used (0-100) and reset time.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Window {
    pub used: f32,
    /// Unix seconds; 0 = unknown.
    pub resets_at: u64,
}

impl Window {
    /// None once the window has reset (the old number no longer applies).
    pub fn live(self, now_unix: u64) -> Option<Window> {
        if self.resets_at != 0 && now_unix >= self.resets_at {
            None
        } else {
            Some(self)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub five: Option<Window>,
    pub week: Option<Window>,
}

#[derive(Default)]
pub struct State {
    pub sessions: Vec<Session>,
    pub usage: Usage,
    pub dirty: bool,
}

/// What the renderer needs for one crab.
#[derive(Clone, Debug)]
pub struct CrabView {
    pub label: String,
    pub activity: Activity,
    pub phase: f32,
    pub elapsed: Option<Duration>,
    pub tasks: (u32, u32),
    pub color: usize,
    pub sub: bool,
    pub first_of_group: bool,
    /// What problem it is on (scrolls if long).
    pub task: String,
    /// What the current tool touches.
    pub detail: String,
    /// 0 = crab (Claude Code), 1 = octopus (Codex / ChatGPT), 2 = cat (Gemini CLI).
    pub mascot: u8,
    /// What it was asked (prompt / subagent description).
    pub goal: String,
    /// Every task-list step: (0 = to do, 1 = doing now, 2 = done, text).
    pub steps: Vec<(u8, String)>,
}

pub fn mascot_of(src: &str) -> u8 {
    match src {
        "codex" => 1,
        "gemini" => 2,
        _ => 0,
    }
}

fn short_name(cwd: &str) -> String {
    let trimmed = cwd.trim_end_matches(['\\', '/']);
    trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).to_string()
}

fn short_type(t: &str) -> String {
    let t = t.rsplit(':').next().unwrap_or(t);
    let t = t.strip_suffix("-purpose").unwrap_or(t);
    t.to_string()
}

impl State {
    pub fn handle(&mut self, ev: &Value, now: Instant) {
        let g = |k: &str| ev.get(k).and_then(Value::as_str).unwrap_or("");
        let event = g("e");
        let sid = g("sid");
        if event == "Usage" {
            let w = |u: &str, r: &str| {
                ev.get(u).and_then(Value::as_f64).map(|used| Window {
                    used: used as f32,
                    resets_at: ev.get(r).and_then(Value::as_u64).unwrap_or(0),
                })
            };
            // Account-wide numbers: newest report wins, a missing window keeps the old one.
            if let Some(f) = w("u5", "r5") {
                self.usage.five = Some(f);
            }
            if let Some(k) = w("u7", "r7") {
                self.usage.week = Some(k);
            }
            self.dirty = true;
            return;
        }
        if sid.is_empty() || event.is_empty() {
            return;
        }
        self.dirty = true;
        let ts = ev.get("ts").and_then(Value::as_u64).unwrap_or(0);

        if event == "SessionEnd" {
            self.sessions.retain(|s| s.id != sid);
            return;
        }

        let idx = match self.sessions.iter().position(|s| s.id == sid) {
            Some(i) => i,
            None => {
                let name = if !g("cwd").is_empty() { short_name(g("cwd")) } else { "claude".into() };
                self.sessions.push(Session {
                    id: sid.into(),
                    name: name.clone(),
                    main: Agent::new("", &name, 0, now),
                    subs: Vec::new(),
                    last_event: now,
                    next_color: 1,
                    src: g("src").to_string(),
                    pending: Vec::new(),
                });
                self.sessions.len() - 1
            }
        };
        let sess = &mut self.sessions[idx];
        sess.last_event = now;
        if !g("title").is_empty() {
            sess.name = g("title").to_string();
            sess.main.label = sess.name.clone();
        }

        let aid = g("aid");
        let atype = g("atype");
        let tool = g("tool");

        // Events about a subagent's lifecycle.
        if event == "SubagentStart" || (!aid.is_empty() && !sess.subs.iter().any(|a| a.id == aid)) {
            if !aid.is_empty() && !sess.subs.iter().any(|a| a.id == aid) {
                let label = if atype.is_empty() { "agent".to_string() } else { short_type(atype) };
                let mut a = Agent::new(aid, &label, sess.next_color, now);
                sess.next_color += 1;
                a.set(Activity::Thinking, now);
                // Match it to the Agent-tool call that launched it (same type first).
                let pick = sess
                    .pending
                    .iter()
                    .position(|(t, _)| !atype.is_empty() && t == atype)
                    .or(if sess.pending.is_empty() { None } else { Some(0) });
                if let Some(i) = pick {
                    a.goal = sess.pending.remove(i).1;
                }
                sess.subs.push(a);
            }
        }
        if event == "PreToolUse" && aid.is_empty() && matches!(tool, "Agent" | "Task") {
            if let Some(ti) = ev.get("ti") {
                let d = ti.get("description").and_then(Value::as_str).unwrap_or("").to_string();
                let t = ti.get("subagent_type").and_then(Value::as_str).unwrap_or("").to_string();
                sess.pending.push((t, d));
                if sess.pending.len() > 16 {
                    sess.pending.remove(0);
                }
            }
        }

        let agent: &mut Agent = if aid.is_empty() {
            &mut sess.main
        } else {
            sess.subs.iter_mut().find(|a| a.id == aid).unwrap()
        };
        agent.last_event = now;

        if let Some(ti) = ev.get("ti") {
            if event == "PreToolUse" || event == "PostToolUse" {
                agent.apply_task_input(tool, ti);
            }
        }
        if event == "TaskCreated" {
            agent.steps.push(Step::Pending);
            agent.step_texts.resize(agent.steps.len() - 1, String::new());
            agent.step_texts.push(g("subj").to_string());
        }
        if event == "TaskCompleted" {
            if let Some(s) = agent.steps.iter_mut().find(|s| **s != Step::Done) {
                *s = Step::Done;
            }
        }

        // Async hooks can arrive slightly out of order: never let an older event
        // override a newer activity.
        if ts != 0 && ts < agent.last_ts {
            return;
        }
        if ts != 0 {
            agent.last_ts = ts;
        }

        let mut clear_subs = false;
        match event {
            "SessionStart" => {
                if agent.activity != Activity::Done {
                    agent.set(Activity::Idle, now);
                }
            }
            "UserPromptSubmit" => {
                let (d, t) = agent.tasks();
                if t > 0 && d == t {
                    agent.steps.clear();
                    agent.step_texts.clear();
                }
                if !g("prompt").is_empty() {
                    agent.goal = g("prompt").to_string();
                }
                agent.detail.clear();
                agent.work_start = Some(now);
                agent.work_end = None;
                agent.set(Activity::Thinking, now);
                clear_subs = true;
            }
            "PreToolUse" => {
                agent.detail = g("det").to_string();
                agent.set(Activity::classify(tool, g("hint")), now);
            }
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                agent.detail.clear();
                agent.set(Activity::Thinking, now);
            }
            "PermissionRequest" => {
                if !g("det").is_empty() {
                    agent.detail = g("det").to_string();
                }
                // Questions (and plan approval) also go through the permission system,
                // but they are the agent asking you something, not a tool wanting access.
                let asking = matches!(tool, "AskUserQuestion" | "ExitPlanMode");
                agent.set(if asking { Activity::Asking } else { Activity::Permission }, now)
            }
            "PreCompact" => agent.set(Activity::Compacting, now),
            "PostCompact" => agent.set(Activity::Thinking, now),
            // Codex: the user pressed Esc.
            "Interrupt" => {
                agent.detail.clear();
                agent.finish(Activity::Idle, now);
            }
            "Notification" => match g("nt") {
                "permission_prompt" if agent.activity != Activity::Asking => agent.set(Activity::Permission, now),
                "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => agent.set(Activity::Asking, now),
                "quota_auto_resume_fired" => agent.set(Activity::Thinking, now),
                "quota_auto_resume_stale" | "quota_auto_resume_disabled" => agent.finish(Activity::Limit, now),
                _ => {}
            },
            "Stop" | "SubagentStop" if event == "Stop" || !aid.is_empty() => {
                agent.detail.clear();
                if !matches!(agent.activity, Activity::Limit | Activity::Error) {
                    agent.finish(Activity::Done, now);
                }
            }
            "StopFailure" => {
                let err = g("err");
                let msg = g("msg").to_ascii_lowercase();
                let limit = matches!(err, "rate_limit" | "billing_error") || msg.contains("limit");
                agent.finish(if limit { Activity::Limit } else { Activity::Error }, now);
            }
            _ => {}
        }
        if clear_subs && aid.is_empty() {
            sess.subs.retain(|a| a.activity.is_working());
        }
        if event == "SubagentStop" && aid.is_empty() {
            // Older Claude Code without agent_id: finish the oldest running subagent.
            if let Some(a) = sess.subs.iter_mut().find(|a| a.activity.is_working()) {
                a.finish(Activity::Done, now);
            }
        }
    }

    /// Drop finished/stale entries. Returns true if anything changed.
    pub fn prune(&mut self, cfg: &Config, now: Instant) -> bool {
        let before: usize = self.sessions.iter().map(|s| 1 + s.subs.len()).sum();
        let sub_keep = Duration::from_secs(cfg.hide_subagent_after_s as u64);
        let done_keep = Duration::from_secs(cfg.hide_done_after_min as u64 * 60);
        let stale = Duration::from_secs(4 * 3600);
        // Claude Code sends no "compaction finished" event, and Esc sends no Stop, so an
        // idle session can stay on COMPACT / THINK forever. Settle those after a while.
        let mut settled = false;
        for s in &mut self.sessions {
            for a in std::iter::once(&mut s.main).chain(s.subs.iter_mut()) {
                let quiet_for = now.duration_since(a.last_event);
                let stuck = (a.activity == Activity::Compacting && quiet_for > Duration::from_secs(180))
                    || (a.activity == Activity::Thinking && quiet_for > Duration::from_secs(900));
                if stuck {
                    a.finish(Activity::Idle, now);
                    a.detail.clear();
                    settled = true;
                }
            }
        }
        for s in &mut self.sessions {
            s.subs.retain(|a| a.activity.is_working() || a.activity.needs_you() || now.duration_since(a.since) < sub_keep);
        }
        self.sessions.retain(|s| {
            let idle_done = matches!(s.main.activity, Activity::Done | Activity::Idle | Activity::Error)
                && s.subs.iter().all(|a| !a.activity.is_working());
            if cfg.hide_done_after_min > 0 && idle_done && now.duration_since(s.last_event) > done_keep {
                return false;
            }
            now.duration_since(s.last_event) < stale
        });
        let after: usize = self.sessions.iter().map(|s| 1 + s.subs.len()).sum();
        settled || after != before
    }

    pub fn views(&self, cfg: &Config, now: Instant) -> Vec<CrabView> {
        let mut out = Vec::new();
        let quiet_after = Duration::from_secs(cfg.hide_idle_after_s as u64);
        // Stable order (first seen first) so crabs don't jump around; the
        // flashing border is what draws your eye to one that needs you.
        for s in &self.sessions {
            if cfg.hide_idle_after_s > 0 && s.is_quiet(now, quiet_after) {
                continue;
            }
            let mk = |a: &Agent, sub: bool, first: bool| CrabView {
                label: a.label.clone(),
                activity: a.activity,
                phase: now.duration_since(a.since).as_secs_f32(),
                elapsed: a.elapsed(now),
                tasks: a.tasks(),
                color: a.color,
                sub,
                first_of_group: first,
                mascot: mascot_of(&s.src),
                task: a.task(),
                detail: a.detail.clone(),
                goal: a.goal.clone(),
                steps: a.steps_view(),
            };
            out.push(mk(&s.main, false, true));
            if cfg.show_subagents {
                for a in &s.subs {
                    out.push(mk(a, true, false));
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------- persistence
// Sessions are saved to %APPDATA%\crabwatch\sessions.json so restarting the overlay
// (rebuild, reboot, crash) doesn't forget sessions that are open but idle.

#[derive(Serialize, Deserialize)]
struct SavedAgent {
    id: String,
    label: String,
    activity: Activity,
    since: u64,
    work_start: Option<u64>,
    work_end: Option<u64>,
    steps: Vec<Step>,
    #[serde(default)]
    step_texts: Vec<String>,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    detail: String,
    color: usize,
    last_ts: u64,
    last_event: u64,
}

#[derive(Serialize, Deserialize)]
struct SavedSession {
    #[serde(default)]
    src: String,
    id: String,
    name: String,
    main: SavedAgent,
    subs: Vec<SavedAgent>,
    last_event: u64,
    next_color: usize,
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct Clock {
    inst: Instant,
    unix: u64,
}

impl Clock {
    fn now() -> Self {
        Self { inst: Instant::now(), unix: unix_ms() }
    }
    fn to_unix(&self, i: Instant) -> u64 {
        self.unix.saturating_sub(self.inst.saturating_duration_since(i).as_millis() as u64)
    }
    fn to_inst(&self, u: u64) -> Instant {
        self.inst
            .checked_sub(Duration::from_millis(self.unix.saturating_sub(u)))
            .unwrap_or(self.inst)
    }
}

fn sessions_path() -> std::path::PathBuf {
    crate::config::dir().join("sessions.json")
}

fn usage_path() -> std::path::PathBuf {
    crate::config::dir().join("usage.json")
}

fn write_atomic(p: &std::path::Path, data: String) {
    let tmp = p.with_extension("json.tmp");
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

pub fn now_unix() -> u64 {
    unix_ms() / 1000
}

impl Agent {
    fn save(&self, c: &Clock) -> SavedAgent {
        SavedAgent {
            id: self.id.clone(),
            label: self.label.clone(),
            activity: self.activity,
            since: c.to_unix(self.since),
            work_start: self.work_start.map(|i| c.to_unix(i)),
            work_end: self.work_end.map(|i| c.to_unix(i)),
            steps: self.steps.clone(),
            step_texts: self.step_texts.clone(),
            goal: self.goal.clone(),
            detail: self.detail.clone(),
            color: self.color,
            last_ts: self.last_ts,
            last_event: c.to_unix(self.last_event),
        }
    }
    fn load(s: SavedAgent, c: &Clock) -> Agent {
        Agent {
            id: s.id,
            label: s.label,
            activity: s.activity,
            since: c.to_inst(s.since),
            work_start: s.work_start.map(|u| c.to_inst(u)),
            work_end: s.work_end.map(|u| c.to_inst(u)),
            steps: s.steps,
            step_texts: s.step_texts,
            goal: s.goal,
            detail: s.detail,
            color: s.color,
            last_ts: s.last_ts,
            last_event: c.to_inst(s.last_event),
        }
    }
}

impl State {
    pub fn save(&self) {
        let c = Clock::now();
        let saved: Vec<SavedSession> = self
            .sessions
            .iter()
            .map(|s| SavedSession {
                id: s.id.clone(),
                name: s.name.clone(),
                src: s.src.clone(),
                main: s.main.save(&c),
                subs: s.subs.iter().map(|a| a.save(&c)).collect(),
                last_event: c.to_unix(s.last_event),
                next_color: s.next_color,
            })
            .collect();
        if let Ok(json) = serde_json::to_string(&saved) {
            write_atomic(&sessions_path(), json);
        }
        if let Ok(json) = serde_json::to_string(&self.usage) {
            write_atomic(&usage_path(), json);
        }
    }

    pub fn load() -> State {
        let c = Clock::now();
        let sessions = std::fs::read_to_string(sessions_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<SavedSession>>(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|s| Session {
                id: s.id,
                name: s.name,
                main: Agent::load(s.main, &c),
                subs: s.subs.into_iter().map(|a| Agent::load(a, &c)).collect(),
                last_event: c.to_inst(s.last_event),
                next_color: s.next_color,
                src: s.src,
                pending: Vec::new(),
            })
            .collect();
        let usage = std::fs::read_to_string(usage_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Usage>(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        State { sessions, usage, dirty: false }
    }
}

const DEMO_TASKS: [(&str, &str); 26] = [
    ("waiting for a prompt", ""),
    ("why does the solver diverge", ""),
    ("find where thrust is computed", "solver.rs"),
    ("fix the injector pressure drop", "injector.py"),
    ("run the regression suite", "cargo run --release"),
    ("read the CEA docs", "cearun.grc.nasa.gov"),
    ("pintle injector design rules", "pintle injector sizing"),
    ("check the landing page layout", "localhost:3000"),
    ("export the CAD drawing", "left click"),
    ("fill the budget sheet", "budget.xlsx"),
    ("model the engine mount", "fusion create sketch"),
    ("commit the fix", "git commit"),
    ("build the release binary", "cargo build --release"),
    ("make the tests pass", "pytest -q"),
    ("compare sales by region", "sales.sql"),
    ("write the design report", "report.md"),
    ("draw the mission patch", "canvas design"),
    ("plan the overlay work", ""),
    ("survey injector papers", "survey injectors"),
    ("look up the market data", "pulse"),
    ("which chamber pressure to use", "Chamber pressure"),
    ("delete the build folder", "rm -rf build"),
    ("long session, compacting", ""),
    ("fix the nozzle solver", ""),
    ("fix the nozzle solver", ""),
    ("deploy the website", "Bash"),
];

/// One crab per pose, for previewing the sprites.
pub fn demo_views(now_s: f32) -> Vec<CrabView> {
    Activity::ALL
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let cycle = (now_s * 0.25 + i as f32 * 0.37) % 1.0;
            let total = 3 + (i as u32 % 4);
            CrabView {
                label: a.word().trim_end_matches(" ?").trim_end_matches('?').to_lowercase(),
                activity: *a,
                phase: if *a == Activity::Done { (now_s % 14.0) as f32 } else { now_s },
                elapsed: Some(Duration::from_secs(37 + i as u64 * 191)),
                tasks: if i % 3 == 2 { (0, 0) } else { ((cycle * (total + 1) as f32) as u32, total) },
                color: if i % 5 == 4 { 1 + i % 6 } else { 0 },
                sub: i % 5 == 4,
                first_of_group: i == 0,
                mascot: 0,
                goal: "fix the nozzle solver so the regression suite passes".into(),
                steps: demo_steps(i),
                task: DEMO_TASKS[i % DEMO_TASKS.len()].0.to_string(),
                detail: DEMO_TASKS[i % DEMO_TASKS.len()].1.to_string(),
            }
        })
        .collect()
}

fn demo_steps(i: usize) -> Vec<(u8, String)> {
    let names = [
        "Read the solver and its tests",
        "Reproduce the divergence",
        "Fix the time-step limiter",
        "Run the regression suite",
        "Update the docs",
    ];
    let done = i % 5;
    names
        .iter()
        .enumerate()
        .map(|(k, n)| ((if k < done { 2 } else if k == done { 1 } else { 0 }), n.to_string()))
        .collect()
}