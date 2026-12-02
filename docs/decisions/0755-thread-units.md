# 0755 Thread units: a thread start kept as a file

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, file format
- Phase/slice: 0.3 program, part eight (K17)
- Date: 2026-12-01
- Amends: 0544 (`jocasta thread new` gains `--from` and `--set`, and `jocasta thread units` is new) and 0687 (`thread_start` gains `from` and `set`)

## Question
A thread he starts again and again (bump the dependencies, triage the week's issues, write the release notes) is typed again each time: its brief, its `done_when`, heavy or not, its budget. 0722 lists "recurring jobs as repo files" as later; schedules (0673) start a brief at a time but can't be started by hand with other values. Where does a reusable start live, what can vary in it, and how is it started?

## Facts
- `src/shared/schedules.rs` (0673): a project's `<data>/projects/<pid>/schedules.yml`, read with `shared/yaml.rs`, holds `brief`, `done_when` and `heavy` per schedule.
- `src/frontier/server/tools.rs` (`start_tool`): `thread_start` and the `cli` command `thread new` read `project`, `title`, `brief`, `done_when`, `heavy`, `budget`, `after` and `priority` (0744) and start through `ThreadStarts::start_with`; the boss's schema (`tool_specs.rs`) requires `project`, `title` and `brief`.
- `src/shared/thread_cli.rs` (0544): `jocasta thread new <project> "<brief>" [--title] [--done-when]… [--heavy] [--whenever]`.
- Step 16 of the plan adds `paths` and `mine` to `thread_start` (0746).

## Options
| Option | Pros | Cons |
|---|---|---|
| A unit file per start in the project's data folder, `{{name}}` places filled by `set`, started by `--from` | One file is one start; the values that vary are named; the same door and checks as any start | One more file format |
| Units in the repo (`.jocasta/units/`) | Shared with the team | A thread could write the start of the next; repo files are the agent's to edit |
| Reuse `schedules.yml` with a schedule that has no days | No new file | Mixes timed and by-hand starts; no places |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 26:
- `<data>/projects/<pid>/units/<name>.yml`, a mapping, **unit 1** (no field): `title` and `brief` (text, required), `done_when` (list of commands), `heavy` (true or false), `budget` (dollars, 1 or more), `paths` (list of globs), `mine` (list of names), `after` (list of threads), `priority` (`now` or `whenever`). Any other key is refused, naming it. A unit's name is lower-case letters, digits and `-`.
- A place is `{{name}}` (letters, digits, `_` and `-`) in any text of the unit; `set` gives each place its value. A place left unset refuses the start: `<door>: unit <unit> has a place {{<name>}} that isn't set; give it with set (--set <name>=<value>).`; a `set` name the unit has no place for is refused the same way.
- `thread_start` and the `cli` command `thread new` gain `from` (a unit's name) and `set` (`{name: value}`); with `from`, `title` and `brief` come from the unit, and an argument given beside it wins over the unit's. The boss's schema then requires only `project`.
- `jocasta thread new <project> --from <unit> [--set name=value]… [--title …] …` and `jocasta thread units <project>` (each unit as `<name>: <title> (places: …)`), neither asking his Allow beyond what any start asks (0544).
- `paths` and `mine` are passed through to the start as its arguments (0746).

## Reason
His words of 2026-12-01 on scope: "do everything even the later one".

## Consequences
- Seam rows in `tests/seams.rs` for `flag:--from`, `flag:--set` and `file:<data>/projects/<pid>/units/<name>.yml`; `docs/abi.md` names the file, the flags, `thread units` and the tool arguments; a paragraph in plan appendix I; manual and README entries.
- Units are his, written by hand; Jocasta never writes one.
- Keep it if he reuses a unit three times.
