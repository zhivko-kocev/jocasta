# 0762 pin-project-lite 0.2.19 before its seventh day

- Status: v1 (decided 2026-12-02)
- Kind: process
- Phase/slice: 0.3.1
- Date: 2026-12-02
- Amends: 0627 (one exception to the 7-day rule, for one crate version)

## Question
On 2026-12-02 the maintainer of `pin-project-lite` yanked every earlier release and published 0.2.19, a soundness fix. cargo-deny refuses the locked 0.2.17 as yanked, so CI is red and 0.3.1's release build cannot publish. 0627 lets a crate in only after 7 days: 0.2.19 would be allowed on 2026-12-09. Take it now, accept 0.2.17 until then, or wait?

## Facts
- The crate's changelog for 0.2.19: its macro accepted syntaxes that pin-project rejects; one allowed code that breaks the drop guarantee, the others let checks be bypassed. 0.2.18 (2026-11-19) is yanked for a bug fixed in 0.2.19; "Releases may yanked if there is a security bug, a soundness bug, or a regression."
- The release is the real maintainer's (taiki-e, the crate's repository), published 5 hours before this record.
- Jocasta reaches the crate only through tokio and axum; no Jocasta source invokes its macro.
- With 0.2.19 locked, `cargo deny check` reads advisories, bans, licenses and sources ok.

## Options
| Option | Pros | Cons |
|---|---|---|
| Take 0.2.19 now, a one-time exception | CI green today; 0.3.1 releases; the fix is in | A release younger than 7 days enters the lock |
| Accept 0.2.17 in cargo-deny until 2026-12-09, then move | 0627 holds | A yanked, unsound version stays locked a week; CI's policy carries a dated exception |
| Change nothing | No rule bends | CI red and no 0.3.1 binaries for a week |

## Recommendation
Accept 0.2.17 until 2026-12-09.

## Choice
His answer of 2026-12-02: take 0.2.19 now (`cargo update -p pin-project-lite --precise 0.2.19` with `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow`), once. 0627's rule stays for every other crate and every later bump.

## Reason
He chose "Take 0.2.19 now, as a one-time exception to the 7-day rule (it's a fix from the real maintainer)". The waiting rule guards against a name someone registered or a hijacked release; here every earlier version is withdrawn by the crate's own maintainer for soundness, so waiting keeps an unsound version, not a safer one.

## Consequences
- `Cargo.lock`: `pin-project-lite` 0.2.19. `.cargo/config.toml` is unchanged; the next `cargo update` follows 0627 again.
- CHANGELOG 0.3.1 says so.
