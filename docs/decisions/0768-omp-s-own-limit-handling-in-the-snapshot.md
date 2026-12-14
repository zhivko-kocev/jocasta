# 0768 omp's own limit handling in the snapshot

- Status: v1 (decided 2026-12-14)
- Kind: seam
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0651 (these two settings are set without a trial)

## Question
omp's usage guide (https://omp.sh/docs/usage) names two settings for running into a subscription's limit: usage-aware fallback, which moves to another account of the same provider and then to the configured fallback models before a hard limit, and Anthropic slow mode, which takes a low-priority lane at the 5-hour limit when Anthropic offers one. Jocasta's omp snapshot sets neither. Does it set them?

## Facts
- omp 19.6.1: `retry.usageAwareFallback` (boolean, default `false`), `retry.usageReservePct` (default 10), `retry.usageReservePolicy` (`confirm`, `auto`, `fail-closed`; default `confirm`: "What to do when every same-provider coding-plan account is inside the reserve margin"), `providers.anthropic.slowMode` (`off`, `auto`; default `off`; `/slow on` sets `auto`).
- This laptop's own values on 2026-12-14 (`omp config get`): `false`, `confirm`, `off`.
- A thread runs with no one at its pane; a `confirm` there waits for an answer that does not come.
- 166 assistant turns in this laptop's omp sessions (2026-08-26 to 2026-12-14) ended with a provider `rate_limit_error`.
- 0651 adopts a setting into the snapshot only after a trial; these change what happens at a limit, not the work, and a trial would need a limit to be reached on purpose.

## Options
| Option | Pros | Cons |
|---|---|---|
| `usageAwareFallback: true`, `usageReservePolicy: auto`, `providers.anthropic.slowMode: auto` | A thread at a limit goes on (another account, a fallback model, or the slow lane) with no question | Work may move to a fallback model or a slower lane without his word |
| The same with `confirm` | He decides each time | An unattended thread waits on a question |
| Leave omp's defaults | Nothing changes | A limit ends the turn |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14: the snapshot sets `retry.usageAwareFallback: true`, `retry.usageReservePolicy: auto` and `providers.anthropic.slowMode: auto`; the reserve stays omp's default 10% and is not written (principle 3). `auto`, not omp's `confirm`, because a thread runs unattended. No trial (amends 0651 for these two).

## Reason
The guide's advice for a limit is already built into omp; Jocasta only has to turn it on for panes no one watches.

## Consequences
- `config/omp/config.yml` carries the three keys; `mise run omp-seams` passes (112 keys).
- `setup_tests.rs`' test of the shipped config's decided values asserts them.
- What omp cannot avoid (every account and fallback at its limit) is 0769's.
