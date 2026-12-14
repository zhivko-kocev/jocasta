# 0772 One stream rule, and the inventory hashes rule files

- Status: v1 (decided 2026-12-14)
- Kind: security, seam
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0728 (the inventory's folders), 0469 (the "Running tests" section)

## Question
omp's stream rules (https://omp.sh/docs/ttsr, read 2026-12-14) watch what the model writes for a pattern and hand it a correction when it appears; a rule costs no context until it fires and fires once a session (`ttsr.repeatMode: once`). Jocasta ships none, and a rule file under omp's agent folder (`~/.omp/agent/rules/`) is not in the inventory of 0728, so a rule that appeared there would change every pane's prompt without his Allow. Ponytail's "Save test output to a file and read it there." duplicates what omp does with a long output. Does Jocasta ship a rule, and does the inventory watch the folder?

## Facts
- omp reads user rules from `<agent>/rules/<name>.md`; `omp ttsr test --rule <file> --source tool --tool bash '<text>'` exits 0 when the rule triggers and 1 when it does not (omp 19.6.1).
- The inventory (`kernel/inventory.rs`) hashes `USER_DIRS` under the agent folder; a served pane (0758) binds `broker::SETTINGS` read-only into its agent folder.
- Every file the build ships under `config/omp/` approves itself (`inventory::shipped`).

## Options
| Option | Pros | Cons |
|---|---|---|
| Ship one rule, for a new dependency; add `rules` to the inventory and the served pane's binds | 0385's "no installs without asking" for the threads, at no context cost; a planted rule holds a launch | One more snapshot file |
| Ship no rule; only add `rules` to the inventory | Nothing new in the prompt | The install rule stays prose in the prompt |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14:
- New `config/omp/rules/jocasta-new-dependency.md`, written by setup to `<agent>/rules/`: condition `\b(bun|npm|pnpm|yarn) (add|install) +[^-\s]|\bcargo add\b|\b(pip|uv pip) install +[^-\s]|\bgo get\b`, scope `tool:bash`; the body tells the model to use what is installed or the standard library when a few lines do it, and otherwise to name the package and why in one line and ask before installing it.
- `inventory::USER_DIRS` and `broker::SETTINGS` gain `rules`: a new or changed rule file holds a launch until his Allow; the shipped one approves itself, and a served pane sees his rules.
- `config/ponytail.md` loses "Save test output to a file and read it there."; the eval variant `ponytail-important-if.md` follows, so it stays Ponytail's body.
- `mise run omp-seams` checks the rule with `omp ttsr test`: it fires on `bun add zod`, `cargo add serde_json`, `npm install left-pad`, `pip install requests`, and not on `bun install`, `bun install --frozen-lockfile`, `npm ci`, `cargo build`, `git add .`.

## Reason
The rule asks at the moment it matters and costs nothing before; a folder omp loads from that the inventory does not watch is a gap in 0728.

## Consequences
- The snapshot has one more file; `jocasta uninstall` removes it as it removes the others.
- A pattern rule reacts; it does not prevent: a command written another way (a script that installs) passes it, and the guard and the fence stay the boundary.
