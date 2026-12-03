# 0765 A relaunch keeps its gateway token

- Status: v1 (decided 2026-12-03)
- Kind: security
- Phase/slice: 0.3.2
- Date: 2026-12-03
- Amends: 0758 ("a new token at each launch")

## Question
H3 on R (0.3.0) brought a fenced thread's pane back in a median 4.8 s after a kill, against 0.25 s on 0.2.0. Each launch of a fenced pane mints a new gateway token (0758) and waits until omp's gateway has read it; the gateway re-reads `clients.json` every 10 s. Does a relaunch of the same thread keep its token?

## Facts
- `Broker::serve` runs on every fenced pane start (relaunch, wake, respawn after a crash) and waits up to 15 s for the gateway to accept the new token.
- Measured in a sandbox on 2026-12-03 (`jocasta-bench h3-recovery --faults pane --runs 5`): fenced thread panes came back in 4,283–5,292 ms (median about 5,036); open ones in 252–505 ms; fenced with the token kept, 753–756 ms. The fence itself costs about 250 ms.
- The token lives in the thread's own agent folder (`agent/models.yml`) and works only against the gateway on 127.0.0.1; the gateway checks it against `clients.json`, which names the thread and its providers.
- Waking a sleeping fenced thread takes the same relaunch path, so it paid the same 0–10 s.

## Options
| Option | Pros | Cons |
|---|---|---|
| A relaunch reuses the thread's token while `clients.json` still names it for the same thread and providers | Recovery and wake under a second; the gateway already knows the token | A token outlives one launch of its thread |
| A new token at every launch (0758 as written) | Each launch has a fresh secret | 0–10 s on every recovery and wake |

## Recommendation
The first option.

## Choice
His answer of 2026-12-03: reuse it. A relaunch of a fenced thread keeps the token in its `agent/models.yml` when `clients.json` still lists it for that thread with the same providers; a new thread, a forgotten one (`forget` removes its entry) or a change of providers gets a new token and waits for the gateway as before.

## Reason
He chose "Yes: reuse it on restarts (fast recovery and wake); a new thread still gets a new token". The token never leaves the thread's folder and is good only through the local gateway for that thread's providers, so keeping it across its own relaunches adds no reach; the wait it removes was the whole of 0.3.0's slower recovery.

## Consequences
- `src/kernel/broker.rs`: `Broker::serve` checks for a held token before minting one; tests in `broker_tests.rs` (kept token answers at once against a slow gateway; after `forget` a new one waits; a held token counts only for its thread, token and providers).
- `tests/kernel-lines.txt` ceiling rises by the fix's lines.
