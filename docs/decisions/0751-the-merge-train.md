# 0751 The merge train: finishes land one at a time, each tested on trunk

- Status: v1 (decided 2026-12-01)
- Kind: product, file format
- Phase/slice: 0.3 program, part eight (the rest of the kernel list, K8)
- Date: 2026-12-01
- Amends: 0426 (a merge joins its project's train), 0454 (after main moved, the checks on the merged tree replace the second review), 0726 (the door on the merged tree asks nobody)

## Question
Two threads of one project finished one after the other both merge into trunk from the review each passed alone. The second lands on a trunk its tests never saw. 0454 answers it by merging trunk into the branch and running a whole review turn again, a model turn that takes minutes and may meet trunk moved again. How do finishes land so that each tree that reaches trunk was checked as it lands, without a second review and without two merges racing in one main checkout?

## Facts
Verified 2026-12-01 in this tree.
- `Finisher::finish` (`src/frontier/server/finish.rs`) runs the door (0726) on the thread's `HEAD`, the clean-room check (0706) and his Allow (0484, 0544), then `merge`: when trunk is an ancestor of the branch it squash-merges at once, else it merges trunk into the branch, sets `Thread::merge_after_review` and asks the review step again; `ReviewFlow::ready` (`review_flow.rs`) then calls `Finisher::after_review`, which squashes only when trunk did not move again ("main moved again during its review; nothing was merged (finish it again)").
- Nothing orders two finishes of one project: each runs in its own tool call and touches the same main checkout.
- The door's checks for a tree are `ReviewFlow::tested` (`review_flow.rs` `tested_in`): the tree checked out in the worktree with no stored result has its checks run at once; a stored result is read by tree. `Doors::clear` (`doors.rs`) asks his Allow for a failing or missing check.
- Waiting work is kept per project in `<data>/projects/<pid>/pending.json` (`pending.rs`, 0687), read on first use, so it outlives a restart; the refresh tick (`refresh.rs`) ticks it.
- `ServiceContext::warmed` is set after the first refresh has found the open threads (`service.rs`).

## Options
| Option | Pros | Cons |
|---|---|---|
| A train per project: a finish joins after his Allow; one at a time the service merges trunk into the branch, runs the door's checks on the merged tree and lands | Every landed tree was checked on the trunk it lands on; no second review turn; merges never race; the line survives a restart | A merge waits for the ones ahead of it; a check run per moved trunk |
| Keep 0454: merge trunk in and review again | A reviewer sees the merged change | A model turn per moved trunk; races remain; trunk can move again during the review |
| Refuse a finish while another lands | Nothing new | He finishes again by hand, as often as threads clash |

## Recommendation
A train per project.

## Choice
The approved plan of 2026-12-01, step 22: the merge train.
- **Joining.** `thread_finish` merge, `jocasta thread finish <thread> merge` and his Finish key keep their checks, the door on the thread's head, the clean-room check and his one Allow box; then the thread joins its project's train instead of merging. While the project's train holds a car, the main checkout is not looked at before his Allow (a landing car's squash is under way there); each car looks at it as it lands. The journal gets `train {pos}` (1 lands first). A thread already in the train is refused: `<thread> is already in the merge train (<n> in line).`
- **Landing.** One car per project lands at a time, the first in line. When the train was empty the finish lands at once and its reply is the merge's, as before; otherwise the reply is `<thread> joined <project>'s merge train, <n> in line after <names>; it lands when they have, and you hear either way.` Landing looks at the thread again (idle, committed, on its branch, the main checkout ready) and refuses a branch with commits it didn't have when it joined (`<thread> has new commits since it joined the merge train; nothing was merged (finish it again).`). When trunk is in the branch it squash-merges as 0426 does. Otherwise trunk is merged into the branch in its worktree (a conflict is aborted as 0454 says), the door's checks run on that merged tree, and only a pass or a project with no checks lands; nothing asks him, since nobody may be there. A failing or missing check undoes the merge of trunk (`git reset --hard` to the head that joined), journals the `door` line with its verdict, and says `<trunk> moved since <thread> was checked, and the checks fail on <branch> with <trunk> merged in:` with the failing lines, then `That merge was undone; nothing was merged.`
- **Leaving.** A car leaves the train when it landed or failed. A failure is the finish's error when it landed at once, else today's line `not merged: <why>` on the thread; a landing from the train is the thread's line with the merge's words. Then the next car lands. A car whose thread is no longer open once the service has found its threads leaves with `[event] <thread> left the merge train: it is no longer open; nothing was merged.`
- **The file.** `<data>/projects/<pid>/train.json`, `{"version": 1, "cars": [{"thread", "title", "branch", "head", "door", "joined_at_ms"}]}` in line order (`thread` is the task id, `head` the branch's commit when it joined, `door` `boss`, `cli` or `key`); written on each change, removed when empty, read on first use; the refresh tick and each landing move it on, so a restart keeps the line and lands it once the thread is found again.
- **The board.** A thread in the train shows the state `landing (<n> in line)`.
- **0454's second review goes.** `Thread::merge_after_review`, `Finisher::after_review` and the review step's merge branch are deleted; the `thread_finish` tool says the merge lands in the train with the checks on the merged tree.
- The train is kernel work (scheduling, a door): `train.rs` joins `tests/kernel-modules.txt`.

## Reason
His words of 2026-12-01, on the scope: "do everything even the later one", and on the kernel: "expand this so the measurements prove the point of the orchestration aka os for harnesses". A train is the scheduler's answer to one shared resource, trunk, the way a kernel serialises writers on one device.

## Consequences
- New file `<data>/projects/<pid>/train.json` and journal kind `train` (plan appendix I, `tests/seams.rs`, `docs/abi.md`); no command, flag, setting or environment variable.
- A merge whose trunk moved costs a check run on the merged tree, not a model turn; a reviewer no longer sees what trunk brought in. The PR finish is unchanged.
- Keep it if it stops one bad merge a month (plan step 22).
- Tests: `train_tests.rs` (two finishes queue and land in order, with `train {pos}` lines and the board's `landing (<n> in line)`; a car whose merged tree fails the door leaves the train with the `not merged` line and the next lands; the train file holds the line in order and a new service reads it), `finish_tests.rs` (a moved trunk is merged, checked and landed with no review turn; a branch with new commits since it joined doesn't land), `e2e_relaunch_tests.rs` (the same end to end on the real server).
