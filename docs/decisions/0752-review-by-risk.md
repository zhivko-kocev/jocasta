# 0752 Review by risk: a tier on every reviewed change, nothing skipped before M2

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, benchmark
- Phase/slice: 0.3 program, part eight (the rest of the kernel list)
- Date: 2026-12-01
- Amends: 0678 (the thread's page gains the fact `Risk`), 0738 (registers M2)

## Question
Every task gets a reviewer turn (0394), whatever its size. A two-line fix with passing checks costs the same review as a 900-line change that adds a dependency. Can code tell the two apart, and may a low-risk change skip its reviewer turn?

## Facts
- The review's proof is made by code from git: the diff's size and files, the test files changed, and the test files that weaken the tests (removed tests, fewer assertions, an added skip/only) (`src/frontier/server/review_proof.rs` `review_proof`, 0453, 0610).
- The proof card, `What this change can do`, is read once the proof is made: files that instruct agents, that run on their own, new dependencies, secrets and changed checks (`change_surface.rs` `Surface::rows`, 0727); a proof stored before 0727 has no card.
- The review's outcome, with its proof, its test result and each check's exit, is kept on the thread (`thread.rs` `ReviewResult`), and the thread's page shows facts from it (`thread_brief.rs` `facts`).
- No measurement says how many true findings a reviewer turn adds on a small, clean change. The evaluation registers its instruments in 0738.
- `jocasta.yaml` has no `review` group (`src/shared/settings.rs` `validate`).

## Options
| Option | Pros | Cons |
|---|---|---|
| A tier by code, shown on the page; a setting that would skip low-risk reviews, honoured only after a measurement says the reviewer adds little there and he agrees | The tier is checkable and costs nothing; no review is lost on a guess | The setting does nothing until M2 has run |
| Skip low-risk reviews now | Saves model spend at once | Unmeasured: the low tier might be where the reviewer finds the bugs nobody looks for |
| No tier | Nothing to build | He reads a two-line page and a 900-line page with the same care |

## Recommendation
The tier on the page now; skipping waits for M2 and his answer.

## Choice
The approved plan of 2026-12-01, step 23: review by risk.
- **The tier** (`src/frontier/server/review_risk.rs` `risk`), from the review's proof and checks:
  - `high` when the proof card has any row, a test file was weakened (removed tests, fewer assertions, an added skip/only), over 400 changed lines (added plus removed) or over 15 files;
  - `low` when at most 60 changed lines, at most 5 files, nothing on the proof card, tests added or untouched (none weakened) and the checks pass (the review's test result is a pass and every check exited 0);
  - `normal` otherwise, and for a proof whose card wasn't read.
- **The page fact** `Risk: <tier> (<why>)` on a thread's page once its review is ready, after `Review`: `low (15 changed lines in 2 files, nothing on the proof card, tests untouched, the checks pass)`, `normal (100 changed lines, 7 files, the checks didn't pass)`, `high (proof card: Secrets, tests weakened in b_tests.rs, 450 changed lines, 20 files)`.
- **The setting** `review.skipLowRisk` (`true` or `false`, default `false`; a bad value is said and read as `false`). Nothing skips a reviewer turn: while it is `true`, a low tier's fact adds `· review.skipLowRisk waits for the M2 measurement; the reviewer still runs`.
- **M2, registered here** (run after the 60 trials of 0738): known bugs are seeded into passing solutions of the 30 benchmark tasks; each seeded change is tiered and reviewed by the reviewer turn as a thread's is. The count is true findings (a finding that names a seeded bug) per low-tier change. Under one true finding per ten low-tier changes, he is asked whether `review.skipLowRisk` may skip; at one or more, it stays a fact. Until then the setting is read and said, never acted on.

## Reason
His words of 2026-12-01, on the scope: "do everything even the later one", and on the kernel's evaluation: "expand this so the measurements prove the point of the orchestration aka os for harnesses". The plan's rule that review by risk "never skips a reviewer turn" keeps it inside "nothing runs behind your back" (0549) until a measurement and his answer say otherwise.

## Consequences
- New setting `review.skipLowRisk` (plan appendix I, `docs/manual.md`); no command, flag, variable, exit code, file or journal kind. The page's facts are not a format other programs read.
- The tier is a heuristic on 0610's patterns: a weakened test the patterns miss reads as untouched.
- M2 joins the evaluation's instruments (0738); its result goes into this record's Measured section.
- Tests: `review_risk_tests.rs` (the rules as a table, each tier's words, the setting said and never acted on), `settings.rs` (the setting's default and a bad value).
