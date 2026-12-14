# 0769 A thread whose turn a rate limit ended waits for quota and goes on

- Status: v1 (decided 2026-12-14)
- Kind: product, seam, file format
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0744 (the quota now also resumes a running thread, not only admits a start)

## Question
Claude Code's cost guide: a session that hits a usage limit continues by itself when the limit resets. Jocasta's quota (0744) holds only new heavy starts at 85%; a running thread whose turn the provider refused (every account and fallback spent, 0768 notwithstanding) sits idle until he types into it. Does Jocasta send it on?

## Facts
- This laptop's omp session files (6.7 GB, searched 2026-12-14): 166 assistant turns ended with `stopReason: "error"` and an `errorMessage` beginning `429 {"type":"error","error":{"type":"rate_limit_error"`, in 97 files on 14 days between 2026-08-26 and 2026-12-14. Other errors (`Connection error.`, `overloaded_error`) are not a limit.
- Nothing in Jocasta reads a turn's `stopReason`; `service.rs` runs `cost_cap::after_turn` at each `AgentEnd`.
- The HUD's last `omp usage` read holds each account's 5h window with `used` and `resetsAt` (`c.day.quota_accounts()`); `pending::quota_hold(accounts, 1.0)` holds while every account is at 100%.
- The turn-end check (0576) would otherwise run on a turn the provider refused and try to continue it.

## Options
| Option | Pros | Cons |
|---|---|---|
| Wait for the window's reset, prompt it to go on, at most 3 stops in a row, then stuck | Unattended work resumes; bounded | One more state on a thread |
| Leave it idle, say so | Nothing new | He finds it hours later |
| Retry at once in a loop | Simple | Burns requests against a spent limit |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14:
- At a thread's turn end (`AgentEnd`), with `threads.resumeAfterLimit` on (default `true`), the last assistant entry of its session (the last 256 KB of the file) is read. A limit stop (`stopReason == "error"` and the message starts `429 ` or contains `rate_limit_error`) adds one to the thread's tries; any other end clears the wait.
- First to third stop: the thread `limited {since, resets_at?, tries, next_try}`; `resets_at` is the earliest reset of a 5h window at 100% or more, `next_try = max(resets_at + 1 min, now + 5 min)`, or `now + 5 min` without one. Journal `limited {resets_at?, tries}`; the first stop raises one event `waits for quota: the provider's rate limit ended its turn`.
- The refresh tick: a waiting thread past `next_try`, idle with no dialog, not paused, while some account's 5h window is under 100%, is woken if asleep and prompted `The provider's rate limit ended your last turn and has reset. Go on from where you stopped.` as `thread_send` delivers; `next_try` moves 5 min on; journal `resumed {waited_ms, tries}`.
- A fourth stop in a row: `stuck: the provider's rate limit ended its turn 3×`, journal `stuck {limit: true, tries: 3}`, an urgent event; his word (`thread_send`) ends it as any stuck thread.
- The turn-end check says nothing for a pane whose last turn ended on the limit.
- `jocasta why`: `waits for quota: the provider's rate limit ended its turn; the 5h window resets at 16:30` (or `…; it is tried again at 16:35`), move `it goes on by itself; jocasta thread send <thread> "<text>" to go on now`. Rows show `waits for quota`.
- The boss's and the project panes are his conversations and are not resumed.

## Reason
The guide's advice, bounded so a spent account isn't hammered and a thread that keeps failing comes to him.

## Consequences
- New `src/kernel/limit_wait.rs` (kernel module; imports `crate::frontier::protocol` for `QuotaAccount` and `ToastPriority`, as `cost_cap.rs` does); `Thread.limited`; the setting in `settings.rs`; `docs/abi.md` journal kinds `limited` and `resumed`, the setting and the `why` text; `tests/abi-samples/journal.jsonl` gains a line of each.
- `tests/kernel-lines.txt`'s ceiling rises by the module's lines.
