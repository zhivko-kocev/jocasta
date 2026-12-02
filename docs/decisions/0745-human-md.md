# 0745 HUMAN.md: what he wants agents to know about him

- Status: v1 (decided 2026-12-01)
- Kind: product, file format
- Phase/slice: 0.3 program, part six (the human at the bench)
- Date: 2026-12-01
- Amends: 0394, 0678 (the review prompt gains a section; a review note can be dropped), 0727 (the instruction list), 0734 (a thread's first prompt gains a block after the start facts)

## Question
Agents learn a project from `AGENTS.md`, its lessons and `REVIEW.md` (0449, 0459, 0733), all about the code. Nothing tells them about the person: his taste, the rules he breaks on purpose, what he does by hand, how he wants to be asked, which decisions are his. Reviewers keep raising his deliberate choices as findings. Where does he write these, who may change them, and what reaches which agent?

## Facts
- A thread's first prompt is its brief, the lessons line, the commit line and the start facts (`src/frontier/server/thread_start.rs` `finished_start`, `thread_setup.rs` `ready_facts`, 0734).
- The review turn's prompt carries the lead, the facts and the project's review rules from trunk (`review_prompt.rs` `ReviewContext`, `review_flow.rs` `begin_review`, 0733).
- `review_rules.rs` reads `REVIEW.md` with `git show <trunk>:REVIEW.md`, never from a worktree, so a thread can't write the rules it is judged by (0733); a file over 64 KiB is not read.
- The reviewer hands each note in through `review_note`, which reads the committed file at the head to check the quote (`review_notes.rs` `checked_card`, 0678, 0707).
- The proof card lists the files that instruct agents (`change_surface.rs` `INSTRUCTS`, 0727); `REVIEW.md` is on it.
- His own files live in `~/.jocasta/agent/` (`paths::config_dir`), outside every repository.

## Options
| Option | Pros | Cons |
|---|---|---|
| `HUMAN.md`: his own in `~/.jocasta/agent/`, a project's at its trunk, five fixed `##` sections, each sent where it matters | One file a person writes in his words; the sections say what goes where; nothing a thread writes reaches a prompt | A project's file changes only by a change that lands |
| Put it in `AGENTS.md` | Nothing new | Mixes the person with the code; every agent gets every line; a thread can edit it in its worktree |
| A setting in `jocasta.yaml` | One place | Prose does not belong in a settings file; no project's own part |

## Recommendation
`HUMAN.md`, his and the project's, from trunk.

## Choice
The approved plan of 2026-12-01, step 15: `HUMAN.md`.
- **The files.** His own `~/.jocasta/agent/HUMAN.md` (under `JOCASTA_CODING_AGENT_DIR` when set) and a project's `HUMAN.md` at the root of trunk, read with `git show <trunk>:HUMAN.md`, never from a worktree (`src/frontier/server/human_file.rs`, on the pattern of `review_rules.rs`). Either may be absent. A file over 64 KiB is not read.
- **The sections**, by exact `##` heading, all optional: `Taste`, `Rules I break on purpose`, `By hand`, `Ask me like this`, `Decisions that are mine`. Text before the first `##` heading, under any other `##` heading, and a `##` inside a code fence is not a section. Blank lines are dropped; each section keeps its first 40 lines and a line its first 300 characters. A heading given twice adds to the same section, up to the 40.
- **A thread's first prompt** carries, after the start facts, `From HUMAN.md (his; follow it):` with the first four sections, his file (`His own:`) then the project's (`This project's (from <trunk>):`), each section as `## <heading>` and its lines. A pull-request review's brief does not carry it: it reviews someone else's work.
- **The review prompt** carries, after the review rules, `Settled by him (never a finding):` with `Taste` and `Rules I break on purpose`, in the same shape.
- **`deliberate:`.** `review_note` drops a finding whose line, or the line above it, in the committed file at the head holds `deliberate:`: it answers the reviewer `review_note: settled by him (deliberate:); not kept.`, keeps nothing and journals `deliberate {file, line}`. Questions and opinions are kept as before.
- **The proof card.** `HUMAN.md` joins the instruction list (0727): a change to it shows under `Instructions for agents`.
- `Decisions that are mine` is read and kept but sent nowhere yet; the contract block of the plan's step 16 uses it.
- His answer of 2026-12-02: a `deliberate:` mark counts only if it was already on trunk before the thread started, so that he wrote it and not the agent. `deliberate(text, line, base)` (`review_notes.rs`) honours the mark on the finding's line or the line above only when the file at the review's base (the merge base of trunk and the head, `review_system::base_of`; a pull request's base) holds a line with the same text, whitespace collapsed, anywhere in it, so a mark moved by unrelated edits still counts. A mark the change added, a mark whose line the change edited, or a review with no known base settles nothing and the finding is kept; `deliberate` is journalled only for an honoured mark.

## Reason
His words of 2026-12-01, on the scope: "do everything even the later one", and on the lightweight parts: "you combine all the good stuff". 0722's framing holds for who may write the file: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents": the project's file comes from trunk, as `REVIEW.md` does, so a thread's edit changes nothing until it has landed and been reviewed.

## Consequences
- New file format (plan appendix I, `tests/seams.rs`, `docs/abi.md`) and journal kind `deliberate`; no setting, flag, command or environment variable.
- His answer of 2026-12-02: a marker the change itself added no longer counts, so an agent cannot silence its reviewer by writing `deliberate:` over its own line; a thread is still never told about the marker. Matching by line text rather than line number keeps his mark when the change moves it; the cost is that a line of his with the same text elsewhere in the file also counts, which only he could have written.
- Keep it if the findings he dismisses as meant go down (plan step 15).
- Tests: `human_file_tests.rs` (exact headings, other headings and fences, the 40-line and 300-character cuts, the 64 KiB limit, his file and the project's in order, the two blocks and their absence, reading from trunk and not from a worktree edit), `review_notes_tests.rs` (the marker on the line and the line above, not two above), `review_prompt_tests.rs` (the section's place), `change_surface_tests.rs` (`HUMAN.md` under instructions).
- Tests of his answer of 2026-12-02 (`review_notes_tests.rs`): a mark on trunk is honoured, a mark the change added is not and the finding is kept, a mark moved by unrelated edits still counts, a different mark at the base does not, and no base settles nothing.
