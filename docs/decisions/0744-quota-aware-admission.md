# 0744 Quota-aware admission and a start's priority

- Status: v1 (decided 2026-12-01)
- Kind: product, seam
- Phase/slice: 0.3 program, part five (K13)
- Date: 2026-12-01
- Amends: 0687 and 0676 (a start waits for quota as well as for room, `now` starts go before `whenever` ones, and the memory-pressure sleep takes a `whenever` thread first)

## Question
The queue of 0687 starts a thread whenever there is room under `threads.maxRunning`, and the memory-pressure sleep of 0676 takes the longest idle pane. Neither knows his subscription: a heavy thread started while every account's 5-hour window is nearly spent stops halfway through its work, and a start he doesn't need soon competes with one he does. When does a start wait for quota, how does he say a start can wait, and what does the sleep rule do with it?

## Facts
- `src/frontier/server/quota.rs` reads `omp usage --json --redact` into one `QuotaAccount {name, 5h, 7d}` per account (0669); `src/frontier/server/day_poll.rs` (`Day::read_quota`) keeps the last good read, and `Day::quota_accounts` gives it to any part of the service. A window's `used` is a fraction, above 1 past the limit.
- `src/frontier/server/pending.rs`: `PendingQueue::tick` starts the oldest start that isn't blocked and whose `after` are met while there is room; `PendingArgs` is what is stored in `<data>/projects/<pid>/pending.json`; `queued` journal lines hold `after`.
- `src/frontier/server/thread_start.rs`: `ThreadStarts::admit` decides, for a start that isn't the queue's own, whether it goes or is stored; `StartOptions` carries `heavy` (0590), `budget` (0686) and `after`.
- `src/frontier/server/sleep.rs`: under `checks.memoryReserveGb` the sleep rule puts one more idle pane to sleep per tick, the longest idle first (0676).
- `src/frontier/server/why.rs`: `jocasta why` names a waiting start's reason (`waits on …`, `blocked`, `waits for room`), and 0741 left `waits for quota` to this step.
- `src/shared/thread_cli.rs`: `jocasta thread new` takes `--title`, `--done-when` and `--heavy`.

## Options
| Option | Pros | Cons |
|---|---|---|
| Hold heavy starts while every account's 5h window is at a setting (default 85 %), let other starts go; a `priority` of `now` or `whenever` per start | A heavy thread doesn't start into a spent window; light work goes on; he says what can wait | One setting, one argument and one flag to document |
| Hold every start at the setting | Simplest rule | Light threads, which spend little, wait too |
| No hold; the toast at 80 % (0456) stays the only signal | Nothing to build | He meets the limit mid-thread |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 14:
- Setting `threads.quotaHoldAt`, a fraction from 0 to 1, default 0.85, 0 turns the hold off. While every account's 5h window, as the last `omp usage` read has it, is at the setting or more, a heavy start waits: `Queued: <title> waits for quota: every account's 5h window is at <n>% or more; it starts when one falls under it.`; its `queued` journal line gains `"reason": "quota"`; `today` and the board list `<title> waits for quota: every account's 5h window is at <n>% or more`; `jocasta why` says `waits for quota: …`. An account whose 5h window is unknown, or no account read yet, holds nothing. Starts that aren't heavy go.
- The reasons a start with room and its `after` met still waits are one enum, `pending::Hold`, with one line per reason; closing time, a spent budget and the night shift join it in their steps.
- `thread_start` gains `priority: "now" | "whenever"` (default `now`), `jocasta thread new` the flag `--whenever`. The queue starts every waiting `now` start before a `whenever` one, each in the order queued. A stored start keeps `"priority": "whenever"` in its `args`, a thread in its `thread.json`.
- Under memory pressure the sleep rule puts a `whenever` thread's pane to sleep before any other idle pane, then the longest idle as before.

## Reason
His words of 2026-12-01 on scope: "do everything even the later one".

## Consequences
- Seam rows in `tests/seams.rs` for the setting `threads.quotaHoldAt` and the flag `--whenever`; `docs/abi.md` names the setting, the flag, the tool argument `priority` and the `queued` line's `reason`; a paragraph in plan appendix I; manual and README entries.
- `tests/seams.rs` gains the id kind `setting:`, asserted by the name the binary carries.
- The hold is read from the HUD's last quota read, so it moves when that read does (every 5 minutes, `QUOTA_MINUTES` in `src/frontier/server/day.rs`); a start the hold keeps starts on the next queue tick after a window falls under it.
- Keep it if he stops hitting a window mid-thread.
