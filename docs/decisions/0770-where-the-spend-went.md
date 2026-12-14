# 0770 Where the spend went: `jocasta usage` and the weekly brief

- Status: v1 (decided 2026-12-14)
- Kind: product, seam
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0680 (the weekly brief gains a section); replaces the one-off session report of 0658

## Question
Claude Code's cost guide: `/usage` attributes the spend and recommends a change for any part at 10% or more. Jocasta's weekly brief has spend by role (0750) and journal counts, no advice; the session report of 0658 (a Python script outside the repository, 2026-08-25 to 11-23: subagents and the advisor 65.8%, requests above 200k tokens 55.2%, 807 cold-cache wakes $1,185 above a warm read) was never run again. Does Jocasta say where the spend went and what to change?

## Facts
- `src/kernel/ledger.rs` reads omp session files into `SessionRecord`s with `RequestRow {agent, at, provider, model, input, cache_read, cache_write, cost}`; `agent` is `main` or the transcript's name (a subagent, `__advisor`).
- `waste_of` counts a cache miss as a request more than `CACHE_MISS_IDLE_MS` (5 min) after the previous one on the same provider and model that writes `CACHE_MISS_WRITE_TOKENS` (10,000) or more.
- `omp_model_cost(provider, model)` is dollars per million tokens (`ledger_tests.rs`: a model priced 3/15/0.3/3.75).
- `weekly_brief::spend_by_role` lists a window's session files through a throwaway `SessionIndex` and maps each to its project by its working folder (`spender_of`).
- Limit stops (0769) are in the session files as assistant entries, not in `RequestRow`s.

## Options
| Option | Pros | Cons |
|---|---|---|
| A word `jocasta usage [--days n]` and a weekly-brief section, both from one reader of the window's session files | The guide's advice where he reads; the numbers 0658 measured, from the product | One more read of the week's sessions |
| Only the weekly brief | No new word | No answer between Mondays |
| Run 0658's script again | Nothing new to build | Outside the product; nobody reruns it |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14:
- `ledger::cache_misses(record)` holds `waste_of`'s rule and `waste_of` calls it.
- New `src/frontier/server/advice.rs`: `ADVICE_SHARE = 0.10`, `LARGE_CONTEXT_TOKENS = 200_000`; `spend_of(records, from, to)` over the request rows in the window gives the total, the requests, the cache-read share, the advisor's cost (agent `__advisor` or ending `/__advisor`), the subagents' (every other agent not `main`), requests above 200k tokens of input, cache read and cache write, and cold-cache wakes (`cache_write × (cache-write rate − cache-read rate)` per million, a model without a price skipped); `advice` gives one row per part at 10% of the total or more, largest first, and one per context file (0771) whose estimated cost is that share.
- `jocasta usage [--days <n>]` (1 to 366, default 7), a read that never asks; the `cli` command `usage`:
  ```
  Spend, last 7 days: $518.20 in 12,340 requests · cache read 97%
  Where it went (10% or more; the rows overlap):
    55%  $285.00  Requests above 200k tokens: …
  Context files:
    acme-api  AGENTS.md  about 1,800 tokens a request
    Jocasta's own: threads about 750 (ponytail.md), the boss about 2,650 (boss-manual.md)
  Limit stops: 3
  ```
  With no row: `Nothing took 10% of the spend or more.`
- The weekly brief gains `Where the spend went` after `Production and cost`, the same rows, or `Nothing took 10% of the week's spend or more.`
- The texts are the builders' (0363).

## Reason
The guide's habit, built on the ledger Jocasta already keeps.

## Consequences
- `Word::Usage { days }`, `WordCall::Usage`, the `cli` command `usage` answered through `Status` (no new kernel import); `docs/abi.md` gains the command and its lines.
- The thesis's table of where the spend goes is this word's output.
