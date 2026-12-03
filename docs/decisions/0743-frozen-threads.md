# 0743 Frozen threads

- Status: dropped (built 2026-12-01; deleted 2026-12-03: it failed its keep rule, and he answered to delete it)
- Kind: product, seam
- Phase/slice: 0.3 program, part five (U3; Linux)
- Date: 2026-12-01
- Amends: 0676 (a thread that would sleep may be frozen instead, where the setting asks it and the machine allows it)

## Question
A thread that has reported sleeps at once (0676): its omp ends, the pane shows the sleeper, and a key, a `thread_send`, a review fix or a finish starts omp again with `--restore`, which takes seconds. On Linux a thread's omp runs in a systemd scope (0730), and cgroup v2 can freeze every process of a scope and push its memory out to a compressed swap. Should a thread be frozen instead of put to sleep, when, and what does he see?

## Facts
- `src/frontier/server/sleep.rs`: `PaneSleeps::sleep` ends the omp (`end_omp`) and respawns the pane as the sleeper; `wake_thread` relaunches it; a pane under way is claimed `busy`, which `refresh.rs` (`closed_threads`) and `pane_launch.rs` (`omp_ended_at`) read as "no crash, no closed thread". Every wake (`wake_by_key`, `Tools::send`, `review_flow.rs`, `finish.rs`, `ci_watch.rs`, `reopen.rs`, `turns.rs`) goes through `wake_thread`.
- `src/frontier/server/fences.rs`: `Fences::wrap` starts a thread's command in `systemd-run --user --scope --unit jocasta-<task>` where `scopes_work()`, and `<thread dir>/fence.json` keeps the unit; `memory_gb` finds the unit's cgroup with `scope_control_group` and reads it with `cgroup_memory_gb(root, group)` (`src/shared/fence.rs`).
- On this PC (Omarchy, kernel 7.2.15) a user scope's cgroup under `user@1000.service` holds `cgroup.freeze`, `memory.current` and `memory.reclaim`, and `/proc/swaps` lists `/dev/zram0` and a swap file.
- A frozen process takes no signal but `SIGKILL` until it is thawed: a scope left frozen when the service stops would keep its processes.
- In Jocasta's own shell (0683) a key in a pane is written to its pty (`Pane::send`); a sleeper's key asks the service for its wake with the pane's key (`ask_wake`, `cli` command `wake`).

## Options
| Option | Pros | Cons |
|---|---|---|
| A setting `threads.idle: sleep \| freeze`, default `sleep`; freeze only with a live scope and a swap device, else sleep as before; a measured keep-or-delete rule | Wakes in well under a second where it works; nothing changes for anyone who doesn't ask; the measurement decides | One more state for the board, `jocasta why` and the wake paths |
| Freeze always where possible | No setting | Changes 0676 for everyone before it is measured |
| Keep sleep only | Nothing to build | A reviewed thread waits seconds for omp to come back each time |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 13 (U3; Linux): settings `threads.idle: sleep | freeze` (default `sleep`) and `threads.frozenMaxMinutes` (default 240). Where the sleep rule would put a thread's pane to sleep, the setting is `freeze`, the thread has a live scope (its `fence.json` unit's cgroup has `cgroup.freeze`) and `/proc/swaps` lists a device: `1` is written to the scope's `cgroup.freeze`, then its `memory.current` to `memory.reclaim` (a partial reclaim is fine), and the journal gets `frozen {before_mb, after_mb, pane}`. The pane is claimed busy as a sleeper is, so silence is not read as a crash, and it does not count as running for the queue (0687). A key (Jocasta's shell asks the wake on any key into a frozen pane), `thread_send`, a review fix or a finish writes `0` to `cgroup.freeze` first and journals `woke {from: "frozen", ms}`. Frozen longer than `threads.frozenMaxMinutes`, it is thawed and put to sleep. Without swap or scope it sleeps as before, and `jocasta diagnose` prints `freeze: not possible (<why>)` (else `freeze: possible (threads.idle: <value>)`). Code: `freeze`, `thaw`, `reclaim`, `swap_present` in `src/shared/fence.rs`, each taking the cgroup root (or `/proc`) as `cgroup_memory_gb` does; the rule in `src/frontier/server/sleep.rs`. The board's row and the dock say `frozen` where they say `asleep`; `jocasta why` names the wait `frozen`. The keep-or-delete rule (plan step 39): in `h6-memory --asleep` run both ways with 8 threads, a frozen thread's resident memory is under 60 MB and its wake is under 1 s while sleep's wake is over 3 s; else this slice is deleted.

## Reason
His words of 2026-12-01: "do everything even the later one", and on the evaluation, "expand this so the measurements prove the point of the orchestration aka os for harnesses": duty 8 (stay small) is measured with `threads.idle: freeze` beside sleep.

## Consequences
- New settings `threads.idle` and `threads.frozenMaxMinutes`; new journal kind `frozen`; `woke` gains `from` and `ms` on a thaw; `slept` and `frozen` gain `pane`, the pane a key wakes. Plan appendix I, `docs/abi.md`, the manual.
- The service thaws every frozen scope when it stops, so no frozen process outlives it; a service that is killed outright leaves a frozen scope frozen until `systemctl --user kill <unit>.scope` or a write of `0` to its `cgroup.freeze`.
- `h6-memory --asleep` (step 12) measures both ways; the result goes into this record's Measured section, and a failed rule deletes the code.

## Measured: frozen threads are deleted
2026-12-03, on the quiet PC (Omarchy, btrfs, `/dev/zram0` and a swap file), R (0.3.0, real model), `jocasta-bench h6-memory --tools omp --threads 0,1,4,8 --runs 1 --asleep` once with `threads.idle: sleep` and once with `threads.idle: freeze` (`~/thesis/data/linux-pc/2026-12-03/h6-memory-R-sleep/` and `h6-memory-R-freeze/`, each with its README):
- 8 threads resting, RSS of the one Jocasta tree: asleep 896.6 MB, frozen 2,746.8 MB.
- A frozen thread's pane: 235–236 MB RSS (the scope's own charge after `memory.reclaim` was 9–11 MB; RSS counts the pages it shares with the other omps) against the rule's 60 MB: **fails**.
- A frozen thread's wake: 1.24 ms (under 1 s: passes). A sleeping thread's wake: 800.5 ms against the rule's "over 3 s": **fails**; sleep is already fast enough that freezing buys nothing a person notices.

The rule fails on two of its three parts. His answer of 2026-12-03: delete it, as the rule says. Deleted by his answer: the settings `threads.idle` and `threads.frozenMaxMinutes`, the freeze, thaw, reclaim and swap check in `kernel/fence.rs`, the freeze path of the sleep rule (`kernel/sleep.rs`), the board's and `jocasta why`'s `frozen`, the journal kind `frozen` and `woke`'s `from: "frozen"`, the `freeze:` line of `jocasta diagnose`, the frozen pane's wake in the shell, and the freeze mode of `h6-memory --asleep` (which stays and measures sleep). `slept` keeps its `pane`. The manual, `docs/abi.md` and plan appendix I say so; no seam row named the settings.
