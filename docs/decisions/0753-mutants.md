# 0753 Mutants: how strong the tests are on the lines a thread changed

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, dependency
- Phase/slice: 0.3 program, part eight (the rest of the kernel list)
- Date: 2026-12-01
- Amends: 0706 (the Works section gains a row that never fails a review)

## Question
A thread's checks pass, but a passing check says nothing about whether its tests would notice the changed lines being wrong. Mutation testing measures that: it breaks the code on purpose and counts how often the tests catch it. Should Jocasta run it on a thread's change, when, for how long, and what may it decide?

## Facts
- `report_result` stores a report only once the full checks pass on the thread's tree (`src/frontier/server/tools.rs` `report_result`, `review_flow.rs` `full_gate`, 0677).
- A project's mise task is run by name under the checks' trust rules with a time limit (`mise.rs` `mise_run_task`, 0616's scorecard does so); a project without the task gets nothing.
- The review page's Works section is the checks, the reviewer's tries and the clean-room check, kept in `<thread dir>/review.json` (`review_notes.rs` `ReviewNotes::works`, 0706); a failed row ends a review with a P0 card (`ReviewNotes::ended`).
- `review.json` is reset when a review starts (`review_flow.rs` `begin_review`, 0678).
- cargo-mutants mutates the code a diff touches with `--in-diff <file>`, runs the tests with nextest (`--test-tool nextest`), writes `mutants.out/outcomes.json` (`caught`, `missed`, `timeout`, `unviable`) and exits 0 (all caught), 2 (some missed) or 3 (some timed out); 1, 4, 5 and 6 are a usage error, a failing baseline and a diff that doesn't fit the tree (cargo-mutants 27.1.0 `src/exit_code.rs`, `src/outcome.rs`). A diff with nothing to mutate exits 0 and writes no outcomes.
- cargo-mutants 27.1.0 was published on 2026-06-02 (crates.io, GitHub release `v27.1.0`), with builds for Linux x64, Windows x64 and macOS x64; none for macOS arm64.
- This repo pins its cargo tools through mise's `github:` and `aqua:` backends (`mise.toml`: cargo-machete, cargo-nextest).

## Options
| Option | Pros | Cons |
|---|---|---|
| A project's own mise task `mutants`, run by Jocasta after a report's checks pass, its last line a Works row, never a gate | Any language: the project says how; costs nothing where it isn't defined; the number reaches the page he reads | Takes minutes of CPU after each report |
| Make it a gate | Weak tests could not pass | Minutes on every report; a flaky or slow run would hold a thread up |
| A cargo-mutants call built into Jocasta | No project task needed | Rust only; Jocasta would name a tool in code |

## Recommendation
The project's `mutants` task, informational, after the report.

## Choice
The approved plan of 2026-12-01, step 24: mutants.
- **When.** After `report_result` stored a report (its full checks passed), the service runs the project's mise task `mutants` in the thread's worktree, in a task of its own that nothing waits for: the report's answer, the review, the stop and every door go on without it. A project with no `mutants` task (or whose mise config may not be loaded, 0559) gets nothing.
- **How.** `JOCASTA_DIFF` names a file holding `git diff <trunk>...HEAD`, written to the temporary folder and removed after the run. The task gets the checks' environment, ends after 15 minutes and ends with the service.
- **What it says.** Its last non-empty line `mutants: <killed> of <total> killed` becomes the Works row `Tests kill <killed> of <total> mutants on the changed lines` (passed, with its time) of the review of that head, and the journal gets `mutants {killed, total, ms}`. A run that fails, runs past its time or ends with another line is the row `mutants not run: <why>`. No row ever fails a review. A row lands only while the thread's head is still the one the run started on; a new review of the same head keeps it.
- **This repo.** `mise.toml` pins `"github:sourcefrog/cargo-mutants" = "27.1.0"` for Linux and Windows (no macOS arm64 build) and defines `mutants` as `bun scripts/mutants.ts`, which runs `cargo mutants --in-diff "$JOCASTA_DIFF" --test-tool nextest --output target/mutants` and prints the line: killed is caught plus timed out, total adds the missed (a mutant that doesn't build is in neither); nothing to mutate is `mutants: 0 of 0 killed`.

## Reason
His words of 2026-12-01, on the scope: "do everything even the later one". The dependency is approved by the plan (his answer 9: "`cargo-mutants`"), for this repo only; 27.1.0 is the newest release and more than 7 days old (0614, 0627).

## Consequences
- New environment variable `JOCASTA_DIFF` and journal kind `mutants` (plan appendix I, `tests/seams.rs`, `docs/abi.md`); new dependency cargo-mutants in `mise.toml` (`docs/installs.md`), its URLs and checksums in `mise.lock` (`mise lock`, which installs nothing), so CI's `mise install --locked` fetches it on Linux and Windows.
- Keep it if it finds weak tests within a month (plan step 24); else the task, the pin and the code go.
- Tests: `mutants_tests.rs` (the line's parse, the Works row and that it never ends a review, the diff reaching the task and its file removed, no task, a failing task and a missing line, a task past its limit ended at the limit).
