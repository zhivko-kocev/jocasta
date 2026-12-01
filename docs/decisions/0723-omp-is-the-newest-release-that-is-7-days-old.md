# 0723 omp is the newest release that is 7 days old

- Status: v1 (decided 2026-12-01)
- Kind: product, process
- Phase/slice: 0.3 program
- Date: 2026-12-01
- Amends: 0693 (omp follows the newest release that is at least 7 days old, not the latest)

## Question
0693 says Jocasta follows omp's latest release. His mise config excludes omp from the package-age rule, so a release that was published an hour ago is installed at once. Should omp wait like every other tool?

## Facts
- Verified 2026-12-01 with `npm view @oh-my-pi/pi-coding-agent time --json`: 19.3.0 was published 2026-11-29, 19.4.0 on 2026-11-30 (14:58 UTC), so 19.4.0 is eligible on 2026-12-07. 19.3.0 is installed here.
- mise's settings documentation (mise 2026.x): `minimum_release_age` holds the age, default `24h`, and `minimum_release_age_excludes` lists tools it does not apply to. Verified 2026-12-01: his `~/.config/mise/config.toml` set only the excludes key, `["oh-my-pi"]`, and no age, so every other tool waited 24 hours, and omp waited none.
- `.github/workflows/omp-latest.yml` installs the newest omp every Monday and on demand, runs `mise run omp-seams` and the guard test, and opens an issue on a break (0693).
- Every other package and crate already follows a 7-day rule (0614, 0627).

## Options
| Option | Pros | Cons |
|---|---|---|
| omp waits 7 days like every tool; the weekly workflow keeps testing the newest | A release that breaks a seam is known (the workflow's issue) before he or a user reaches it | A fix released in the last week is not yet installed |
| Keep omp excluded (0693 as written) | The newest omp at once | A break reaches users first |

## Recommendation
The first option.

## Choice
His rule of 2026-12-01: omp follows the newest release that is 7 days old.
- README, manual and plan appendix I say so and name the version last checked.
- `.github/workflows/omp-latest.yml` is unchanged: it tests the newest release, so a break is known before that release is 7 days old.
- In his mise config the `minimum_release_age_excludes` line is gone and `minimum_release_age = "7d"` is set (the default is 24 hours), so omp and every other tool wait 7 days. Done 2026-12-01 in `~/.config/mise/config.toml`; `mise settings get minimum_release_age` prints `7d`.

## Reason
He wants omp to wait like every other tool, with a machine check that sees a break first.

## Consequences
- 0693's "latest release" is "the newest release that is 7 days old" everywhere it appears in the user texts.
- ultron's own `minimum_release_age_excludes` line is removed in its repository (zhivko-kocev/ultron), under its own rules.
- 19.4.0 becomes eligible on 2026-12-07; the freeze that pins the benchmark build to it is a later record.
