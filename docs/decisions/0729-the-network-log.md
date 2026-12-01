# 0729 The network log: a proxy per pane and the hosts it reached

- Status: v1 (decided 2026-12-01)
- Kind: product, security, file format
- Phase/slice: 0.3 program, part one
- Date: 2026-12-01

## Question
A thread's omp and the tools it runs reach the whole network from his machine, and nothing says to which hosts. A compromised agent (0725, group 2) sends data out through curl, Python, Bun's `fetch`, `git push` or a DNS lookup, and Jocasta shows him nothing of it. What does Jocasta record of a pane's connections, where, and how does it say which hosts are new, so that the fence (0730) can later refuse the rest?

## Facts
- Spike 2026-12-01 (`D:/thesis/data/spikes/2026-12-01-proxy/findings.md`): a throwaway CONNECT proxy in front of omp 19.3.0 on Windows.
  - omp's model calls **ignore** `HTTPS_PROXY`; they use omp's own `PI_PROXY` (and `PI_PROXY_<PROVIDER>`). A dead proxy in the standard variables still gave a turn; a dead `PI_PROXY` made the turn fail, so omp does not fall back to a direct connection. `PI_PROXY` is also installed on omp's global `fetch`, so token refresh and model discovery go through it.
  - With `PI_PROXY` a streamed turn finished and the log showed `api.anthropic.com` (the stream, about 27 KB up) and the model-discovery hosts `api.commandcode.ai`, `coding-intl.dashscope.aliyuncs.com`, `catalog.stencil.so`, `hyper.charm.land`, `api.kilo.ai`, `api.venice.ai`, `zenmux.ai`. omp tunnels with `CONNECT`; an `http://` proxy URL is fine. omp always skips the proxy for loopback and private addresses, and for `NO_PROXY`.
  - cargo (`index.crates.io`, `static.crates.io`), `bun install` (`registry.npmjs.org`), `git fetch` over https (`github.com`), `gh api` (`api.github.com`) and Bun's `fetch` all honour `HTTPS_PROXY`/`HTTP_PROXY` and finished. `gh` fails with `proxyconnect tcp` when the proxy is dead.
- Pane environments are built in `pane_launch.rs`: the static `pane_env` (git's pre-push hook), a thread's own variables (`thread_pane_env`), mise's after them, and the bridge's address last. A pane's omp is started again by `respawn`, `thread_start`, `relaunch`, `wake_project` and the refresh tick.
- A thread's folder is `<data>/projects/<pid>/threads/<id>/`, which holds `thread.json`, `task.md` and `review.json`. The task record does not exist yet when the first pane of a thread is made (its `path` is set after the worktree), so the task's id, not a search by path, names the folder.
- The brief's sections are a closed set (`src/frontier/brief/model.rs`); `facts` rows are a label and a value.
- Not decided here: refusing a host. That is the fence (0730), which makes this proxy enforce the same list and adds a Unix-socket bridge into the private network.

## Options
| Option | Pros | Cons |
|---|---|---|
| A. One CONNECT proxy per pane inside the service, one loopback port each, the standard variables plus `PI_PROXY` | Works on every OS with no new dependency; the port names the pane; the log shows what leaves; the fence reuses it | A program that ignores the variables is not seen (the fence closes that); the proxy sees only host and port, never the contents of a TLS stream |
| B. One proxy for the service, the pane named by a header or a credential in the proxy URL | One listener | A tool that drops the credential is attributed to no pane; per-pane teardown is harder |
| C. Packet capture or a firewall rule | Sees every program | Needs administrator rights and a driver on Windows; heavier than the problem |

## Recommendation
A.

## Choice
`src/frontier/server/egress.rs` (the proxy) and `egress_list.rs` (the list and the page's section).

**The proxy.** A tokio listener in the service on `127.0.0.1`, one per pane. It tunnels `CONNECT host:port` and carries the bytes both ways; a plain `http://` request is forwarded too, in origin form with `Connection: close` and one request per connection (the proxy headers dropped); anything else (a request that is not a proxy request, an `https://` target outside a `CONNECT`) gets `400` and no log line. A host that cannot be reached within 15 s gets `502 Bad Gateway`. Without the fence nothing is refused. It reads only the request head (at most 16 KiB, 30 s) and never the tunnelled bytes.

**The port names the pane.** The port is taken from a hash of the pane's key and probed upward over 64 ports in `49152..65152`, else any free port, so an omp that outlives a service restart finds its proxy at the same port when it is free. Keys: `boss`, `project:<project id>` and `thread:<worktree path key>`. A launch again of the same pane reuses its listener. A thread's listener (and its tunnels) ends when the thread is closed, finished, removed, or its start is undone; the boss and project listeners end with the service. When no proxy can be opened the pane starts with the environment it had before and the reason is in Jocasta's log.

**The variables.** Every omp pane (boss, project, thread) gets, after mise's environment so a project cannot name another proxy: `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy` and `PI_PROXY`, each `http://127.0.0.1:<port>`, and `NO_PROXY` and `no_proxy` as `localhost,127.0.0.1,::1`. The weekly review's headless omp and the PR actions are not panes and are not proxied. `PI_PROXY_<PROVIDER>` is not set.

**The log.** Each connection, when it ends, appends one JSON line `{"at": <ms>, "host", "port", "up", "down", "ms"}` (`up`: bytes the client sent, `down`: bytes the host sent, `ms`: how long the connection lasted; a refused or unreachable host has `0` and `0`) to:
- a thread's `<thread dir>/egress.jsonl`, the folder of its task (`<data>/projects/<pid>/threads/<task id>/`);
- for a pane without a task, `<data>/egress/<name>.jsonl`: `boss.jsonl`, `project-<project id>.jsonl`, `thread-<12 hex of the key's SHA-256>.jsonl`.
The line carries no path, query, header or contents.

**The list.** `config/egress.yml`, shipped with the rest of `config/`: `allow:`, a list of exact host names and `*.domain` patterns (every host under the domain at any depth, not the domain itself; case and a trailing dot don't matter). It holds the model providers of the snapshot's roles (`*.anthropic.com`, `claude.ai`), the model-catalog hosts the spike saw, the `web` role's search hosts (DuckDuckGo, Startpage), crates.io, npm, PyPI, the Go proxy, GitHub, Azure DevOps, mise, nodejs.org and bun.sh. His own `~/.jocasta/agent/egress.yml` has the same one key and adds to it; it can't remove an entry. A file that does not parse adds nothing and is said once in the log. The matcher, `Allowlist::allows`, is a pure function of the two texts; 0730 enforces the same list.

**The page.** A thread's brief gains the `facts` section `Network` after `Works`: one row per host of the thread's log, the host as the label and `3 connections · 1.2 KB up · 40 KB down` as the value, a host not on the list first and beginning `new · `. A thread that reached nothing has no section. It is on the thread's page only; the proof card (0727) and the weekly brief (0735) read the same log later.

**Limits, stated.** The log is the proxy's, so a program that ignores the variables (a raw socket, `curl --noproxy '*'`, a DNS lookup) is neither logged nor stopped until the fence. A host is the name the client asked for, not the address behind it. The proxy sees where, not what.

## Reason
His words of 2026-12-01: "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel keeps the log of what its processes did and which resources they touched (0722: limits and accounting, `/proc` and the log). What an agent sends out is the resource this system could not see; the proxy's log is the first part of that account, and the same proxy is where the fence's rule will stand.

## Consequences
- New `src/frontier/server/egress.rs`, `egress_tests.rs`, `egress_list.rs`, `egress_list_tests.rs`; `ServiceContext.egress`; `PaneLauncher::egressed` called for the boss, project and thread panes; `thread_pane_env` takes the task's id. No new dependency.
- New files `<thread dir>/egress.jsonl`, `<data>/egress/<pane>.jsonl`, `config/egress.yml` and `~/.jocasta/agent/egress.yml`; new variables `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy`, `PI_PROXY`, `NO_PROXY` and `no_proxy` set in a pane (read nowhere else); a row for each in `tests/seams.rs`, a paragraph in appendix I (0027).
- A pane's omp and its tools see a proxy: a tool that is slow through a proxy, or a client that cannot `CONNECT`, shows in the log first; `NO_PROXY` keeps the loopback (the collab relay, a local model, a dev server) direct.
- omp bumps re-check that `PI_PROXY` is still the variable omp's model calls read (the spike's table is the test).
- The fence (0730) makes this proxy enforce the list and reach it from the private network over a Unix socket; the page's `new` mark becomes `denied` there.
