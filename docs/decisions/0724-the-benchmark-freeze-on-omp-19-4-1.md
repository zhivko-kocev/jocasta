# 0724 The benchmark freeze on omp 19.4.1

- Status: v1 (decided 2026-12-01)
- Kind: benchmark, process
- Phase/slice: 0.3 program
- Date: 2026-12-01
- Amends: 0723 (how the 7-day rule applies to the benchmark build, once)

## Question
0723 says omp is the newest release that is 7 days old, and the benchmark freeze was planned for 2026-12-07 on omp 19.4.0. He wants the thesis with the professor on 2026-12-04. Does the benchmark build wait for 19.4.0's seventh day, or freeze now on the omp this PC runs?

## Facts
- Verified 2026-12-01 with `npm view @oh-my-pi/pi-coding-agent time --json`: 19.4.0 was published 2026-11-30 14:58 UTC, 19.4.1 on 2026-12-01 18:53 UTC. Neither is 7 days old; 19.2.1 (2026-11-25) is.
- `omp --version` on this PC prints `omp/19.4.1`. `mise run omp-seams` on it: `omp 19.4.1 knows all 107 keys Jocasta writes`.
- This PC: Omarchy (Arch Linux, Hyprland), kernel 7.2.15-4-omarchy, `/home` on btrfs, zram swap, `bwrap` 0.13.1. The Windows laptop is not here.
- The 0.3.0 commits (0726–0730, 0732–0735, 0737) were built beside `main`, so `main` is still the 0.2.x build the benchmarks were registered on (0725, 0736).

## Options
| Option | Pros | Cons |
|---|---|---|
| Freeze now on 19.4.1, a written one-time exception; the product keeps the 7-day rule | The measurements run this week; the build of record is the omp he runs | The benchmark omp is younger than the product's rule allows |
| Wait for 19.4.0 on 2026-12-07 | Follows 0723 to the letter | The thesis goes out without numbers |
| Freeze on 19.2.1, the newest 7-day-old omp | Follows the rule today | Not the omp he runs; a downgrade |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 2: the benchmark build is `main` at this record's commit (the freeze commit **F**, named in `docs/status.md`), on omp 19.4.1, published 2026-12-01, before its seventh day, by his word.
- The exception is for the benchmark build only. The product's rule (0723) stays: README and manual still say to use the newest omp release that is 7 days old, and name 19.4.1 as the one this build was last checked with.
- The machine of record is this PC (Omarchy, btrfs). The Windows rows (`bench/README.md`, "Two machines") and A5 are his to run later on the laptop.
- F is held in a detached worktree (`../jocasta-frozen`) once 0.3.0 lands on `main`, so the 0.2.x build stays runnable beside it.

## Reason
His words: "use the latest leave the rule", confirmed as: measure on omp 19.4.1 now as a written one-time exception; the 7-day rule stays for the product. And on time: "if we dont achieve by friday no big deal i send it on monday so just do everything no rule how much it takes".

## Consequences
- Plan 5.4's omp row, README and the manual say "last checked with omp 19.4.1".
- Every benchmark result of this program names omp 19.4.1 and the build (F, or the 0.3.0 release commit) in its `conditions`.
- If he meant the 7-day rule gone altogether, this record is rewritten as an amendment of 0723 and his mise config's `minimum_release_age` line goes.
