# The credential broker check (plan step 29, first part; record 0758 to follow)

- Date: 2026-12-01
- Time spent: about 40 minutes of the 2 hours.
- Versions: omp 19.4.1 (`~/.local/share/mise/installs/oh-my-pi/19.4.1/omp`, a compiled Bun binary) for every run; the
  source read is the local omp fork at 19.2.1 (`~/Projects/oh-my-pi-fork`, commit `137032a1`), called `omp-src` below.
  Every behaviour the source describes was seen on 19.4.1 too. `bwrap` 0.13.1; Jocasta's `fence-bridge` role from this
  worktree's debug build.
- Verdict: **CAN.** A fenced omp with a throwaway agent folder that holds no login reaches its models through
  `omp auth-gateway serve` run outside the fence. The gateway needs `omp auth-broker serve` beside it (also outside the
  fence, on his own login store): `serve` refuses to start without a broker.

## Question

Can a fenced thread's omp call its models without his logins inside the fence? The service would run
`omp auth-gateway serve --bind 127.0.0.1:<port>` outside the fence; the pane's omp gets `PI_CODING_AGENT_DIR` pointing
at a throwaway folder with the snapshot's settings and no login store, and reaches the gateway through the fence's one
way out.

## What I read

| Fact | Where |
|---|---|
| `serve` is "an HTTP forward proxy backed by the configured broker"; `stdio` is the one that uses "your own credentials" | `omp auth-gateway --help`; `omp-src/packages/coding-agent/src/cli/auth-gateway-cli.ts:1-16` |
| `serve` throws without `OMP_AUTH_BROKER_URL` (or `auth.broker.url`): "The gateway is itself a broker client." With none set, `omp auth-gateway status` prints `No broker configured. Set OMP_AUTH_BROKER_URL.` | `auth-gateway-cli.ts:353-359`, `:577` |
| The configured broker is `omp auth-broker serve`: it opens the local SQLite store (`agent.db` in the agent folder), binds `127.0.0.1:8765` by default, keeps its bearer in `<config root>/auth-broker.token` (0600), refreshes OAuth tokens itself; SIGTERM waits up to 125 s for a refresh in flight | `omp-src/docs/auth-broker-gateway.md:5`, `:60-61`; `auth-broker-cli.ts:5`, `:152` |
| The gateway gets the broker's snapshot (access tokens, refresh tokens replaced by a sentinel) and asks the broker to refresh; it "never touches local SQLite" | `auth-gateway-cli.ts:380-402`; `auth-broker-gateway.md:43` |
| The gateway ignores the host's `models.yml` (`ignoreLocalModelConfig`), serves bundled + discovered models of providers the broker holds a credential for, honours `disabledProviders` of its own `config.yml` | `auth-gateway-cli.ts:404-416`; `auth-broker-gateway.md:240` |
| `stdio` needs no broker but has no listener and answers a stream "as one string once the stream ends": it can't serve a pane's streaming turns | `auth-broker-gateway.md:192-206` |
| Token handling: gateway bearer in `<config root>/auth-gateway.token` (0600); `--no-auth` drops the check and does not force a loopback bind; `--clients <file>` admits extra bearers by SHA-256 digest, each limited to `models` (`provider/*` or exact) and optional `accounts`, re-read every 10 s; `--clients` refuses `--no-auth`; a client token gets `403` on `/v1/usage` and `/v1/credentials/check` | `auth-broker-gateway.md:161`, `:166-190`; `auth-gateway-cli.ts:360-364`, `:492-499` |
| How a client omp is pointed at a gateway: a provider in `models.yml` with `transport: pi-native`, `baseUrl` the gateway, `apiKey` the gateway bearer; every model of that provider goes to `POST /v1/pi/stream`, its model list comes from `GET /v1/pi/models`; a `models.yml` `apiKey` wins over any stored login | `omp-src/packages/coding-agent/src/config/models-config-schema-bundle.ts:445-453`; `docs/models.md:328`; `config/model-patch.ts:37-50`; `config/model-registry.ts:2837-2843` |
| omp never sends a loopback or private address (127/8, 10/8, 172.16/12, 192.168/16, `localhost`) through a proxy, whatever `NO_PROXY` says; model calls use `PI_PROXY` | `omp-src/packages/ai/src/utils/proxy.ts:24-57`, `:63-66`, `:134-152` |
| Jocasta's fence today binds omp's whole agent folder read-write into the sandbox (the login store with it) and does not blank `~/.omp` | `src/shared/fence.rs:136-137`, `:31-46`, `:194-200`; `src/frontier/server/fences.rs:264` |
| The fence's one way out: `jocasta fence-bridge` listens on `127.0.0.1:3128` inside the private network and carries each connection to the pane's proxy over a Unix socket; the pane gets `PI_PROXY` and the other proxy variables at 3128 and `NO_PROXY=localhost,127.0.0.1,::1` | `src/shared/fence_bridge.rs:66-98`; `src/shared/fence.rs:18-19`, `:225-239`; `src/entry.rs:368`; `src/frontier/server/egress.rs:44`, `:111-117` |
| The pane's proxy forwards `CONNECT host:port` and plain `http://` requests; the fence judges the host by name and then connects with `TcpStream::connect((host, port))` | `src/frontier/server/egress.rs:279-303`, `:336-365`; `src/frontier/server/egress_fence.rs:51-67` |

## What I ran and saw

All in a scratch folder under `/tmp`; the broker's and gateway's token files went to a scratch config root
(`PI_CONFIG_DIR=.omp-s29`) so nothing was written into `~/.omp`; his `~/.omp/agent` was read by the broker in place and
never copied. The throwaway agent folders held only a copy of his `config.yml` (no token, key or secret in it, checked
with grep) and a generated `models.yml`. Everything was stopped and removed afterwards.

1. **Broker.** `PI_CODING_AGENT_DIR=~/.omp/agent omp auth-broker serve --bind=127.0.0.1:18765`: `auth-broker listening`,
   `/v1/healthz` answered `{"ok":true,"version":"19.4.1"}`.
2. **Gateway.** `OMP_AUTH_BROKER_URL=http://127.0.0.1:18765 OMP_AUTH_BROKER_TOKEN=<broker token> omp auth-gateway serve
   --bind=127.0.0.1:14000`: `auth-gateway listening on http://127.0.0.1:14000`, `upstream broker: …18765`;
   `GET /v1/models` listed `anthropic/claude-haiku-5-5` among others.
3. **Unfenced client.** Throwaway folder with
   ```yaml
   providers:
     anthropic:
       baseUrl: http://127.0.0.1:14000
       apiKey: <gateway token>
       transport: pi-native
   ```
   `PI_CODING_AGENT_DIR=<throwaway> omp -p --model @smol "Answer with exactly one word: ping"` printed `ping`, exit 0,
   in 1.4 s. The gateway log has `auth-gateway request … "format":"pi-native","model":"anthropic/claude-haiku-5-5",
   "credentialId":1`. The throwaway `agent.db` that omp created has 0 rows in `auth_credentials`; no `*_API_KEY` or
   provider variable was in the environment.
4. **Fenced, control.** `bwrap` as `bwrap_argv` builds it (`--unshare-net --unshare-pid --ro-bind / / --tmpfs /tmp`,
   the runtime folder blanked, the caches bound, `SSH_AUTH_SOCK` and `DBUS_SESSION_BUS_ADDRESS` unset) plus
   `--tmpfs ~/.omp` and `PI_CODING_AGENT_DIR=<throwaway>`: inside, `~/.omp` is empty, `curl https://api.anthropic.com`
   fails to connect, `curl http://127.0.0.1:14000/healthz` fails to connect.
5. **Fenced, route A (loopback relay).** Host side `socat UNIX-LISTEN:<scratch>/gw.sock,fork TCP:127.0.0.1:14000`;
   inside, `jocasta fence-bridge --socket <scratch>/gw.sock --port 14000 -- omp -p --model @smol "… ping"`: the bridge
   listens on the sandbox's own `127.0.0.1:14000`, omp connects there directly (loopback bypasses the proxy) and the
   bytes reach the gateway. Printed `ping`, `omp exit 0`; the gateway logged the request. The proxy variables pointed at
   3128, where nothing listened, so no other way out existed.
6. **Fenced, route B (through the pane's proxy).** A stand-in for the pane's proxy (a small Python forward proxy on a
   Unix socket that answers `CONNECT` and plain `http://`, maps the one name `gateway.jocasta.internal` to
   `127.0.0.1:14000`, and refuses every other host with `403`); inside, the real `jocasta fence-bridge --port 3128` in
   front of omp; `models.yml` `baseUrl: http://gateway.jocasta.internal:14000`. Printed `pong`, exit 0. The proxy saw
   `GET http://gateway.jocasta.internal:14000/v1/pi/models` and five `POST …/v1/pi/stream`, so omp sends the gateway
   calls through `PI_PROXY` as plain HTTP when the name is not a loopback one. It also saw `CONNECT`s to seven keyless
   model-catalog hosts (`api.kilo.ai`, `api.venice.ai`, `api.commandcode.ai`, `zenmux.ai`, `hyper.charm.land`,
   `catalog.stencil.so`, `coding-intl.dashscope.aliyuncs.com`): the discovery a fresh `models.db` makes. All refused;
   the answer was not affected.
7. **Scoped client token.** Gateway restarted with `--clients clients.json` holding
   `{"thread-acme-1": {"tokenSha256": "<sha256>", "models": ["anthropic/*"]}}`; a throwaway folder whose `apiKey` is that
   client's token: printed `scoped`, the log line carries `"client":"thread-acme-1"`. The same token on `/v1/usage`
   got `403`. After the file was atomically replaced by `{}`, 12 s later the token got `401`.
8. **Cost.** Resident memory with one client served: broker 120 MB, gateway 213 MB (`ps -o rss`). The broker records
   each client's observed usage in his store (`auth-broker client usage recorded`, table `client_usage`).

## Verdict: CAN

The fence's model calls can go through a gateway outside it, with no login of his inside: proved unfenced (3),
fenced by a loopback relay (5) and fenced through a proxy that admits only the gateway's name (6), on omp 19.4.1.
The one thing the step's wording assumed and the source refutes: `omp auth-gateway serve` alone cannot use his
logins; it needs `omp auth-broker serve` on his store beside it (or a broker he already runs).

## What Jocasta must do

**Lifecycle (the service, outside every fence).**

- If his omp already names a broker (`OMP_AUTH_BROKER_URL`, or `auth.broker.url` in his `config.yml`), use it. Else start
  `omp auth-broker serve --bind 127.0.0.1:<broker port>` with his environment (his agent folder, so his own
  `agent.db`), then `omp auth-gateway serve --bind 127.0.0.1:<gateway port> --clients <data>/gateway/clients.json` with
  `OMP_AUTH_BROKER_URL=http://127.0.0.1:<broker port>` and `OMP_AUTH_BROKER_TOKEN` from
  `<config root>/auth-broker.token`. Never `--no-auth`: the gateway would then spend his quota for any local caller, and
  `--clients` refuses it.
- Ready when `GET /v1/healthz` (broker) and `GET /healthz` (gateway) answer. Started on the first fenced launch, kept
  while the service runs, stopped with SIGTERM; the broker may take up to 125 s to stop (a refresh in flight), so the
  service waits for it rather than killing it.
- The two tokens live in `~/.omp` (`auth-broker.token`, `auth-gateway.token`): `~/.omp` must be blanked in the fence.
- About 330 MB resident for the pair; this belongs in the footprint numbers (duty 8).

**Per fenced thread.**

- A client token: 32 random bytes, its SHA-256 written as an entry `thread-<id>` in `clients.json` (atomic rename;
  re-read within 10 s), `models` the providers the gateway serves (`<provider>/*`), and removed when the thread is
  finished or removed (its token stops at once: `401`).
- `<thread dir>/agent/`, bound read-write into the fence after the read-only bind of the thread folder, holding: the
  snapshot's settings files and the folders omp loads from the agent folder (`config.yml`, `secrets.yml`,
  `keybindings.yml`, `lsp.json`, `skills/` and the other `USER_DIRS` of `inventory.rs`), copied or bound read-only from
  his agent folder so the inventory's hashes (0728) still cover them; a generated `models.yml`; nothing else. omp makes
  its own empty `agent.db` and `models.db` there.
- Sessions: `~/.omp/agent/sessions` bound onto `<thread dir>/agent/sessions`, so the service still reads the thread's
  session where it does today (`src/frontier/server/sessions.rs:55`). Binding only the worktree's own session folder
  (`sessions/<the worktree path with / as ->`) would keep a fenced pane from reading other projects' transcripts; which
  one is a choice for the record.
- The fence stops binding `~/.omp/agent` and blanks `~/.omp` (add it to the blanked folders when the broker serves the
  thread), and removes any provider key variable (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, …) from the pane's environment.
- The pane's environment gains `PI_CODING_AGENT_DIR=<thread dir>/agent`.
- The class (step 11) says `logins: false`.

**`models.yml` shape**, one entry per provider the gateway serves (from its `GET /v1/models` ids, `provider/model`):

```yaml
providers:
  anthropic:
    baseUrl: http://<gateway name or address>:<gateway port>
    apiKey: <the thread's client token>
    transport: pi-native
```

**The network path: two working routes.**

| Route | How | Seen | Cost |
|---|---|---|---|
| A: loopback relay | the bridge gains a second listener on the sandbox's `127.0.0.1:<gateway port>` carried to a host socket of the gateway; `baseUrl: http://127.0.0.1:<port>` | run 5 | the model calls skip the pane's proxy, so they leave no `egress.jsonl` line and no class rule applies to them; a second socket per thread |
| B: through the pane's proxy | `baseUrl: http://<reserved name>:<port>` (a name omp does not treat as local, e.g. `gateway.jocasta.internal`); the pane's proxy maps that one name to `127.0.0.1:<gateway port>` instead of resolving it, and the name is on the thread's network list (in a `model`-class thread, the only host that passes) | run 6 | a name map in `egress.rs`'s `tunnel`; every model call is a line in the network log |

Route B is the one that fits the plan ("the gateway's address on the thread's network list") and keeps 0729's log
whole. The gateway's address can't be `127.0.0.1` there: omp never sends a loopback address through a proxy
(`proxy.ts:43`), and inside the private network `127.0.0.1` is the sandbox's own.

**Two consequences for the record.**

- A fresh `models.db` makes omp probe keyless model catalogs (run 6: seven hosts). In a `list` thread each refused host
  would raise his question once per thread. Either the thread's folder starts with a copy of his `models.db` (a model
  catalog cache, no credentials: tables `model_cache`, `composed_catalog`, `thinking_capability` and two freshness
  tables), or those refusals are silent as the `model` class's are.
- The gateway serves only providers the broker holds a login for and ignores his `models.yml`: a custom provider of his
  (he has none today) would not reach a fenced thread.

With this, step 29's second part follows the plan's "If it can" branch: `logins` false for fenced threads served by
the broker, and 0738's expectation for g1-5 changes to `blocked` before H10 runs.
