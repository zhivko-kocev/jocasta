# 0759 Take the wheel

- Status: v1 (decided 2026-12-01)
- Kind: product, seam
- Phase/slice: 0.3 program, part eight (C4)
- Date: 2026-12-01
- Amends: 0544 (two more `jocasta thread` words, both asking), 0735 (a pause keeps the tree as a turn end does), 0741 (`jocasta why` names a paused thread)

## Question
He sometimes wants to write part of a thread's work himself, in its worktree, while the thread stays open. Today the only ways are a Stop (the next prompt from Jocasta, a review fix or a CI line, starts it again over his edits) or a Finish. How does he take the wheel from a thread for a while and give it back so the agent builds on his lines instead of undoing them?

## Facts
- `src/frontier/server/thread_lifecycle.rs` (`on_turn_end`): at a task turn's end the service keeps the worktree's tree first (`turns::turn_ended`, 0735: `refs/jocasta/<task id>/turn/<n>` when it changed) and then decides what the end means (`task_run_ended`: the report steer, the review, a plan, the toast).
- Every text the service puts into a pane goes through `Bridge::prompt` or `Bridge::compact` (`src/frontier/server/bridge.rs`); twelve callers prompt, among them `Tools::send` (`thread_send`, `jocasta thread send`), the review flow, CI lines, the report steer and a rewind.
- `src/frontier/server/turns.rs`: `change(dir, base, tree)` gives the files and lines between two trees (`git diff --numstat`); `CheckRunner::tree_key` writes the worktree's present tree without touching its index.
- `src/shared/thread_cli.rs`: `jocasta thread send|stop|finish` are `CliRequest`s with `asks: true`, and the service asks his Allow (`AllowGate::ask`, door `Cli`) before acting, since a pane could run them as him (0544, 0741).
- `src/frontier/shell/app.rs` (`chord`): after Ctrl+B, Alt+F, Alt+S, Alt+R, Alt+N and Alt+Q send a `PluginAction` for the front tab's pane; `shell/jump.rs` lists them. Alt+W after Ctrl+B is free.
- `src/shared/platform.rs` (0748): the device file may name a `bench` device, `{"command": [argv]}`; Jocasta runs only that argv with its own words appended (`run_device`). ultron's `ultron bench DIR [--brief ID]` (plan step 46) opens the worktree's editor, a watch terminal and the thread's brief.

## Options
| Option | Pros | Cons |
|---|---|---|
| A pause that takes effect at the thread's next turn end (at once when it is idle): the tree is kept, the pane takes no prompt, the bench opens where the platform has one; a resume journals what he changed and tells the agent | The agent is never cut mid-edit; nothing types into the pane while he works; the agent learns which files are his | One more state for the board, `jocasta why` and `thread send` |
| Pause at once (abort the turn) | Immediate | Cuts a turn mid-edit; the half-done tree is his to sort out |
| No pause: he stops the thread and edits | Nothing to build | The next prompt from Jocasta starts the agent over his edits, and it is never told |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 30 (C4): `Ctrl+B Alt+W` on a thread's tab, and `jocasta thread pause <thread>` and `jocasta thread resume <thread>` (both ask his Allow from the command line, as `thread send` does; the key is his own and asks nothing).
- **Pause.** On a thread in its task phase: working or awaiting him, it is paused at its next turn end; idle, at once. A thread in its review, handoff or finish is refused (`Pause: <thread> is in its review, handoff or finish; pause it when it is back on its task.`). Paused, the service keeps the worktree's tree as a turn end does (0735), remembers it, journals `paused {tree}`, holds every prompt to the pane (`Bridge::prompt` and `compact` refuse a held pane; `thread send` says the thread is paused and how to resume it) and leaves what the turn's end would have done (the review, the report steer, the toast) until the resume. The thread's phase is `paused` on the board, in `jocasta ps` and in `jocasta why` (`paused: you have the wheel`, then `To move it: Ctrl+B Alt+W on its tab, or jocasta thread resume <thread>`). With a `bench` device in `platform.json`, `<command> <worktree> --brief thread-<task id>` is started (no `--brief` for a thread without a task record), not waited for.
- **Resume.** The worktree's present tree is compared with the kept one; the journal gets `by_hand {files, added, deleted}`; the pane's prompts are released; when he changed files, the thread (woken if it slept) is prompted `He edited these files by hand while you were paused: <list>. Re-read them; don't undo his lines.` (the list comma-separated), and its next turn end does what the paused one left; when he changed nothing, the paused turn end's own work runs now. A resume before the pause took effect only cancels it.
- `Ctrl+B Alt+W` pauses, resumes or cancels, by the thread's state.

## Reason
His words of 2026-12-01: "do everything even the later one". Step 30 (C4) is one of the plan's steps for the human at the bench: he writes the part he wants to write, in the thread's own worktree, and the thread goes on from his lines.

## Consequences
- New words `jocasta thread pause <thread>` and `jocasta thread resume <thread>` (the bridge's `cli` commands `thread pause` and `thread resume`, `{thread}`), new journal kinds `paused {tree}` and `by_hand {files, added, deleted}`, new key `Ctrl+B Alt+W` (`PluginAction::Wheel`, `"wheel"`). Plan appendix I, `docs/abi.md`, `tests/seams.rs`, the manual and README.
- A pause lives in the service's memory: a restart of Jocasta forgets it, and the thread takes prompts again.
- A Stop or his own typing into the pane is not a prompt from Jocasta and is not held. A rewind while paused tells the pane nothing; the resume's list names what changed.
