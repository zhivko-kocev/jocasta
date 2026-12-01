# 0726 The doors: the tree that leaves has a passing check on record

- Status: v1 (decided 2026-12-01)
- Kind: product, security
- Phase/slice: 0.3 program, part one
- Date: 2026-12-01
- Amends: 0613 (a push asks about its checks first, on every branch and tag, before the protected-branch question it still asks); 0677 (the checks gain a third depth, `Door`, and finish runs it before anything else)

## Question
Where work leaves a thread or a pane (a push, a merge, a pull request), which checks must have passed, and who may override them?

## Facts
- A push from a pane to an unprotected branch runs nothing; a push to a protected branch asks Allow once per repo and then goes direct (`src/shared/push_hook.rs`, `src/frontier/server/push_gate.rs`, 0613).
- Finish runs the clean-room check only when Docker is up (`works::finish_check`, 0706, 0708); it never asks whether the tree it merges has passed `verify` or `test`.
- Check results are stored per git tree, versions and command, pass and fail alike (`checks.rs`, `<data>/checks/<tree 12>/<name>.json`, 0542, 0546), so asking about a tree that was checked costs a file read.
- `ReviewFlow::checks_for` has two depths: `Quick` (a turn's end) and `Full` (`report_result`, the review) (0677).
- The hook's pass for a folder on this disk (`is_folder_remote`) is not a door: nothing leaves the machine.

## Options
| Option | Pros | Cons |
|---|---|---|
| One rule at all three doors: the tree has a passing check on record, or his Allow says "untested" | One sentence; the same answer from the store at every door; nothing leaves on a red tree unseen | A push of a tree nobody checked has to wait for its checks |
| Ask at finish only | No hook work | A pane pushes anything to any branch; the PR it opens is a push already |
| Ask Allow at every push | Simple | Allow fatigue; says nothing about the tree |

## Recommendation
One rule at three doors.

## Choice
The approved spec (plan phase 3, step 18):
- **The depth `Door`** (`review_flow.rs`): the `Full` checks plus the project's mise task `prepush` when it has one, run after the `verify` or `test` task and before `done_when`. `ReviewFlow::tested(thread, commit)` and `tested_at(dir, project, thread, commit)` resolve `<commit>^{commit}` and `<commit>^{tree}` and answer one of `TestState::NoChecks` (no `verify`, `test` or `prepush` task and no `done_when`), `Passed`, `Failed` (the gate lines of `gate_reply`) or `Missing`. The answer comes from `CheckRunner::recorded`, which reads the store for any tree of the repository (nothing runs, no hit is counted). When no result is on record and the worktree's own tree key equals that tree, the checks run now through the runner and their result is the answer; any other tree with no result is `Missing`.
- **Push.** `run_push_hook` asks the service for every push that brings a commit to any ref (a branch or a tag, not a deletion: an all-zero local id) or that touches a protected branch; a push that only deletes unprotected refs passes unasked, and so does a push to a folder remote. `PushGate::verdict` runs the door for each ref with a commit before the protected-branch question, which follows unchanged. A failing tree: `not pushed: the checks fail on <branch> at <sha7>:` and the gate lines. No result and another tree checked out: `not pushed: <branch> at <sha7> has no passing check on record. Check that commit out clean and push again; Jocasta runs the checks at the push.` A project with neither `verify` nor `test` passes; so does a repository that is no Jocasta project. The hook's wait for the service grows from 150 s to 35 minutes (a check's own limit is 30 minutes, then his 2 minutes of Allow), and its two fixed refusals no longer say "to a protected branch": `jocasta: this push is refused.` and `jocasta: this push is refused: <why>`.
- **Merge and PR.** `Finisher::finish` runs the door on the worktree's `HEAD` after `ready` and before `works::finish_check`. A failing tree: `Finish: the checks fail on <sha7>:` and the gate lines; a missing result the check couldn't produce: `Finish: no passing check is on record for <sha7>, and the checks couldn't run (see Jocasta's log).` With no check tasks his Allow box gains the line `Untested: this project has no verify or test task.` The merge that follows a review of trunk merged in (0454) runs the door again before it squashes.
- **Override.** A refusal at any door opens one Allow box (`allow.rs`): `Push untested <branch> in <name>?`, `Merge untested <thread>?` or `Open a PR of untested <thread>?`, with the failing lines as its detail (a finish box also names what the finish does). Allow lets that crossing through; the Allow box of a finish that was overridden is not asked a second time. A Deny is remembered for the door and the tree, in memory for as long as the service runs, so the same tree at the same door asks once; a new commit is a new tree and asks again. A Deny that wasn't his choice (no answer in time, a closed popup) is not remembered.
- **Journal.** Kind `door` in `<data>/journal.jsonl` (0688): `{door: push|merge|pr, tree, verdict: passed|failed|untested|no_checks|overridden}` about the project and the thread when there is one. `failed` and `untested` are refusals (a Deny, or an Allow that never came); `overridden` is his Allow.
- **The squash commit** ends with a paragraph of trailers: `Jocasta-Thread: <task id>`, `Jocasta-Checks: <checks> passed (tree <tree 12>)` or `Jocasta-Checks: untested (his Allow)`, and `Jocasta-Review: <n> rounds, <pass|not a pass>`. `<checks>` are the check names of the `Door` depth, joined by `, `.
- **This repository.** `mise.toml` gains `check-wsl` (on Windows: `git ls-files -z`, tarred into `~/jocasta-check` of WSL Ubuntu with `wsl.exe -d Ubuntu` (the distribution is named `Ubuntu` on the laptop; the spec said `Ubuntu-24.04`, which `wsl -l` does not list), then `mise trust`, `mise install` and `mise run check` there; elsewhere it only says so) and `prepush` (`run_windows` runs `check-wsl`; elsewhere it runs `true`).

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel gives agents permissions; this is the permission that matters most for code: nothing leaves on a tree no one checked, and the only way around it is his Allow, worded "untested". The checks are not new: the store already answers per tree, so the door costs a file read when a thread has reported, and one run when it hasn't.

## Consequences
- Every push from a pane, every merge and every PR needs a passing check for that exact tree; only his Allow overrides. A thread whose push comes before its report waits at the push for its checks.
- A push of a branch whose tree isn't the one checked out waits for no one: it is refused with the line that tells the agent to check that commit out clean.
- The agent's `git push --no-verify` stays denied by the guard (0613), but the guard is not the boundary (0722); the fence (0730) is.
- Remembering a Deny is per service run: a restart asks again.
- Plan appendix I: the `Door` depth, the `door` journal kind, the three Allow titles, the trailers, the hook's new wait and refusal texts, and the repository's `check-wsl` and `prepush` tasks (0027).
- Tests: `e2e_doors_tests.rs` (pushes through the real server and the pre-push request), `finish_tests.rs` (merge, PR, override, remembered Deny, trailers) and `review_flow_tests.rs` (`tested`).
