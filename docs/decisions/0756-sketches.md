# 0756 Sketches

- Status: v1 (decided 2026-12-01)
- Kind: product, seam
- Phase/slice: 0.3 program, part eight (C5)
- Date: 2026-12-01
- Amends: 0513 (reopened: a sketch has no plan mode and no review, which 0513 kept for every thread: "the machine reviewer always runs", and plan mode stays until the plan gate by size is decided)

## Question
Every thread opens in plan mode, waits for his approval and ends in a review (0285, 0453, 0513). That is right for work that lands, and too slow and too dear for "what if we tried …": a rough try he looks at and throws away or builds properly. How does he try an idea quickly without the plan, the review or a merge, what does it cost, and how does a good one become a real thread?

## Facts
Verified 2026-12-01 in this worktree.
- `src/frontier/server/thread_start.rs`: every start goes through `ThreadStarts::start_with`, whose branch and folder come from `worktrees::thread_place` (`feature/<slug>` in `<project>.wt/<slug>`); the running limit (`admit`, 0687) and the fence (`Panes::fenced`, 0730) apply to every start there.
- `src/frontier/server/pane_launch.rs`: `after_overlay` loads `config/heavy.yml` for a heavy thread and `config/review.yml` for a pull-request review (which turns `plan.defaultOnStartup` off), and `--max-cost` from `thread_budget` (0686).
- `config/omp/config.yml` names his `smol` role (`modelRoles.smol`); `config/heavy.yml` shows a role may name another (`default: "@slow"`).
- `src/frontier/server/review_flow.rs`: `task_ended` starts the review turn; without a trunk or a branch it skips it, marks the commit reviewed, announces the task done and hands off.
- `src/frontier/server/finish.rs`: `Finisher::finishable` holds Finish's refusals before any merge or PR, for every door (the key form, the boss's tool, `jocasta thread finish`, a brief's button).
- `src/shared/words_cli.rs`: 0741's `parity` test fails when a boss tool has no word in `BOSS_TOOL_WORDS`.
- `src/frontier/server/refresh.rs` runs a full refresh step list on the tick; `weekly_brief.rs` builds the weekly brief from the journal and the task records.

## Options
| Option | Pros | Cons |
|---|---|---|
| A thread kind `sketch`: its own branch prefix, no plan mode, no review, the `smol` role, a small cap, never merged, graduated into a real thread, removed after some days | Cheap and quick; the fence, the running limit and the journal hold as for any thread; nothing rough reaches trunk | One more kind for the start, the finish and the review to know |
| A thread with plan mode off and a low budget, nothing else | Nothing new | It can be merged; it is reviewed at full cost; nothing cleans it up |
| No sketches | Nothing to build | He tries ideas by hand or pays a full thread for each |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 27 (C5):
- **The words.** `jocasta try <project> "<what if>" [--n 1..3]` (`cli` command `sketch start`, arguments `project`, `what_if`, `n`) and the boss's tool `sketch_start` with the same arguments. `n` sketches of the idea start, titled by its first words, `<title> (k of n)` when there are several, each told to take its own approach. The boss's tool asks as `thread_start` does (a project other than the one he last focused); `jocasta try` asks his Allow in his terminal before anything starts, by 0741's rule: a sketch has no plan to wait at and spends at once, and a pane could run the word as him. `try` is `sketch_start`'s word in `BOSS_TOOL_WORDS`.
- **The kind.** A sketch is a thread of kind `sketch` (`thread.json` `kind`, `pending.json`'s stored `args.kind`) on branch `sketch/<slug>` in the same `<project>.wt/` folders. Its omp loads `config/sketch.yml` after the project's overlay: `plan.defaultOnStartup: false` and `modelRoles.default: "@smol"`. Its cost cap is `sketch.maxCostUsd` (default 2), unless the start gives a budget. It is fenced and counted by the running limit as threads are; a start over the limit waits in the queue.
- **No review.** Its task's end announces it done and hands off with no review turn; `report_result` says a sketch has no review.
- **Never merged.** Finish refuses it at every door: `Finish: a sketch is never merged; graduate it first.`
- **Graduate.** `jocasta try graduate <sketch>` (`cli` command `sketch graduate`, argument `thread`) starts an ordinary thread in the sketch's project, titled as the sketch without ` (k of n)`, whose brief is the sketch's idea plus `Start from sketch <branch>: read its diff and build it properly.` It plans first, so it asks nothing, as `jocasta thread new`. The sketch's record keeps `graduatedAt`.
- **Removal.** At most every 10 minutes the refresh tick finds every sketch older than `sketch.keepDays` (default 7): an open one's workspace is closed and its worktree removed whatever it holds, a closed one's folder likewise, then its branch is deleted, its record closed as removed and left in state `sketch removed`, and the journal gets `sketch_removed {branch, days}`. What can't go yet is logged and tried on the next sweep.
- **The week.** The weekly brief's journal facts gain `Sketches: <n> made, <m> graduated, $<x>` (sketches created in the week, those graduated, their spend).

## Reason
His words of 2026-12-01 on scope: "do everything even the later one".

## Consequences
- Seam rows in `tests/seams.rs` for `command:jocasta try`, the flag `--n` and the settings `sketch.maxCostUsd` and `sketch.keepDays`; `docs/abi.md` names the word, the tool and its arguments, the `cli` commands, the journal kind `sketch_removed`, `config/sketch.yml` and the settings; a paragraph in plan appendix I; manual and README entries.
- `worktrees::thread_place` takes the branch prefix (`feature` or `sketch`).
- A sketch's worktree is removed with its uncommitted changes after its days: its changes were only ever its own. He graduates what he wants to keep.
- Keep it if he graduates some and the weekly cost stays under his cap.
