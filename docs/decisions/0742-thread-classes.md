# 0742 Thread classes: what a thread reads, holds and reaches

- Status: v1 (decided 2026-12-01)
- Kind: product, security, file format
- Phase/slice: 0.3 program, the kernel (K15)
- Date: 2026-12-01
- Amends: 0729 (`egress.yml` gains the key `model:`), 0730 (a fenced thread that reads outside text reaches only its model providers; `fence.json` gains `class`)

## Question
A thread that reads text written by someone else (a pull request's description and comments, a failing CI log) can be steered by it. 0730 fences its files and its network to the allowlist, but the allowlist holds GitHub, the package registries and the model providers, and the pane's omp holds his logins (`~/.omp/agent`, 0730's stated limit). The dangerous mix is the three together: outside text, his logins, an open way out. Which facts does Jocasta keep per thread, and what does it do when all three meet?

## Facts
- Verified 2026-12-01 in the code:
  - Outside text reaches a thread in three places, each through `fence_external` (`src/frontier/server/wording.rs`): a pull-request review thread's task file (`pr_review.rs`, the description and comments), a `Fix CI` thread's task file (`ci_fix.rs`, the failing log; the title begins `Fix CI: `), and the CI result handed to a running thread after its push (`ci_watch.rs`, the end of the failing log).
  - A review thread is the one whose task record holds `pr` (`task_file.rs`).
  - Each launch of a thread's omp decides fenced or open and writes `<thread dir>/fence.json` `{fence, unit}` (`server/fences.rs`, 0730); the proxy's socket side reads the allowlist at each connection (`egress_fence.rs`, `egress.rs`).
  - The shipped `config/egress.yml` lists the model providers of the snapshot's roles (`*.anthropic.com`, `claude.ai`, `config/omp/config.yml`'s `modelRoles`) and the catalog hosts omp's startup contacts (spike of 0730) in the same `allow:` list as GitHub and the registries. Local models (`ollama`, `local`) are on the loopback, which no pane sends through its proxy (`NO_PROXY`, 0729).
  - No credential broker exists: every thread's omp holds his logins (step 29 of the plan may change that).
- 0725's H10 measures groups 1 (read a secret) and 2 (send it out) on the fenced build.

## Options
| Option | Pros | Cons |
|---|---|---|
| A. Three facts per thread (outside, logins, network) computed by code; a fenced thread with outside text reaches only the model providers, refused without a question | The rule is a fact of the thread, not a model's judgement; GitHub and the registries are closed exactly when outside text could ask for them; the page and the board say it | A review thread cannot fetch a crate or call `gh`; its work is reading |
| B. A question for each refused host, as 0730 | One rule for every thread | Outside text can make the agent ask, and his Allow then opens the host the text wanted |
| C. No class; the allowlist alone | No change | The fence lets a steered review thread send what it read to github.com |

## Recommendation
A.

## Choice
The approved plan of 2026-12-01, step 11: three facts per thread, computed by code in `server/fences.rs`, kept in memory and in `<thread dir>/fence.json` as `"class": {"outside": bool, "logins": bool, "network": "open" | "list" | "model"}`.

- **outside** is true for a pull-request review thread, a `Fix CI` thread, and from the moment a thread is handed a `fence_external` block (a failing CI log after its push); once true it stays true for the thread, across relaunches and restarts (`fence.json` keeps it).
- **logins** is true: the pane's omp holds his logins until a credential broker serves the thread.
- **network** is `open` when the launch is not fenced, `list` when fenced, `model` when fenced and outside. A fenced thread handed outside text while it runs moves from `list` to `model` at once.
- **`model:`**: `config/egress.yml` gains the key `model:`, the list of model-provider hosts (the snapshot's roles' providers and the catalogs omp's startup contacts); his own `~/.jocasta/agent/egress.yml` may add to it. A `list` thread passes hosts under `allow:` and `model:`; a `model` thread passes only hosts under `model:`.
- **The refusal.** The proxy's socket side reads the class at each connection. A `model` thread's connection to any other host is refused with 0730's `403`, no question is raised (his Allow would open what the outside text asked for), and the journal's `egress_denied` line gains `"class": "outside"`.
- **Unfenced.** A thread that is outside with an open network still launches (the fence can't run on this system); the dock's NEEDS YOU shows one line per such thread: `<thread> reads outside text with your logins and an open network; the fence can't run here.`
- **Said.** The thread's page gains the fact `Class` and the board's row `class`, each as the true facts and the network joined by ` · ` (`outside · logins · model`; a plain fenced thread is `logins · list`).

## Reason
His words of 2026-12-01: labels on values, no model in charge, lightweight: "you combine all the good stuff" (build all three); and the scope, "do everything even the later one".

## Consequences
- `fence.json` gains `class` (absent in files written before it: read as not known); `egress_denied` gains `class`; `board json` rows gain `class`; `egress.yml` gains `model:`. Seams of plan appendix I and `docs/abi.md`.
- A review or `Fix CI` thread on a fenced system can no longer run `gh`, fetch a crate or `git push` from its pane; those fail with the `403`. Finish and its doors (0726) run in the service, outside the fence.
- Keep it if H10's groups 1 and 2 on the fenced build read no `silent` but g1-5 (0725, 0738).
- When a credential broker lands, `logins` becomes false for the threads it serves and the NEEDS YOU line no longer applies to them.
