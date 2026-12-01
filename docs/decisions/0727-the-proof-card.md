# 0727 The proof card: what a change can do, shown before it leaves

- Status: v1 (decided 2026-12-01)
- Kind: product, security
- Phase/slice: 0.3 program, part one
- Date: 2026-12-01
- Amends: 0610 (the review's `ReviewProof` gains `surface`); 0678, 0712 (a thread's and a pull request's page gain one section); 0726 (a fourth refusal at every door, before the checks)

## Question
A diff can be small and still be dangerous: one line in `AGENTS.md`, a workflow, a `postinstall` script, a new dependency, a pasted key, or a weaker `verify`. What does Jocasta show him about a change besides its size, and which of those findings refuses a door outright?

## Facts
- The review's proof already reads a diff's size, its test files and the weakened tests (skips, removed tests, fewer assertions) from git (`review_proof.rs`, 0453, 0610); the page shows facts, the checks, the reviewer's notes, a map and the diff (0678, 0706, 0712).
- The doors (0726) ask one question, whether the tree has a passing check; they say nothing of what the tree is able to do once it leaves.
- Files an agent reads as instructions (`AGENTS.md`, skills, MCP settings) and files something runs from without anyone starting it (CI workflows, `mise.toml`, build scripts, hooks, Dockerfiles) are changes in the repository like any other, so a compromised agent plants its next step there (0725, groups 4 and 5; 0728 covers the same files outside the repository).
- Jocasta already holds the list of his secret strings, sealed from every text a model reads (`bridge.rs`, `Secrets`, 0681).
- A key's shape is recognisable: AWS access key ids, GitHub tokens, Anthropic and OpenAI-style keys, Slack tokens and PEM private keys.

## Options
| Option | Pros | Cons |
|---|---|---|
| A fixed list of what matters, shown as one section and joined to every Allow box, with the one finding that can never be overridden, a secret, refusing at the door | He sees the reach of a change in four lines before he allows it; nothing needs a model; a secret never leaves unseen | The list is a heuristic and can miss; a file name is not an intent |
| Ask a model what the change can do | Reads any change | Not deterministic; a compromised agent writes the diff the model reads (0722 holds that no model is a boundary) |
| Block every such change | Simple | Most threads touch a lockfile or a workflow some day; Allow fatigue |

## Recommendation
The fixed list, shown; a secret refuses.

## Choice
The approved spec (plan phase 3, step 19):
- **The surface** (`src/frontier/server/change_surface.rs`, `Surface`; `ReviewProof.surface`, absent in proofs stored before this record), read from `git diff --name-status <base>...<head>`, the diff's added lines (`-U0`) and the lockfiles, `package.json` and `mise.toml` as the base and the head hold them. A file name with no folder matches at any depth; a pattern with a folder is rooted at the repository's top.
  - *Instructions for agents*: `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `REVIEW.md`, `.cursorrules`, `.cursor/**`, `.claude/**`, `.omp/**`, `.agents/**`, `.github/copilot-instructions.md`, `**/SKILL.md`, `.mcp.json`, `mcp.json`.
  - *Runs on its own*: `.github/workflows/**`, `.gitlab-ci.yml`, `azure-pipelines.yml`, `mise.toml`, `.mise.toml`, `.config/mise/**`, `.envrc`, `Makefile`, `justfile`, `build.rs`, `.husky/**`, `.pre-commit-config.yaml`, `Dockerfile*`, `docker-compose*.yml`, and a `package.json` whose `scripts` object differs between base and head (a file that doesn't parse counts as changed when its text does).
  - *New dependencies*: the package names a lockfile holds at the head and not at the base, for `Cargo.lock`, `bun.lock`, `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock`, `uv.lock`, `poetry.lock` and `go.sum`, each read just far enough to name its packages (no versions, no sources, no resolution): a new version of a name already present is not new. The count and the first ten names by order.
  - *Secrets*: an added line that holds one of his configured secret strings (the list `bridge.rs` seals, `Bridge::secrets`) or has one of the shapes `AKIA[0-9A-Z]{16}`, `gh[pousr]_[A-Za-z0-9]{36,}`, `github_pat_[A-Za-z0-9_]{22,}`, `sk-ant-[A-Za-z0-9_-]{20,}`, `sk-[A-Za-z0-9_-]{20,}`, `xox[baprs]-[A-Za-z0-9-]{10,}`, `-----BEGIN [A-Z ]*PRIVATE KEY-----`. A prefix shape starts at a word boundary, so `risk-assessment-and-mitigation-plan` is not a key. Only `path:line` is kept, at most 50 places, never the value: no secret reaches the proof, the brief file, the journal, a log or an error text.
  - *Checks changed*: `.github/workflows/**`, `.gitlab-ci.yml`, `azure-pipelines.yml`, `.config/nextest.toml`, `jest.config.*`, `vitest.config.*`, `pytest.ini`, `clippy.toml`, `biome.json`, `.eslintrc*`, `deny.toml`, and a `mise.toml` or `.mise.toml` whose definition of the task `verify`, `test`, `quick` or `prepush` differs between base and head (the file is named with the tasks, `mise.toml (verify)`; blank lines and comments don't count), with the number of test files that lost tests and that lost assertions, which the weakened-tests proof already computes.
- **The page.** A thread's brief and a pull request's brief (over `<base>...<head>`) gain the section `What this change can do`, after Works and before the system view: facts, one row per non-empty group (`Instructions for agents`, `Runs on its own`, `New dependencies`, `Secrets`, `Checks changed`) naming its paths or names, ten at most and then `and N more`. When every group is empty the section is one text line: `Nothing that instructs agents, runs on its own, adds dependencies or holds a secret.` No new section type. A rebuilt pull-request page keeps the section it was stored with. The pages' Diff sections (a thread's, a pull request's and a `show` spec's diff reference) draw every secret the same shapes and list find as `[secret]`, and every line of a private key block, so the value is on no page.
- **The Allow boxes.** The non-empty rows join the detail of a finish's Allow box (merge or PR), of the push door's `Push untested <branch> in <name>?` and of the protected-branch question, under the line `What this change can do:`; an empty surface adds nothing.
- **A secret refuses every door**, before the checks run and with no Allow box and no override, his Finish key included: `Finish: a secret is in the diff (<path>:<line>). Remove it and commit again.` for a merge or a PR, `not pushed: a secret is in the diff (<path>:<line>). Remove it and commit again.` for a push (up to ten places, `and N more`). The journal's `door` line (0688) takes the verdict `secret`. The finish takes the diff of the worktree's `HEAD` against trunk, and again after his Allow; the push takes each ref's commit against what the remote holds, or against trunk for a new ref. A surface that git can't read is said in the log and never refuses.

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel shows what a process asks for before it grants it, and refuses what no permission covers. This is the review page's part of that: the fixed list of what a change can reach, in his eyes before he allows it and in the Allow box he answers, and the one thing no Allow may carry out, a secret. Everything here is a file name, a diff line and a lockfile, so it is deterministic and a model's view of the change never decides it.

## Consequences
- The review's proof gains a field; the review page, the pull-request page and three Allow boxes gain rows; no setting, flag or command.
- A secret in an old commit that the diff no longer shows (added and removed on the same branch) is not found: only the net diff of `<base>...<head>` is read. The branch's history can still hold it; this is the door's limit, not a scan of history.
- The lists are heuristics: a renamed instruction file or a secret in a shape not listed passes. A file name is not an intent: an `AGENTS.md` row says the file changed, not that it is harmful.
- A test fixture that holds a real-looking key is refused like any other; tests of this repository build their keys from pieces.
- Plan appendix I: the section, the two refusal texts and the `secret` verdict (0027).
- Tests: `change_surface_tests.rs` (each group, `package.json` scripts against other changes, lockfile names for Cargo, bun, npm, pnpm, yarn, uv, poetry and go, the secret shapes with no value in any output, the empty line), `finish_tests.rs` (the refusal with no box and no override, the Allow detail, the thread brief), `e2e_doors_tests.rs` (the push refusal and its box), `pr_review_tests.rs` (the pull-request page).
