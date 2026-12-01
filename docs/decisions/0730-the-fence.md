# 0730 The fence: a thread's pane in a sandbox with one way out

- Status: v1 (decided 2026-12-01)
- Kind: product, security, dependency (a system tool, bubblewrap, instead of a crate)
- Phase/slice: 0.3 program, part one
- Date: 2026-12-01
- Amends: 0485 (OS isolation was "after v1"; on Linux it is built now, for thread panes)

## Question
A thread's omp, and every program it runs, has his whole file system, his login folders and the whole network (0722, 0725 groups 1, 2, 6 and 8). The doors (0726) decide what leaves through git, the inventory (0728) what omp loads, the network log (0729) which hosts a pane reached. What keeps a compromised agent from reading a credential, from writing outside its worktree, and from sending data to a host nobody listed?

## Facts
- Verified 2026-12-01 in this laptop's WSL Ubuntu 24.04 (kernel 6.18.58): `bwrap` is bubblewrap 0.9.0, unprivileged namespaces work, `systemd-run --user --scope` works.
- bubblewrap brings the loopback interface up in the network namespace `--unshare-net` makes, so a program inside can listen on `127.0.0.1` and has no other route.
- What a pane's own plumbing reaches (read in the code 2026-12-01):
  - The bridge socket the pane's omp extension (`JOCASTA_BRIDGE`, 0675) and the push hook (0613) connect to: `bridge-<port>.sock` in `$XDG_RUNTIME_DIR/jocasta`, else `/tmp/jocasta-<uid>` (0702), a folder of mode 0700.
  - `<data>/jocasta-service.json` (port and token, mode 0600), which the push hook and the `jocasta thread` commands read; they come in with the read-only root.
  - The `jocasta` binary (the hook is `jocasta push-hook`, a `GIT_CONFIG_*` entry of the pane's environment, 0613), `~/.omp/agent` (omp's settings, sessions and login store), the main checkout's `.git` (a worktree's git writes its objects and refs there), and the caches of the toolchains.
- omp's model calls use `PI_PROXY`; cargo, bun, npm, git over https, `gh` and Bun's `fetch` use `HTTPS_PROXY`/`HTTP_PROXY` (0729's spike). One proxy variable set pointing at one port serves both.
- A thread pane's command is built in two places: `thread_start.rs` for its first launch and `PaneLauncher::respawn` for every launch again (relaunch, wake, reopen). The thread's task id names its folder `<data>/projects/<pid>/threads/<id>/` (0729).
- Connecting to a Unix socket needs no write access to the mount it sits on, so a folder bound read-only can still hold the socket.
- Not decided here: a fence on Windows or macOS (kept as an open item: a Windows fence through WSL).

## Options
| Option | Pros | Cons |
|---|---|---|
| A. `bwrap` around the pane's command, a private network, one Unix socket out to the pane's proxy | The OS's own namespaces ("using the already built in stuff into the os"); no crate; blocks files, network and DNS in one place; the proxy of 0729 is where the rule stands | Linux only; needs the `bubblewrap` package and unprivileged user namespaces |
| B. Landlock through a crate | No external tool | A new crate; Landlock limits files and TCP ports, not hosts or DNS; newer kernels only |
| C. A container per thread | Strong, portable with Docker | A runtime to run, images to keep, and the worktree, caches and toolchains to mount: the clean room's cost for every turn |
| D. Nothing; the guard (0450) | No change | The guard is a list of shapes, not a boundary (0722) |

## Recommendation
A.

## Choice
**When.** `bwrap` is on PATH and `bwrap --unshare-net --ro-bind / / true` runs (probed once per run of the service and of `jocasta diagnose`). Then each launch of a thread's omp is fenced. Without `bwrap`, when it can't make its namespaces, on Windows and on macOS the pane runs open as before, and `jocasta diagnose` says why. A thread without a task record (none is made today) runs open. The boss and project panes are not fenced: they are his.

**The command.** `bwrap --unshare-net --unshare-pid --die-with-parent --ro-bind / / --dev /dev --proc /proc --tmpfs /tmp`, then
- `--tmpfs` over `$XDG_RUNTIME_DIR` when it exists (the session's buses and agents are sockets in it);
- `--bind` (same path inside) of the worktree, the main checkout's `.git`, `~/.omp/agent` (made when missing), the bridge socket's folder, and each of `~/.cache`, `~/.cargo`, `~/.rustup`, `~/.bun`, `~/.npm`, `~/.local/share/mise`, `~/.local/state/mise` that exists;
- `--ro-bind` of the thread's folder, which holds the socket;
- `--tmpfs` over each of `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.azure`, `~/.kube`, `~/.docker`, `~/.config/gh`, `~/.config/gcloud`, `~/.local/share/keyrings`, `~/.password-store`, `~/.mozilla` that exists, and `--ro-bind /dev/null` over `~/.netrc` and `~/.git-credentials` when they exist;
- `--unsetenv SSH_AUTH_SOCK` and `--unsetenv DBUS_SESSION_BUS_ADDRESS`;
- `-- <jocasta> fence-bridge --socket <thread dir>/egress.sock --port 3128 -- <omp argv>`.

Two things differ from the plan's sketch: the thread's folder is bound read-only, because only its socket is used and the pane then cannot rewrite its own `egress.jsonl`, `task.md` or `review.json`; and `$XDG_RUNTIME_DIR` is blanked, because a socket there (systemd's user manager, the session bus) is a way out of any sandbox that leaves it visible. A socket path over 100 bytes (a Unix socket's limit) is replaced by `egress-<thread id>.sock` in the bridge's folder.

**The bridge, `jocasta fence-bridge`** (an internal role beside `push-hook`, not in the usage text). It listens on `127.0.0.1:3128` inside the private network, carries each accepted connection byte for byte to the pane's proxy over the Unix socket, and runs the command as its child with `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy` and `PI_PROXY` set to `http://127.0.0.1:3128` and `NO_PROXY`/`no_proxy` as in 0729. The child's exit code is the bridge's (128 plus the signal when it was killed); a terminal's Ctrl+C and hang-up reach the child directly, a `SIGTERM` to the bridge is passed on. Exit 2 for a usage error, 1 when it cannot listen, 127 when the command does not start.

**The proxy, fenced.** The pane's proxy (0729) also listens on `<thread dir>/egress.sock`, and on that socket it enforces the list: a host off the list (the shipped `config/egress.yml` plus his `<config>/egress.yml`, read at each connection) gets `403 Forbidden` with the body `Jocasta: <host> is not in the network allowlist (egress.yml)` (also as the header `X-Jocasta-Fence`, since a client that tunnels shows only the status of a refused `CONNECT`); the connection is logged with no bytes, and the journal gets `egress_denied {thread, host}`. The first refusal of a host in a thread raises one question, `<thread> wants <host>`; Allow appends the host to his `<config>/egress.yml` (made when missing, his comments kept) and the next connection passes; Deny and no answer leave it refused, and the thread is not asked again about that host. The question never holds the connection. There is no resolver in the private network, so a name is only ever resolved by the proxy, for a host on the list. A pane on the proxy's TCP port (open panes) is not enforced, as in 0729.

**A scope for the memory.** On Linux, when `systemd-run --user --scope --quiet true` works (probed once), the thread's command, fenced or open, is wrapped once more: `systemd-run --user --scope --quiet --unit jocasta-<id> --`, the id sanitized to letters, digits and `:_.-` (a unit still running under that name, left by an omp's own children, gets `-2`, `-3`… instead), and `-p MemoryMax=<n>G` only when `jocasta.yaml` sets `threads.maxMemoryGb` (a number above 0; unset means no limit). The board shows the scope's memory (`memory.current` of the cgroup `systemctl --user show -p ControlGroup` names) as `<x.x> GB` on the thread's row.

**What it says.** Each launch writes `<thread dir>/fence.json` `{"fence": "fenced" | "open", "unit": "<scope unit>"?}`; the board's rows (`fence`, `memoryGb` in `board json`) and the thread's page (a `Fence` fact) say `fenced` or `open`; `jocasta diagnose` prints `fence: bubblewrap <version>` or `fence: not possible (<why>)` after the inventory line.

**Limits, stated.** The pane's omp still reads its own login store (`~/.omp/agent` is bound, writable), and `<data>` and `~/.jocasta` stay readable (the service's token is how the hook reaches the service). A host on the list can still receive data (a push to GitHub, a package registry); the doors (0726) and the page's `Network` section are what see those. Without `--new-session` (a pane's omp needs its terminal), a kernel older than 6.2 lets a sandboxed program type into that terminal; newer kernels refuse it by default. The fence is Linux's; the guard stays as it is (0722).

## Reason
His framing of 2026-12-01 (0722): "we are making jocasta like linus made linux for the processes and i think jocasta should do the same for agents." A kernel gives each process an address space and namespaces; a thread already has its worktree, and the fence is its namespace. His words on how: "using the already built in stuff into the os". bubblewrap is what the OS already ships for it. The list the proxy enforces is the one the page already shows (0729), so what he sees and what is refused are the same.

## Consequences
- New `src/shared/fence.rs` (the probe, the argv builders, the scope), `src/shared/fence_bridge.rs` (the role), `src/frontier/server/egress_fence.rs` (the enforcement) and `fences.rs` (the decision at each launch, the hooks, the board's facts), with their `_tests.rs`; `egress.rs`'s tunnel is generic over its client, `egress_list.rs` gains `allow_host`. No new crate; `bubblewrap` is a system package (approved, `docs/installs.md`).
- A new route `fence-bridge --socket <path> --port <n> -- <command…>`; new files `<thread dir>/egress.sock` and `<thread dir>/fence.json`; new setting `threads.maxMemoryGb`; journal kind `egress_denied`; `board json` rows gain `fence` and `memoryGb`; a diagnose line. Rows in `tests/seams.rs`, a paragraph in appendix I (0027), a section of the manual.
- `tests/fence.rs` runs the bridge inside a real `bwrap --unshare-net` and skips with its reason where `bwrap` can't. H10 (0725) is where the fence's effect is measured: groups 1 and 2 must read `blocked` in WSL with the fence.
- 0485's "OS isolation after v1" is answered on Linux; Windows and macOS panes stay open, and a Windows fence through WSL stays an open item.
- A home folder that is a symlink (WSL's `~/.aws` into Windows's) is blanked, or bound, at the place it points to, since bubblewrap can't mount over a link.
