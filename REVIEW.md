# Review rules

Jocasta's reviewer reads this file from trunk (0733) and applies the rules whose `When:` patterns match the files a change touches.

## A seam needs a record
When: `src/**/*.rs` `config/*.yml` `config/*.md`
A new or changed command, flag, exit code, environment variable, file under `<data>` or journal kind must be in plan appendix I, `tests/seams.rs` and `CHANGELOG.md`, with a record (0722) when it is a seam, a file format, a dependency or a security rule.

## Private text has one door
When: `src/frontier/**/*.rs`
Private text is `Private<T>`; `for_his_eyes()` is called only under `src/frontier/today/` and `src/frontier/brief/`. A model, a log, the journal or an error text never gets a private field or a secret value.

## Tests sit beside their module
When: `src/**/*.rs`
New behaviour has a deterministic test in `<module>_tests.rs`. No `sleep` for timing: wait for the event. A test deleted, skipped or weakened to pass is a finding.

## No secrets, no real names
A key, token, private name or personal path in the diff is a P0. The repository is public: placeholders only (`acme`, `client-a`, `example-org`).

## Say less in the code
When: `src/**/*.rs` `bench/**` `evals/**`
Name what the change makes deletable. No new layer, option or abstraction without a smell in this diff (`config/design-rubric.md`); a method that only forwards its arguments goes.
