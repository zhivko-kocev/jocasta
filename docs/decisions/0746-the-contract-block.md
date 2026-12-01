# 0746 The contract block: paths, his parts and the decisions that are his

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, file format
- Phase/slice: 0.3 program, part six (the human at the bench)
- Date: 2026-12-01
- Amends: 0539 (a report can wait for his part, and is refused once for dependencies), 0540 (`task.md` gains `## Contract`; the prompt gains the contract's lines), 0544 (`jocasta thread new` gains `--path` and `--mine`), 0677 (the turn-end and the full gate check the contract first), 0745 (`Decisions that are mine` is used)

## Question
A thread's task file says what to do and which commands must pass (0540), nothing more. Three things he wants to say at the start are missing: where a change may land, which part of the work he writes himself (to keep his hands in the code), and which decisions are his rather than the agent's. How are they given, held and enforced, and what does he see of them?

## Facts
- `thread_start` takes `project`, `title`, `brief`, `done_when`, `heavy`, `budget` and `after` (`src/frontier/server/tool_specs.rs`, `tools.rs` `start_tool`); `jocasta thread new` takes `--title`, `--done-when` and `--heavy` (`src/shared/thread_cli.rs`).
- `task.md` and `prompt.md` are rendered from `thread.json` (`task_file.rs`); the prompt is appended at every launch of the thread's omp.
- A pane's turn end asks the service for the quick check through the bridge's `stop` (`review_flow.rs` `pane_check`, `check_tree`); `report_result` runs the full gate (`full_gate`) before it stores anything (0677).
- At a task's end with new commits the review starts (`thread_lifecycle.rs` `task_run_ended`, `review_flow.rs` `task_ended`); a ready thread sleeps by `sleep_when_idle` (0676).
- The proof card finds new dependencies in the lockfiles (`change_surface.rs` `read`, 0727) and its globs are `globset`'s.
- omp's `ask` call and its result are in the session file; `ask_question.rs` reads a form's question as omp does (0589).
- `HUMAN.md`'s `Decisions that are mine` is read and kept but sent nowhere (0745).

## Options
| Option | Pros | Cons |
|---|---|---|
| A contract given at the start (`paths`, `mine`), his decision classes from the project's `HUMAN.md`, enforced by the gates the thread already meets | One place to say it; nothing new to run; the agent hears the rule and meets it at every turn end | A region is a marker convention the agent must keep |
| Tell the agent in the brief only | Nothing to build | Nothing holds it; a reviewer finds the breach late, if at all |
| A file-system fence per thread | Hard boundary | Breaks builds and tools that write elsewhere; far heavier than a gate |

## Recommendation
The contract at the start, held by the gates.

## Choice
The approved plan of 2026-12-01, step 16: the contract block.
- **Given.** `thread_start` gains `paths: [glob]` and `mine: [name]`; `jocasta thread new` gains `--path <glob>` and `--mine <name>`, both repeatable. A glob the proof card's matcher can't read, or a name that isn't one word, refuses the start, named by its door. A start that waits keeps them in `pending.json`. The decision classes are the lines (without a list's bullet) of `Decisions that are mine` in the project's `HUMAN.md` on trunk, read when the thread starts; a pull request's review has none. All three are kept in `thread.json` as `contract {paths, mine, decisions}`.
- **`task.md`** gains `## Contract` after `## Done when`: `- Done when:`, `- Budget:`, `- Paths:`, `- His parts:`, `- Decisions that are his:` (`any`, `none` or the default cap when absent). A thread with a contract gets the same `## Contract` heading in its prompt with only the lines it has: `Paths: change only files matching <globs>; the checks fail on any other.`; the reserved-work rule; `Decisions that are his: <classes>. When your work needs one, stop and ask with the ask tool: the facts, two to four options with one line each, your recommendation. Decide everything else yourself and list it in report_result's decisions.` A thread without one gets the prompt it got before.
- **Paths.** With `paths` set, the turn-end check and the full gate fail on each file changed since the thread left trunk (committed, uncommitted or new, ignored files left out) that no glob matches: `gate: <file> is outside this thread's paths (<globs>)`. Globs match as the proof card's.
- **Reserved work.** A region is the lines between comment lines holding `JOCASTA-MINE-BEGIN <name>` and `JOCASTA-MINE-END <name>`, for a name given in `mine` (a region with no end runs to its file's end; files are found with `git grep` over tracked and new files). The prompt says: `Parts that are his (reserved work): <names>. Build around each: mark its place with comment lines holding `JOCASTA-MINE-BEGIN <name>` and `JOCASTA-MINE-END <name>`, leave between them a stub holding `JOCASTA-MINE-TODO` and tests that fail until he writes it, and never fill it in.` The service hashes each region when the agent's turn starts (its state goes from idle to working, which is when a prompt is delivered) and when it ends. A change inside the agent's turn after the region first existed fails the turn-end check and the full gate with `gate: lines inside <name> are his (reserved work); revert them.`; a change between turns (and before his `thread send` to a thread waiting for him) is his: journal `by_hand {name, lines}` (its lines now, 0 when he removed it), and his lines are the ones the agent must keep. The hashes live in the service's memory; after a restart they are read again at the next turn.
- **His part.** While a region holds `JOCASTA-MINE-TODO`, the turn-end check runs no check (they are red until he writes it). A `report_result` then stores the report without the full checks, tells him `<thread>: your part <name> is ready; the checks are red until you write it.` (an urgent line, one per part) and answers the thread `Report stored for <title>; it waits for his part (<names>). Stop here: he writes it and tells you.`; at its turn's end no review starts and the thread sleeps. `jocasta why` says `awaiting your part <names>`. His `thread send` afterwards notes his lines (`by_hand`), runs the checks (as the `check` tool does) and sends his text with `He wrote his part (<names>). The checks now:` and their result, and `Go on, and hand in report_result again when the work is done.`; the thread's next report and task end go through the gate and the review as before.
- **Decisions that are his.** Each `ask` of a thread with classes that he answered (read from its session file when the question ends and at each turn end) is journalled `decision {question, answer}` and appended to `<thread dir>/decisions.md`: `## <question>`, a `<!-- ask <call id> -->` marker that keeps it once, `- At:`, `- Options:` (the form's options or radio and checkbox values) and `- His answer:`. When the classes hold `dependencies`, the proof card finds new dependencies on the thread's branch and the thread has no answered question, `report_result` is refused once: `report: this change adds dependencies (<names>), which he decides. Ask him.` The next report goes through.
- **Pages.** The thread's page gains `Decisions`: `You decided` (from `decisions.md`), then `The thread decided` (from its report's decisions). The weekly page's journal facts gain `Questions per thread`: `decision` lines over the threads reviewed that week.

## Reason
His words of 2026-12-01, on the scope: "do everything even the later one", and on the lightweight parts: "you combine all the good stuff". The idea behind the bench holds the rest: the person stays the author of what matters to him, so the part he keeps for himself is enforced by the same gates every thread meets, and the decisions he named as his reach him as questions instead of being made for him.

## Consequences
- New flags `--path` and `--mine` of `jocasta thread new`, new `thread_start` arguments `paths` and `mine`, new file `<thread dir>/decisions.md` and new journal kinds `by_hand` and `decision` (plan appendix I, `tests/seams.rs`, `docs/abi.md`). No setting, environment variable or exit code.
- A region's hash is per thread and in memory; a change he makes while the service is down is read as the base at the next turn, not journalled.
- The turn-end check sees only edits not yet committed (0617): a region the agent changes and commits in one turn is caught by the full gate at its report, not at that turn's end.
- Keep reserved work if he uses it weekly; keep decisions if sent-back reviews fall while questions per thread stay under 3 (plan step 16).
- The code is split by 0740's kernel line: `src/frontier/server/contract.rs` (paths, regions, the gate's lines, the turn hooks; added to `tests/kernel-modules.txt`, as the gate is kernel work) and `src/frontier/server/decisions.rs` (the classes, `decisions.md`, the dependencies refusal's text, the page's section; outside the kernel). The kernel reaches the decisions only through the review flow (`ReviewFlow::questions_answered`, `refuse_dependencies`) and `thread_setup::decision_classes`, so `tests/kernel-imports.txt` does not grow. The start's parsers `paths_of` and `mine_of` sit in `thread_start.rs` beside `done_when_of`.
- Tests: `contract_tests.rs` (paths and names as given, the outside-paths line, changed files since trunk, regions and their markers, the in-turn change and its line, the between-turn change, the scan; and, importing `decisions.rs`, the classes, the dependencies refusal once, `decisions.md` kept once, the page's section), `review_flow_tests.rs` (the outside-paths gate at the full gate and the turn end; the reserved region at the full gate and `by_hand` in the journal; a report while the TODO marker stands runs no check, tells him and sleeps with no review), `thread_start_tests.rs` (the contract and the classes from trunk in the record and the prompt), `thread_cli_tests.rs` (`--path`, `--mine`), `task_file_tests.rs` (`## Contract`), `production_tests.rs` (`Questions per thread`).
