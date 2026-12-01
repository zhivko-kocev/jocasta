# 0749 Journal pointers: the session behind a line, and the time he made a thread wait

- Status: v1 (decided 2026-12-01)
- Kind: product, file format
- Phase/slice: 0.3 program, part eight (K10)
- Date: 2026-12-01
- Amends: 0688 (journal lines about a thread point into its session; two new kinds), 0680 (the weekly brief gains two facts)

## Question
The journal (0688) says what happened to a thread, but not where in its omp session it happened, and it says nothing about the time a thread spent waiting on him or about a plan he sent back. Which fields and kinds does the journal gain, so a line can be followed into the session and the weekly page can name what costs the most and how long threads wait on him?

## Facts
- `src/frontier/server/journal.rs`: `Journal::thread(kind, &Thread, fields)` writes a line about a thread the service holds; `Thread.session_path` (`src/frontier/server/thread.rs`) is the omp session file once omp's integration or herdr reported it, else `None`.
- The journal's format is "journal 1" in `docs/abi.md` (0739): a version only gains keys and kinds; a reader skips a kind it does not know.
- A plan waits on him from `plan_ready` (`thread_lifecycle.rs`) until the pane leaves the wait (`on_state`'s unblocked branch); omp's session counts each plan he sent back from Plan Review (`SessionStats.plan_sent_back`, `sessions.rs`), which `plan_sent_back` already compares to tell the boss (0471).
- A question waits from `blocked` until the same unblocked branch; a review from `review_ready` (`review_flow.rs`) until he sends the work back (`Tools::send`, his own words typed into the pane after a review) or finishes it (`finish.rs`).
- His Allow is asked about a thread at a door it crosses (`doors.rs`, 0726) and for a host its fence refused (`fences.rs`, 0730); `AllowGate::ask` returns when he answers, or Deny counts by a timeout.
- `src/frontier/server/production.rs`: `weekly_numbers` reads the week's journal lines into `WeeklyNumbers`, whose `rows` are the weekly brief's "The week in the journal" facts; `stuck`, `over_budget` and `sent_back` are counted there already.

## Options
| Option | Pros | Cons |
|---|---|---|
| Pointers on every line about a held thread with a known session (`session` the file name, `offset` its size then); `plan_rejected` and `waited {ms, for}` written when he answers; the weekly page's `Top cause` and `Waited on you, median` from them | One place writes the pointer; the answer's time is the one moment the wait is known whole; additions only (journal 1 holds) | The offset is the session's size when the line was written, not the exact entry |
| Pointers to the session's entry id | Exact | The service reads the session in steps and has no entry id at most write sites |
| Time waits from notifications instead of the journal | No new kind | `notifications.jsonl` says when he was told, not when he answered |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 20:
- A line written about a thread the service holds whose session file is known gains `"session": "<file name>", "offset": <bytes>`: the session file's name and its size at that moment, so a reader opens the session there.
- New kind `plan_rejected` `{}`: he sent a plan back from omp's Plan Review (its session counted one more send-back).
- New kind `waited` `{ms, for}`, written when he answers, `for` one of `plan` (a plan approved or sent back), `question` (a question answered), `allow` (an Allow box about a thread answered, Allow or Deny) and `review` (a ready review he sent back or finished); `ms` from when the thread began to wait on him.
- The weekly page's journal facts gain `Top cause`: the most frequent of stuck, over budget, sent back and plan rejected, with its count (`none` in a week with none), and `Waited on you, median`: the median `ms` of the week's `waited` lines (`none` without one).

## Reason
His words of 2026-12-01 on scope: "do everything even the later one"; and on the kernel: labels on values, no model in charge and lightweight, "you combine all the good stuff".

## Consequences
- `docs/abi.md` names `plan_rejected` and `waited` among journal 1's kinds and the two pointer fields; `tests/abi-samples/journal.jsonl` shows both; plan appendix I has the paragraph. No command, flag, variable, exit code or file is added, so `tests/seams.rs` gains no row.
- A wait the thread leaves without his answer (it was stopped, his Allow timed out) writes no `waited` line.
- Keep it if the weekly page names a top cause he acts on.
