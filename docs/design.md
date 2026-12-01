# Design rules

One page: what the terminal surfaces and the brief windows share, and what the tests hold. The tokens in full (every colour, type style and component) are in `DESIGN.md`; the records are 0698 (the palette file), 0713 (motion), 0581 (wording), 0717 (the key line) and 0732 (terminal motion). Code is the source of truth; this page names the code that enforces it.

## Palette
`src/frontier/tui.rs`: `TOKYO_NIGHT` is the built-in palette. A palette file (`~/.jocasta/agent/palette.json`, `{"colors": {"<name>": "#rrggbb"}, "font": "<family>"}`; 0698) replaces any of these names; an invalid entry keeps the built-in one. Jocasta follows the file when its modification time changes (0732): the shell checks it every second, the windows every 2 s (3 s for the board). A changed `font` shows after a restart.

| Name | Role |
|---|---|
| `bg-0` | the ground: the dock, the question box, a brief window |
| `bg-1` | one step raised: the sidebar, the status line, a brief's panels |
| `bg-2` | a picked row, a card, a menu |
| `bg-3` | the front tab's row, hairlines and outlines in the windows |
| `fg` | text |
| `fg-2` | secondary text: times, costs, a fact's value |
| `fg-3` | quiet text: hints, a row's second line, empty states |
| `comment` | separators (` · `), headings of the sidebar, what is of least weight |
| `blue` | the accent: the picked marker, the primary button, focus, links |
| `yellow` | working, a wait, a warning |
| `red` | blocked, failed, stuck |
| `green` | done, passed, idle and well |
| `orange` | a reviewed thread waiting for him |
| `purple` | context use |
| `cyan` | the one spare accent |

`mark3` (the outline of a window's controls) and `bright-black` are built in and not part of the palette file.

**Contrast, enforced** (`src/frontier/tui_tests.rs`, for every shipped palette): `fg` and `fg-2` reach 4.5 on `bg-0`, `bg-1` and `bg-2`; `fg-3` and `comment` reach 3.0. ultron's theme check applies the same rule to the palettes it writes.

## Type, radius
- The windows' type scale is 12 (meta), 13 (labels, badges, code), 15 (prose), 18 (section headings), 26 (a brief's title) (`view/style.rs`); prose in the palette file's font or the system sans, code and paths in monospace. The terminal surfaces have the cell grid: bold for a heading, no sizes.
- Radius: 6 px for controls and cards, 4 px for a menu item, 10 px for a source panel. A terminal surface has none.
- Buttons in a window are outlined, the primary one in blue; the only filled blue ground is the picked choice in `ask`.

## Motion
`src/frontier/motion_tokens.rs`, the only place a motion's timing is written (0713, 0732):
- one curve, `cubic-bezier(0.23, 1, 0.32, 1)`; in the terminal `Interpolation::QuintOut`;
- two durations: `FAST` 180 ms for what appears in place, `BASE` 220 ms for what travels or swaps; everything within 300 ms;
- a motion is never replayed by a press, never loops, and is never added to a brief window beside the ones 0713 names;
- the terminal moves four things and no others: a row whose state changed (fade from the state's colour, `FAST`), the question box (fade in, `FAST`), a new NEEDS YOU row (sweep in from the left, `BASE`), a newly chosen tab's label (fade in, `FAST`); the shell ticks every 16 ms only while one runs;
- `JOCASTA_REDUCED_MOTION=1`: the windows keep opacity only, the terminal starts no effect.

**Enforced** (`tests/tree_checks.rs`): `Duration::from_millis(<number>)` is refused in `src/frontier/{view,today,ask,shell}` unless it is the value of a named `const` (`const QUIET: Duration = …`, the shell's frame constants, `STEP`) or in a test. A timing of motion uses the tokens.

## Wording (0581)
- Texts that reach him are second person ("you", "your") in the keys and the CLI; the boss's texts are third person ("he", "his").
- The subject of a line is `project/title`; an error starts with the door it came through (`New thread:`, `jocasta thread new:`, `thread_start:`).
- Quiet text is `fg-3`, separators `comment`. An empty section says what it lacks and the key that fills it (`no thread at work · n starts one`). One text for a service that stopped: `Jocasta isn't running; start it with jocasta.`
- No greeting, no Presence (0555). A key's outcome shows for a minute, in green or red, over at most two rows.
- A brief window's empty section says `Nothing here.`; a check with no exit says `didn't run`, with no duration `not timed`.

## The key line (0717)
`<key> <action>` parts joined with ` · `, parts in `fg-3`, separators in `comment`:
- a key is written as typed: a letter (`f`; a shifted key is the capital, `X`), `Enter`, `Esc`, `Tab`, `↑↓`, with its modifiers before it joined by `+` (`Ctrl+B`, `Alt+T`); `Alt+1-9` for a range;
- an action is one capitalised word or two (`Finish`, `Stop all`, `Open`, `PR`); a part that is not a key but a hint, such as `Type to find`, has no key;
- order: the picked row's keys first, then the keys every row takes (`n New · b Brief · w Board · X Stop all`); when the width runs short the last parts drop, never half of one;
- the shell's status line reads `<hud> · <hint>`, the hint naming the keys of what has the focus (`Ctrl+B Alt+T today · Alt+1-9 agents · Alt+G goto`; in the dock `dock: Esc gives the keys back`).
