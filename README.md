# Jocasta

**Run a team of coding agents from one conversation: each works on its own branch, and nothing lands until it is shown to work and you say so.**

[![A finished thread's review page: Works, the System view, proven findings and the code behind Show code, then a pull request's page kept as a record](docs/media/review-page.gif)](docs/media/review-page.mp4)

<sub>Jocasta 0.2's review windows, recorded in the test VM of [ultron](https://github.com/zhivko-kocev/ultron). [Full-quality video](docs/media/review-page.mp4).</sub>

**Jocasta 0.3.0 in two minutes** ([the terminal demo](docs/demo/0.3.0.gif), [asciinema cast](docs/demo/0.3.0.cast)): a thread starts, its untested push is refused at the door, a host off the list gets the fence's 403, a turn is rewound, and the thread's proof card says what the change can do. The model is a scripted stand-in; everything else is real.

## Why

Coding agents now run for minutes or hours, and one at a time is too slow. Run five in five terminals and you become their dispatcher: you track which one waits on you, which one broke the build, which branch is whose, and you review diffs whose author says "done" without having run anything.

Jocasta gives that job to an agent. You talk to one omp, **the boss**. It turns each request into a **thread**: a separate omp on its own git branch and worktree, which plans first, works, runs your checks and is reviewed. Reviews start with whether the change *works*, every finding comes with a command that proves it, and you write the verdict in your own words. You hear about a thread when it needs you; otherwise it stays out of your way.

It is built on [omp](https://github.com/can1357/oh-my-pi) (oh-my-pi, the coding agent) and adds no code inside it: configuration, a few tools and a background service in its own terminal shell. omp's own features (plan mode, subagents, LSP, compaction, dictation) work as they always do.

> Status: v1 beta. It is used daily on Windows 11. The Linux and macOS builds pass the test suite in CI; on Linux, Jocasta is the default boss of [ultron](https://github.com/zhivko-kocev/ultron), whose test VM recorded the clips below.

## What it is

Jocasta is to agents what a kernel is to processes: it schedules them, gives each its own space, decides what each may do, limits and accounts for it, and offers one stable interface. Each duty below has its own measurement (record 0738); the paths are under `src/kernel/` unless named.

| Duty | A kernel gives processes | Jocasta gives agents | Where it lives |
|---|---|---|---|
| Lock a bad process in | namespaces | the fence (Linux, bubblewrap): only the worktree writable, no network but the allowlist, no logins inside; each thread's class | `fences.rs`, `egress_fence.rs`, `broker.rs`, `fence.rs` |
| Keep processes apart | an address space | a worktree and branch per thread, its own memory scope | `worktrees.rs`, `fence.rs` |
| Schedule | a scheduler | the queue, the running limit, `after`, quota and budget holds, the merge train | `pending.rs`, `thread_start.rs`, `train.rs` |
| Stop and restart | signals | abort, sleep, wake, pause, stop all; threads resume after a restart | `sleep.rs`, `thread_lifecycle.rs`, `wheel.rs` |
| Limits and the bill | limits and accounting | cost cap, loop cap, wall time, day and project budgets, memory scope, the ledger | `cost_cap.rs`, `ledger.rs` |
| Decide "done" | permissions | Allow, the checks and the doors: no push, merge or PR without a passing check on its exact tree; the proof card | `doors.rs`, `checks.rs`, `push_gate.rs`, `allow.rs`, `src/frontier/server/change_surface.rs` |
| A written interface | system calls and a stable ABI | the bridge's tools, a command-line word for each, `docs/abi.md` under contract tests | `bridge.rs`, `tool_specs.rs`, `bridge_wire.rs`, `tests/seams.rs` |
| Stay small | a small kernel | one binary, a footprint budget per OS | `bench/footprint-budget.<os>.json` |
| The log | `/proc` and the log | `status --json`, the board, the journal, `jocasta why`, `jocasta log` | `journal.rs`, `why.rs` |
| Help, not hurt | | measured: the agent with Jocasta against the agent alone on 30 tasks | `evals/` |

## Features

Features marked *0.2* or *0.3* are new in that Jocasta release; earlier releases don't have them.

- **Threads on worktrees, with a boss.** The boss starts, watches and steers threads; it never edits your code itself. Threads run in parallel, each isolated on its own branch, and each starts in omp's plan mode and waits for you to approve its plan. A thread can carry `done_when` commands, and its review runs them.
- **Works-first reviews with proven findings** *(0.2)*. A review runs the project's check first, then the reviewer tries the change (commands for a CLI or library, a headless browser and screenshots for a web UI). A change that doesn't work ends the review at once with one P0 card, before any reviewer spend. Every finding carries a proof, a command and the output it must give, which Jocasta runs itself and keeps only when it reproduces; anything unproven is a question or one of at most three opinions. Notes are checked against the committed code, a change that weakens the tests fails, and design findings are judged against a shipped code-quality rubric.
- **The system view** *(0.2)*. The reviewer draws the system before and after the change, every part anchored to a line of code, plus what the change brings and what it takes away, each with its proof or anchor. The page shows After, with a Before / After switch.
- **Your words, one-click verdict** *(0.2)*. Edit any card, add your own comments and a summary, and press **Polish** (grammar and phrasing only, a local model first) or **To English** before you publish. **Approve**, **Request changes** or **Comment** sends one GitHub review with your kept comments, or votes on Azure DevOps. The diff stays behind a reveal until you ask for it.
- **Native windows that follow your desktop** *(0.2)*. Review pages, the boss's `show` briefs and the board are native windows drawn with [iced](https://iced.rs), on Windows, Linux and macOS. They, the `today` dock and the question box take their colours and font from an optional palette file (ultron writes it from its theme), Tokyo Night without one.
- **The board** *(0.2)*. `jocasta board` (or `w` in the dock) opens a live window of every open thread: its phase, what it runs now, its age, cost against budget, context, last check and its PR's CI. Each phase change is also a line in `notifications.jsonl`, which ultron turns into a phone push.
- **Clean-room checks** *(0.2)*. With Docker running, a check runs on the committed tree only, in a local container that sees no home folder, no host environment and no Docker socket. Other people's pull requests run there or not at all without your OK; your own threads run there once before Finish.
- **The guard.** A shipped rule list stops or asks about destructive commands (force pushes, `reset --hard`, recursive deletes, reading tokens). Merges, PRs and other irreversible steps need a code that you type into a question drawn over your terminal. A push to `main` asks you once per repo.
- **Light defaults.** News stays off until you list feeds, the weekly big-picture review runs only for projects you name, omp's advisor reviews at the end of a turn and interrupts only for blockers, the boss takes a model turn only for thread outcomes, and commit messages try a local model first.
- **`today`.** Beside the boss: what needs you, what's underway, what landed today, your calendar, your model quota and today's spend, your notes, and optional weather and news.
- **Cost in view.** Each thread shows its spend, its peak context, its cache hits and its compactions. A thread warns you at $50, and the tab bar shows today's total. A project's checks run once per git tree state, so an unchanged tree is never tested twice.
- **Briefs on demand.** The boss's `show` draws animated diagrams, code maps and diffs from a spec. `jocasta view <brief-id>` opens a stored brief again, and `jocasta brief open spec.json` lets any agent or script open its own spec the same way; briefs are kept 30 days *(all three 0.2)*.
- **Memory and inbox.** `history_search` lets every agent search past sessions of the same project. GitHub and Azure DevOps reviews and failed pipelines, plus an iCal calendar, appear in `today`.
- **Nothing runs behind your back.** When you close Jocasta, everything it started stops. Threads continue where they left off the next time you open it.
- **Doors, a fence and a proof card** *(0.3)*. Every push, merge and pull request needs a passing check on record for its exact tree, and a secret in the diff refuses them all. On Linux each thread's omp runs fenced: a read-only file system but its worktree, no network but an allowlist (every connection logged on its page), no logins of yours inside. A thread's page says what the change can do: new instructions for agents, new dependencies, changed checks. omp loads no new or changed extension, skill or MCP file without your Allow.
- **A queue that knows your limits** *(0.3)*. Threads wait for room, for each other, for your model quota and for your day's or project's budget; a thread that loops, overspends or runs too long stops and asks. Finishes land one at a time on a merge train, each checked on the trunk it lands on. `jocasta why` says why a thread waits and what moves it.
- **You stay the author** *(0.3)*. `HUMAN.md` tells every agent your taste and the decisions that are yours; a thread asks you those and decides the rest. Mark a part `--mine` and the thread builds around it for you to write; take the wheel to edit a thread's worktree by hand. Each thread has a timeline of its turns you can rewind, and the weekly page counts your decisions, your lines and your calls.
- **A written interface** *(0.3)*. Every command, exit code, variable, file format and bridge message is in [`docs/abi.md`](docs/abi.md) with a version and a sample checked against the code; a platform such as ultron offers its devices through one file, `platform.json`.
- **Windows, Linux and macOS.** One `jocasta` binary with its terminal shell built in; CI tests all three on every push.

## See it

All recorded with Jocasta 0.2 in ultron's test VM, with the placeholder project `acme-api`.

| | |
|---|---|
| [![Review page](docs/media/review-page.gif)](docs/media/review-page.mp4) | **A review, top to bottom.** A finished thread's page: Works (a passed clean-room check, a failed try step), the System view with Before / After and Brings / Takes away, the thread's path, proven findings and the code behind *Show code*; then a pull request's page whose review has ended, kept as a record (no buttons). [Video](docs/media/review-page.mp4) |
| ![A live pull-request review](docs/media/review-pr-live.webp) | **A live pull-request review.** Proven findings with *Show its code*, an opinion in Macedonian and your own comment mixing English and Hebrew, Polish and To English on each card, your own comment box, and the summary with a suggested English wording before Approve / Request changes / Comment. (Drawn by the same renderer offscreen: a live review needs a signed-in model.) |
| [![Brief entrance](docs/media/brief-entrance.gif)](docs/media/brief-entrance.mp4) | **A brief from the boss's `show`.** "Invoice export: how it works now" draws in once when it opens; Play walks the pipeline node by node with its caption, then the files changed and the next steps. [Video](docs/media/brief-entrance.mp4) |
| [![The board](docs/media/board.gif)](docs/media/board.mp4) | **The board on workspace 4.** Four threads start one after another; each row fades in with its phase, age and budget, under a header with open threads, running checks and today's spend. [Video](docs/media/board.mp4) |
| [![Theme switch](docs/media/theme-switch.gif)](docs/media/theme-switch.mp4) | **Following the desktop.** The same brief under ultron's themes, among them Nord, Catppuccin Latte and Tokyo Night: the window takes the desktop's colours and font. [Video](docs/media/theme-switch.mp4) |
| ![The boss pane with today docked, in Nord](docs/media/boss-dock-nord.webp) | **The boss and `today`.** Threads in the sidebar, the boss pane, and `today` naming what's missing in red (here: omp and gh not signed in); the question box asks you to type its code before Stop everything. |

## How a thread runs

```mermaid
flowchart LR
  A[You ask the boss,<br/>or press Ctrl+B Alt+N] --> B[New branch and worktree,<br/>omp in plan mode]
  B --> C{You approve<br/>the plan}
  C --> D[The thread works,<br/>runs the project's checks]
  D --> E[Review: does it work,<br/>then proven findings]
  E --> F{Finish: merge<br/>or open a PR}
  F --> G[Worktree removed,<br/>the thread lands]
```

While threads work, you keep talking to the boss. It tells you when one needs you (a plan to approve, a question, a review that is ready) and otherwise stays quiet.

## Requirements

- **Windows 11, Linux (x64) or macOS (Apple silicon).** Windows 11 is in daily use; the Linux and macOS builds pass the test suite in CI.
- **[omp](https://github.com/can1357/oh-my-pi)** on your PATH and signed in to a model provider: run `omp`, then `/login`. Use the newest omp release that is at least 7 days old (0723): Jocasta isn't pinned to one, a weekly check against the newest omp reports what breaks before that release is old enough, and this release was last checked with omp 19.6.1 (0766). Jocasta names no model: the boss and threads use your omp model roles, and a `--heavy` thread uses your `slow` role.
- The terminal shell needs no install: it is built into `jocasta`.
- **git**, version 2.54 or newer for the push check.
- **[mise](https://mise.jdx.dev)**: installs Jocasta on Linux and macOS. On every system, setup pins gh with it, and each project can have its own check and test tasks.
- **On Linux and macOS:** a terminal that sends Alt and Shift keys through the kitty keyboard protocol: foot, kitty, WezTerm or Ghostty. **On Linux** also `notify-send` (libnotify) for notifications and `xdg-open` (xdg-utils) to open links and screenshots.
- **Optional:** Docker, for clean-room checks *(0.2)*; without it they are reported as not possible and your own threads still finish.

When something here is missing, Jocasta says so once at start, in a notification and in red at the top of `today`.

## Install

### Windows

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/zhivko-kocev/jocasta/main/scripts/install.ps1 | iex
```

This installs to `%LOCALAPPDATA%\Programs\jocasta\` and adds that folder to your user PATH. The download is checked against a checksum committed in this repository. To upgrade, run the same command again, then close Jocasta and open it again.

### Linux and macOS

```sh
mise use -g github:zhivko-kocev/jocasta
```

mise downloads the latest release for your system, checks GitHub's build attestation of the archive, and puts `jocasta` on your PATH. To upgrade, run `mise upgrade`; a running Jocasta keeps the old build until you close it and open it again.

Without mise, `curl -fsSL https://raw.githubusercontent.com/zhivko-kocev/jocasta/main/scripts/install.sh | sh` installs to `~/.local/lib/jocasta/` (set `JOCASTA_INSTALL_DIR` for another folder) and adds it to your PATH in your shell's rc file, so open a new terminal afterwards; the download is checked against a checksum committed in this repository, and running the same command again upgrades.

On [ultron](https://github.com/zhivko-kocev/ultron), Jocasta is already installed and set up: it is the boss on workspace 1, its review windows open on workspace 2 and the board on workspace 4.

To install a build of your own instead, run `mise run build` in this repository, then `JOCASTA_INSTALL_FROM="$PWD/dist" sh scripts/install.sh`.

## First run

**1. Set up.** Open a new terminal, then run:

```sh
jocasta setup
```

Setup connects Jocasta to omp. It writes Jocasta's tuned omp files (settings, keys, language servers and a skill) over yours in `~/.omp/agent`, keeping a copy of each file it replaces; your logins, sessions and memory aren't touched. On Windows it also adds a Windows Terminal colour scheme. **Each change is shown as a diff and written only after you type `y`.** Run it again after each upgrade. Anything it writes, `jocasta uninstall` takes back out, and your own files come back.

**2. Add your projects.** A project is a git repository. Add one at a time:

```sh
jocasta project add ~/code/acme-api        # Linux and macOS
jocasta project add C:\code\acme-api       # Windows
```

You can also have Jocasta watch a folder in `~/.jocasta/agent/projects.yaml`. It then picks up every repository in that folder:

```yaml
version: 1
roots:
  - path: /home/you/code   # on Windows: C:/code
    depth: 1               # how many folder levels to look into
    ignore: [archive]      # optional
```

To check what Jocasta found, run `jocasta project list`.

**3. Open Jocasta.**

```sh
jocasta
```

This opens Jocasta's session. The boss is on the left, and `today` is docked on the right. Each project and each thread gets its own workspace (Alt+1…9 switch between them). If omp isn't signed in yet, type `/login` in the boss pane; a red line at the top of `today` names anything else that is missing and how to fix it.

**4. Start a thread.** Tell the boss what you want, for example "in acme-api, add retries to the HTTP client". You can also press **Ctrl+B, then Alt+N**, pick the project and write a brief. Either way:

1. The thread opens in a new workspace and writes a plan. Read it and approve it in that pane.
2. It works. `today` shows its state, time, cost and context use.
3. When it's done, you get a notification, and its review page opens in a window of its own.
4. Press **Ctrl+B, then Alt+F** to finish it. Choose Merge or PR, then type the three-letter code that the question shows.

## Using it

### Keys

| Keys | What they do |
|---|---|
| Ctrl+B, then Alt+N | Start a new thread (pick a project, write a brief) |
| Ctrl+B, then Alt+F | Finish the focused thread: merge it or open a PR |
| Ctrl+B, then Alt+R | Ask for a review of the focused thread's commits |
| Ctrl+B, then Alt+S | Stop the focused thread's current run |
| Ctrl+B, then Alt+W | Take the wheel: pause the focused thread so you can edit its worktree by hand; press it again to resume, and the thread is told which files you changed |
| Ctrl+B, then Alt+Q | Quit Jocasta (it asks first if threads are working) |
| Alt+1 … Alt+9 | Switch workspaces (Alt+1 is the boss) |
| Alt+[ and Alt+] | Move between agents |
| Hold Right Ctrl | Talk to the boss from anywhere in Windows. omp transcribes your speech on your machine, and the text is sent when you let go |
| Ctrl+B, then Alt+T, or a click in `today` | Give `today` the keys: ↑↓ pick a row, Enter goes to it, f, s, r, n Finish, Stop, Review, New; b Brief, w Board; Esc gives them back. In a narrow window `today` opens over the boss pane until Esc |

Questions that need your permission appear in front of whatever you're doing, drawn over your terminal. To allow, type the code it shows. Esc denies, and so does no answer within 2 minutes.

### Commands

| Command | What it does |
|---|---|
| `jocasta` | Open the work surface, starting Jocasta's server if needed |
| `jocasta setup` | Show and apply Jocasta's changes to omp, mise and (on Windows) Windows Terminal |
| `jocasta setup --yes` | Apply them without asking (for install scripts); the list is still printed |
| `jocasta setup --refresh <file>` | Put `jocasta.json` or `mcp.json` back to the shipped version, keeping a backup |
| `jocasta project list \| add <path> \| remove <name or id>` | Manage projects |
| `jocasta thread new <project> "<brief>" [--done-when "<cmd>"] [--heavy] [--whenever] [--when away] [--path <glob>] [--mine <name>] [--budget <usd>] [--after <thread>]` | Start a thread from the command line (`--when away` keeps it for the night shift, while your platform says you're away; `--whenever` lets your other waiting starts go first; a heavy start waits while every account's 5-hour window is at 85% or more); `--path` keeps its changes inside the globs, `--mine` names a part you write yourself (it builds around it and waits for you); `--budget` stops it at that many dollars, `--after` starts it once that thread is merged |
| `jocasta thread new <project> --from <unit> [--set <name>=<value>]...` | Start a thread from a unit you wrote: a start you reuse, kept as a YAML file with `{{name}}` places that `--set` fills; `jocasta thread units <project>` lists them |
| `jocasta thread list \| status \| send \| stop \| finish` | Inspect and steer threads (`send`, `stop` and `finish` ask for your permission) |
| `jocasta worktree leftover \| remove <path>` | List or remove leftover worktrees |
| `jocasta view <brief-id>` | Open a stored brief or review page in its own window *(0.2)* |
| `jocasta brief open <spec.json \| ->` | Check a `show` spec as the boss's `show` does and open it in a window *(0.2)* |
| `jocasta board` | Open the board *(0.2)* |
| `jocasta today`, `jocasta ps`, `jocasta top` | Print today, list the threads, open the board *(0.3)* |
| `jocasta why <thread>` | Say why a thread waits and what moves it *(0.3)* |
| `jocasta usage [--days <n>]` | Say where the last days' spend went, each part at 10% or more with what to change, and how heavy each project's context files are *(0.4)* |
| `jocasta log [-f] [--thread <id>] [--kind <kind>]` | Print the journal, one line per event, even with Jocasta closed *(0.3)* |
| `jocasta try <project> "<what if>" [--n 1..3]`, `jocasta try graduate <sketch>` | Try an idea as a quick sketch (no plan, no review, $2 at most, never merged; asks for your permission), and turn a good one into a real thread *(0.3)* |
| `jocasta note`, `remind`, `inbox done`, `worklog`, `review big-picture`, `lesson` | Do what the boss's tools do, without asking the boss; each asks for your permission first *(0.3)* |
| `jocasta diagnose` | Collect state and logs, and open a read-only omp to find what's wrong |
| `jocasta status --json` | Print whether Jocasta runs, what needs you, today's spend and the open threads as one JSON line (for status bars) |
| `jocasta uninstall` | Remove everything install and setup added, after one confirmation |
| `jocasta --version` | Print Jocasta's and omp's versions |

The [manual](https://github.com/zhivko-kocev/jocasta/blob/main/docs/manual.md#commands) has every flag and exit code.

## Configuration

| Path | What's there |
|---|---|
| `~/.jocasta/agent/jocasta.yaml` | Jocasta's settings: port, quiet hours, weather, GitHub, Azure DevOps, calendar, news, clean-room checks |
| `~/.jocasta/agent/projects.yaml` | Your projects and watched folders |
| `%LOCALAPPDATA%\jocasta\data` (Windows), `~/.local/share/jocasta/data` (Linux), `~/Library/Application Support/jocasta/data` (macOS) | Data and logs (`logs/jocasta-YYYY-MM-DD.log`, kept for 7 days) |
| `~/.omp/agent/` | omp's own config, which setup edits only with your `y` |
| `AGENTS.local.md` in a project | Private notes that every agent in that project reads (keep it gitignored) |
| `~/.jocasta/agent/HUMAN.md`, `HUMAN.md` in a project | What every agent should know about you: your taste, the rules you break on purpose, what you do by hand, how to ask you, the decisions that are yours. Threads follow it; reviewers don't raise what you settled there, nor a line you mark `deliberate:` (optional; a project's file counts once it is on trunk) |
| `~/.jocasta/agent/boss.yml`, `pane.yml` | Your own omp settings for the boss and for every project and thread pane (optional) |
| `~/.jocasta/agent/palette.json` | Colours that replace Jocasta's Tokyo Night by name, read at start and again when the file is rewritten (optional; ultron writes it from its theme) |
| `~/.jocasta/agent/platform.json` | What your machine offers Jocasta (a secret store, whether you're at the desk, and more), written by your platform, never by Jocasta (optional; ultron writes it). Jocasta runs only the commands it names; a new or changed one waits for your Allow before anything starts, and `jocasta diagnose` lists its devices. With a secret store in it, `jocasta setup` saves your calendar, Gmail and Jira secrets there on Linux too |

The omp settings setup installs carry the author's model roles, all Anthropic models. With another provider omp falls back to your default model. To choose your own models (or any other omp setting) durably, put them in `~/.jocasta/agent/boss.yml` for the boss and `~/.jocasta/agent/pane.yml` for every project and thread pane, for example `modelRoles: {default: openai/gpt-5.5}`. Jocasta loads them after its own settings and before the guard, so `jocasta setup` never overwrites them and the guard still has the last word.

Every key, its default and its range is in the [manual's Config section](https://github.com/zhivko-kocev/jocasta/blob/main/docs/manual.md#config).

## Safety: what to know

The guard stops honest mistakes. It is not a security boundary; the doors and the fence are. Jocasta's guard is a list of command patterns that omp blocks or asks about. It catches the usual ways to lose work or leak a login, but **it is pattern matching, not a sandbox.** A script the agent writes and then runs, a command hidden in an unusual form, or code run through omp's `eval` tool can get past it. The doors hold wherever Jocasta runs: nothing is pushed, merged or opened as a pull request without a passing check on its tree or your Allow. The fence runs only on Linux with `bubblewrap` and only around threads: the boss and project panes, and every pane on Windows and macOS, run as you, with your logins. Treat the guard as a seatbelt, and read each plan before you approve it.

omp's `/share` inside Jocasta stays on your machine. In an omp outside Jocasta, it uploads the whole conversation.

The [manual](https://github.com/zhivko-kocev/jocasta/blob/main/docs/manual.md#what-the-guard-doesnt-stop) lists exactly what the guard stops and what it can't.

## Develop

You need [mise](https://mise.jdx.dev); it installs the pinned toolchain (Rust, Bun and the cargo tools). Jocasta is written in Rust, its windows are drawn with [iced](https://iced.rs), and the docs and config checks are TypeScript run with Bun.

```sh
mise trust mise.toml
mise install --locked
mise exec -- bun install --frozen-lockfile
mise run check                              # lint, type checks and every test
mise run build                              # release build into dist/
```

[CONTRIBUTING.md](CONTRIBUTING.md) covers how to propose a change, the decision records, the placeholder-names rule and releases; the [manual's development section](https://github.com/zhivko-kocev/jocasta/blob/main/docs/manual.md#development) has the details.

## Docs

- **[The manual](https://github.com/zhivko-kocev/jocasta/blob/main/docs/manual.md):** everything setup writes, `today` row by row, every config key, the guard's rules, and the Linux and macOS differences.
- **[`docs/abi.md`](docs/abi.md):** Jocasta's written interface, for scripts and platforms that build on it.
- **[CHANGELOG.md](CHANGELOG.md):** what each release brought.
- **[`docs/decisions/`](https://github.com/zhivko-kocev/jocasta/tree/main/docs/decisions):** why each behaviour is the way it is, with one record per decision.
- **[`docs/plan.md`](https://github.com/zhivko-kocev/jocasta/blob/main/docs/plan.md):** the design and the vision behind it.
- **[DESIGN.md](DESIGN.md):** the look: colours, type and motion.

## Credits

- [herdr](https://github.com/herdrdev/herdr) (Apache-2.0, no longer used; 0683): the shell was a fork of it until phase 6. The vendored [portable-pty](https://github.com/wezterm/wezterm/tree/main/pty) (MIT) with its ConPTY patches, and [alacritty_terminal](https://github.com/alacritty/alacritty) (Apache-2.0), make the shell's terminals.
- [oh-my-pi](https://github.com/can1357/oh-my-pi) (MIT): the agent in every pane, and dictation with its local Parakeet TDT 0.6B v3 model.
- [ratatui](https://github.com/ratatui/ratatui) (MIT): `today` and the questions.
- [iced](https://github.com/iced-rs/iced) (MIT): the review, brief and board windows.
- [Ponytail](https://github.com/DietrichGebert/ponytail) (MIT): in `config/ponytail.md`.
- News headlines come from [brutalist.report](https://brutalist.report), and weather from [Open-Meteo](https://open-meteo.com) (CC BY 4.0).

## License

MIT. See [LICENSE](LICENSE).
