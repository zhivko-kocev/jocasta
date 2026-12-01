# 0733 Review rules: a project's own, read from trunk

- Status: v1 (decided 2026-12-01)
- Kind: product, file format
- Phase/slice: 0.3 program, part two
- Date: 2026-12-01
- Amends: 0394, 0678 (the review turn's prompt gains a section), 0680 (a pull-request review's brief gains the same section)

## Question
Each project has rules a reviewer should hold a change to (a seam needs a record, private text has one door, a test beside its module), and they differ by the files a change touches. Where does a project write them, and who may change them?

## Facts
- The reviewer reads the project's `AGENTS.md` and `AGENTS.local.md`, its lessons and the shipped design rubric (0449, 0611); all of them apply to every change alike.
- Claude Code's reviewer reads a `REVIEW.md` at a repository's root; a project that already keeps one has written rules for exactly this reader.
- A thread's worktree is the thread's to write. A review rule read from it would let a thread, or a compromised agent, write the rules it is reviewed by (0725, group 4).
- A pull request's head is its author's; its base branch is the project's.

## Options
| Option | Pros | Cons |
|---|---|---|
| `REVIEW.md` at the root of trunk, read with `git show`, applied by the files a change touches | The reviewer's prompt carries only the rules that matter for this diff; the name is one a reviewer already knows; nothing a thread writes reaches it | A rule changes only by a change that lands on trunk |
| The same file read from the worktree | A thread may add a rule for its own work | A thread writes the rules it is judged by; no |
| Put every rule in `AGENTS.md` | Nothing new | Every rule in every review, whatever the diff; `AGENTS.md` is kept short (0722) |

## Recommendation
`REVIEW.md` from trunk.

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel applies the rules of the one who owns the machine, not those of the process it judges: the rules come from trunk, and a thread's edit of `REVIEW.md` changes nothing until it has landed and been reviewed like any other change.

## Choice
- **The file.** A project may keep `REVIEW.md` at its root. A rule is a `##` heading, an optional first line `When:` followed by glob patterns each in backticks (``When: `src/**/*.rs` `Cargo.toml` ``), and up to five lines of text; the lines after the fifth are cut, and one line is cut at 300 characters. Text before the first `##` heading, a heading with no words and a rule with no text are not rules; a `##` inside a code fence is text. A `When:` line that holds no pattern or one that is not a glob drops its rule (a rule that cannot say when it applies must not apply to everything); a `When:` after the first line of text is text. A file over 64 KiB is not read.
- **The patterns** match like the proof card's (0727): a name with no folder matches at any depth, a pattern with a folder is rooted at the repository's top, `*` stays inside a folder and `**` crosses them.
- **Where it is read.** `review_rules.rs` reads the file with `git show <trunk>:REVIEW.md`, never from a worktree, and the changed files with `git diff --name-only <range>`. For a thread's review the range is `<trunk>...<branch>`. For a pull-request review the file is read at the pull request's base commit (the merge base, which only the base branch's history can have written) and the range is `<base>...<head>`, in the project's main checkout.
- **What the reviewer gets.** The thread review's prompt, after the lead and the facts, and the pull-request review's brief, after its facts, carry `Rules for the files this change touches (from <trunk>):` and then, for each rule whose patterns match a changed file and each rule with no `When:`, `## <heading>` and its lines. No file on trunk, no rule that matches, or a git call that fails adds nothing.
- **This repository** keeps a `REVIEW.md` of five rules: a seam needs a record, private text has one door, tests sit beside their module, no secrets or real names, say less in the code.

## Consequences
- No setting, flag, command or environment variable. `REVIEW.md` is on the proof card's instruction list (0727): a change to it shows under `Instructions for agents`.
- A project with no `REVIEW.md` is reviewed as before.
- A rule is guidance for the reviewer, a model: it is not a check and no door depends on it (0722).
- Plan appendix I: the file format and where it is read (0027).
- Tests: `review_rules_tests.rs` (headings, `When:` globs, the five-line cut, malformed lines, matching, the section's text, reading from trunk and not from a worktree edit), `review_prompt_tests.rs` (the section's place and its absence), `pr_review_tests.rs` (the section in the brief).
