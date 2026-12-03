<p align="center">
  <img src="assets/crabwatch.png" width="112" alt="Crabwatch icon">
</p>

<h1 align="center">Crabwatch</h1>

<p align="center">
  A tiny always-on-top pixel-art overlay that shows what your AI coding agents are doing.<br>
  <b>Claude Code</b> (crab) &middot; <b>Codex CLI / ChatGPT</b> (octopus) &middot; <b>Gemini CLI</b> (cat)
</p>

<p align="center">
  <a href="https://github.com/sikalosstef/crabwatch/releases/latest"><img src="https://img.shields.io/github/v/release/sikalosstef/crabwatch?color=D97757&label=download" alt="latest release"></a>
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-34B98F" alt="platforms">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-7D8CF2" alt="MIT license"></a>
</p>

![crab, octopus and cat](docs/mascots.png)

One creature per session, plus coloured ones for its subagents. Each one shows:

- **what it is doing**, with a different drawing for each kind of tool (Excel, CAD, git, tests, web search, browser, …)
- **what it is touching**: the file, command or search query
- **what problem it is on**: the current task-list step, or the prompt you gave it
- **progress** through its task list, and **how long** it has been working
- a flashing border when it is **done**, **asks you something**, needs **permission**, or hits a **usage limit**
- **hover over a creature** to see its goal and every step of its plan: done, in progress, or still to do

Crabs vanish when nothing is happening and come back as soon as a session does something.

![every pose](docs/poses.png)

![hover panel](docs/hover.png)

Written in Rust and drawn in software. On Windows the overlay uses about 10 MB of RAM
and almost no CPU.

> Unofficial fan project. Not affiliated with or endorsed by Anthropic.

## Install

Pick one:

**A. Ask your AI to do it.** Paste this into Claude Code (terminal or the desktop app's
Code tab), Codex or Gemini CLI:

> Install Crabwatch from https://github.com/sikalosstef/crabwatch by following the
> "For AI assistants" section of its README.

**B. One line in a terminal:**

```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/sikalosstef/crabwatch/main/install.ps1 | iex
```

```sh
# macOS / Linux
curl -fsSL https://raw.githubusercontent.com/sikalosstef/crabwatch/main/install.sh | sh
```

**C. By hand (Windows):** download **`crabwatch.exe`** from the [latest release](../../releases/latest)
and run it. Windows SmartScreen may warn about an unknown app, because the exe isn't
code-signed. Click **More info → Run anyway**, then answer **Yes** when it asks to install.

Installing:
- copies the program to `~/.crabwatch/` (`%USERPROFILE%\.crabwatch\` on Windows)
- adds observer hooks for every agent it finds, after saving a backup of each file:
  - Claude Code: `~/.claude/settings.json`
  - Codex CLI: `~/.codex/hooks.json`
  - Gemini CLI: `~/.gemini/settings.json`
- starts Crabwatch when you log in and whenever an agent session starts

Afterwards, **restart open agent sessions**, because hooks load when a session starts.
**Codex** asks you to approve new hooks once: run `/hooks` inside Codex.

Right-click the tray icon for options, or open **Settings** to pick the screen, corner,
size, opacity and more. The settings take effect immediately.

To uninstall, go to Settings → Claude Code → **Remove hooks**, quit the overlay, and delete
`~/.crabwatch`.

### macOS and Linux

Everything matches Windows, with these differences:
- There is no tray icon. Open the settings with `~/.crabwatch/crabwatch settings`, or turn
  click-through off and double-click the overlay. **Quit the overlay** is in Settings →
  Behaviour.
- The hover panel needs click-through **off**, because a click-through window gets no mouse
  position on these systems.
- Linux runs it through X11 or XWayland: pure Wayland doesn't let apps place their windows
  or keep them on top.
- The Mac and Linux builds compile on GitHub for every release but haven't been tested on
  real machines yet. Reports welcome.

## For AI assistants

Steps to install Crabwatch for the user. Ask the user before downloading, and report each
result.

**macOS / Linux:** run `curl -fsSL https://raw.githubusercontent.com/sikalosstef/crabwatch/main/install.sh | sh`,
then check that `~/.crabwatch/crabwatch` exists and a `crabwatch` process is running.

**Windows** (PowerShell):

1. Download the latest release exe:
   ```powershell
   $tmp = Join-Path $env:TEMP 'crabwatch-setup.exe'
   Invoke-WebRequest https://github.com/sikalosstef/crabwatch/releases/latest/download/crabwatch.exe -OutFile $tmp -UseBasicParsing
   ```
2. Stop any running copy and install. This copies the exe to `%USERPROFILE%\.crabwatch`
   and adds hooks to the agents' config files (backups are written next to them):
   ```powershell
   Get-Process crabwatch -ErrorAction SilentlyContinue | Stop-Process -Force
   Start-Process $tmp -ArgumentList install -Wait -NoNewWindow
   ```
3. Start the overlay:
   ```powershell
   Start-Process "$env:USERPROFILE\.crabwatch\crabwatch.exe"
   ```
4. Verify: `%USERPROFILE%\.crabwatch\crabwatch.exe` exists, a `crabwatch` process is
   running, and `~/.claude/settings.json` has hooks whose command contains
   `crabwatch.exe hook`.
5. Tell the user to restart their open agent sessions. If Codex is installed, also tell
   them to approve the hooks with `/hooks` inside Codex.

Install into `%USERPROFILE%\.crabwatch`, not AppData. When a Store-packaged app (like the
Claude desktop app) runs a program, Windows redirects that program's AppData writes into
the app's private storage, where other programs can't find them.

## What the crabs mean

| Pose | Meaning |
|---|---|
| lightbulb | thinking |
| paper + glasses | reading / searching files |
| hard hat + wrench | editing code |
| terminal | running commands |
| spinning globe | reading a web page |
| magnifying glass | web search |
| browser window + pointer | driving a browser |
| monitor + mouse | computer use |
| green spreadsheet | Excel / sheets / CSV |
| spinning wireframe | CAD / 3D (Fusion, Blender, …) |
| branch graph | git |
| gears | building / installing |
| bubbling flask | running tests |
| bar chart | data, SQL, notebooks, market data |
| quill + page | writing docs (md, docx, pdf, …) |
| rainbow brush | design / images |
| clipboard | updating its task list |
| headphones + signal | delegating to subagents |
| lightning | other (MCP) tools |
| yellow `?` bubble | asking you a question |
| orange `!` bubble | waiting for permission |
| purple spiral | compacting context |
| check + confetti, then Zzz | done |
| empty battery | usage / rate limit reached |
| fire | API error |

Long text under a crab scrolls. The progress bar counts task-list steps. With no task
list it shows an animated "busy" bar. Crabs hide after 20 s with nothing happening
(tray → *Hide when nothing happens*). Questions, permission prompts and limits always
stay visible.

The overlay floats above normal and borderless-fullscreen apps. Games in *exclusive*
fullscreen mode own the display, and no overlay can draw over them.

## Usage limits

For Claude, a small card with an hourglass shows how much of your **5-hour** window is
used and when it resets. The **weekly** limit appears once it passes 75% (adjustable).
Claude Code only shares these numbers with its *status line*, which Crabwatch installs.
That works in terminal Claude Code. The desktop app doesn't run status lines, so the
card stays hidden there.

## How it works

Each agent runs `crabwatch hook` (`hook codex`, `hook gemini`) for every event: tool
use, prompt, subagent start/stop, stop, notifications, and so on. The hook trims the
event JSON and sends it to `127.0.0.1:47811` over UDP, then exits within milliseconds.
Nothing leaves your machine. Codex and Gemini events and tool names are translated to one
shared vocabulary, so every mascot gets the same poses. If the overlay isn't running, a
session start launches it.

Settings are in `%USERPROFILE%\.crabwatch\config.json`, and open sessions are remembered
in `sessions.json` next to it.

## Build from source

Needs Rust 1.85+ on Windows.

```powershell
cargo build --release
.\target\release\crabwatch.exe install
```

| Command | What it does |
|---|---|
| `crabwatch` | overlay + tray icon |
| `crabwatch settings` | settings window |
| `crabwatch install` / `uninstall` | add / remove the Claude Code hooks |
| `crabwatch simulate` | play a fake 60 s session on the overlay |
| `crabwatch preview out.png` | render every pose to a PNG |
| `crabwatch make-icon assets/crabwatch.ico` | regenerate the app icon |

Pushing a `v*` tag builds `crabwatch.exe` on GitHub Actions and attaches it to a release.

## License

MIT
