# 0734 A thread starts ready: setup, the project card and delivered CI results

- Status: v1 (decided 2026-12-01)
- Kind: product, seam
- Phase/slice: 0.3 program, part two
- Date: 2026-12-01
- Amends: 0685 (the start facts grow into the project card and their heading changes); 0577 (`WHEN_YOU_FINISH` gains a line)

## Question
The first turns of a thread, and the minutes after its push, are spent on things code already knows or can wait for. What does Jocasta do before the first prompt and after the push, so the thread works on the task and not on its environment?

## Facts
- Friction baseline (`jocasta-bench friction`, this repository, 75 days, 14 sessions, 5,097 shell calls, `D:/thesis/data/friction/2026-12-01/bench/friction.json`): 485 calls (9.5 %) begin by setting up the environment (`export`, `.` or `source`); 2,993 (58.7 %) only search or read; 1,258 `wait` calls and 188 CI-polling commands (`gh run view|watch|list`, `gh pr checks`).
- The exports in those sessions were `MISE_TRUSTED_CONFIG_PATHS` (the most), `RUSTUP_TOOLCHAIN=1.100.0`, `CARGO_BUILD_JOBS=4|6`, a `PATH` with the bun and cargo bins, and sourcing a hand-made `target/jenv.sh`. They are the developer's own omp sessions, started in shells where mise was not activated.
- `mise env` in this repository already prints `RUSTUP_TOOLCHAIN=1.100.0`, `RUSTUP_HOME`, `CARGO_HOME`, the PATH with the pinned tools and `CARGO_BUILD_JOBS=4` (`mise.toml`'s `[env]`). A pane Jocasta starts gets that env: `thread_pane_env` (`pane_launch.rs`) runs `with_mise`, which merges `mise env --json` into the pane's environment once mise's config for the folder is trusted (0473, 0596).
- `MISE_TRUSTED_CONFIG_PATHS` is read by mise before it loads a config, to decide whether `mise.toml` may be loaded; a `[env]` entry in that file is not read until it is trusted, so it cannot trust itself. It stays his shell's or the global config's (Jocasta trusts a worktree's unchanged copy of a trusted config itself, 0596).
- `zig` and `target/jenv.sh` belong to the herdr fork's build (0649); nothing in this repository's checks needs them.
- A fresh worktree has no `node_modules`; `bun run typecheck`, `lint`, `knip` and `test` need it, so the first `verify` of a thread starts with an install.
- The start facts of 0685 carry branch, trunk, `HEAD` and which of `quick`, `verify`, `test` the project has; a block over 60 lines goes whole into `facts.md` and the prompt carries its first 40.
- Stored check results are `<data>/checks/<tree 12>/<task>.json` with `{command, versions, exit, ms, at, gates}` (0542); `costs.json` holds memory and cores, not durations.
- A thread that pushes from its pane goes through the door (0726); a PR Jocasta opens itself closes the thread at once (0677, `pr_landed`), and its CI shows on the dock (0668).

## Options
| Option | Pros | Cons |
|---|---|---|
| Setup, a project card in the start facts and a CI watch that tells the thread | The thread starts with tools installed and the layout in hand; it never polls | A slow `setup` delays the first prompt; the card is a heuristic |
| Only a better `AGENTS.md` | No code | A written layout goes stale; nothing installs or waits |
| Warm worktrees first | Fastest start | Measured first (0722's plan); not this slice |

## Recommendation
All three parts, each bounded and each skipped when it has nothing to say.

## Choice
- **Setup before the first prompt** (`thread_setup.rs`; `mise.rs` `mise_setup_steps`, `mise_setup_step`). After the worktree exists and before the first prompt of a thread (not of a pull-request review), the service runs, in the worktree with the checks' env and the project's `MISE_ENV`, under the checks' time limit (`CHECK_TIMEOUT_MS`, 30 minutes) each:
  1. `mise install`, when mise may load the folder's config for Jocasta (the same trust rule as the checks, 0559) and the folder holds a mise config or defines tasks;
  2. `mise run setup`, when the project defines a task of that name.
  The first step that fails ends the setup; the thread starts anyway. The start facts then carry `Setup: \`mise run setup\` failed (exit <n>):` (or `\`mise install\``, or `(it ran past its limit or did not start)` for a time-out) and the last 20 lines of the step's output, stdout and stderr together, without colour codes. Journal kind `setup` `{thread, step: install|setup, exit, ms}`, one line per step that ran (`exit` is null for a time-out).
- **This repository.** `mise.toml` gains `[tasks.setup]` = `bun install --frozen-lockfile`, the one thing a fresh worktree lacks, and a comment in `[env]` that says why nothing else is added: `RUSTUP_TOOLCHAIN` and the PATH come from the pinned tools, `CARGO_BUILD_JOBS` is already `4` (the memory limit its comment names; the sessions that set `6` did it for a single build), and `MISE_TRUSTED_CONFIG_PATHS` cannot live in the file it trusts. A Jocasta pane has mise's env applied already, so the exports the baseline shows do not repeat in threads; the measured sessions were outside Jocasta.
- **The project card.** `start_facts` (`thread_facts.rs`, `StartCard`; the computations in `project_card.rs`) grows, in this order, each part skipped when empty:
  1. the heading `Facts as of <sha7> (computed by Jocasta; don't re-run git status, git log, ls or a layout search for them):` and the four lines of 0685 (`branch`, `trunk`, `HEAD`, `mise tasks`, now among `quick`, `verify`, `test`, `prepush`);
  2. the setup failure, when there was one;
  3. `Tools:` the lines of `mise current` as `name version, …`;
  4. `Checks:` each of `quick`, `verify`, `test`, `prepush` the project defines with the duration of its last run on record (`12 s`, `3 min 4 s`) or `(no run on record)`. The run is looked up under the trees of the project's last 30 commits (`git log -30 --format=%T`), newest first, in `<data>/checks/<tree 12>/<task>.json`; so another project's task of the same name does not show;
  5. `Layout:` the top-level folders with their tracked-file counts (`git ls-files`) and each one's four largest subfolders, 30 lines at most;
  6. `Tests live in:` the five folders with the most test files (`*_test.*`, `*_tests.rs`, `*.test.*`, `*.spec.*`, `test_*.py`, or a file under `tests/`, `test/` or `__tests__/`);
  7. `Changed most (last 200 commits):` the twenty tracked files most often in the last 200 non-merge commits, each with its count and the first doc or comment line of its first 40 lines (`//!`, `///`, `//`, `#`, `--`, `/*`, `*`, `<!--`, `"""`, `;`; a shebang is not one), cut to 80 characters; a commit that touched more than 100 files is not counted (a mass rename says nothing about what changes together);
  8. `Often changed together with <path>:` for each tracked path the brief names (at most five; a word with its backticks, `:line` and punctuation removed), the five files that changed with it in three or more of those commits, most often first.
  The block is the prompt's whole: over 60 lines it goes to the thread's `facts.md` and the prompt carries its first 40 lines and `Full facts: <path>` (0685); the prompt is then cut from the end, by whole lines, to 4,000 characters, the `Full facts:` line kept. The review facts (`review_facts`) keep 0685's heading.
- **Delivered results** (`ci_watch.rs`). When a push from a thread's pane to a GitHub remote is allowed at the door (0726, `PushGate::verdict`), each branch it brings is watched: on the refresh tick, every 60 seconds and for at most 60 minutes, the service runs `gh run list --branch <branch> --json status,conclusion,databaseId,headSha --limit 1` in the thread's worktree. `headSha` is added to the three fields so a run of an older commit is not taken for this push's. At the first run on the pushed commit that is `completed`, the thread gets one prompt: `CI for <branch>: <conclusion>.`; when the conclusion is not `success`, `skipped` or `neutral`, it follows with `Failing jobs: <names>` (the jobs named in `gh run view <id> --log-failed`) and the last 40 lines of that log as `fence_external("ci-log", …)` (outside text, 0681). The thread is woken if its omp sleeps. Journal kind `ci` `{thread, branch, conclusion}`, written when the prompt was taken; a prompt that was refused is tried again a minute later. A watch ends with its conclusion, its hour, a missing `gh`, or its thread; a new push of the same branch from the same worktree starts it again. Not watched: Azure DevOps and other hosts; a PR Jocasta opens itself (its thread closes with it, and the dock shows its CI, 0668); a trunk update the finish makes.
- **The pane prompt.** `WHEN_YOU_FINISH` (the end of every layered thread's `prompt.md`) gains `- Jocasta watches CI and long checks and tells you the outcome; don't poll them.`

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel gives a process its address space ready and delivers its signals; it does not have the process ask. Here the worktree is made ready before the first prompt, what git and the file system know is handed over, and the outcome of CI is delivered, so the 9.5 % of shell calls that rebuild the environment, the 58.7 % that only look, and the polling are work the service does once.

## Consequences
- A start can take as long as `mise install` and `setup` take, up to 30 minutes each; the pane's omp is up and waits for its first prompt meanwhile. `mise install` runs only where the project's mise config may be loaded (paranoid trust, 0473), so the worktree's own `setup` task is code the project's trusted config names, like `verify`.
- The prompt text grows up to 4,000 characters; with the layer off the brief ends with the same facts.
- A push that the remote then rejects has a watch that finds no run and ends after an hour. A push from the service itself (a PR Jocasta opens) is not watched.
- The card is computed from the worktree's `HEAD`, the tracked files and the last 200 commits: it can be stale a few commits later, and says `as of <sha7>`.
- Plan appendix I (0027): the two journal kinds `setup` and `ci`, the `WHEN_YOU_FINISH` line, the heading text and the card's lines; no command, flag, environment variable or file under `<data>`.
- Tests: `project_card_tests.rs` (each part on lists and on a temp repo, the co-change count), `thread_facts_tests.rs` (the order, the 4,000-character cut, the 60-line overflow), `thread_setup_tests.rs` (a stand-in mise: both steps, a failing setup with its last 20 lines, a failing install, no setup task, no mise), `ci_watch_tests.rs` (a stand-in gh: a failure with its log, a pass, a run still going, another commit's run, the hour, a closed thread, nothing twice).

## Measured: warm worktrees are not built
`jocasta-bench cold-thread` times a thread's start to its first passing quick check in this repository (a detached worktree of `HEAD`, then `mise run quick`: rustfmt and `cargo check --all-targets`), cold, and again with the main checkout's `target/` cloned into the worktree first (`cp -a --reflink=always`; nothing is ever copied for real). On 2026-12-01 neither machine could clone, so no warm run was made and the 30 % rule of the program could not be met:
- Windows 11, D: and C: both NTFS (no block cloning; the bench makes no ReFS call): one cold run, 157.0 s (169.0 s with the worktree on C:).
- WSL Ubuntu, ext4: two cold runs, 132.9 s and 144.5 s (median 138.7 s); `cp --reflink=always` answers `Operation not supported`.
The warm part (cloning `target`, `node_modules` and `.venv` at thread start, journal kind `warm`) is therefore not shipped and adds no seam. The cold check is about two and a half minutes on both machines; a copy that is not a clone is excluded by the rule above. The measurement repeats on any machine whose volume can clone (Btrfs, XFS with reflink, APFS, ReFS) with the same command; the claim is open there.

2026-12-02, Btrfs: on the Omarchy PC (M6 of 0738), `jocasta-bench cold-thread --repo ~/Projects/jocasta --work ~/Projects/cold-work --runs 3` cloned: cold 146.8, 120.2 and 96.5 s, warm 106.7, 73.8 and 43.7 s, medians 120.2 s against 73.8 s, 38.6 % faster (`~/thesis/data/linux-pc/2026-12-02/cold-thread/cold-thread.json`), measured while a model benchmark loaded the machine, both arms alike. That meets the 30 % rule, and the warm part is built by 0747 (journal kind `warm`).
