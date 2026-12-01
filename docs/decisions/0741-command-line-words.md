# 0741 Command-line words

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, security rule
- Phase/slice: 0.3 program, part three (K2, K3, C8)
- Date: 2026-12-01
- Amends: 0544 (the `jocasta` command gains a word for every boss tool but one; the rule of which words ask)

## Question
The boss's tools (`tools_for(Role::Boss, _)`) reach the service's own functions, and 0544 gave him `jocasta thread` and `jocasta worktree` for the thread ones. The rest (today, the inbox, the worklog, the big-picture review, lessons) are reachable only through a model turn, and nothing says why a thread waits or prints the journal. Which words does the `jocasta` command gain so that no model is in charge of anything he can do himself, and which of them ask his Allow?

## Facts
- `src/shared/thread_cli.rs` sends a `CliRequest {command, args, asks}` over the bridge's `cli` role and resolves `EXIT` (0 done, 1 refused or failed, 2 bad usage, 3 Jocasta isn't running); `asks: true` makes the command say in his terminal that it asks him first (0544).
- `src/frontier/server/tools.rs`: `Tools::cli` dispatches `thread new|list|status|send|stop|finish`, `worktree list|remove`, `status json`, `board json`; the boss's `today`, `note`, `remind`, `inbox_done`, `worklog`, `lesson` and `big_picture_review` are `Tools` functions with no `cli` command. `lesson` already asks his Allow with the lesson's full text.
- `src/frontier/server/tool_specs.rs`: the boss's tools are `history_search`, `projects`, `thread_start`, `thread_status`, `thread_send`, `thread_stop`, `thread_finish`, `show`, `today`, `note`, `remind`, `inbox_done`, `worklog`, `lesson`, `big_picture_review`, `worktree_remove`.
- `<data>/journal.jsonl` (0688) is one JSON line per event, written by the service; a reader needs no service.
- A thread's stop reasons live in `Thread.stuck` (`stuck: …`, `over budget: …`, 0677, 0686); a waiting start in `pending.json` (0687) waits on its `after` threads or for room under `threads.maxRunning`; a sleeping pane is known to the launcher (0676).
- Any process of his user can run `jocasta`, a pane's agent included (0544's reason for the Allow on `thread send`).

## Options
| Option | Pros | Cons |
|---|---|---|
| A word per boss tool, the changes asking his Allow as `thread send` does, the reads at once; a table and a test hold the parity | No boss-only power but one; a pane can't change his inbox, worklog or lessons behind his back | Eleven new words to document |
| Only the reads (`today`, `ps`, `why`, `log`) | Small | The model stays in charge of his inbox, worklog and lessons |
| Every word without an Allow | Fastest to type | A pane's agent could file notes, reminders and lessons as him |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 7: new words routed by `src/shared/route.rs` (clap, 0637) and mapped in `src/shared/words_cli.rs`, sent over the bridge's `cli` role with `EXIT` like `jocasta thread`:
- Reads, none of which asks: `jocasta today` (the `today` text); `jocasta ps` (the output of `thread list`); `jocasta top` (as `jocasta board`); `jocasta log [-f] [--thread <t>] [--kind <k>]` (prints `<data>/journal.jsonl` lines, works without the service; `-f` follows); `jocasta why <thread>` (service command `thread why`: the phase; why it waits: `stuck…`, `over budget…`, `waits on <parent>`, `waits for room`, `asleep`, `awaiting your plan approval | answer | review`; then `To move it: <key or command>`).
- Changes, each asking his Allow (a pane could run it as him): `jocasta note <project> "<text>"`; `jocasta remind "<text>" --at "<HH:MM | YYYY-MM-DD HH:MM>" [--project <p>]`; `jocasta inbox done <id>`; `jocasta worklog [--project <p>] [--date YYYY-MM-DD]`; `jocasta review big-picture <project>`.
- `jocasta lesson <project> --title <t> --when "<applies_when>" --rule "<rule>" [--source <s>] [--retire-when <c>]`: the service's existing Allow box with the lesson's text is the one box.
- `BOSS_TOOL_WORDS` maps every boss tool to its word (`projects` → `thread list`, `show` → `brief open`, `thread_*` and `worktree_remove` → their words); `history_search` is the one exception: "a word would let a pane search another project's history". The test `parity` fails when a boss tool has neither a word nor an exception, or a word doesn't route.

## Reason
His words of 2026-12-01 on labels on values, no model in charge and lightweight: build all three ("you combine all the good stuff"); and on scope, "do everything even the later one".

## Consequences
- Seam rows in `tests/seams.rs` for the commands `today`, `ps`, `top`, `log`, `why`, `note`, `remind`, `inbox`, `worklog`, `review`, `lesson` and the flags `--follow`, `--thread`, `--kind`, `--at`, `--project`, `--date`, `--when`, `--rule`, `--source`, `--retire-when`; a paragraph in plan appendix I; manual and README entries.
- The service's `cli` dispatcher gains `today`, `thread why`, `note`, `remind`, `inbox done`, `worklog`, `review big-picture` and `lesson`.
- The wait reasons of later steps (`waits for quota`, `frozen`, `paused`) are added to `thread why` by the steps that make them; until then no thread can wait for them.
- A new boss tool needs its word in the same change, or a reason in the exception list.
