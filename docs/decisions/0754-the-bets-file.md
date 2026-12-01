# 0754 The bets file

- Status: v1 (decided 2026-12-01)
- Kind: benchmark, file format, seam
- Phase/slice: 0.3 program, part eight (K4)
- Date: 2026-12-01

## Question
Six of Jocasta's policies stand on a bet about today's models: Ponytail, the advisor, the plan gate, works-first, the design rubric and the boss's tool diet. Each was measured once, on one model, or never; nothing says when the bet should be tried again. Where are they written down, and how does he see which are due?

## Facts
Verified 2026-12-01.
- **Ponytail** (0421, 0427): one run on 2026-10-14, 12 cases × 3, on "his default model" (`CHANGELOG.md`; the model's name is not recorded): 36/36 against the baseline's 36/36, lines × 0.89, tokens × 1.09, wall time × 1.91, $2.74 against $2.40; KEEP by 0375's rule by a hair, kept on his word. Arm `evals/variants/ponytail.yaml`; the conditional block of 0545 is `f-ponytail-if.yaml`, never run.
- **The advisor** (0616, 0620, 0695, 0719): 23 % of his spend in the window of 0620. The T1 screen of 2026-11-27 ran `advisor-end` (the shape shipped since 0695) on A1: 24/24 like the base, main cost × 0.99 plus $0.056 of advisor a trial, time × 1.31; not a win, kept because 12 small cases can't price 0695's long-session finding. Its model is the snapshot's `advisor` role, `anthropic/claude-fable-5-2:medium` (`config/omp/config.yml`). `f-advisor.yaml` (0620) never ran.
- **The plan gate** (0285, 0513, 0545): every thread starts in plan mode and waits on his approval; 0513 decides a gate by size after the full run from A1 against A2 (`a2.yaml`), which never ran (the task benchmark waits for `tasks.jsonl`); 0545's `f-keep-context.yaml` never ran either.
- **Works-first** (0706): the check runs by code before any reviewer turn; never measured, and no variant file switches it.
- **The rubric** (0609, 0611): about 600 words of design rules in every review, at most three non-blocking findings; 0611 says no study measures a reviewer given a rubric; never measured, no variant file.
- **The boss's tool diet** (0719): five tool cuts in `config/boss.yml`, −12.2 % request bytes on a replay of a scripted 13-request boss session with no model call; the live boss check is still to run; the replay's variants stayed in the run folder, outside the repo.
- The snapshot's roles are `modelRoles` in `config/omp/config.yml`; the boss's own `default` is in `config/boss.yml` (Fable 5.2 at high, 0590).
- `jocasta-bench` already reads `evals/variants/<name>.yaml` (`evals/variants.rs`).

## Options
| Option | Pros | Cons |
|---|---|---|
| `evals/bets.yml` with one entry per policy and `jocasta-bench bets [--due]` | One place; "due" is computed from the snapshot, not remembered | A file to keep current after each run |
| A section in `docs/status.md` | Nothing to build | Nothing tells him when a bet is due |
| Nothing | No work | A policy outlives the model it was measured on |

## Recommendation
The file and the word.

## Choice
The approved plan of 2026-12-01, step 25:
- **`evals/bets.yml`, bets 1** (no field): a list of entries `{policy, role, weakness, arm, last: {date, result, model}, retest_when}`. `role` is the snapshot role whose model the bet rests on (a builder's addition the "due" rule needs): a key of `modelRoles` in `config/omp/config.yml`, or `boss` for `config/boss.yml`'s `default`. `arm` names a variant; one that no `evals/variants/<arm>.yaml` matches reads `none yet`. `last.date` and `last.model` are `null` when the bet was never measured or the model was not recorded; `last.result` then says so. An unknown key is refused.
- **The six entries**: Ponytail (`default`, arm `ponytail`), the advisor (`advisor`, `advisor-end`), the plan gate (`plan`, `a2`), works-first (`slow`, `works-first-off`, none yet), the rubric (`slow`, `rubric-off`, none yet) and the boss's tool diet (`boss`, `boss-diet`, none yet), each filled from the facts above.
- **`jocasta-bench bets [--due]`** prints every entry; with `--due` only those whose `last.model` differs from their role's model in the snapshot (a `null` model differs), and `No bet is due: each was last measured on its role's model now.` when none is. It reads the repo's files only, calls no model and writes nothing. Exit 0, 2 on a usage error, 1 when the file or the snapshot can't be read.

## Reason
His words of 2026-12-01 on the scope: "do everything even the later one"; and on the evaluation, "expand this so the measurements prove the point of the orchestration aka os for harnesses".

## Consequences
- A run that measures a bet updates its entry's `last` in the same commit as its numbers.
- At the time of writing five of the six are due: only the advisor was last measured on its role's model.
- Plan appendix I, `tests/seams.rs`, `docs/abi.md` and `bench/README.md` gain the word and the file (0027, 0739).
