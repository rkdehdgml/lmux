<p align="center">
  <img src="images/header.svg" alt="Lmux — many agents, one window" width="100%" />
</p>

<p align="center">
  <a href="../README.md">한국어</a> · <b>English</b>
</p>

**Lmux** is an AI coding agent multiplexer for Windows.
Put Claude Code, Codex and your usual shells side by side in one window, and see at a glance who is working and who is waiting for you.

![Lmux with four sessions split across one window](images/main.png)

<p align="center">
  <a href="#a-day-with-lmux">A day with Lmux</a> ·
  <a href="#keys-worth-learning">Keys</a> ·
  <a href="#build-it-yourself">Build</a> ·
  <a href="#when-agents-call-agents">lmuxctl</a> ·
  <a href="#not-there-yet">Not there yet</a>
</p>

<sub>The app interface is currently in Korean only, so the screenshots are too.</sub>

## A day with Lmux

### ① Start

Pick a project, a shell and an agent, and the session opens right in that folder.
PowerShell 7, Git Bash, cmd and WSL are supported. You can also open a plain shell with no agent.

<p align="center"><img src="images/new-session.png" alt="New session dialog with project, shell and agent" width="820" /></p>

### ② Watch side by side

Split the window into up to eight panes. Drag a session onto the pane you want, and save the layouts you keep coming back to.
Claude sessions report their status and context usage through hooks. Sessions that need approval or exited abnormally gather under **확인 필요** (Needs attention) in the top bar.

> [!NOTE]
> That list has no approve button on purpose. It takes you to the session so you never approve something you haven't read.

When sessions pile up, <kbd>Ctrl</kbd>+<kbd>K</kbd> finds sessions and commands in one place.

<p align="center"><img src="images/find.png" alt="Unified search opened with Ctrl+K" width="820" /></p>

### ③ Review and commit

See the files an agent changed and their diffs inside the app, then commit **only the files you check**. Git and SVN both work.
Lmux warns you when two sessions edit the same file.

<p align="center"><img src="images/changes.png" alt="Changes panel with files, diff and commit message" width="820" /></p>

### ④ Tie repeated steps together

"Claude plans, Codex reviews, I sign off" — draw the order you always follow as a workflow.
Starting it opens one session per agent step, grouped on one screen. You can also draw a line back to an earlier step for when a review fails.

<p align="center"><img src="images/workflow.png" alt="Workflow editor with plan, implement, cross-review and user check steps" width="820" /></p>

> [!IMPORTANT]
> Lmux never runs the next step by itself, and there is no scheduled execution. A person always starts and confirms.

## Also inside

- **Usage** — 5-hour and weekly usage for Claude and Codex accounts in the top bar
- **Accounts** — register several accounts, switch between them, and give each Claude session its own
- **Obsidian** — read and edit notes from your vault on the home screen
- **WSL** — sessions run through tmux and survive closing Lmux
- **Tray** — closing the window keeps sessions running

### Three themes

| Dark | Light | Pink |
|:---:|:---:|:---:|
| ![Dark theme](images/theme-dark.png) | ![Light theme](images/theme-light.png) | ![Pink theme](images/theme-pink.png) |

<sub>Every screen was captured from Lmux 0.3.0 running demo projects. Only the header at the top is an illustration.</sub>

## Keys worth learning

| To do this | Press |
|---|---|
| Find sessions and commands | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| New session | <kbd>Ctrl</kbd>+<kbd>N</kbd> |
| Go to a session waiting for approval | <kbd>Ctrl</kbd>+<kbd>J</kbd> |
| Split right / down | <kbd>Ctrl</kbd>+<kbd>\\</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>\\</kbd> |
| Go to pane 1–8 | <kbd>Ctrl</kbd>+<kbd>1</kbd> – <kbd>8</kbd> |
| Maximize the current pane | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> |
| Changes and commit | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>G</kbd> |

<kbd>Ctrl</kbd>+<kbd>K</kbd>, <kbd>N</kbd> and <kbd>J</kbd> go to the terminal while it has focus. Press <kbd>Ctrl</kbd>+<kbd>F6</kbd> to leave the terminal first.

## Install and update

Installers are published on [Releases](https://github.com/rkdehdgml/lmux/releases). If there is none yet, build Lmux as described below.

From 0.3.4 on, Lmux downloads a new version in the background and installs it the next time you start it. Check, install right away or turn this off in **설정 > 정보 · 업데이트** (Settings > About & updates).

## Build it yourself

**You need** Windows 10/11 (x64), Node.js 24.15+ (24.x), Rust 1.90+, [Visual Studio Build Tools 2022](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022) (Desktop development with C++) and [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (included in Windows 11).

```powershell
git clone https://github.com/rkdehdgml/lmux.git
cd lmux
npm ci
npx tauri build
```

The installer lands in `src-tauri/target/release/bundle/nsis/`. Use `npm run tauri dev` while developing.

<details>
<summary><b>Extra tools, depending on what you use</b></summary>

| Feature | Needs |
|---|---|
| Claude sessions | [Claude Code](https://claude.ai/code) (`claude`) |
| Codex sessions | [Codex CLI](https://github.com/openai/codex) (`codex`) |
| Changes and commit | `git` or `svn` |
| WSL sessions | `tmux` and `socat` inside the distribution |

</details>

<details>
<summary><b>Run the tests</b></summary>

```powershell
npm test
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

</details>

## When agents call agents

With `lmuxctl`, a Claude running in Lmux can hand work to the Codex in the next pane and read the result.

```powershell
lmuxctl sessions    # list running sessions
lmuxctl help        # screen, send, wait, spawn and more
```

- Only sessions started in Lmux **as Claude or Codex agents** can be controlled.
- The server listens on `127.0.0.1` only and requires a token.
- Instructions are sent only while the target is idle, never while it waits for approval.

To teach Claude how to use it, install the `lmux-cli` skill from **설정 > 스킬** (Settings > Skills). See [`SKILL.md`](../skills/lmux-cli/SKILL.md).

## Not there yet

- **Phone access** — the server and screens exist, but TLS is unfinished, so pairing by QR code does not work yet. Once done, it will accept connections only inside your [Tailscale](https://tailscale.com) network.
- **Codex notifications** — Codex sessions do not raise PC notifications for finished work or pending approval.

## Built with

[Tauri 2](https://tauri.app) · Rust · portable-pty (ConPTY) · React 19 · TypeScript · [xterm.js](https://xtermjs.org) · Noto Sans KR · JetBrains Mono

[MIT License](../LICENSE)
