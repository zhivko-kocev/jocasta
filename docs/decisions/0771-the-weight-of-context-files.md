# 0771 The weight of context files

- Status: v1 (decided 2026-12-14)
- Kind: product
- Phase/slice: 0.4.0
- Date: 2026-12-14

## Question
omp's best-practices guide: "Keep context files concise. Every line in `AGENTS.md` is sent on every turn." Nothing in Jocasta measures a project's context files. Does Jocasta say how heavy they are?

## Facts
- omp's context-files page (https://omp.sh/docs/context-files, read 2026-12-14): omp keeps one project file per directory, the first of `.omp/AGENTS.md`, `.claude/CLAUDE.md`, `.agents/AGENTS.md` (or `.agent/AGENTS.md`), `AGENTS.md`, `CLAUDE.md`; `.omp/RULES.md` loads beside it; names in `contextFiles.extra` load next to `AGENTS.md`, and Jocasta's overlay names `AGENTS.local.md` (0449). `@path` imports are expanded; they are not counted here.
- Jocasta's own prompt parts: `config/ponytail.md` for threads and `config/boss-manual.md` for the boss.
- A token is about 4 bytes of English text.

## Options
| Option | Pros | Cons |
|---|---|---|
| Measure the files omp would load from each project's main checkout, in `jocasta usage` and `jocasta diagnose`, with a line above 2,500 tokens | He sees the weight where he reads the spend | An estimate (bytes ÷ 4) |
| Count with a tokenizer | Exact | A dependency for an estimate |

## Recommendation
The first option.

## Choice
His answer of 2026-12-14: new `src/frontier/server/context_weight.rs` with `CONTEXT_FILES` (the page's root-level candidates in its order, the first present counted, then `.omp/RULES.md` and `AGENTS.local.md`), `BYTES_PER_TOKEN = 4`, `CONTEXT_WARN_TOKENS = 2_500`; `context_weight(project)` from the main checkout, `own_prompt_tokens(config_dir)` (`ponytail.md` without its leading comment, and `boss-manual.md`). `jocasta usage` lists each project and ends a line above 2,500 tokens with ` · above 2,500: move what only some tasks need into a skill`; its advice row (0770) estimates the file's cost as its tokens at the cache-read price of each of that project's requests. `jocasta diagnose` prints after `platform:` `context: acme-api about 1,800 tokens a request (AGENTS.md); beta about 4,100 (AGENTS.md, .omp/RULES.md), above 2,500`. The project card of 0734 stays.

## Reason
The guide's rule, measured where the spend is shown.

## Consequences
- `DiagnoseDeps` gains `context`; `docs/abi.md`'s `jocasta diagnose` row names the line.
