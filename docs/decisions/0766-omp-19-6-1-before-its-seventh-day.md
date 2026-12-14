# 0766 omp 19.6.1 before its seventh day

- Status: v1 (decided 2026-12-14)
- Kind: process, seam
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0723 (once)

## Question
The 0.4.0 iteration reads omp's best-practices guide and builds on settings omp added after 19.4.1 (`retry.usageAwareFallback`, `providers.anthropic.slowMode`, stream rules tested with `omp ttsr test`). omp 19.6.1 was published on 2026-12-14. Is 0.4.0 checked with it, before its seventh day?

## Facts
- 0723: Jocasta follows the newest omp release that is at least 7 days old; on 2026-12-14 that is 19.4.8 (2026-12-07).
- `mise run omp-seams` on 19.6.1 at first failed: `config/headless.yml: omp 19.6.1 doesn't know async.enabled`. omp 19.4.10's changelog: "`async.enabled`, `bash.autoBackground.*`, and `eval.autoBackground.*` have been removed". 19.6.1 has `async.printWake` (default `true`): "In print mode (-p, --mode json), keep running after the last prompt for managed job results and wake the session to handle them", which is what `async.enabled: false` was set for (the weekly review's reviewer subagent, 0470).
- With that key gone, `mise run omp-seams` passes: "omp 19.6.1 knows all 108 keys Jocasta writes".
- 5.5's list re-read against the changelog from 19.4.2 to 19.6.1: no extension event, session entry type, CLI flag or `omp usage --json` field Jocasta reads was removed or renamed. A backgrounded bash result still carries `details.async {state, jobId, type}` (session files of 2026-12-13 and 14); `omp usage --json` still has `limits[].window.id` `5h`/`7d` with `amount.usedFraction`. Breaking changes that do not touch Jocasta: `/modelpreset` sets `modelPreset` (Jocasta sets none), `disabledExtensions` adds across layers, extension widgets are scoped to a conversation (the bridge registers none), `encourageEdits` and `out.enabled` removed (Jocasta sets neither).
- The benchmark build stays frozen on 19.4.1 (0724); nothing is measured again.

## Options
| Option | Pros | Cons |
|---|---|---|
| Check 0.4.0 with 19.6.1 now, once | The iteration uses settings and stream-rule tests of the omp it ships with | A release under 7 days old |
| Check it with 19.4.8 | The 7-day rule holds | `async.enabled` breaks there too; the guide's settings are checked against an older omp |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14: 0.4.0 is checked with omp 19.6.1, a one-time exception to 0723. `config/headless.yml` no longer sets `async.enabled`; omp's default `async.printWake: true` keeps print mode up for the reviewer's result.

## Reason
The iteration is grounded in omp's current guide; checking it with an older omp would check different settings.

## Consequences
- `config/headless.yml` sets only `advisor.enabled: false`; its test in `e2e_allow_tests.rs` says so.
- Plan 5.4's omp row names 19.6.1 on 2026-12-14; README and the manual name it at the release.
- The 7-day rule holds again from the next release.
