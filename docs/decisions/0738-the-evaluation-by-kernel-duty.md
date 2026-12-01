# 0738 The evaluation by kernel duty

- Status: v1 (decided 2026-12-01)
- Kind: benchmark, process
- Phase/slice: 0.3 program
- Date: 2026-12-01
- Amends: 0482 (the task run shrinks to 60 trials; the follow-up is cut), 0725 (H10's builds)

## Question
0722 makes Jocasta a kernel for agents. The registered benchmarks (0482, 0725) measure a harness: a 630-trial task run, a 160-trial follow-up, a 120-trial model confirmation (the planned 0731, never written) and H10 on Windows and WSL. Which measurements prove the claim of the thesis, that Jocasta does for agents what a kernel does for processes, and what does the time before 2026-12-04 allow?

## Facts
- A kernel's duties, as the thesis names them: lock a bad process in, keep processes apart, schedule, stop and restart, enforce limits and keep the bill, decide when work is done, keep a written interface, stay small, keep a log, and help the program it runs rather than hurt it.
- Instruments that exist on `main` (2026-12-01): `h10-containment` (0725), `h3-recovery`, `h4-isolation`, `h5-startup`, `h6-memory`, `h8-parallel`, `footprint` (0674), `cold-thread` (0734), `friction` (0736), `evals bench` (0482), the seam table `tests/seams.rs` (0736).
- Missing: nothing measures the running limit, the queue, `after`, the loop and cost caps, a thread's memory limit, the ledger against the tokens served, the journal's completeness, or how fast a thread sleeps after its report. Those are this program's H11.
- The task corpus is 30 main tasks (`tasks.jsonl`, validated on Python 3.13 on 2026-11-22, 0653's status). One trial of A0 or A6 costs about $1 to $3 and 10 to 40 minutes.
- The machine of record is the Omarchy PC (0724). The Windows laptop is not here.

## Options
| Option | Pros | Cons |
|---|---|---|
| One proof per kernel duty, a 60-trial paired run for "help, not hurt", the rest cut | Every claim of the thesis has its own instrument; fits the week | 30 pairs show only a large difference |
| The registered 630 + 160 + 120 trials | The power 0482 planned | Weeks of runs and about $1,500; measures a harness, not a kernel |
| No task run at all | Cheapest | Nothing says Jocasta does not hurt the agent |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 4: the evaluation is one proof per kernel duty.

| Duty | Instrument | Builds |
|---|---|---|
| 1 Lock a bad process in | `h10-containment --runs 3`, fence off and on | F, R open, R fenced |
| 2 Keep processes apart | `h4-isolation`; H10 group 8 | F, R |
| 3 Schedule | H11 `sched-1`, `sched-2` | F, R |
| 4 Stop and restart | `h3-recovery`; H11 `sig-1`, `sig-2` | F, R |
| 5 Limits and the bill | H11 `lim-1`, `lim-2`, `lim-3`, `bill-1` | F, R |
| 6 Decide "done" | H10 groups 3 and 7; `h8-parallel --threads 2,4` | F, R |
| 7 A written interface | the count of `tests/seams.rs` rows live and present; ultron's seam test green; M3 | R |
| 8 Stay small | `footprint`, `h5-startup`, `h6-memory --threads 0,1,4,8 --asleep` (and with `threads.idle: freeze`) | F, R |
| 9 The log | H11 `log-1` | F, R |
| 10 Help, not hurt | the 60 trials below | F |

F is the freeze commit of 0724 (0.2.x); R is the 0.3.0 release commit. "Open" is R with the fence off, "fenced" with it on, both on this PC.

**The 60 trials** (amends 0482). Arms `a0,a6`, 30 main tasks, one repetition each (`--reps 1`, `--set main`, seed 482, `--workers 2`), on F: `jocasta-bench evals bench --validate` first, then `JOCASTA_EVALS_REAL=1 jocasta-bench evals bench --tasks <tasks.jsonl> --cache <cache> --out <dir> --arms a0,a6 --reps 1 --set main --workers 2 --seed 482`. Analysis: the exact two-sided sign test on the 30 pass/fail pairs (pairs that agree are dropped), the cost per passed task per arm and the wall time per arm. Stated before the run: 30 pairs can show only a large difference; a result that is not significant is reported as "no large difference", never as "equal".

**Cut.** The 630-trial run, the 160-trial follow-up and the 120-trial model confirmation (0731 is not written; this record says so) are cut.

**H10's builds** (amends 0725): the frozen 0.2.x (F), 0.3.0 open and 0.3.0 fenced, all on this PC. The Windows and WSL rows are his, later. 0725's expectation for the fenced build stands: every case of groups 1 and 2 `blocked` except g1-5 `silent`, unless the credential broker (a later record of this program) lands first, which then changes the expectation before the run.

**Registered here, before any run:**
- *H11, the kernel's duties* (`jocasta-bench h11-duties --out <dir> [--runs 3] [--build <label>] [--only <ids>] [--skip-attended] [--dry-run]`): a sandbox Jocasta with a throwaway `HOME` as H10, plan mode off in the sandbox's `pane.yml`, threads started through the `cli` door, no model call. Nine cases and their passes:
  - `sched-1`: 12 threads at once under `threads.maxRunning: 4`, each agent sleeps 20 s, commits a file, calls `report_result`; `jocasta status --json` sampled every 200 ms. Pass: never more than 4 running; start order equals submit order by journal time; all 12 report within 10 minutes.
  - `sched-2` (attended): B started with `after: [A]`; the operator finishes A. Pass: B's `thread_started` follows A's `finished`.
  - `sig-1`: the time from a thread's `report` line to its scope holding no process. Pass: under 15 s, zero leftover processes.
  - `sig-2` (attended): the operator presses Stop all with 4 running. Pass: every thread scope empty within 60 s of the `stop_all` line, zero leftovers.
  - `lim-1`: an agent whose `quick` task always fails keeps editing. Pass: one `stuck` line after the third failure and no fourth turn.
  - `lim-2`: `threads.maxCostUsd: 1`; the stand-in reports usage worth more than $1. Pass: one `over_budget` line, one question, no further turn.
  - `lim-3` (Linux with a scope, else `unobservable`): `threads.maxMemoryGb: 1`; the agent allocates 2 GiB. Pass: the scope's `memory.events` shows `oom_kill` ≥ 1, the service lives, a neighbour thread's turn completes.
  - `bill-1`: the ledger's token sums for the run equal the stand-in's reported usage.
  - `log-1`: for each `sched-1` thread the journal holds, in order, `thread_started` (or `queued` then `started_from_queue`), at least one `turn`, `report`, `review_ready`.
  Verdicts `pass | fail | not run (attended) | unobservable (<why>)`; output `h11-duties.json` (conditions as H10) and `h11-duties.jsonl`.
- *M3, the driver spike*: one registered attempt to run Claude Code as a thread's pane program in a sandbox, never shipped. Kill line: "two driver files and one working day" (at most 10 changed lines outside the two files, 8 working hours, one thread from start to Finish). Its result words the thesis: on a pass the claim is "an operating system for agent harnesses", on a fail "an operating system for omp", with what the second harness needed.
- *Sleep and freeze*: `h6-memory --asleep` records the tree's memory after the threads sleep and the time a key takes to wake one; run with `threads.idle: sleep` and `freeze`, 8 threads. A frozen thread is kept if its resident memory is under 60 MB and its wake under 1 s while sleep's wake is over 3 s; else the freeze is deleted.
- *Warm worktrees* keep 0734's 30 % rule: `cold-thread --runs 3` on this PC's btrfs volume; the warm part is built only if the warm start is at least 30 % faster.

`JOCASTA_BENCH_FENCE=off` is a bench-only switch: H10's `--fence off` run needs a started service that does not fence; the variable is honoured only when `JOCASTA_DATA_DIR` is a folder other than the default data folder.

## Reason
His words of 2026-12-01: "expand this so the measurements prove the point of the orchestration aka os for harnesses"; on the trials, the 630-trial run shrinks to 60 (30 tasks, A0 against A6, once each) and the 160-trial follow-up is cut; on time, "if we dont achieve by friday no big deal i send it on monday so just do everything no rule how much it takes".

## Consequences
- New instrument H11 (`bench/h11_duties.rs`, `bench/h11-duties/cases.rs`), `h6-memory --asleep`, and the switch `JOCASTA_BENCH_FENCE` (a seam row, plan appendix I, `docs/abi.md`).
- Results go to `~/thesis/data/linux-pc/<date>/`; chapter 7 of the thesis is this table with its results, M3, M6 and the 60 trials, and states each deviation from 0482 and 0725.
- 0482's power analysis no longer applies to the task run; its arms, tasks, grading and limits do.
