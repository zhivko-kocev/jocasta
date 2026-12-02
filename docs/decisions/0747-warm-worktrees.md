# 0747 Warm worktrees: a thread's build folders cloned in where the volume can share blocks

- Status: v1 (decided 2026-12-02)
- Kind: product, seam
- Phase/slice: 0.3 program, part six (U4)
- Date: 2026-12-02
- Amends: 0734 (before its setup steps, a start clones the main checkout's build folders; its "Measured" section said this was not built)

## Question
A fresh worktree has no `target`, `node_modules` or `.venv`, so a thread's first check builds from nothing. 0734 measured this and could not try the warm start, since neither machine's volume could clone. On a volume that can, is the warm start fast enough to ship under the program's 30 % rule, and how does a start make one without ever copying a build folder for real?

## Facts
- M6, `jocasta-bench cold-thread --repo ~/Projects/jocasta --work ~/Projects/cold-work --runs 3`, on the Omarchy PC's Btrfs volume, 2026-12-02 (`~/thesis/data/linux-pc/2026-12-02/cold-thread/cold-thread.json`): cold 146.8, 120.2 and 96.5 s; warm (the main checkout's `target/` cloned in with `cp -a --reflink=always` first) 106.7, 73.8 and 43.7 s; medians 120.2 s against 73.8 s, 38.6 % faster; clone supported. Both arms ran while a model benchmark loaded the machine, the same load for each.
- 0734's "Measured" section: on 2026-12-01 Windows (NTFS) and WSL (ext4) could not clone, so no warm run was made; the program's rule is that warm worktrees ship only at 30 % or more, and a copy that is not a clone is excluded.
- `bench/cold_thread.rs` clones with `cp -a --reflink=always`, which fails on a file system that cannot share blocks (`Operation not supported` on ext4 and tmpfs, `Invalid cross-device link` across volumes) without copying the files' data.
- macOS's `cp -c` clones with `clonefile` on APFS and falls back to a full copy elsewhere, so `cp -ac` alone does not keep the rule there.
- `thread_setup.rs` (0734) runs before a thread's first prompt, after its worktree exists, and not for a pull-request review; `mise install` and `mise run setup` run there.

## Options
| Option | Pros | Cons |
|---|---|---|
| Clone `target`, `node_modules`, `.venv` from the main checkout before setup, where the volume shares blocks; remember the first refusal for the service's run | 38.6 % off the first check here; costs no disk until a file changes; no copy for real ever | A start waits for the clone (seconds on Btrfs); a stale `target` is rebuilt by cargo anyway |
| Copy for real where cloning fails | Works on every volume | Gigabytes per thread; excluded by the rule |
| Not built | Nothing to keep | The measured 46 s per thread stays |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 17 (U4), gated by M6 (step 38), which gave 38.6 %. After a thread's worktree exists and before its setup steps (`thread_setup.rs`), `warm.rs` takes each of `target`, `node_modules` and `.venv`, in this order, that the main checkout holds as a folder and the worktree lacks (not even as a file or a link), and runs `cp -a --reflink=always <main>/<dir> <worktree>/<dir>` (Linux and other Unix), or `cp -ac` on macOS only when both are on one APFS volume (`df -P` and `mount`), under the checks' time limit. The first refusal (any failure) removes what the refused `cp` left, stops the start's clones and is remembered for the rest of the service's run: no later start tries, and the log says once that worktrees start cold until Jocasta restarts. Windows makes no clone. A start that cloned at least one folder journals `warm {dirs, ms}`.

## Reason
His words of 2026-12-01: "do everything even the later one". The program's rule, kept by 0734 and 0738: warm worktrees ship only if the measurement gives 30 % or more, and a copy that is not a clone is excluded. M6 gave 38.6 % on this PC's Btrfs volume.

## Consequences
- New journal kind `warm {dirs, ms}` (`dirs` the folders cloned, `ms` the time the clones took). Plan appendix I, `docs/abi.md`, the manual; no new command, flag, variable, exit code or file.
- On NTFS, ext4, tmpfs or a worktree on another volume, the first start tries once, the refusal is logged and every later start is cold, as before.
- The cloned folders share blocks until a build writes them; a build that rewrites most of `target` uses its disk as a cold one would.
- Tests: `warm_tests.rs` (the folders chosen, the clones in order through a stand-in copier, the refusal remembered with its leftover removed and the second folder not tried, a real `clone_dir` that either shares blocks or leaves nothing).
