# 0764 A report with nothing to review sleeps

- Status: v1 (decided 2026-12-03)
- Kind: product
- Phase/slice: 0.3 program, part nine
- Date: 2026-12-03
- Amends: 0676 (a thread's pane sleeps at once after its report when there is nothing to review, not only once `ReviewFlow::ready` has run)

## Question
0676 puts a thread's pane to sleep at once when its review is ready and its handoff is written. A thread that reports with no new commit on its branch gets no review, so nothing marks it to sleep: its omp stays up until he sends it something or closes it. Should such a thread sleep?

## Facts
- `src/kernel/thread_lifecycle.rs`, `task_run_ended`: a task turn whose HEAD has not moved since the thread's base or its last review is a plain turn (`finished its turn: …`); only a moved HEAD reaches `ReviewFlow::task_ended` and, through `ready`, `sleep_when_idle = true`.
- `src/kernel/sleep.rs`, `PaneSleeps::candidate`: a thread pane is a candidate only with `sleep_when_idle` set; without it the idle minutes never apply to a thread.
- On the quiet PC, 2026-12-03, `h6-memory --asleep` on R (`~/thesis/data/linux-pc/2026-12-03/h6-memory-R-sleep-norest/`): eight threads whose brief changed nothing reported and never slept; the bench needed an operator prompt to make each one commit so the sleep rule would take it.
- `ReviewFlow::report_in` says whether a thread's report came after its last review.

## Options
| Option | Pros | Cons |
|---|---|---|
| A thread whose turn ends with its report in and no new commit sleeps at once, as a reviewed thread does (minus the review and its handoff) | No omp left up with nothing to do; the same wake paths bring it back | A report he wants to answer at once costs a wake (under a second, 0743's measurement) |
| Keep it awake | Nothing changes | An idle omp held for hours per such thread, against 0676's aim |
| Sleep it after `service.paneIdleMinutes` as a project pane | Gentler | A second rule for threads; a reported thread waits on nothing of its own |

## Recommendation
The first option.

## Choice
His answer of 2026-12-03: a thread that reports with no commit ahead of its base, or of its last review, sleeps once it reports. At the end of a task turn with the HEAD unmoved and its report in (`report_in`), the thread is marked `sleep_when_idle` and one sleep check runs at once (`PaneSleeps::now`), the same path a reviewed thread takes after its handoff, minus the review and the handoff. The sleep rule's conditions stay: an idle omp with no jobs, no dialog open, no question of Jocasta's waiting, and not the pane he has focused (it sleeps once he looks elsewhere). Any turn at work again clears the mark (0676); his message, a key in its tab or a finish wakes it.

## Reason
His words: "Yes: with nothing to review, it sleeps once it reports, as a reviewed thread does."

## Consequences
- No new seam: the journal's `slept` and `woke` lines are 0676's and 0743's.
- `h6-memory --asleep` needs no operator prompt to make its threads commit before they rest.
- Test: `a_report_with_no_new_commit_gets_no_review_and_the_thread_is_due_to_sleep_at_once_0764` in `src/kernel/thread_lifecycle_tests.rs`.
