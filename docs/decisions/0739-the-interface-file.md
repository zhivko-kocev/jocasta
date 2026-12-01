# 0739 The interface file

- Status: v1 (decided 2026-12-01)
- Kind: process, seam, file format
- Phase/slice: 0.3 program
- Date: 2026-12-01
- Amends: 0027 (a seam change updates `docs/abi.md`, plan appendix I and `tests/seams.rs` together)

## Question
0722 makes Jocasta a kernel for agents, and a kernel keeps a written interface (0738's duty 7). ultron reads `status --json`, `notifications.jsonl` and the palette file; a status bar, his scripts and a second harness would read more. Where is the interface written, how does a format change, and how does ultron learn that a format broke before he meets it?

## Facts
- The seams are listed in plan appendix I (0027) and asserted by `tests/seams.rs`, whose table `test/docs/seams.test.ts` holds against appendix I, `src/shared/route.rs`, `bench/main.rs` and the `JOCASTA_*` variables of `src/` (0736). Appendix I is a history of changes, one paragraph per slice, not a reference a reader outside the repo can use.
- No format a reader outside Jocasta parses carries a version: `status --json` (`Status::status_json`, `src/frontier/server/status.rs`), `board json` (`board::board_json`, `src/frontier/server/board.rs`), the lines of `<data>/notifications.jsonl` (`Events::after_notify`, `src/frontier/server/events.rs`; the board's phase lines, `board.rs`) and `<data>/journal.jsonl` (`Journal::append`, `src/frontier/server/journal.rs`). Only `inventory.json` and `opened.json` have `version: 1`.
- A notification line says its `reason` (`blocked`, `done`, `failed`, `event`, `phase`) but not what it asks of him: an Allow box (`popups::allow_question`, raised by `NativeServer::notify`, `src/frontier/server/native.rs`), a plan waiting for approval (`thread_lifecycle.rs`) and a thread's question are all `blocked`. ultron's attention queue (plan step 43) needs that class.
- The bridge's tools per role come from `tools_for(role, layer)` (`src/frontier/server/tool_specs.rs`); no document lists them.
- Jocasta's CI (`.github/workflows/ci.yml`) never runs ultron's code; ultron has no test of Jocasta's formats yet.

## Options
| Option | Pros | Cons |
|---|---|---|
| `docs/abi.md` as the reference, samples from the real serializers checked by a test, ultron's seam test run in Jocasta's CI | A reader has one file; a changed format fails a test on both sides | One more file to keep with each seam change |
| Appendix I stays the only list | Nothing new | A reader outside the repo reads a history; nothing catches a broken reader |
| A JSON Schema per format | Machine-checked shapes | A dependency and a second language for one reader |

## Recommendation
The first option.

## Choice
The approved plan of 2026-12-01, step 5: `docs/abi.md` is Jocasta's written interface, in seven sections: (1) the rule: every format has a version, a version only gains, a removal or a changed meaning needs a record and a new major version; (2) commands and exit codes; (3) environment variables; (4) files and formats; (5) the bridge: messages, capabilities and the tool table per role; (6) window app ids; (7) the driver contract: what a harness must provide (a launch argv and the bridge events of plan 5.5).

The versions:
- `status --json` and `board json` gain the top-level `"schema": 1`, first.
- Each `notifications.jsonl` line gains `"v": 1` and `"class"`: a `blocked` line for an Allow box or a plan approval is `approve`, any other `blocked` line is `question`, `done` and `failed` are `done`, `event` and `phase` are `info`.
- `journal.jsonl` is "journal 1" in `docs/abi.md`; no field per line. The palette file is "palette 1" the same way, a `show` spec "spec 1".

`tests/abi-samples/` holds `notifications.jsonl`, `status.json`, `board.json`, `palette.json`, `platform.json`, `brief-spec.json` and `journal.jsonl`, written by `tests/abi_samples.rs` from the product's serializers (`NotificationLine`, `StatusDocument`, `Board` under `Versioned`, `journal_line`); the input formats (palette, spec) are checked against their readers. A sample that differs fails the test; `JOCASTA_ABI_ACCEPT=1` rewrites it. `platform.json` is the format of the plan's step 18, which Jocasta reads from that step's record on. A second test holds section 5's tool table to `tools_for`. `test/docs/seams.test.ts` also requires every `tests/seams.rs` id in `docs/abi.md`. CI job `ultron-seam` clones ultron's `main` and runs `JOCASTA_ABI_SAMPLES=$PWD/tests/abi-samples bash tests/jocasta-abi.sh`; while that file does not exist it prints `ultron has no seam test yet` and passes.

**Amends 0027:** a slice that changes a seam updates `docs/abi.md`, plan appendix I and `tests/seams.rs` in the same change.

## Reason
His words of 2026-12-01: "expand this so the measurements prove the point of the orchestration aka os for harnesses"; a kernel's written interface is the duty this file proves (0738, duty 7); the class on each notification line is what ultron's attention queue reads (plan steps 28 and 43).

## Consequences
- Readers of `status --json`, `board json` and `notifications.jsonl` see new keys; nothing was removed or renamed.
- Every later seam step adds its entry to `docs/abi.md`; the seams test fails until it does.
- ultron's step 49 writes `tests/jocasta-abi.sh` against these samples; from then on a renamed field fails Jocasta's CI.
