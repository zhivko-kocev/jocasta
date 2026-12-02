# 0757 Presence and attention: the attention budget, closing time and the night shift

- Status: v1 (decided 2026-12-01)
- Kind: product, seam
- Phase/slice: 0.3 program, part eight (C6, C7, K11)
- Date: 2026-12-01
- Amends: 0687 and 0744 (closing time and the night shift join `pending::Hold`), 0680 (the morning brief gains `Where you left off` and `Night shift`), 0739 (`notifications.jsonl`'s `result` gains `held`)

## Question
Every notification Jocasta raises pulls him out of what he is doing, whatever it asks of him; the queue starts threads at any hour; and work he could leave running while he is away waits for him to start it. How many pulls an hour does Jocasta allow itself, what happens to the rest, when does the day end, and how does a start wait for the night?

## Facts
Verified 2026-12-01 in this worktree.
- `src/frontier/server/events.rs`: `Events::notify` raises every toast as a notification through the surface and logs one `notifications.jsonl` line; `NoteClass::of` gives each its class (0739): `approve` (his Allow box or a plan approval), `question`, `done`, `info`. An Allow box's or a popup's notification carries `until` (it closes when he answers, `native.rs`); a plan approval's comes from `ThreadLifecycle::plan_ready` with the thread's pane.
- `src/frontier/server/thread_start.rs`: `ThreadStarts::note_focus` sees the focused pane on every refresh.
- `src/frontier/server/pending.rs`: `pending::Hold` holds the reasons a start with room still waits (0744: quota), and `PendingQueue::tick` runs on the refresh tick.
- `src/shared/platform.rs`: `presence()` runs the platform's presence device (0748), keeps the answer 30 s and blocks; no device, or a failed run, is `None` ("not possible here", never away).
- `src/frontier/server/sessions.rs`: `SessionStats::last_line` is the first line of a session's last assistant message.
- `src/frontier/brief/morning.rs`, `src/frontier/server/day_briefs.rs`: the morning brief is built by code on the first tick after 06:00.
- `src/frontier/server/production.rs`: the weekly brief's journal numbers, with `waited` lines (0749).

## Options
| Option | Pros | Cons |
|---|---|---|
| A budget of pulls an hour that holds what can wait and batches it, a closing time that stops new starts and writes where each thread was left, and a night-shift start the platform's presence admits | Fewer interruptions with no question lost; evenings end; nights do work; all measurable from the journal | Three settings or arguments, one more hold kind, held notifications to explain |
| Quiet hours only (0298) | Exists | All or nothing; nothing is batched; no night work |
| Nothing | Nothing to build | Every thread pulls him whenever it likes |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 28 (C6, C7, K11):
- **Attention budget.** A pull is a notification of class `approve` or `question`; each raised pull is counted for an hour and journalled `pull {class}`. Setting `attention.maxPullsPerHour` (default 6, 0 = no budget). While the last hour holds that many pulls, every notification that would follow is held (its `notifications.jsonl` line has `result: "held"`), except one that closes when he answers (an Allow box, a question of the service's own), which blocks a call and always shows. On each refresh tick: with room again, the held plan approvals still waiting are told as one visit (`2 plans wait for your approval`, a pull), the held `done` and `info` notifications as one line (`3 threads are ready for you`, with `(and N other notices)` for those of no thread), and each held question whose thread still waits; without room, a question held 15 minutes goes anyway. When his focus lands on the pane of a pull, the journal gets `reached {ms, class}`. The weekly brief's journal facts gain `Pulls per hour` (pulls over the hours of the week with any journal line), `Raise to reach, median` and `Thread time waiting on you` (the sum of the `waited` lines).
- **Closing time.** Setting `day.closingTime: "HH:MM"`. From then to midnight the queue starts nothing: a start waits (`<title> waits: closing time`, `queued` `reason: "closing"`, `jocasta why` says it). On the first refresh tick past it each day the boss gets one `[event] closing time: start nothing new` line, and each open thread's task file gets `## Tomorrow` with the first line of its last answer (`thread.json` `tomorrow {at, line}`). The next morning brief lists those written in the day before under `Where you left off`.
- **Night shift.** `thread_start` and `jocasta thread new` take `when: "away"` (CLI `--when away`). Such a start always waits in the queue and is admitted only while the platform's presence is `away` and the quota is under `threads.quotaHoldAt` (0744's hold, for any night-shift start). With no presence device it waits with `waits: night shift needs a platform that reports presence`; otherwise, until he is away, `waits: night shift, until you're away` (`queued` `reason: "night"`). The queue reads presence off the runtime's threads only while a night-shift start waits. `today` and the board list `tonight: <n>` above the waiting starts; `started_from_queue` gains `when: "away"`; the thread's record keeps `when`. The morning brief lists the threads the night shift started in the day before under `Night shift`, with each one's state.
- Closing time holds every start but a night-shift one: by his answer of 2026-12-02, a thread marked for the night starts as soon as he is away, closing time or not.

## Reason
His words of 2026-12-01 on scope: "do everything even the later one".

## Consequences
- Seam rows in `tests/seams.rs` for the settings `attention.maxPullsPerHour` and `day.closingTime`; `docs/abi.md` names them, the tool argument `when`, the journal kinds `pull` and `reached`, `queued`'s new reasons, `started_from_queue`'s `when` and the notification result `held`; a paragraph in plan appendix I; manual and README entries. The flag `--when` rides on `jocasta thread new` (its row in `tests/seams.rs`).
- Held notifications live in the service's memory: a service that stops loses what it held (the threads' own states still show in `today`).
- `pending::Hold` gains `Closing` and `NightShift`.
- Keep it if pulls per hour fall and threads do not wait on him longer; he stops reopening threads after hours; mornings start with reviews ready.
