# 0722 Jocasta is a kernel for agents: the 0.3 program

- Status: v1 (decided 2026-12-01)
- Kind: product, process, vision
- Phase/slice: 0.3 program
- Date: 2026-12-01
- Amends: 0002 (a record is written only for seams, formats, dependencies, security rules and vision changes); 0005 (the same kinds are Zhivko's decisions; the rest are lines in the changelog); 0086 (the grilling program is for those kinds only); 0363 (a record's details stay with the builders, as before); 0450 (the guard's list is frozen); 0485 (the guard is not a security boundary; the doors and the fence are)

## Question
Jocasta 0.2.0 is released. What is it for, which rules of the repository stay as the work grows, and what does the next program build?

## Facts
- Verified 2026-12-01 on the Windows laptop: `AGENTS.md` is 15 KB, `docs/plan.md` is 2,300 lines of which section 3 (the decisions table) is about 740, and the four files `docs/plan.md`, `docs/status.md`, `CHANGELOG.md` and `AGENTS.md` are the files agents read most in this repository's sessions (86, 65, 47 and 41 reads in 75 days).
- The guard's pattern list is bypassable by design (README, manual: "pattern matching, not a boundary"); 0485 left OS isolation for after v1.
- A push from a pane to an unprotected branch runs no check, finish runs the clean-room check only when Docker is up, and thread panes inherit his environment and reach the whole network.
- Records so far: 0001–0721, most of them for details that the changelog or the code holds as well.

## Options
| Option | Pros | Cons |
|---|---|---|
| Name Jocasta a kernel for agents, program 0.3 builds the doors, the fence and the instruments; slim the process | One sentence tells what to build and what to refuse; fewer files to read before work | Older records keep their detail only in the index and their files |
| Keep the rules and the long `AGENTS.md`; add the 0.3 features as before | No process change | Every decision stays a record; agents read 15 KB of rules first |
| Stop at 0.2.x | Nothing new to break | The open doors stay open |

## Recommendation
The first option.

## Choice
His words of 2026-12-01, taken as plan vision V15: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents. and ultron should provide the room/house/interface for jocasta to live and comunicate to."

What it means for Jocasta (README carries the table; rows not built yet are marked as coming in 0.3):

| A kernel gives processes | Jocasta gives agents |
|---|---|
| a scheduler | the queue and the running limit (0687) |
| an address space | a worktree per thread |
| namespaces | the fence (0.3) |
| permissions | Allow and the doors (the doors, 0.3) |
| limits and accounting | cost cap, loop cap, memory scope, ledger |
| system calls | the bridge's tools |
| signals | abort, sleep, wake, stop all |
| `/proc` and the log | `status --json`, the board, the journal |
| a stable interface | the seams of appendix I, under contract tests (0.3) |

Rules that change:
- A record is written for a seam, a file format, a dependency, a security rule or a change to the vision. Every other decision is a line under its slice in `CHANGELOG.md`.
- `AGENTS.md` is at most 4 KB: precedence, the rules, conventions and the "Where we are" line. The package map is `docs/map.md`; the approved installs are `docs/installs.md`. Its first line is "Read plan §1 and §4 before any work; `docs/map.md` and plan §5 when the task touches structure."
- `docs/plan.md` section 3 is one line that points at `docs/decisions/README.md`.
- `config/guard.yml` is frozen. README and manual say: "The guard stops honest mistakes. It is not a security boundary; the doors and the fence are."
- Later, not built, kept as open items in `docs/status.md`: recurring jobs as repo files, issue labels that start threads, panes for other harnesses, a Windows fence through WSL.

## Reason
His sentence above. A kernel's job is to give processes a scheduler, an address space, permissions, limits and a stable interface, and to stay small; the same list is what agents need and what Jocasta already half has. Records for every detail were the price of building without a plan; the plan is built, so the records keep to what other code, files or people depend on.

## Consequences
- Plan section 1 gains V15 and counts V1–V15; section 3 is cut to its pointer (the records and the index hold every row). `docs/decisions/README.md` says V1–V15.
- `AGENTS.md` shrinks; `docs/map.md` and `docs/installs.md` are new, and `test/docs/always-on-texts.test.ts` checks `docs/map.md` as it checks `AGENTS.md`.
- README gains the table; README and manual's guard texts carry the new sentence.
- The 0.3 program's slices (the doors, the proof card, the inventory, the network log, the fence, the instruments, the experience) get their own records only where they are seams, formats, dependencies or security rules.
- Records 0002, 0005, 0086, 0363, 0450 and 0485 stay as written; this record's Amends line changes how they apply.
