# 0763 One machine of record: the PC

- Status: v1 (decided 2026-12-03)
- Kind: benchmark
- Phase/slice: 0.3 program, part nine
- Date: 2026-12-03
- Amends: 0720 (two machines), 0724 (the Windows rows and A5 left for the laptop)

## Question
0720 measures on two machines, his PC (Linux) and his Windows 11 laptop, and 0724 left the laptop's rows and A5 to him for later. Every instrument of 0738's duty table has now run on the PC, on F and on R. Do the Windows rows still run?

## Facts
- On the PC (Omarchy, btrfs, swap on), 2026-12-02 and 2026-12-03: H10 on F, R open and R fenced; H11 on F and R; H3, H4, H8 on F and R; the 60 trials on F; M6; the footprint, H5 and H6 runs on F and R (`~/thesis/data/linux-pc/`).
- The laptop's runs would add Windows numbers for the same builds; on Windows H11's `lim-3`, `sig-1` and `sig-2` read `unobservable` (no systemd scope) and there is no fence (0730 is Linux only), so the Windows rows cannot prove duties 1, 4 and 5.
- A5 counts his own interventions from his sessions; it needs his use, not a machine.

## Options
| Option | Pros | Cons |
|---|---|---|
| The PC is the one machine of record; the Windows rows are not run | One set of conditions; every duty provable; the thesis is complete without the laptop | No Windows numbers; the product still ships for Windows |
| Keep the Windows rows for later | Both platforms measured | The thesis waits on runs that cannot prove three duties |

## Recommendation
The first option.

## Choice
His answer of 2026-12-03: the PC's runs replace the Windows rows. The PC is the one machine of record for 0.3; the laptop rows of `bench/README.md`'s "Two machines" table are not run for this thesis. A5, if run, records his sessions on the PC. The Windows build keeps its CI checks and its footprint budget (`bench/footprint-budget.windows.json`), unmeasured since 0.2.0.

## Reason
His words: "replace the windows benchmarks with the pc ones". The duties the thesis proves need the fence and the scopes, which exist only on Linux; one machine keeps the comparison of F and R under one set of conditions.

## Consequences
- `bench/README.md`'s "Two machines" section says the laptop column is not run for 0.3 (0763).
- The thesis's chapter 7 states one machine of record and drops the Windows rows from its deviations' "later".
- `docs/status.md` drops the Windows rows from what is his.
