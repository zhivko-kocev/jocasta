# 0732 Terminal motion: the windows' tokens in the shell, four effects on tachyonfx

- Status: v1 (decided 2026-12-01)
- Kind: product, dependency
- Phase/slice: 0.3 program, part three
- Date: 2026-12-01
- Amends: 0713 (the curve and the two durations move out of `view/motion.rs` into one module the windows and the terminal share; the terminal surfaces gain motion), 0698 (the palette file is read again when it changes, no longer once at start), `DESIGN.md` (the terminal surfaces have no motion; no theme change without a restart)

## Question
The iced windows have one curve and two durations (0713); the terminal surfaces, where he spends the day (the sidebar, the dock, the question box, the tabs), have no motion at all: a row changes state, a question appears, a tab comes to the front, and the screen jumps. What moves in the terminal, on what, and how is it kept from growing into decoration?

## Facts
- `src/frontier/view/motion.rs` held `FAST` (180 ms), `BASE` (220 ms) and `ease`, the bisection of `cubic-bezier(0.23, 1, 0.32, 1)`; nothing in the shell could use them without reaching into the view's module. `JOCASTA_REDUCED_MOTION=1` is read there (0713, 0721, 0718) and keeps the windows to opacity only.
- The shell draws only on damage (0683): a pane's output, a title, a service message, an input that changes what is shown; its loop sleeps up to `SLOW_TICK` (1 s) when nothing is dirty. Frames are one write each inside DEC 2026 synchronized output, after 3 ms of quiet (at most 12 ms).
- The sidebar (`shell/sidebar.rs`) and the dock (`today/view.rs`, the rows' `Frame`) draw plain coloured runs into a ratatui `Buffer` on every frame, from nothing: an effect that edits the buffer after the draw needs no state of its own in the surface.
- `tachyonfx` 0.25.2 (MIT, published 2026-09-06, older than the 7-day rule) paints effects into a ratatui `Buffer`: `fx::fade_from_fg`, `fx::fade_from`, `fx::sweep_in`, each with a timer `(milliseconds, Interpolation)`. It depends on `ratatui-core ^0.1.2`, which is the `ratatui-core 0.1.2` already in `Cargo.lock` under ratatui 0.30.2: one copy, no second ratatui. With its default features off it adds `bon` and `bon-macros` (builders), `micromath`, `compact_str` 0.10 (beside the 0.9.1 already there) and `prettyplease`; `cargo deny check` passes with no new licence.
- Interpolation `QuintOut` is `1 - (1 - t)^5`, a strong ease-out of the same family as the windows' curve; the crate has no custom cubic-bezier timer.
- The palette file is read once at start (0698). ultron rewrites it when the desktop's theme changes, so after a theme change Jocasta draws in the old colours until it is restarted.
- Contrast of the built-in Tokyo Night text colours on `bg-0`…`bg-2` (WCAG): `fg` 9.0–10.6, `fg-2` 6.9–8.1, `fg-3` 4.9–5.7, `comment` 2.35–2.76.

## Options
| Option | Pros | Cons |
|---|---|---|
| `tachyonfx` for four effects on the shared tokens | Effects on any buffer area, finished and tested; the timers take the tokens as milliseconds | One crate and its builder macro crate in the build |
| The four effects written by hand | No dependency | Colour interpolation, a sweep's gradient and area handling to own |
| No terminal motion | Nothing to build or tick | The windows move and the terminal, where he lives, jumps |

## Recommendation
`tachyonfx`, four effects and no more; the hand-written effects stay the fallback if the crate costs the footprint budget.

## Choice
- **Tokens** (`src/frontier/motion_tokens.rs`): `FAST` 180 ms, `BASE` 220 ms, `CURVE` `(0.23, 1, 0.32, 1)`, `ease` and `reduced()`. The iced windows (`view/app.rs`, `view/board.rs`, `view/motion.rs`) and the terminal (`shell/fx.rs`) take them from there; `view/motion.rs` keeps what only the windows use (`STEP`, the stagger, the rise, `Motion`).
- **Four effects and no others**, each started by one trigger:
  1. a row, in the dock or the sidebar, whose state changed fades its foreground in from the state's colour over `FAST` (a dock row's state is its thread's state and check mark, a NEEDS YOU row's kind; a sidebar row's is its state glyph);
  2. the question box fades in from the ground over `FAST` when a question appears (a different code is a new question);
  3. a new NEEDS YOU row sweeps in from the left over `BASE`;
  4. a newly chosen tab's label fades in from its ground over `FAST`.
  Easing is `Interpolation::QuintOut`. What a surface first shows starts nothing, a look at no rows (a dock not loaded yet) forgets nothing, and a new row that is not a NEEDS YOU row starts nothing.
- **The tick.** An effect is painted into the buffer after the surfaces are drawn (the question's after the question). While an effect runs the loop wakes every 16 ms (`FRAME`) and redraws; with none running it waits as before (`SLOW_TICK` and damage), so the idle shell costs what it did. One frame advances an effect by at most 100 ms.
- **Reduced motion.** `JOCASTA_REDUCED_MOTION=1` (the one variable, read by the windows and the shell) starts none of the four terminal effects; the windows keep their opacity-only form (0713). It is read when the shell starts.
- **Live theme.** The shell's 1 s tick and the brief and board windows' polls (2 s and 3 s) compare the palette file's modification time with the last look and load it again when it changed; the sidebar, the dock, the question box and the windows draw in the new colours at once (`PaletteFile`, `tui.rs`). A new font family still shows after a restart (iced takes its default font at start).
- **Design rules enforced** (`docs/design.md`): `tests/tree_checks.rs` refuses a `Duration::from_millis(<number>)` in `src/frontier/{view,today,ask,shell}` outside a named `const` and outside tests; a test requires, for every shipped palette, a contrast of at least 4.5 for `fg` and `fg-2` and 3.0 for `fg-3` and `comment` on `bg-0`, `bg-1` and `bg-2`.
- **One palette value changes**: the built-in `comment` goes from `#565f89` to `#697196` (contrast 3.05–3.58 instead of 2.35–2.76; it is the value `mark3` already had). Separators and the shell's dim text move one step lighter.
- **Dependency**: `tachyonfx = "=0.25.2"` with default features off, approved by him on 2026-12-01 (`docs/installs.md`).

## Reason
Zhivko's framing in 0722: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents. and ultron should provide the room/house/interface for jocasta to live and comunicate to." A kernel shows what changed and does not decorate; the room it lives in should say, in the place where he looks, that a state changed or a question arrived, within the 300 ms and on the one curve of decision 15, and say nothing the rest of the time. Four triggers, each a state he cares about, and one switch that turns all of it off.

## Consequences
- `Cargo.toml`: `tachyonfx = { version = "=0.25.2", default-features = false }`; `Cargo.lock` gains `tachyonfx`, `bon`, `bon-macros`, `micromath`, `prettyplease` and a second `compact_str`. `mise run footprint` stays inside its budget (the numbers are in the changelog line).
- New modules `motion_tokens.rs` and `shell/fx.rs`; `today/view.rs`'s `Frame` gains `states` (what the dock's motion watches); `tui.rs` gains `PaletteFile` and `load_palette` replaces the look instead of setting it once.
- An effect started for a row paints at the area the row had in that frame; if the layout moves in the next 220 ms (a resize) the effect finishes where it was.
- Plan appendix I (0027): no command, flag, file or journal kind; the one environment variable `JOCASTA_REDUCED_MOTION` now also turns the terminal effects off. `DESIGN.md` says the terminal surfaces move in four places and follow a changed palette file; `docs/design.md` holds the tokens and the rules.
