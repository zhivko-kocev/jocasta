# 0735 The timeline, checkpoints and what he opened

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, file format
- Phase/slice: 0.3 program, part three
- Date: 2026-12-01
- Amends: 0678 and 0721 (the thread's page gains `Timeline` and opens a file's code one file at a time); 0688 (journal kinds `turn`, `rewound`, `plan_approved`; the `finished` line gains four fields); 0680 (the weekly page gains facts); 0613 and 0726 (a ref under `refs/jocasta/` is never pushed)

## Question
He reads a thread's work as a diff at the end. What did the thread do, in what order, can he put the files back to an earlier turn, and how much of what he merges did he read?

## Facts
- Jocasta already journals what a thread does (0688) and keeps check results per git tree (0542), but a thread's page shows only the end state. Nothing records the tree after each turn.
- A rewind inside the pane is a file edit the agent would not know about: its next edit would be from a stale read.
- The page opens a hunk behind `Show code`, one diff for the whole change; no event says which file he looked at.
- A ref under a name no one pushes costs nothing and keeps its tree alive for `git gc`.

## Options
| Option | Pros | Cons |
|---|---|---|
| Per-turn tree refs, a timeline from the journal, a rewind behind Allow and a record of opened files | Reuses git and the journal; the rewind is undoable; the unread share is measured | One more file and one more ref namespace |
| Commits on the branch per turn | Simple | Pollutes the branch he squashes and pushes |
| Only the journal | No git | Nothing to rewind to |

## Recommendation
Refs under `refs/jocasta/`, rows from the journal, one Allow-guarded rewind, one small file for what he opened.

## Choice
- **Turns** (`turns.rs`). At the end of each turn of a thread in the task phase (not a pull-request review, not the review phase) where the worktree's tree differs from the last kept turn's (the first turn compares with the merge base of trunk, else `HEAD`), the service journals `turn` `{thread, n, tree, base, files, added, deleted}` and keeps the tree alive with `git commit-tree` under `refs/jocasta/<task id>/turn/<n>` in the main checkout's repository. `base` is the tree compared against. The newest 100 are kept, the oldest go first. All of a thread's refs are removed when the thread is finished or its leftover worktree is removed. They are never pushed: the push hook refuses (exit 1, `jocasta: refs/jocasta/ is Jocasta's own and never leaves this machine.`) any push whose local or remote ref name starts with `refs/jocasta/`, before anything else, and `PushGate` refuses the same.
- **Timeline** (`timeline.rs`). The thread's page gains the section `Timeline`: one row per journal event of that thread (`started`, `setup`, `plan approved`, `turn 4 · 3 files +41 −7`, `verify failed`, `report`, `review round 1: 2 findings`, `sent back`, `Allow: merge`, `door push: passed`, `CI <branch>: <conclusion>`, `rewound to turn n`, `stuck`, `finished`). Quick-check passes are not rows. A turn row whose ref is still kept opens to its files (`path +a −d`) and carries the outlined button `Rewind to here`.
- **Rewind** (brief op `rewind {turn}`), for an idle thread in the task phase only. It asks one Allow box, `Rewind <thread> to turn <n>?`, detail `Later turns' changes leave the worktree; commits stay.` Then it keeps the present state as the next turn (journal `turn` with `before_rewind: true`, so a rewind is undone by rewinding to that turn), runs `git add -A`, `git read-tree --reset -u <tree>` and `git reset -q`, journals `rewound {to}`, wakes the thread and prompts the pane `He rewound the worktree to turn <n>. Files on disk changed; re-read before editing.` Later turns are kept; numbering continues.
- **What he opened** (brief op `opened {file}`, `reading.rs`). The window's page opens a changed file's code one file at a time (`Fold::File`); a card's `Show its code` counts for the card's file. The first opening of a file in a window sends `opened`; the service keeps the set in `<thread dir>/opened.json` `{"version": 1, "files": [<path>, …]}` (at most 5,000 paths of at most 500 characters, no newline). The finish Allow box (merge or PR through the boss or the command) gains the line `You opened <a> of <b> changed files.` and the `finished` journal line gains `opened_files`, `changed_files`, `opened_lines`, `changed_lines` (lines are added plus deleted of the opened files and of all changed files, `trunk...branch`).
- **The weekly page** gains the facts `Cost per merged thread` (mean spend of the week's merged threads), `Lead time, median` (the former `Wall time a finished thread, median`), `Lines merged unread (on the page)`, `Hosts contacted: <n> (<m> new)`, `Doors: <p> passed, <f> refused, <o> overridden` and, when `jocasta-bench friction` has written `<data>/friction/<date>/friction.json`, the three shares (shell calls that only search or read, that begin by setting the environment up, tool calls that failed). `Stuck` stays.

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel keeps a log of what a process did and can restore its state; it does not leave that to the process. Here the service records each turn's tree, shows the order of events, restores the files only on his Allow, and counts how much of what he merges he opened.

## Consequences
- A turn's tree is taken from the worktree at the turn's end: a change made and reverted inside one turn leaves no turn; a turn made with no file change leaves none.
- Refs are objects in the main repository: `git gc` keeps their trees until the thread ends. A thread closed with its worktree left over keeps its refs until the worktree is removed.
- "Opened" is what the window reported: a file read elsewhere, or in the terminal, is not counted. A window opened again counts its files again at the service only once (the set is stored).
- Plan appendix I (0027): the file `<thread dir>/opened.json`, the journal kinds `turn`, `rewound`, `plan_approved`, the fields of `finished`, the brief ops `rewind` and `opened`, the refusal text of the push hook, the Allow box's text.
