# 0767 `jocasta thread new` takes `--budget` and `--after`

- Status: v1 (decided 2026-12-14)
- Kind: seam
- Phase/slice: 0.4.0
- Date: 2026-12-14

## Question
Claude Code's cost guide and omp's best-practices guide both start bounded, ordered work from the shell. The boss's `thread_start` takes `budget` (a thread's dollar cap) and `after` (0687), but `jocasta thread new` has no flag for either, so a start from the shell can't be capped or queued behind another thread. Does the word get them?

## Facts
- `src/kernel/tools.rs:418-419` reads `budget` with `budget_of` (a number, 1 or more) and `after` with `after_of` (a list of thread references, resolved like `thread_send`'s; unknown is an error) for every door, the `cli` door included.
- `src/shared/thread_cli.rs` `new_thread_request` builds the `cli` request and knows neither flag; `--anything-else` is usage (exit 2).
- 0741's parity test lists boss tools against words, not flags; it does not change.

## Options
| Option | Pros | Cons |
|---|---|---|
| `--budget <usd>` once and `--after <thread>` repeatable, passed as `budget` and `after` | The shell starts what the boss starts; the service keeps its one rule for each | Two more flags |
| Leave them to units (`--from`) | No new flag | A one-off start needs a unit file |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14: `jocasta thread new … --budget <usd> --after <thread>…`. `--budget` takes one value, trimmed and read as a number that is finite and above 0, given once, sent as the number `budget`; `--after` is repeatable, each value sent unchanged in the array `after`. Anything else is the usage, exit 2. The service's own rules (a budget of 1 or more, an `after` it can find) refuse the rest, as they do for the boss.

## Reason
One start, the same arguments, whichever door it comes through.

## Consequences
- `THREAD_USAGE`, `docs/abi.md`'s `jocasta thread` row, README and the manual name both flags.
- Tests in `thread_cli_tests.rs`: the request with both, and `--budget abc`, `0`, `inf`, twice, a bare `--budget` and a bare `--after` as usage.
