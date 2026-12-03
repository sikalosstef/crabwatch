# Crabwatch

A tiny always-on-top pixel-crab overlay for **Claude Code** on Windows.

One crab per Claude Code session, plus coloured crabs for its subagents. Each crab shows:

- **what it is doing**, with a different drawing for each kind of tool (Excel, CAD, git, tests, web search, browser, …)
- **what it is touching**: the file, command or search query
- **what problem it is on**: the current task-list step, or the prompt you gave it
- **progress** through its task list, and **how long** it has been working
- a flashing border when it is **done**, **asks you something**, needs **permission**, or hits a **usage limit**

Crabs vanish when nothing is happening and come back as soon as a session does something.

![every pose](docs/poses.png)

The overlay is about 10 MB of RAM and uses almost no CPU: one layered Win32 window drawn
in software, written in Rust.

> Unofficial fan project. Not affiliated with or endorsed by Anthropic.

## Install

1. Download **`crabwatch.exe`** from the [latest release](../../releases/latest).
2. Run it. Windows SmartScreen may warn about an unknown app, because the exe isn't
   code-signed. Click **More info → Run anyway**.
3. Answer **Yes** when it asks to install. That:
   - copies itself to `%LOCALAPPDATA%\crabwatch\`
   - adds async hooks to `~/.claude/settings.json`, after saving a backup next to it
   - starts it with Windows
4. **Restart any open Claude Code sessions**, because hooks load when a session starts.

That's it. A crab appears in the corner whenever a session is working. Right-click the
crab in the tray for options, or open **Settings** to pick the screen, corner, size,
opacity and more. The settings take effect immediately.

To uninstall, go to tray → Settings → Claude Code → **Remove hooks**, quit from the tray,
and delete `%LOCALAPPDATA%\crabwatch` and `%APPDATA%\crabwatch`.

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

## How it works

Claude Code runs `crabwatch hook` asynchronously for each event (tool use, prompt,
subagent start/stop, stop, notifications, …). The hook trims the event JSON and sends
it to `127.0.0.1:47811` over UDP, then exits. It never blocks Claude Code, and nothing
leaves your machine. If the overlay isn't running, the message is simply dropped.

Settings are in `%APPDATA%\crabwatch\config.json`, and open sessions are remembered in
`sessions.json` next to it.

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

Pushing a `v*` tag builds `crabwatch.exe` on GitHub Actions and attaches it to a release.

## License

MIT
