# 0736 Instruments: friction, seam contracts and shots

- Status: v1 (decided 2026-12-01)
- Kind: benchmark, process
- Phase/slice: 0.3 program
- Date: 2026-12-01

## Question
The 0.3 program changes what agents meet in a thread (a ready environment, a project card, delivered CI results), what Jocasta promises its callers (the seams of plan appendix I) and how its windows and terminal surfaces look. How is each of the three measured or kept from drifting, so that a claim of "better" has a number or a picture behind it?

## Facts
- Session counts, 75 days, this machine (`D:/thesis/data/friction/2026-12-01/counts.json`, taken through the `archive` namespace): 51,642 tool calls, 3.67 % failed. In this repository's sessions 4,957 `bash` calls, of which 59.9 % only search or read and 9.8 % begin by setting the environment up (`export`, `.`, `source`); 1,228 `wait` calls; 185 CI polls; `docs/plan.md`, `docs/status.md`, `CHANGELOG.md` and `AGENTS.md` are the files read most (84, 62, 47, 38).
- omp keeps a session as `<agent dir>/sessions/<cwd dir>/<time>_<id>.jsonl`; its header names the cwd, assistant `message` entries hold `toolCall` parts (`name`, `arguments`) and a `toolResult` message has `toolName` and `isError`. `shared::omp_session` already lists, heads and walks those files for the session index and the ledger (SRV-B-10).
- The 0.3 program's slice "a thread starts ready" (0734) claims to remove work the agents repeat. Without a count before and after, that claim is an opinion.
- Appendix I of `docs/plan.md` lists the commands, flags, exit codes, environment variables and file formats a caller may depend on. Today `tests/entry.rs` checks some of them; nothing fails when the list and the binary differ.
- The iced windows already draw offscreen in two ignored tests (`view_shots`, `board_shots`); the terminal surfaces have no picture test. Seven items of `docs/status.md` are "not checked live".
- `bench/` holds the benchmark harness; a subcommand registers in `bench/main.rs`, writes `<out>/<name>.json` with the run's conditions (`lib/output`) and keeps its pure rules beside a `_tests.rs` file.

## Options
| Option | Pros | Cons |
|---|---|---|
| A. Three instruments: `jocasta-bench friction`, a seam contract test, `mise run shots` | Each claim of the program has a before-and-after number or picture; the first two exist before the freeze | Three small pieces to keep; the third waits for phase 5 |
| B. Count by hand when the thesis needs it | Nothing to build | The baseline of 2026-12-01 cannot be repeated; no weekly reading |
| C. Telemetry inside the product | Always on | Sends nothing today by rule; session files already hold the data |

## Recommendation
A.

## Choice
Three instruments.

1. **Friction** (built before the freeze; only `bench/` changes). `jocasta-bench friction --project <dir> --since <days> --out <dir> [--sessions <dir>]` reads the project's session files through `shared::omp_session` (those whose header cwd is the project or inside it; the sessions dir is omp's `sessions` folder unless given) and writes `friction.json`: `conditions`, the window, the sessions read, calls and failures by tool, the share of `bash` calls that only search or read, the share that begin with `export`, `.` or `source`, `wait` calls, CI polls and the twenty most-read files relative to the project. Counts only: no command, prompt or file content is written. The classification is the one that produced the baseline:
   - *search or read*: the first command after any leading `cd … &&` or `;` segments has its program in `awk cat diff echo fd find grep head jq ls nl rg sed sort stat tail tree wc which`, or is `git` with a sub-command in `blame branch diff grep log ls-files rev-parse show status`; and the command has no file redirect (a redirect to `/dev/null` or into a stream does not count), no `sed -i`, `rm`, `mv` or `cp`.
   - *environment set-up*: the first command after any leading `cd` is `export`, `.` or `source`.
   - *CI poll*: the pattern `gh\s+(run\s+(view|watch|list)|pr\s+checks)` anywhere in the command.
   - *most read*: the `read` tool's `path` without its trailing `:<selector>`, relative to the project.
   The run of 2026-12-01 over 75 days is the baseline of 0734; the same command runs again after phase 5 and weekly.
2. **Seam contracts** (built before the freeze, by another slice; recorded here). `tests/seams.rs` holds, for every command, flag, exit code, environment variable and file format of plan appendix I, one assertion against the built `jocasta`, as `tests/entry.rs` does. A test in `test/docs/` fails when appendix I and the list in `tests/seams.rs` differ, so an interface cannot change without its contract and its appendix changing together.
3. **Shots** (built in phase 5; "see first"). `mise run shots` writes every surface in every fixture state to `target/shots/`: the iced windows as PNG (the ignored `view_shots` and `board_shots` tests), the terminal surfaces as HTML where each cell is a coloured span, and `index.html` as a contact sheet. `mise run shots -- --check` compares the SHA-256 of each file with `tests/shots/accepted.<os>.json` and writes old and new side by side on a difference; `-- --accept` rewrites the list. It joins this repository's `prepush` (0726), so a change of look is seen and accepted by a person before it leaves.
   The driver is `scripts/shots.ts`. It runs the ignored `*_shots` tests with `JOCASTA_SHOTS_DIR=target/shots` (the iced windows write PNGs, the terminal surfaces — the today dock in seven states, the question box in five, the shell's dock, question over dock and sidebar — write HTML from a ratatui `Buffer`, one span per run of cells with the same style), writes `target/shots/index.html` with every shot embedded, and with `--check` writes `target/shots/diff/<name>.html` for each changed or new shot, the accepted and the new one side by side. The repository keeps only hashes: `--accept` also keeps the shots in `target/shots/accepted/`, and a diff page shows the accepted shot only while its hash matches the list, else it says the accepted shot is not on this machine. The list is per OS (`tests/shots/accepted.windows.json`, `.linux.json`, `.macos.json`) because the windows draw with the system's fonts; the Linux list is made by running `mise run shots -- --accept` in WSL, a macOS list by running it on a Mac, and `--check` without a list for its OS fails and says so.

## Reason
His words of 2026-12-01: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel is trusted for its stable interface and its accounting: the contract tests keep the first, friction is the accounting of what agents waste, and the shots keep the look from changing unseen. None of the three changes what the product does.

## Consequences
- New `bench/friction.rs` and `bench/friction_tests.rs`, registered in `bench/main.rs` as `friction`; a section in `bench/README.md`. No new crate; the classifier is a set of pure functions with unit tests.
- Baseline: `jocasta-bench friction --project D:\jocasta --since 75` on 2026-12-01 gave 4,977 shell calls, 59.2 % search or read, 9.7 % environment set-up, 1,237 `wait` calls and 185 CI polls, within one percent of `counts.json` (the difference is this day's own calls and the `archive` namespace's slightly different session set).
- After the freeze of 2026-12-07, `config/agents/drift.md` gains the line that runs `jocasta-bench friction --project <the project> --since 7 --out <data>/friction/<date>` weekly (`config/` is frozen until then, so it is not edited now).
- The seam contract test belongs to the slice that writes `tests/seams.rs`; the shots to phase 5. Each is built under this record; this record changes only if the instrument's rule changes.
- Shots: `scripts/shots.ts` (tests in `test/scripts/shots.test.ts`), `mise.toml`'s `shots` task, the ignored `terminal_shots` tests beside the today, ask and shell tests, `shots_dir()` in `shared::testing` (the two `*_shots` window tests write there too), `tests/shots/accepted.<os>.json`. A change that moves one pixel changes a hash: the person looks at `index.html` and accepts. Dev-only: no command, flag or file a caller depends on, so no row in `tests/seams.rs`.
- A friction run reads only the project's own session files on the machine it runs on and writes counts and project-relative file paths; it sends nothing.
