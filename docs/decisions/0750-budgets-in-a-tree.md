# 0750 Budgets in a tree: a day's, a project's and a thread's wall time

- Status: v1 (decided 2026-12-01)
- Kind: product, seam
- Phase/slice: 0.3 program, part eight (K12)
- Date: 2026-12-01
- Amends: 0686 (the cost cap gains a day's and a project's budget and a thread's wall time beside a thread's dollars) and 0744 (the holds of `pending::Hold` gain a spent budget)

## Question
0686 caps a thread's dollars and nothing above it: twelve threads under their caps can still spend a day's money, one project can eat the week, and a thread that loops without spending (waiting on a slow check, polling) runs for hours. Where do a day's and a project's budget stop new work, how is he asked to raise one, what stops a thread that runs too long, and where does he see what each role spent?

## Facts
- `src/frontier/server/cost_cap.rs` (0686): after every turn's end a thread at or over its dollars is stuck (`over budget: $5.10 of $5`), journals `over_budget {spent, budget}`, says NEEDS YOU once and asks `Raise by $<n>` or `Stop the thread` (`popups::over_budget_question`); `Thread::budget_asked` keeps it to once.
- `src/frontier/server/status.rs`: `StatusViews::spend_today` counts today's spend over every omp session (0274, 0464) on the refresh tick, and `spend_last` holds the last figure; `SessionIndex` (`sessions.rs`) gives each session file's `cost_by_day` and its header's `cwd`.
- A thread's worktree is `<main checkout's parent>/<folder>.wt/<slug>` (`worktrees.rs`, `thread_place`); a project pane runs in the main checkout; the boss in `boss::boss_home()`.
- `src/frontier/server/pending.rs` (0744): the reasons a start with room still waits are one enum, `Hold`, with one line each; `jocasta why` (`why.rs`) names it.
- `src/frontier/server/weekly_brief.rs`: the weekly brief's `Production and cost` section has each project's thread cost; nothing splits spend by who spent it.
- `~/.jocasta/agent/jocasta.yaml` has `threads.maxCostUsd` (0686) and no day, project or time setting.

## Options
| Option | Pros | Cons |
|---|---|---|
| A day's and a project's budget per local day hold new starts and ask once to raise by 25 % of the budget; a thread's wall time stops it as the cost cap does; spend by role reported weekly | The tree of 0686 grows by the two levels he spends on; nothing running is killed by a day's cap; one question a day at most per budget | Three settings and a raise that lasts the day only |
| The same, the raise asking him for an amount | He picks the sum | A form for one number, every time |
| Day and project caps stop running threads too | A hard ceiling | A thread halfway through its work is lost; 0686 already caps each thread |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 21:
- Settings `budget.dayUsd` (dollars a local day, above 0), `budget.projectUsd` (`{<project name>: dollars a local day}`) and `threads.maxWallMinutes` (minutes from a thread's start, 1 or more), each absent by default, which is off.
- The day's spend is the HUD's (`status.rs`); a project's is the same day's spend of the omp sessions run in its main checkout or its worktrees (`<folder>.wt/`), counted on the refresh tick only while a project budget is set.
- At or over the day's budget a new start waits: `<title> waits: today's budget is spent ($x of $y)`; over its project's, `<title> waits: <project>'s budget for today is spent ($x of $y)`. Both are `pending::Hold` reasons (the `queued` line's `reason` is `day_budget` or `project_budget`), listed by `today` and the board and said by `jocasta why`. A running thread goes on: its own cap (0686) is what stops it.
- The first time a budget holds a start in a day, `over_budget {scope: "day" | "project", spent, budget}` is journalled and he is asked once that day: `Today's budget is spent. Raise it by $<n>?` (or `<project>'s budget for today is spent. Raise it by $<n>?`), `n` 25 % of that budget, at least $1. A raise lasts the rest of the local day and is not written to his settings; held starts go on the next queue tick.
- A thread whose wall time since its start reaches `threads.maxWallMinutes` while it works or at its turn's end stops as an over-budget one does: stuck with `over time: <spent> of <cap>` (minutes), `over_time {spent_min, cap_min}` journalled, NEEDS YOU once and one question, `Raise by <n> minutes` (`n` the setting) or `Stop the thread`.
- The thread's own `over_budget` line gains `scope: "thread"`.
- The weekly brief's `Production and cost` gains `Spend by role`: the week's spend of the boss, threads (worktrees), project panes and other sessions; reported, never capped.

## Reason
His words of 2026-12-01 on scope: "do everything even the later one".

## Consequences
- Seam rows in `tests/seams.rs` for the three settings; `docs/abi.md` names them, the `queued` reasons and the new and grown journal kinds; a paragraph in plan appendix I; manual and README entries.
- A raise answered after midnight raises nothing: the budget is a new day's.
- The project's spend counts sessions by where they ran, so a project's session moved to another folder by hand is not counted; spend by role is the same rule over the week.
- Keep it if a cap fires before he would have noticed.
