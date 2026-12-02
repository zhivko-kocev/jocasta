# 0761 H11's three cases settled by his answers

- Status: v1 (decided 2026-12-02)
- Kind: benchmark
- Phase/slice: 0.3 program, part nine
- Date: 2026-12-02
- Amends: 0738 (the passes of H11's `log-1`, `sig-2` and `lim-3`)

## Question
H11's first run on `main` (one run, the stand-in model) failed three cases because 0738 wrote their passes against what other records decided: `log-1` wants a `turn` line before the `report`, `sig-2` wants every thread scope empty after Stop all, and `lim-3` wants an `oom_kill`. For each, does the product change or the benchmark?

## Facts
- `log-1`: 0735 writes a thread's `turn` line when its omp run ends. A report handed in during a turn is journalled before that turn's `turn` line, so 0738's order `turn, report` fails a thread that did everything right.
- `sig-2`: 0686 and its confirm box (`Stop every running turn?`) say Stop all sends `abort` to every pane and leaves phases and stuck states as they are. Each thread keeps its omp, idle, so its scope is never empty; 0738 wanted it empty.
- `lim-3`: on this PC (swap on, zram), `MemoryMax=1G` alone held the scope at its limit and swapped the excess out: 5,116 `max` events, a 1,024 MB `memory.peak`, 1,242 MB in swap, no `oom_kill`. `MemorySwapMax=0` would kill it but stops 0743's frozen threads pushing memory to swap.
- `docs/status.md` laid out the three conflicts for him on 2026-12-02 with the ways out of each.

## Options
| Option | Pros | Cons |
|---|---|---|
| Reword the three passes to what the product decided (the benchmark changes) | The product stays as 0686, 0735 and 0743 decided; each pass still proves its duty | Passes change after a run; the change is written here, before R's run is judged |
| Change the product: a `turn` line at the report, Stop all ending threads, `MemorySwapMax=0` | 0738's passes stand | Changes decided behaviour to suit a benchmark; Stop all would lose what it means; frozen threads lose swap |
| Change the stand-in to report in a second turn (`log-1` only) | No record moves | Hides the order a real agent produces |

## Recommendation
The first option, for all three.

## Choice
His answers of 2026-12-02, one per case. The benchmark changes, not the product.

- **`log-1`.** Pass when each `sched-1` thread's journal holds its start (`thread_started`, or `queued` then `started_from_queue`), a `report`, at least one `turn` and `review_ready`, with `review_ready` after both the `report` and the `turn` that held it; `report` and `turn` come in either order. The turn that held a report is the thread's first `turn` line at or after it, else its last one before it. Every `queued` line still needs its `started_from_queue`.
- **`sig-2`.** Stop all keeps its meaning (0686: it ends every turn; threads keep their phases). Pass when, within 60 s of the `stop_all` line, every running thread's turn has ended (none of the case's threads working in `status --json`: omp idle, the turn's tool call aborted) and no process other than the thread's idle omp remains in its scope: its tool children are gone. An `omp` process and what holds it inside the scope (the fence's `bwrap`) count as the thread's omp. The evidence records how many omp processes remain.
- **`lim-3`.** Being held at the memory limit counts as enforced. Pass when the scope's `memory.events` shows `max` > 0 (the limit reached and held) or `oom_kill` ≥ 1, `memory.peak` (else the highest `memory.current` sampled) is no more than 5 % over the limit (1,075 MB of 1,024 MB), the service lives and the neighbour thread's turn completes. The bench samples the scope while the allocation runs, until a kill or until the allocation's command comes back.

## Reason
His words of 2026-12-02: on `log-1` and on `sig-2`, "what is the best approach here?", leaving the choice to the builder; on `lim-3`, "swap_counts". The best approach for `log-1` and `sig-2` is to change the benchmark: 0735 places a report before its turn's line for a reason (the line closes the run), and the pass should check that the review comes after both, not that the agent's work arrives in a fixed order; Stop all is his brake on spending and must not end threads he means to keep, so its proof is that every turn stops and nothing the turns started survives, which is what a kernel's stop owes. For `lim-3` his choice is that a scope held at its limit, swapping the excess, is a limit enforced; the 5 % bound keeps a limit that leaks from passing.

## Consequences
- `bench/h11_duties.rs`: `log_gaps` replaces `missing_in_order`; `judge_sig2` takes a `Stopped` (the turns' end, each scope's clearing, leftovers, omp left), and `split_scope` counts a scope's processes from `/proc`; `judge_lim3` accepts `max` > 0 and bounds the peak. `bench/h11-duties/cases.rs` words the three passes as above; `bench/h11_duties_tests.rs` covers each rule.
- No product change, no new seam. `bench/README.md`'s H11 section and `docs/status.md` say so.
- Runs already made judge again from their evidence where it holds what the new rule needs: `log-1` from the journal, `lim-3` from `atLimit` and `peakMb`; an old `sig-2` row has no turn time or omp count and is run again.
