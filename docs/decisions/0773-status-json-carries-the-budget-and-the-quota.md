# 0773 `status --json` carries the day's budget and the quota; ultron 0.4.1 shows them

- Status: v1 (decided 2026-12-14)
- Kind: file format
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0739 (the `status --json` format gains keys)

## Question
Claude Code's cost guide keeps usage in view in the status line. ultron's bar reads `needsYou`, `underway` and `front.project` from `jocasta status --json`, not the spend, and the document carries neither the day's budget (0750) nor the quota windows the HUD reads (0456, 0669). Does the bar show them?

## Facts
- `docs/abi.md`: a format of schema 1 only gains keys; a removal needs a record and a new version (0739). Adding keys keeps schema 1.
- `Day::quota()` holds the subscription windows as the HUD last read them, each the most used of that window across his accounts (`QuotaWindow {window, used, resetsAt?}`).
- `settings::read_day_budget_usd()` is `budget.dayUsd` or none.

## Options
| Option | Pros | Cons |
|---|---|---|
| Add `budgetDay` and `quota` to `status --json`; ultron shows the spend, the budget and the 5h window | One read gives the bar what it needs; no new command | Two more keys in a published format |
| ultron runs `omp usage --json` itself | No change to Jocasta | A second, slower read; no budget |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14:
- `status --json` gains `budgetDay` (`budget.dayUsd`, `null` when unset) and `quota` (`[{window: "5h" | "7d", used, resetsAt?}]` from the HUD's last read, `[]` before one). Schema stays 1.
- ultron 0.4.1: `JABI_STATUS` prints three more lines (today's spend, the day's budget, the 5h window's percent, each whole or empty); the bar's Jocasta block appends ` · $12/$40` (` · $12` without a budget, nothing without a spend) and ` · 5h 42%`, and turns urgent at 85% of the 5h window or once the spend reaches the budget.

## Reason
The guide's habit of usage in view, from the document ultron already reads.

## Consequences
- `tests/abi-samples/status.json` and ultron's fixture carry the two keys.
