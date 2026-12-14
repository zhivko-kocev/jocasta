# 0774 serde 1.0.230, ab_glyph 0.2.33 and owned_ttf_parser 0.25.3 before their seventh day

- Status: v1 (decided 2026-12-14)
- Kind: process, dependency
- Phase/slice: 0.4.0
- Date: 2026-12-14
- Amends: 0627 (once)

## Question
On 2026-12-14 `cargo deny` fails on four yanked crates in `Cargo.lock`, so `mise run check` fails and 0.4.0 cannot be committed (0564, 0476). The versions that replace them are under 7 days old. Does 0.4.0 wait for them, or take them now?

## Facts
- crates.io on 2026-12-14: serde, serde_core and serde_derive 1.0.229 (2026-07-18) are yanked; 1.0.230 was published on 2026-12-08 (6 days). owned_ttf_parser 0.25.1 (2025-07-24) is yanked; 0.25.2 and 0.25.3 were published on 2026-12-11 (3 days), with ab_glyph 0.2.33 the same day ("Update min owned_ttf_parser to 0.25.3"). owned_ttf_parser comes in only on Linux, through `iced` → `iced_winit` → `winit` → `sctk-adwaita` → `ab_glyph`.
- On Linux, ab_glyph 0.2.32 does not compile against owned_ttf_parser 0.25.2 or 0.25.3 (`field face of struct PreParsedSubtables is private`); ab_glyph 0.2.33 with owned_ttf_parser 0.25.3 compiles (a scratch crate in WSL Ubuntu, 2026-12-14). The Windows check never builds ab_glyph; `mise run check-wsl` showed the break.
- The commit before 0.4.0 (`4fefdf2`) fails `cargo deny` the same way: the advisory database changed, not the code.
- The three serde_json vulnerabilities of the same day (RUSTSEC-2026-0649, -0650, -0659) are fixed by serde_json 1.0.157, which is 7 days old and is in 0.4.0 already.
- 0627: a crate version must be 7 days old to enter `Cargo.lock`; `.cargo/config.toml` sets `global-min-publish-age = "7 days"`. Cargo takes a younger version only when `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` is set for the command.
- With that set, `cargo update -p serde --precise 1.0.230` moves serde, serde_core and serde_derive, and `cargo update -p ab_glyph --precise 0.2.33` moves ab_glyph and owned_ttf_parser (to 0.25.3); nothing else changes.

## Options
| Option | Pros | Cons |
|---|---|---|
| Wait until 2026-12-18 | The 7-day rule holds | 0.4.0 stays uncommitted four days |
| Take the new versions now, once | 0.4.0 is committed today with a green check | Five versions under 7 days old |
| A temporary yanked-crate exception in `deny.toml` | The 7-day rule holds | A security config changed, and changed back |

## Recommendation
The third option.

## Choice
His answer of 2026-12-14: break the 7-day rule this time only. serde, serde_core and serde_derive 1.0.230, ab_glyph 0.2.33 and owned_ttf_parser 0.25.3 enter `Cargo.lock`, pinned with `--precise`; `.cargo/config.toml` is unchanged.

## Reason
A yanked version is one its authors withdrew; its replacement from the same authors is the smaller risk, and 0.4.0 is committed with a green check. ab_glyph 0.2.33 comes with owned_ttf_parser 0.25.3 because no older ab_glyph builds against it.

## Consequences
- `Cargo.lock` holds the five versions; the override was set for the `cargo update` commands only.
- The 7-day rule holds again from the next change to `Cargo.lock`.
