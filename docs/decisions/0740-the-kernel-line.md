# 0740 The kernel line

- Status: v1 (decided 2026-12-01)
- Kind: process
- Phase/slice: 0.3 program
- Date: 2026-12-01
- Amends: 0684 (where omp is named is a checked list, not a sentence)

## Question
0722 makes Jocasta a kernel for agents, and 0684 says omp is named in two places only. Neither is checked: nothing stops a new file from naming omp, and nothing says which modules are the kernel or keeps the kernel from reaching into the windows. How is the line between the kernel and the rest drawn so a test holds it, and how big is each side?

## Facts
- 0684's Choice: "`config/bridge-extension.ts` and `pane_launch.rs`'s argv are the only omp-specific code; nothing else in the service names omp". On `main` at ed01029 (2026-12-01), 53 non-test files under `src/` name omp in their code (a string holding the word, an `omp_*` name, an `Omp*` type, `PINNED_OMP` or a `.omp` path), comments left out: the setup (`src/setup/`), the server's launch, session, quota and process modules, `src/shared/omp_session.rs` among them.
- The modules the plan names as the kernel all exist: 27 under `src/frontier/server/` (`thread`, `thread_start`, `thread_lifecycle`, `pending`, `bridge`, `tool_specs`, `tools`, `checks`, `check_costs`, `doors`, `push_gate`, `allow`, `sleep`, `journal`, `cost_cap`, `surface`, `own_surface`, `fences`, `egress`, `egress_fence`, `egress_list`, `inventory`, `turns`, `finish`, `worktrees`, `pane_launch`, `context`) and 11 under `src/shared/` (`bridge_wire`, `ledger`, `fence`, `fence_bridge`, `push_hook`, `guard`, `process`, `proctree`, `git`, `line_rpc`, `service_file`). None was dropped.
- Their `use` items, test code left out, reach 78 times (as file and module pairs) outside the kernel: `crate::frontier::brief` from `tools.rs` and `egress_list.rs`, `crate::shared::pollers` from `checks.rs` and `sleep.rs`, and server modules off the list (`wording`, `task_file`, `review_flow`, `boss`, `day`, `works` and others), most from `tools.rs`, `context.rs`, `thread_start.rs` and `finish.rs`. None reaches `view`, `today` or `ask`.
- `mise run kernel-lines` on the same commit: the kernel is 38 files, 17,826 lines (14,352 code lines); the rest of the product 178 files, 58,090 lines (47,350 code lines); the kernel is 23.5 % of the product's lines.
- `tests/tree_checks.rs` already holds 0610's and 0681's checks on `syn` with a baseline file beside it (`tree-baseline.txt`, 0645).

## Options
| Option | Pros | Cons |
|---|---|---|
| Lists beside `tree_checks.rs`: the files that name omp, the kernel's modules, and today's outside imports that may only shrink; the folder move later | The line is checked today without moving code under the 0.3.0 measurements; a new file naming omp or a new outside import fails at once | Today's 53 files and 78 imports stay until each is cut |
| Move the kernel to `src/kernel/` now | The line is a folder | A mechanical move under the release and its measurements; the imports still need a check |
| Keep 0684's sentence and no test | No work | It is already false and nothing would say so |

## Recommendation
The first option, with the folder move after the release.

## Choice
The approved plan of 2026-12-01, step 6: the kernel line is held by three lists and two tests in `tests/tree_checks.rs`.
- **`omp_names`.** The non-test files under `src/` (every `.rs` file but `*_tests.rs`) whose code, with line, block and doc comments removed, matches `"[^"]*\bomp\b[^"]*"|\bomp_[a-z_]+\b|\bOmp[A-Z]\w+|PINNED_OMP|\.omp\b` must equal `tests/omp-names.txt`. A file that is not listed fails with `omp is named in a new file: <path> (0684, 0740)`; a listed file that no longer matches fails with `remove <path> from tests/omp-names.txt`.
- **`kernel_imports`.** `tests/kernel-modules.txt` lists the kernel's module files. A `use` in a kernel module (test code left out; `super` and `self` resolved from the file's place) fails when it reaches `crate::frontier::{brief, view, today, ask}`, `crate::shared::pollers`, or a module of `src/frontier/server/` that is not on the list; an item of the server module itself (`server/mod.rs`) is not a module and passes. Today's violations are the pairs `<kernel file> <module>` of `tests/kernel-imports.txt`; a new pair fails with `<file> imports <module>, which is outside the kernel (0740)`, and a listed pair that no longer occurs fails with ``remove `<pair>` from tests/kernel-imports.txt``, so the file only shrinks.
- **`mise run kernel-lines`** (`scripts/kernel-lines.ts`) prints the files, lines and code lines of the kernel and of the rest of the product, and the kernel's share, for the thesis.

The move of the kernel's files to `src/kernel/` is not this record's step: it lands after the 0.3.0 release commit, as the plan's step 36 says.

## Reason
His answers of 2026-12-01: 0537 and 0684 stand for the product, and the evaluation is to "expand this so the measurements prove the point of the orchestration aka os for harnesses". A kernel the thesis can name needs a line a test holds and a size it can count.

## Consequences
- 0684's "only two places" is replaced by `tests/omp-names.txt`: naming omp in another file is a decision written into that list, never a side effect.
- Cutting an outside import from a kernel module removes its pair from `tests/kernel-imports.txt` in the same change; the list's length is the kernel's debt.
- The kernel's size (duty 8, "stay small", of 0738) is counted by `mise run kernel-lines`; step 36 turns the count into a ceiling a test enforces.
