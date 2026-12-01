# 0737 The jump box and the export

- Status: v1 (decided 2026-12-01)
- Kind: product, seam, file format
- Phase/slice: 0.3 program, part three
- Date: 2026-12-01
- Amends: 0404 and 0683 (goto, Alt+G, becomes the jump box); 0678 and 0721 (a stored brief can leave Jocasta as one page)

## Question
The shell has many places to go and many keys, and he remembers few of them. And a brief lives only in Jocasta's window and its store: how does it reach someone who doesn't run Jocasta?

## Facts
- `Alt+G` (and `Ctrl+B g`) opens goto: a typed text, Enter goes to the first agent whose label has it (0404, 0683). It reaches agents only.
- The shell already holds what a bigger list needs: the sidebar's rows (agents with their state text) and the service's `today` (open threads with their state, their projects, the day's briefs). The actions behind `Ctrl+B` (`Alt+T`, `Alt+F`, `Alt+S`, `Alt+R`, `Alt+N`, `Alt+Q`) and the dock's keys are fixed.
- The question box (0553, 0717) is the shell's one box over everything; its look and place are known.
- A brief is `<data>/briefs/<id>.json`, a typed model of twelve section kinds (0678, 0706, 0710, 0712, 0735), drawn by the windows (0721). Its strings can hold what a thread saw: keys in a diff, a token in a log tail. The proof card (0727) already knows the shapes of keys; the bridge (0681) already knows the stored secrets.
- `jocasta view <id>` opens a window, so it needs a desktop; a page in a file needs none.

## Options
| Option | Pros | Cons |
|---|---|---|
| A. The goto prompt becomes one filtered list over what the shell holds; a command writes a brief as one sealed HTML file | No new key, no new endpoint; the same sealing as everything that leaves | The export keeps no pictures |
| B. A command palette served by the service | One list for every surface | A new endpoint, for data the shell has |
| C. Export the brief's JSON as it is | Trivial | Not readable by anyone without Jocasta; carries every string unsealed |

## Recommendation
A.

## Choice
- **The jump box** (`shell/jump.rs`). `Alt+G` and `Ctrl+B g` open it; no key is added. It is drawn in the question box's place and look (title ` Jump to `, a blue border), a typed line on top, the list below with the picked line lit, and the line `↑↓ pick · Enter goes · Esc closes` at the bottom. The list, in this order, with its group named at the right edge of each line: `agent` (each sidebar row: its label and its state text), `thread` (each thread of `today`'s Underway and Needs you that has a pane and isn't an agent already listed: its title, its project and its state), `project` (each project of those threads, `<n> open thread(s)`, going to its first thread), `brief` (today's briefs), `action` (`Open today (the dock)`, `Finish the front thread`, `Stop the front thread`, `Review the front thread`, `Start a new thread`, `Quit Jocasta`, each with its chord `Ctrl+B Alt+T` …) and `key` (every key and what it does: the window's, the prefix's, the dock's).
- **Matching.** An agent matches as goto did: its label has the typed text, any case. Every other line matches when each typed word, split at anything that is not a letter or digit, starts some word of the line's text or detail, so `alt f` finds Finish and `ac log` finds `acme-api · login`. No typed word shows every line.
- **Keys in the box.** Typing, Backspace, Up and Down (the picked line starts at the top again after each typed character; Down stops at the last line), Enter, Esc. Enter on an agent, thread or project goes to its pane; on a brief opens it (as the dock's Enter does); on an action does what the chord does (the front tab's thread for Finish, Stop and Review); on a key only closes the box. Esc closes. A question from the service takes the keys over the box, as over everything.
- **The status row** names the keys of the box while it is open (`jump: Enter goes · Esc closes`); its resting hint reads `Alt+G jump`. The box adds no motion: no effect starts for it.
- **The export** (`brief/export.rs`). `jocasta brief export <id> [--out <file>]` reads `<data>/briefs/<id>.json` and writes one HTML file with a `<style>` block and no script (a content-security-policy `default-src 'none'; style-src 'unsafe-inline'` says so), by default `<data>/exports/<id>.html`; the folder and any folders of `--out` are made. It prints the absolute path and exits 0. An id that is no brief id or has no stored brief prints `jocasta: no brief <id> is stored.` and exits 1, as `jocasta view` does; a file that can't be written exits 1 with the reason.
- **The page.** Its colours are the palette this run draws with (the palette file, else Tokyo Night). Every section kind is drawn: text, facts, checks, flow and system (boxes by layer, marked by state or by kept, added or removed, then the arrows as lines), map (the groups as columns, the links as lines), diff (a line per diff line, added in green and removed in red), cards (severity, kind, file and line, the note, the quote and the command that proved it), works (each try with its tail), verdict, list and timeline (a turn's files under its row). A link is a link only when it begins `https://` or `http://`.
- **Sealing.** Every string of the page, titles and ids included, passes `change_surface::redact` (the shapes of 0727: AWS, GitHub, Anthropic and OpenAI-style keys, Slack tokens, private-key blocks) and each stored secret of 8 or more characters that the bridge blanks (0681: the calendar URL, the Gmail and Jira secrets, the service token while a service runs, the ntfy server, token and topics), each becoming `[secret]`; then it is escaped. No `Private<T>` field is read: the brief model has none, and the export takes no `HumanView`. A work row's screenshots are not carried, since a picture can't be sealed; the page says how many it left out.

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel has one way to find what is running and what a key does; the jump box is that way for the shell, without a new key or call. A brief that leaves the machine is the other side of V1's rule that nothing leaves unseen: it leaves only sealed, as a file he chose to write, never sent by Jocasta.

## Consequences
- The shell's `goto` field and its `goto_key` are replaced by `jump`; nothing outside `shell/` knew them. The status row's `goto:` prompt goes: the box shows the typed line itself.
- The box lists only what the shell has been told: before the first message of the service it lists agents, actions and keys.
- `stored_secrets` (`server.rs`) is the one list of what is blanked; the bridge and the export call it.
- A page can't hold a hunk's folding or a button: it is the brief as it stood when exported.
- Plan appendix I (0027): the command `jocasta brief export <id> [--out <file>]` and its `--out`, the folder `<data>/exports/` with `<id>.html`, exit 1 for an id with no stored brief; `tests/seams.rs` gains the rows; `docs/manual.md`, `docs/map.md`, `docs/design.md` and `CHANGELOG.md` say it.
- Tests: the jump box's list, order, matching, keys and drawing (`shell/jump_tests.rs`); the export's sections, escaping, sealing, paths and errors (`brief/export_tests.rs`); the command end to end (`tests/entry.rs`) and its seam row.
