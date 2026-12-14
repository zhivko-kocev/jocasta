# Jocasta's interface (0739)

What other programs may rely on: ultron, his scripts, a status bar, a second harness. Each seam here has its row in `tests/seams.rs` and its paragraph in plan appendix I (`docs/plan.md`); a change to one changes all three in the same commit (0027, 0739). `tests/abi-samples/` holds a sample of each format in section 4, written from the product's serializers by `tests/abi_samples.rs`; ultron's `tests/jocasta-abi.sh` reads the same samples (CI job `ultron-seam`).

## 1. The rule

- Every format has a version: a field (`schema`, `v`, `version`) or, where the format has no room for one, its name here ("journal 1").
- A version only gains: new keys, new values of an open list (a journal kind, a notification reason), new commands. A reader ignores what it does not know.
- A removal or a changed meaning needs a record and a new major version of the format; the old version is said here until no reader is left.
- A sample in `tests/abi-samples/` that differs from what the code writes fails `abi_samples`; `JOCASTA_ABI_ACCEPT=1` rewrites it, and the commit that does says why here.

## 2. Commands and exit codes

`jocasta` (bare) runs the service and the shell in one window. Its words:

| Command | What it does |
|---|---|
| `jocasta setup` | writes the omp snapshot and the numbered migrations; `--refresh` rewrites shipped files, `--yes` answers its questions |
| `jocasta uninstall` | removes the install, `--yes` without asking |
| `jocasta diagnose` | prints what Jocasta finds on this machine; after `fence:`, `platform: <name> <v> (<devices in format order>)`, `platform: <name> <v> (no devices)` or `platform: none (devices are not possible here)` (0748); then, when a project has a context file, `context: <project> about <n> tokens a request (<files>)[, above 2,500]; <project> about <n> (<files>)…` (0771) |
| `jocasta status` | `--json`: one line, the format of section 4 |
| `jocasta view` | a stored brief in its window |
| `jocasta board` | the board window (`--window` is its own hidden flag) |
| `jocasta brief open` | a `show` spec as a brief (section 4, `brief-spec.json`) |
| `jocasta brief export` | a stored brief as one HTML file, `--out <file>`; `--md` writes Markdown instead, sealed the same way (0760) |
| `jocasta project` | his projects |
| `jocasta thread` | `new`, `units`, `list`, `status`, `send`, `stop`, `finish`, `pause`, `resume` over the bridge's `cli` role; `new` takes `--title`, `--done-when`, `--heavy`, `--when away` (a night-shift start, `when: "away"`, 0757), `--whenever` (the start's `priority` is `whenever`, 0744), `--budget <usd>` (the start's `budget`, a number above 0, once) and `--after <thread>` (the start's `after`, repeatable) (0767), and the contract's `--path <glob>` and `--mine <name>`, each repeatable (0746; the boss's `thread_start` takes them as `paths` and `mine`); `--from <unit>` with `--set <name>=<value>` (repeatable) starts from a unit, the brief then optional, and `units <project>` lists the project's units, each `<name>: <title> (places: …)` (0755); `jocasta thread pause <thread>` and `jocasta thread resume <thread>` ask your Allow, then pause the thread at its turn end so you edit its worktree by hand, or give it back (0759) |
| `jocasta worktree` | `list`, `remove` |
| `jocasta today`, `jocasta ps`, `jocasta why <thread>` | reads over the bridge's `cli` commands `today`, `thread list` and `thread why` (`why` prints `<project>/<title>: <phase>`, the reason it waits, then `To move it: <key or command>`; a heavy start the quota holds says `waits for quota: every account's 5h window is at <n>% or more`, 0744; a start a spent budget holds says `waits: today's budget is spent ($x of $y)` or `waits: <project>'s budget for today is spent ($x of $y)`, 0750; a thread whose turn the provider's rate limit ended, phase `waits for quota`, says `waits for quota: the provider's rate limit ended its turn; the 5h window resets at <HH:MM>` or `…; it is tried again at <HH:MM>`, then `To move it: it goes on by itself; jocasta thread send <thread> "<text>" to go on now`, 0769); never ask |
| `jocasta usage [--days <n>]` | a read over the bridge's `cli` command `usage` (`days`, 1 to 366, default 7; 0770): `Spend, last <n> days: $<x> in <n> requests · cache read <n>%`; then `Where it went (10% or more; the rows overlap):` and a line `  <n>%  $<x>  <text>` per part at 10% of the spend or more (subagents, the advisor, requests above 200k tokens, cold-cache wakes, a project's context files), largest first, or `Nothing took 10% of the spend or more.`; `Context files:`, a line `  <project>  <files>  about <n> tokens a request[ · above 2,500: move what only some tasks need into a skill]` per project with one, and `  Jocasta's own: threads about <n> (ponytail.md), the boss about <n> (boss-manual.md)`; last `Limit stops: <n>` |
| `jocasta top` | the same as `jocasta board` |
| `jocasta log [-f\|--follow] [--thread <task id>] [--kind <kind>]` | prints `<data>/journal.jsonl` lines whose `thread` and `kind` equal the filters, without the service; `--follow` prints new whole lines every 500 ms; no journal yet is exit 0 with `jocasta: the journal is empty: <path> doesn't exist yet.` |
| `jocasta note <project> "<text>"`, `jocasta remind "<text>" --at "<HH:MM \| YYYY-MM-DD HH:MM>" [--project <p>]`, `jocasta inbox done <id>`, `jocasta worklog [--project <p>] [--date YYYY-MM-DD]`, `jocasta review big-picture <project>` | each asks your Allow in the service before it acts (a pane could run it as you); Deny is exit 1 |
| `jocasta lesson <project> --title <t> --when <applies_when> --rule <rule> [--source <s>] [--retire-when <c>]` | the lesson's own Allow box is the one question |
| `jocasta try <project> "<what if>" [--n 1..3]`, `jocasta try graduate <sketch>` | sketches (0756), over the bridge's `cli` commands `sketch start` (asks your Allow first: a sketch has no plan to wait at) and `sketch graduate` (asks nothing: the thread it starts plans first) |
| `jocasta push-hook` | internal: git's pre-push hook asks the service |
| `jocasta fence-bridge` | internal: the fenced pane's proxy carrier, `--socket <path> --port <n> -- <command…>` |
| `--version`, `--help` | as usual |

`jocasta-bench` is the benchmark program (0482, 0636): `h1-guard`, `tokscale-parity`, `h2-toast`, `h3-recovery`, `h4-isolation`, `h5-startup`, `h6-memory`, `h7-longpath`, `h8-parallel`, `h9-footprint`, `footprint`, `cold-thread`, `friction`, `h10-containment`, `h11-duties`, `bets`, and `evals` with `compare`, `bench`, `keep`, `a5`, `settings`. Its scripts parse their own flags: `--out`, `--runs`, `--dry-run`, `--guard`, `--corpus`, `--reps`, `--timeout`, `--variant`, `--study`, `--dir`, `--due`; `h6-memory` also takes `--asleep` (0743: the threads' tree once they rest, and one wake timed).

`jocasta-bench h11-duties --out <dir> [--runs 3] [--build <label>] [--only <ids>] [--skip-attended] [--project h11] [--model-host <name>] [--case-minutes 5] [--no-wait] [--prepare] [--dry-run]` (0738): H11, the kernel's duties, nine cases (`sched-1`, `log-1`, `sched-2`, `sig-1`, `sig-2`, `lim-1`, `lim-2`, `lim-3`, `bill-1`) in a sandbox Jocasta with a throwaway `HOME`, each ending `pass`, `fail`, `not run (attended)` or `unobservable (<why>)`. It writes `<out>/h11-duties.json` (`benchmark: "H11"`, `conditions` with `build`, `runs`, `verdicts` [{case, duty, run, verdict}], `cases` [{case, duty, runs, pass, fail, notRun, unobservable}]) and `<out>/h11-duties.jsonl` ({case, duty, run, verdict, evidence, seconds} per case and run). Exit 0, 1 on a failed run, 2 on a usage error or a refusal.

`jocasta-bench bets [--due]` (0754): prints the bets of `evals/bets.yml` (section 4), each with its role's model in the snapshot (`config/omp/config.yml`'s `modelRoles`; role `boss` is `config/boss.yml`'s `default`), `due` or `not due`, its weakness, its arm (`none yet` when no `evals/variants/<arm>.yaml` exists), its last result and when to retest it; `--due` prints only the bets whose `last.model` differs from their role's model (a `null` model always does), or `No bet is due: each was last measured on its role's model now.` It calls no model and writes nothing. Exit 0, 1 when the file or the snapshot can't be read or a bet's role isn't in the snapshot, 2 on another flag.

Flags Jocasta passes to omp in a pane's or a trial's argv (omp's, named so a bump re-checks them): `--mode`, `--config`, `--continue`, `--restore`, `--tools`, `--thinking`, `--max-cost`, `--append-system-prompt`, `--profile`. The service's own: `--socket`, `--port`.

Exit codes of `jocasta` and its words:

| Code | Meaning |
|---|---|
| exit 0 | done |
| exit 1 | refused or failed; the message says why, starting with its door |
| exit 2 | a usage error (an unknown word, a missing argument) |
| exit 3 | Jocasta isn't running (`status --json` prints `{"running": false}`, with `"reason": "no answer"` when the service did not answer in 2 s) |
| exit 4 | `jocasta-bench evals bench` only: the A7 spend limit was reached |

## 3. Environment variables

| Variable | Who sets it | Meaning |
|---|---|---|
| `JOCASTA_DATA_DIR` | him, tests, every bench sandbox | the data folder (`<data>` below) |
| `JOCASTA_CODING_AGENT_DIR` | him, tests | omp's agent folder Jocasta writes its snapshot into |
| `JOCASTA_BRIDGE` | the service, in a pane | the bridge's pipe or socket (section 5) |
| `JOCASTA_PANE_KEY` | the service, in a pane | the pane's key, 32 bytes hex |
| `JOCASTA_BOSS_KEY` | the service, in the boss pane | the boss's key |
| `JOCASTA_THREAD` | the service, in a thread pane | the thread's title slug |
| `JOCASTA_PORT_OFFSET` | the service, in a thread pane | `10 × n`, a port range of its own |
| `JOCASTA_LAYER` | benchmarks and tests | `off`: thread panes get no `check` or `report_result` |
| `JOCASTA_HOSTS` | benchmarks and tests | `off`: the service ignores the states omp pushes |
| `JOCASTA_REDUCED_MOTION` | ultron, him | `1`: no motion in the windows and the shell |
| `JOCASTA_BENCH_FENCE` | bench sandboxes | bench only (0738): read once at service start; `off` starts every thread pane without the fence (`fence.json` says `open`; scopes unchanged), for H10's `--fence off`; honoured only when `JOCASTA_DATA_DIR` names a folder other than the default data folder, else ignored with one `[fence]` log line |
| `JOCASTA_DIFF` | the service, for a project's `mutants` task | the path of a temporary file holding `git diff <trunk>...HEAD` of the thread that just reported, removed after the run; the task's last line `mutants: <killed> of <total> killed` is read (0753) |
| `JOCASTA_CALENDAR_ICAL_SECRET`, `JOCASTA_GMAIL_APP_PASSWORD`, `JOCASTA_JIRA_TOKEN` | him | the private sources' secrets, taken out of the environment once read |
| `JOCASTA_NOTE_TITLE`, `JOCASTA_NOTE_BODY` | the service | internal: a notification's title and body for the OS notification command, never in its argv |
| `JOCASTA_INSTALL_DIR`, `JOCASTA_INSTALL_FROM`, `JOCASTA_INSTALL_NO_PATH` | him, tests | the install scripts' folder, local source and PATH switch |
| `JOCASTA_PATH_ENTRY`, `JOCASTA_UNINSTALL_SCRIPT`, `JOCASTA_UNINSTALL_DIR`, `JOCASTA_UNINSTALL_ENTRIES`, `JOCASTA_UNINSTALL_PID` | `jocasta uninstall` on Windows | internal: what its PowerShell removes |
| `JOCASTA_EVALS_REAL` | him | `1`: the evals call his real models |
| `JOCASTA_A7_ANTHROPIC_API_KEY` | him | the A7 arm's key |
| `JOCASTA_FOOTPRINT_EXE`, `JOCASTA_FOOTPRINT_KEEP`, `JOCASTA_FOOTPRINT_SANDBOX` | `jocasta-bench footprint` | the measured binary, keep the sandbox, the inner sandbox |
| `JOCASTA_SHOTS_DIR` | `mise run shots` | where the shots are written |
| `JOCASTA_HERDR_SMOKE` | tests | `1`: the live process-tree smoke |
| `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy`, `PI_PROXY`, `NO_PROXY`, `no_proxy` | the service, in a pane | the pane's network proxy (0729, 0730) |
| `PI_CODING_AGENT_DIR` | him, tests; the service inside a served thread's sandbox | omp's agent folder; in a fenced thread the credential broker serves, `<thread dir>/agent` (0758) |

## 4. Files and formats

Paths: `<data>` is the data folder, `<thread dir>` a thread's folder in it, `<pid>` a project's id.

**Formats other programs read**, each with its sample in `tests/abi-samples/`:

- `status --json` (`status.json`), **schema 1**: `{schema, running, version, needsYou, blocked, underway, spendToday, budgetDay, quota: [{window, used, resetsAt?}], threads: [{project, title, state, needsYou}], front: {project, thread}}`; `state` is `working`, `blocked`, `idle`, `done` or `unknown`. `budgetDay` is `budget.dayUsd`, `null` when unset; `quota` is the subscription windows as the HUD last read them, `window` `5h` then `7d`, `used` the fraction used (0..1, above 1 past the limit) by the most used of his accounts, `resetsAt` an ISO time when omp knows it, and `[]` before `omp usage` answered (0773; added keys, so schema 1). `front` is the tab he has in front: its project's name and, for a thread's tab, the thread's title; both `null` when no tab is in front, the shell didn't answer, or the tab is the boss's; `thread` alone `null` for a tab of a project that is no thread's (the approved plan's step 32: `ultron note` sends a note to that project).
- `board json`, the bridge's `cli` command behind the board window (`board.json`), **schema 1**: `{schema, rows: [{paneId, project, title, phase, line, since, cost?, budget?, context?, check?, pr?: {number, ci}, fence?, class?, memoryGb?}], queued: [text], checks: {running, waiting}, spendToday}`; `class` (0742) is the thread's true facts then its network joined by ` · ` (`outside · logins · model`); `phase` is `landing (<n> in line)` while the thread waits or lands in its project's merge train (0751).
- `<data>/notifications.jsonl` (`notifications.jsonl`), **v 1**: one line per notification, `{v, at, paneId, reason, class, title, body, result}`. `reason` is `blocked`, `done`, `failed`, `event` or `phase`. `class` says what it asks of him: `approve` (a blocked one waiting on his Allow box or his approval of a plan), `question` (any other blocked one), `done` (done and failed), `info` (event and phase). `result` is the notification's answer (`shown`, `no_foreground_client`, `error`, `repeat` when not shown again, `logged` for a phase line).
- `<data>/journal.jsonl` (`journal.jsonl`), **journal 1** (no field per line): `{at, kind, project, thread?, …fields}`, append-only; a reader skips a kind it does not know. Kinds include `thread_started`, `queued`, `gate`, `turn`, `report`, `review_ready`, `sent_back`, `stuck`, `over_budget`, `over_time`, `allow`, `door`, `egress_denied`, `inventory`, `plan_approved`, `plan_rejected`, `waited`, `rewound`, `published`, `finished`, `stop_all`, `slept`, `woke`, `bisect`, `ci`, `setup`, `warm`, `deliberate`, `mutants`, `by_hand`, `decision`, `train`, `call`, `paused`, `sketch_removed`, `pull`, `reached`. One line below per field or kind that a record added:
  - every line about a thread whose omp session is known: `session` (the session file's name) and `offset` (its size in bytes when the line was written) (0749)
  - `egress_denied` `{host, class?: "outside"}`: `class` when a thread of network `model` was refused, which asks nothing (0742)
  - `deliberate` `{file, line}`: a reviewer's finding on or below a `deliberate:` line at the head that the file already held at the review's base, not kept (0745)
  - `plan_rejected` `{}`: he sent a plan back from omp's Plan Review (0749)
  - `waited` `{ms, for}`: written when he answers, `for` one of `plan`, `question`, `allow` (an Allow box about a thread, Allow or Deny pressed) and `review` (a ready review sent back or finished), `ms` from when the thread began to wait on him (0749)
  - `queued` `{after, reason?}`: `after` the task ids it waits for; `"reason": "quota"` when a hold is why it waits (0744)
  - `sketch_removed` `{branch, days}`: a sketch past `sketch.keepDays` lost its worktree and branch (0756)
  - `pull` `{class}`: a notification that asks something of him (`approve` or `question`) was raised (0757)
  - `reached` `{ms, class}`: his focus landed on the pane of a pull, `ms` after it (0757)
  - `queued` `reason` may be `closing` or `night`, and `started_from_queue` gains `"when": "away"` for a night-shift start (0757)
  - `slept` `{pane}` names the pane a key wakes (0743); `frozen` and `woke`'s `{from: "frozen", ms}` are no longer written since frozen threads were deleted (0743, 2026-12-03), and a reader of older journals skips them as unknown
  - `mutants` `{killed, total, ms}`: a project's `mutants` task after a report's full checks passed (0753)
  - `by_hand` `{name, lines}`: he changed a region that is his between the thread's turns; `lines` its lines now, 0 when he removed it (0746)
  - `decision` `{question, answer}`: he answered a question of a thread whose decisions are his (0746)
  - `train` `{pos, rereview?}`: a finish by merge joined its project's merge train at place `pos`, 1 landing first; a second line `{pos: 1, rereview}` when the landing car left the train to be reviewed again on the merged tree, `rereview` `overlap` (trunk changed files the branch changed) or `outside` (a trunk commit without a `Jocasta-Thread` trailer) (0751)
  - `over_budget` gains `scope`: `thread` (with the thread), `day` (project `""`) or `project`, each `{scope, spent, budget}`, the day's and a project's written once a day when the budget first holds a start; `over_time` `{spent_min, cap_min}` a thread at its wall time; `queued`'s `reason` is also `day_budget` or `project_budget` (0750)
  - `call` `{size}` (`small`, `medium`, `large`) or `{first_pass}` (bool): his call on a thread's dock row in the two minutes after its plan's approval, one line per answer (0760)
  - `paused` `{tree}` when his pause takes effect (the worktree's tree then), and `by_hand` `{files, added, deleted}` at his resume: what he changed in the worktree while it was paused (0759)
  - `warm` `{dirs, ms}`: before a thread's setup, the main checkout's `target`, `node_modules` or `.venv` (`dirs`, those cloned) were cloned into its worktree, sharing blocks, in `ms`; no line when nothing was cloned or the volume refused (0747)
  - `limited` `{tries, resets_at?}`: the provider's rate limit ended a thread's turn; `tries` the limit stops in a row (1 to 3), `resets_at` the 5h window's reset in ms when known. `resumed` `{waited_ms, tries}`: it was prompted to go on. A fourth stop in a row is `stuck` `{limit: true, tries: 3}` (0769)
- `<data>/notifications.jsonl` (`notifications.jsonl`), **v 1**: one line per notification, `{v, at, paneId, reason, class, title, body, result}`. `reason` is `blocked`, `done`, `failed`, `event` or `phase`. `class` says what it asks of him: `approve` (a blocked one waiting on his Allow box or his approval of a plan), `question` (any other blocked one), `done` (done and failed), `info` (event and phase). `result` is the notification's answer (`shown`, `no_foreground_client`, `error`, `repeat` when not shown again, `logged` for a phase line, `held` when the attention budget held it, 0757).
- `~/.jocasta/agent/palette.json` (`palette.json`), **palette 1** (no field): written by ultron, read by Jocasta when its modification time changes: `{colors: {<name>: "#rrggbb"}, font?}`, names `bg-0`, `bg-1`, `bg-2`, `bg-3`, `fg`, `fg-2`, `fg-3`, `comment`, `blue`, `cyan`, `yellow`, `red`, `green`, `purple`, `orange`.
- `~/.jocasta/agent/platform.json` (`platform.json`), **version 1** (0748): the device file, written by the platform, never by Jocasta: `{"version": 1, "platform": "<name>", "platformVersion": "<v>", "devices": {"presence": {"command": [argv], "field": "presence"}, "attention": {"command": [argv], "classes": [..]}, "secrets": {"command": [argv]}, "bench": {"command": [argv]}, "cell": {"tool": "bwrap"}, "scope": {"tool": "systemd-run"}, "swap": {"compressed": true}, "localModel": {"endpoint": "<url>"}, "phone": {"command": [argv]}}}`. Unknown keys are ignored at any level; a device absent or malformed (`command` not a non-empty list of strings) is not possible here; another `version`, no `platform` or not JSON is no file. Jocasta runs only the argv given, never through a shell, with its words appended: secrets `get <name>` (5 s, exit 1 = none), `set <name>` (the secret on stdin), `rm <name>`; attention `<title> --class <c> --thread <t>`; bench `<worktree> --brief <id>`; phone `<title> <body>`; presence nothing, and it prints a JSON object whose `field` holds `here`, `focus` or `away` (kept 30 s). The file is hashed in the inventory: a change holds launches until his Allow.
- A `show` spec (`brief-spec.json`), **spec 1**: `{title, sections: [{type, heading?, …}]}`, the types `text`, `facts`, `flow`, `map`, `diff`, `list`; a `diff` or `map` may name a `thread` instead. The boss's `show` tool and `jocasta brief open` read it; an unknown key is refused.
- `~/.jocasta/agent/HUMAN.md` (his; under `JOCASTA_CODING_AGENT_DIR` when set) and `<project>/HUMAN.md` (read only as `git show <trunk>:HUMAN.md`, never from a worktree), Markdown, **HUMAN 1** (no field; 0745): five optional sections by exact `##` heading, `Taste`, `Rules I break on purpose`, `By hand`, `Ask me like this`, `Decisions that are mine`; other text is ignored and a `##` inside a code fence is text; blank lines are dropped, a section keeps 40 lines and a line 300 characters; a file over 64 KiB is not read.
- `<data>/projects/<pid>/units/<name>.yml`, a thread unit (his, written by hand; Jocasta only reads it), YAML, **unit 1** (no field; 0755): a mapping of `title` and `brief` (text, required), `done_when`, `heavy`, `budget`, `paths`, `mine`, `after`, `priority`, the keys and values of `thread_start` (section 5); any other key refuses the start. `{{name}}` in any text is a place `set` fills; a place left unset, or a `set` name with no place, refuses the start naming it. `<name>` is lower-case letters, digits and `-`.

**Files Jocasta keeps** (their formats are Jocasta's own; a reader outside it relies only on what the line says):

| File | What it holds |
|---|---|
| `<data>/jocasta-service.json` | the running service's port and token; a stale one means not running |
| `<data>/service.lock` | `{pid, start}`: one service |
| `<data>/board.lock` | held while the board window is open |
| `<data>/panes.json` | the panes Jocasta started omp in |
| `<data>/reviewed.json` | each worktree's last reviewed commit |
| `<data>/thread-numbers.json` | each open thread's port number |
| `<data>/spend-days.json` | `{local-day: usd}`, the last 14 days |
| `<data>/ntfy-sent.json` | what was already pushed to his phone |
| `<data>/watcher.json` | the watcher's last scan |
| `<data>/inventory.json` | `{version: 1, approvedAt, entries}`: the hashed instruction files he allowed |
| `<data>/egress/<pane>.jsonl` | a pane's network log |
| `<data>/checks/costs.json` | each check's peak memory and cores |
| `<data>/checks/hits.log` | shared check hits |
| `<data>/checks/pruned-on` | the day the check folders were last pruned |
| `<data>/checks/<tree 12>/cleanroom-<hash 8>.json` | a clean-room run's result |
| `<data>/briefs/<id>.json` | a stored brief |
| `<data>/exports/<id>.html` | an exported brief |
| `<data>/projects/<pid>/pending.json` | thread starts waiting for room, another thread, quota or a spent budget; each with its `args` (`priority: "whenever"` when so, 0744) |
| `<data>/projects/<pid>/train.json` | the project's merge train (0751): `{version: 1, cars: [{thread, title, branch, head, door, joined_at_ms}]}` in line order, the first landing; gone when the train is empty |
| `<data>/exports/<id>.md` | a brief exported with `--md` (0760) |
| `<data>/weekly/<week>.json` | `{version: 1, picks: ["<project id>/<task id>"]}`: the week's (`2026-W49`) threads he picked for `Three you'd talk about`, at most three (0760) |
| `<data>/projects/<pid>/schedules.yml` | a project's schedules |
| `<data>/logs/jocasta-YYYY-MM-DD.log` | the day's log |
| `<thread dir>/review.json` | `{head, notes}` of the review |
| `<thread dir>/opened.json` | `{version: 1, files}`: what he opened on the page |
| `<thread dir>/decisions.md` | the questions he answered for a thread whose decisions are his (0746): per question `## <question>`, `<!-- ask <call id> -->`, `- At:`, `- Options:`, `- His answer:` |
| `<thread dir>/fence.json` | how the pane was launched: `{"fence": "fenced" \| "open", "unit"?, "class"?: {"outside": bool, "logins": bool, "network": "open" \| "list" \| "model"}}` (0730, 0742); written at each launch and when a running thread is handed outside text; no `class` means not known; `logins` is false for a thread the credential broker serves (0758) |
| `<thread dir>/egress.jsonl` | the thread's network log |
| `<thread dir>/egress.sock` | the fenced pane's proxy socket |
| `<thread dir>/agent/`, `<thread dir>/agent/models.yml` | a served thread's own omp agent folder (0758): its `models.yml` (`providers: {<provider>: {baseUrl: http://gateway.jocasta.internal:<port>, apiKey: <the thread's token>, transport: pi-native}}`, 0600), a copy of his `models.db`, his settings bound read-only inside the sandbox, the worktree's one session folder, and what omp writes there |
| `<data>/gateway/clients.json` | the credential gateway's scoped clients, omp's `--clients` format: `{"thread-<pid>-<task>": {"tokenSha256": <hex>, "models": ["<provider>/*"]}}`, 0600 (0758) |
| `<data>/gateway/broker.log`, `<data>/gateway/gateway.log` | the output of `omp auth-broker serve` and `omp auth-gateway serve` |
| `~/.jocasta/agent/projects.yaml` | his projects |
| `~/.jocasta/agent/jocasta.yaml` | his settings; `threads.quotaHoldAt` (a fraction from 0 to 1, default 0.85, 0 = no hold) holds a heavy start while every account's 5h window is at it or more (0744); `threads.resumeAfterLimit` (true or false, default true) sends a thread whose turn the provider's rate limit ended on once its quota has reset (0769); `budget.dayUsd` (dollars a local day) and `budget.projectUsd` (`{<project name>: dollars a local day}`) hold every new start, or the project's, once spent, and `threads.maxWallMinutes` stops a thread that long from its start, each off when absent (0750); `sketch.maxCostUsd` (a sketch's cost cap, default 2) and `sketch.keepDays` (days before a sketch's worktree and branch are removed, default 7) (0756); `attention.maxPullsPerHour` (pulls an hour before notifications are held, default 6, 0 = no budget) and `day.closingTime` (`HH:MM`: from then to midnight nothing starts) (0757) |
| `~/.jocasta/agent/boss.yml` | the boss's overlay |
| `~/.jocasta/agent/egress.yml` | hosts he adds to `config/egress.yml`, the same two keys |
| `~/.jocasta/agent/setup/<NNNN>-<slug>.json` | a migration's record |
| `~/.jocasta/agent/setup/omp-backup/<UTC %Y%m%dT%H%M%SZ>/` | omp's files as they were before setup wrote them |
| `config/sketch.yml` | a sketch's omp overlay (0756): plan mode off at startup, `modelRoles.default: "@smol"` |
| `config/egress.yml` | the shipped hosts: `allow:` (a pane is expected to reach) and `model:` (the model providers), each a list of exact names or `*.domain`; a fenced thread of network `list` passes both, one of network `model` (fenced and reading outside text) only `model:` (0729, 0742) |
| `evals/bets.yml` | **bets 1** (no field; 0754), in the checkout: a list of `{policy, role, weakness, arm, last: {date, result, model}, retest_when}`, `date` and `model` `null` when never measured or not recorded; an unknown key is refused; read by `jocasta-bench bets` |

## 5. The bridge

One local pipe between the service and every pane's omp, the `jocasta` CLI words and the push hook (0675, 0684): `\\.\pipe\jocasta-bridge-<port>` on Windows, the Unix socket `${XDG_RUNTIME_DIR}/jocasta/bridge-<port>.sock` (else `/tmp/jocasta-<uid>/`) elsewhere; JSON lines of at most 4 MiB. **Protocol version 1** (`v` in `hello` and `welcome`).

**Messages.** A peer opens with `hello`: a pane `{t: "hello", v, key, pid, session, harness, harness_version, caps}`, a CLI peer `{t: "hello", v, token, role: "cli"}`. The service answers `{t: "welcome", v, role, tools}` or closes.

| From | `t` | Fields | Meaning |
|---|---|---|---|
| pane | `call` | `id, tool, args` | a tool call; answered by `result` |
| pane | `stop` | `id` | the turn-end check; answered by `stop_result {id, context}` |
| pane | `event` | `name, …` | `agent_start`; `agent_end {idle, jobs, session}`; `usage {tokens, percent}`; `todo {done, total}`; `input {open, kind: ask | approval | plan}`; `caps {caps, session}`; `shutdown` |
| pane | `ack`, `nack` | `id[, error]` | the answer to a `prompt` or `compact` |
| any | `cancel` | `id` | the caller stopped waiting |
| cli | `cli` | `id, command, args` | a CLI word (`thread new`, `status json`, `board json`, `today`, `thread why`, `note`, `remind`, `inbox done`, `worklog`, `review big-picture`, `lesson`, `sketch start`, `sketch graduate`, `thread pause`, `thread resume`, …; arguments named as the boss tools name them); answered by `result` |
| cli | `push` | `id, …` | the push hook's question; answered by `result {allow}` |
| service | `result` | `id, ok, text` | a call's or a word's answer |
| service | `prompt` | `id, text, deliver` | a prompt into the pane |
| service | `compact` | `id, mode, instructions` | a handoff |
| service | `abort`, `shutdown` | | end the turn, end omp |

**Tool arguments.** `thread_start` (the boss's tool, and `thread new` over the `cli` role) takes `project`, `title`, `brief`, `done_when`, `heavy`, `budget`, `after` and `priority`: `now` (the default) or `whenever` (0744); every waiting `now` start goes before a `whenever` one, each in the order queued, and under memory pressure a `whenever` thread is put to sleep first. It also takes `when`: `away` (0757), a night-shift start that waits in the queue until the platform's presence device says he is away and the quota is under its hold. `sketch_start` (the boss's, and `sketch start` over the `cli` role) takes `project`, `what_if` and `n` (1 to 3, default 1) (0756); `sketch graduate` takes `thread`, the sketch's title or branch. `tests/abi-samples/` has no sample of tool arguments; `src/kernel/tool_specs_fixture.json` holds each tool's schema.

`from` and `set` (0755): with `from`, the start is the project's unit of that name (section 4) with each `{{place}}` filled from `set` (`{name: value}`), any other argument given beside it over the unit's; `title` and `brief` are then not needed, and the boss's schema requires only `project`.

**Brief actions.** The `cli` command `brief act {id, action}` runs a button of a stored brief and answers with the brief after it, whole: a thread brief's `finish`, `send`, `rewind` and `opened`, a pull request's `edit`, `polish`, `english`, `verdict`, `add`, `summary`, `publish` and `submit`, and the current week's weekly brief's `pick {thread}` (`<project id>/<task id>`: picks a thread that landed or was removed in the week, or takes one back; at most three, 0760). `brief live {id}` says whether its buttons act.

**Capabilities** a pane's omp reports (`caps`): `prompt`, `abort`, `shutdown`, `usage`, `jobs`, `compact`. A missing one is not possible there, and the service degrades by it (0684).

**Tools by role** (`tools_for(role, layer)`; the layer is the benchmark's switch `JOCASTA_LAYER`):

| Role | Layer | Tools |
|---|---|---|
| boss | on, off | `history_search`, `projects`, `thread_start`, `sketch_start`, `thread_status`, `thread_send`, `thread_stop`, `thread_finish`, `show`, `today`, `note`, `remind`, `inbox_done`, `worklog`, `lesson`, `big_picture_review`, `worktree_remove` |
| thread | on | `history_search`, `report_result`, `check`, `review_note`, `review_try`, `review_system` |
| thread | off | `history_search`, `review_note`, `review_try`, `review_system` |
| project | on, off | `history_search` |

Every boss tool has a `cli` word (`BOSS_TOOL_WORDS`, held by the `parity` test) except `history_search`: a word would let a pane search another project's history.

The thread tool `review_note` answers a finding whose line, or the line above it, at the head holds `deliberate:`, on a line the same file already held at the review's base (a mark the change added does not count), with `review_note: settled by him (deliberate:); not kept.` and stores nothing (0745).

## 6. Window app ids

On Linux each window has an app id ultron places by:

| App id | Window |
|---|---|
| `jocasta-review` | a thread's or a pull request's brief (ids `thread-…`, `pr-…`) |
| `jocasta-show` | a brief the boss showed (ids `show-…`) |
| `jocasta-brief` | any other brief (the morning brief) |
| `jocasta-board` | the board |

## 7. The driver contract

What a harness must provide to run as a thread's pane program:

1. **A launch argv** the service can build: the program, its working folder (the thread's worktree), an extension or hook that connects to the bridge, and the thread's settings (model, tools, a cost cap) as flags; the pane's environment carries `JOCASTA_BRIDGE`, `JOCASTA_PANE_KEY`, `JOCASTA_THREAD` and `JOCASTA_PORT_OFFSET`.
2. **The bridge events of plan 5.5**: a `hello` with its `caps`; `agent_start` and `agent_end` around each turn; the turn-end check (`stop`, waiting for `stop_result` and taking its context into the next turn); `input` while it waits on him; `usage` for its context; `shutdown`.
3. **Prompts**: it takes a `prompt` while idle (capability `prompt`), and ends a turn on `abort`.
4. **Tools**: it offers the role's tools of section 5 to its model and sends each call as `call`.

omp is the one harness that meets it today (0537, 0684).
