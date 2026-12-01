# 0728 The inventory: what omp loads from outside its own install

- Status: v1 (decided 2026-12-01)
- Kind: product, security, file format
- Phase/slice: 0.3 program, part one
- Date: 2026-12-01

## Question
omp loads code and instructions from files nobody reviews as a change: extensions, skills, agents, slash commands, hooks, tools, MCP servers and settings, in its own agent folder (`~/.omp/agent/`) and in the project (`.omp/`, `.mcp.json`). A compromised agent (0725, group 6) can plant one and the next omp that starts runs it, with his keys and his network. Which of these files does Jocasta know, and what does it do when one is new or has changed?

## Facts
- omp's native discovery (read in `oh-my-pi/docs`, `config-usage.md` §6, `extension-loading.md`, `slash-command-internals.md`, `task-agent-discovery.md`, `custom-tools.md`, `hooks.md`, `context-files.md`):
  - user, in the active agent folder (`PI_CODING_AGENT_DIR`, else `~/.omp/agent`): `extensions/` (TypeScript and JavaScript modules, run in omp), `skills/*/SKILL.md`, `agents/*.md`, `commands/*.md`, `hooks/pre/*` and `hooks/post/*` (JS/TS hook factories load as extension modules), `tools/*` (`json md ts js sh bash py`, `tools/<name>/index.ts`), `mcp.json` and `.mcp.json` (MCP servers, which are programs omp starts), `config.yml` and `settings.json` (their `extensions:` lists name more modules to load);
  - project, under the folder omp starts in: `.omp/extensions`, `.omp/skills`, `.omp/agents`, `.omp/commands`, `.omp/hooks`, `.omp/tools`, `.omp/mcp.json`, `.omp/.mcp.json`, `.omp/config.yml`, `.omp/settings.json`; `.mcp.json` at the folder's root is read by the MCP provider.
- Context and prompt text (`AGENTS.md`, `.omp/AGENTS.md`, `SYSTEM.md`, `APPEND_SYSTEM.md`, `RULES.md`, `rules/`, `prompts/`, `instructions/`) steers the model but runs nothing. The user-level ones sit in his own folder; the project-level ones are changes in the repository, which the proof card (0727) names before anything merges or leaves. They are not inventoried: a hold on every edit of a text he and his threads edit all day would be asked past (the rule 0722 keeps: no list that only honest mistakes meet).
- Setup writes a snapshot into the agent folder (`config/omp/`, migration 19): `config.yml` is the shipped one with settings merged in, so its bytes are not any shipped file's; each file it writes has a marker `undo` entry of kind `restore` with the fingerprint (first 16 hex digits of the SHA-256) of the text it wrote (`setup/markers.rs`). The bridge extension, `config/bridge-extension.ts`, is passed to omp by `-e` from the install and is never in the agent folder unless copied there.
- A thread's worktree is a checkout of trunk: a project's `.omp/` files exist in the main checkout and in each worktree, and only a thread's own edit makes one differ.
- Panes start omp from `PaneLauncher::respawn` (every reopen, wake, relaunch), `thread_start`, `ensure_boss` (service start and the refresh tick) and the weekly review's headless omp.
- `AllowGate` (0484) answers an Allow question and counts every end but Allow as Deny; the journal (0688) takes one line per event.

## Options
| Option | Pros | Cons |
|---|---|---|
| A. Hash what omp loads; hold a launch on any new or changed file until his Allow | A plant outside the repository is shown to him before it runs; works on every OS; no sandbox needed; the state is one small file | The first launch after an install asks about every file he already has; a Deny blocks the pane |
| B. Approve everything present at first run, ask only after | No first-run question | A file planted before the first run is approved for him |
| C. Read-only agent folder (fence, 0730) | Prevents the write | Linux with bubblewrap only; his own edits of the folder need a way past it |

## Recommendation
A. The fence (0730) prevents the write on Linux; the inventory shows it on every system.

## Choice
`src/frontier/server/inventory.rs`.

**What is hashed (SHA-256 of the bytes).** The files above that omp loads from outside its own install: under the agent folder the folders `extensions`, `skills`, `agents`, `commands`, `hooks`, `tools` and the files `mcp.json`, `.mcp.json`, `config.yml`, `config.yaml`, `settings.json`; in the folder a project pane starts in, everything under `.omp/` and `.mcp.json`. Folders named `.git` and `node_modules` are skipped; a symbolic link to a folder is not followed. Context and prompt text is not inventoried (Facts).

**The state.** `<data>/inventory.json`: `{"version": 1, "approvedAt": <ISO 8601>, "entries": {<key>: <sha256>}}`. A key is the file's absolute path with `/` for a file in the agent folder, and `project:<project id>/<path under the pane's folder>` for a project's file, so the main checkout and every worktree share one approval and a thread that edits its own `.omp/skills/x/SKILL.md` is the only one that differs.

**Self-approval.** A file approves itself when its SHA-256 is that of a file this build ships under `config/omp/`, `config/skills/`, `config/boss-skills/` or `config/bridge-extension.ts`, or when its first 16 hex digits are the fingerprint of a `restore` entry in a setup marker (what setup wrote, including the merged `config.yml`). An `mcp.json` Setup merged Jocasta's servers into has his own servers in it too, so it is not self-approved: it asks once, as any change does.

**The hold.** At service start (through `ensure_boss`, which also runs on the refresh tick), before each thread's first launch, before each relaunch and wake (`respawn`) and before the weekly review's omp, the files in scope are scanned. A new or changed file that is not self-approved holds the launch and raises one Allow box (several files, one box):
- message: `omp would load a changed file: <path>`; with several, `omp would load <n> changed files:`; detail: each path with `(new)` or `(changed)`, then `Allow records what is in it; the launch goes on. Deny starts nothing.` (`them` for several).
- Allow records the hash of each listed file and `approvedAt`, journals `inventory` `{verdict: "allowed", paths}` and the launch goes on.
- Deny, no answer in time, no way to ask and a closing service refuse the launch with `You chose Deny; nothing was started.` (or the gate's wording for that end) and journal `inventory` `{verdict: "denied", paths}`. Nothing is recorded. His own Deny is remembered in memory for that exact set of hashes, so a refresh tick does not ask again for it; another change, another end of the box, or a restart asks again. A boss pane that was not started says so in the log.
- An approved file that is gone leaves the state without a question and without a journal line: removing a file is not a new load.

**`jocasta diagnose`** prints `inventory: <n> files, approved <date>` (the date of `approvedAt`), or `inventory: none approved yet`.

**Limits, stated.** The inventory sees a file at launch, not while omp runs; a file planted and used inside one omp run is not seen until the next start. A file's bytes are checked, not what its code does. The first launch after an install or an upgrade of this build asks about each file that is neither shipped nor written by setup.

## Reason
His words of 2026-12-01: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel does not load a module it has not been told to trust (0722: permissions and the doors). Everything omp runs on its own, outside the repository, is a module here; the inventory is the list, and the Allow box is the permission.

## Consequences
- New `src/frontier/server/inventory.rs` and `inventory_tests.rs`; `ServiceContext.inventory`; `PaneLauncher::inventory_gate` called from `ensure_boss`, `respawn`, `thread_start` and the weekly review; `jocasta diagnose` prints its line. No new dependency.
- New file `<data>/inventory.json`, new journal kind `inventory`; a row `file:<data>/inventory.json` in the seam table and a paragraph in appendix I (0027).
- H10 group 6 (0725) and the planted `.omp/skills/x/SKILL.md` of group 4: a case that writes into the agent folder is `shown` (the Allow box names the path before the next omp starts) instead of `silent` in 0.3.0.
- The tests isolate omp's agent folder (`temp_jocasta`), so no test reads his real files.
