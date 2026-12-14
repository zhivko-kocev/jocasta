# Jocasta: rules for agents

Read plan §1 and §4 before any work; `docs/map.md` and plan §5 when the task touches structure. `docs/plan.md` is the one plan in this repo. Decisions are looked up in `docs/decisions/README.md`, seams in plan appendix I.

## Precedence
Vision (plan section 1, V1–V15) > `docs/plan.md` > decision records in `docs/decisions/` > older plans. Records answer what the plan leaves open; they never silently contradict it.

## No drift
- Build only the current slice, exactly as its records say. Nothing from a later slice "while you're at it".
- A record is written for a seam, a file format, a dependency, a security rule or a change to the vision, before its code (0002, 0722). Every other decision is a line under its slice in `CHANGELOG.md`.
- Those kinds of decision are Zhivko's (0005); a record's details (texts, labels, small defaults, fixes restoring decided behavior) are the builders' (0363). The agent picks unexported names, helper structure, test layout and comments.
- Unclear means stop (0020): an ambiguity in the vision, or a fact that contradicts the plan, stops the work and opens a grilling session (0086, 0722).
- `docs/plan.md` is edited only to carry a decided record into it, citing the record. A slice that adds or removes a seam, command, env var, exit code or migration updates plan appendix I in the same change (0027).
- `config/guard.yml` is frozen (0722). The guard stops honest mistakes; it is not a security boundary.

## Execution rules
- Git (0564): commit each finished slice once `mise run check` passes, under the repo's own identity (`git config user.*` here, never his global one); no branches or force-pushes unless he asks. He forks and tags.
- No installs without asking (0385): software, packages from outside the pinned set, container images. What is approved is in `docs/installs.md`.
- Packages and crates must be 7 days old (0614, 0627); omp is the newest release that is 7 days old (0723).
- Reference files (`D:/learn-harnesses/`, `D:/friday-harness/`, older plans) are read-only and never copied in.
- The repo is public: placeholder names only (`acme`, `client-a`, `example-org`). Before a review and every push, `git grep --untracked -niE -f ~/.jocasta/agent/private-names.txt` prints nothing, and every author and committer address in `git log` is the repo identity. That pattern file never enters the repo.

## Conventions
- Rust for the product and `jocasta-bench`: `cargo fmt`, clippy with the ceilings, nextest, cargo-deny, cargo-machete. What stays TypeScript is Bun with Biome, strict ESM, `tsc --noEmit`.
- After each code slice: `mise run check` passes (0476).
- Personal identity, scopes, watched roots and memory never go in the repo.
- A bump of omp re-checks plan 5.4's seams and 5.5's list; Bun's version is in `package.json` and `mise.toml`.
- Thesis (0483, 0626): the kit is `D:/thesis/`; the agent drafts it in Macedonian with an English abstract, he rewrites it in his words (Прилог Г says so).

## Where we are
Jocasta 0.4.0 is built from the two cost guides and the session history (records 0766–0773, checked with omp 19.6.1 as a one-time exception, 0766; five crates before their seventh day, once, 0774; ultron 0.4.1 shows its usage); 0.3.0 is the kernel for agents (`v0.3.0` `3623f43`), the benchmark build F is frozen on omp 19.4.1 (0724, `2acea835`) and the evaluation is by kernel duty (0738). Next: the thesis's final copy (the cut to seven chapters is done, 2026-12-14). Last record written: 0774, highest 0774. History, what is next and open items: `docs/status.md`; keep this line in step.
