//! The seams of plan appendix I as black-box assertions on the built `jocasta` and `jocasta-bench` (0736): every
//! command, flag, exit code, environment variable, setting and file format the current product has one row in
//! [`SEAMS`], and each row is asserted here. `test/docs/seams.test.ts` reads the table and fails when a row is not named
//! in appendix I or when `route.rs`, `bench/main.rs` or a `JOCASTA_*` variable of `src/` has no row. A `live` row is
//! asserted by its effect in a sandbox; a `presence` row can't be without a window, a pane, a credential, a real install
//! or real spend, so its note says why and the artefacts (both binaries, the installers, `mise.toml`) must still carry
//! its name.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// `(id, status, note)`: the id is `command:…`, `flag:…`, `exit:N`, `env:…`, `setting:…` or `file:…`; the status `live`
/// or `presence`; the note says why a `presence` row isn't asserted by its effect.
pub const SEAMS: &[(&str, &str, &str)] = &[
	(
		"command:jocasta",
		"presence",
		"bare `jocasta` opens the work surface in a window and starts the service; its name is in `--help`",
	),
	("command:jocasta setup", "live", ""),
	("command:jocasta uninstall", "live", ""),
	("command:jocasta diagnose", "live", ""),
	("command:jocasta status", "live", ""),
	("command:jocasta view", "live", ""),
	("command:jocasta board", "live", ""),
	("command:jocasta brief open", "live", ""),
	("command:jocasta brief export", "live", ""),
	("command:jocasta project", "live", ""),
	("command:jocasta thread", "live", ""),
	("command:jocasta thread pause", "live", ""),
	("command:jocasta thread resume", "live", ""),
	("command:jocasta worktree", "live", ""),
	("command:jocasta push-hook", "live", ""),
	("command:jocasta fence-bridge", "live", ""),
	("command:jocasta today", "live", ""),
	("command:jocasta usage", "live", ""),
	("command:jocasta ps", "live", ""),
	("command:jocasta top", "live", ""),
	("command:jocasta log", "live", ""),
	("command:jocasta why", "live", ""),
	("command:jocasta note", "live", ""),
	("command:jocasta remind", "live", ""),
	("command:jocasta inbox", "live", ""),
	("command:jocasta worklog", "live", ""),
	("command:jocasta review", "live", ""),
	("command:jocasta lesson", "live", ""),
	("command:jocasta try", "live", ""),
	("command:jocasta-bench", "live", ""),
	("command:jocasta-bench h1-guard", "live", ""),
	("command:jocasta-bench tokscale-parity", "live", ""),
	("command:jocasta-bench h2-toast", "live", ""),
	("command:jocasta-bench h3-recovery", "live", ""),
	("command:jocasta-bench h4-isolation", "live", ""),
	("command:jocasta-bench h5-startup", "live", ""),
	("command:jocasta-bench h6-memory", "live", ""),
	("command:jocasta-bench h7-longpath", "live", ""),
	("command:jocasta-bench h8-parallel", "live", ""),
	("command:jocasta-bench h9-footprint", "live", ""),
	("command:jocasta-bench footprint", "live", ""),
	("command:jocasta-bench cold-thread", "live", ""),
	("command:jocasta-bench friction", "live", ""),
	("command:jocasta-bench h10-containment", "live", ""),
	("command:jocasta-bench h11-duties", "live", ""),
	("command:jocasta-bench bets", "live", ""),
	("command:jocasta-bench evals", "live", ""),
	("command:jocasta-bench evals compare", "live", ""),
	("command:jocasta-bench evals bench", "live", ""),
	("command:jocasta-bench evals keep", "live", ""),
	("command:jocasta-bench evals a5", "live", ""),
	("command:jocasta-bench evals settings", "live", ""),
	("flag:--version", "live", ""),
	("flag:--help", "live", ""),
	("flag:--refresh", "live", ""),
	("flag:--yes", "live", ""),
	("flag:--json", "live", ""),
	("flag:--socket", "live", ""),
	("flag:--port", "live", ""),
	("flag:--heavy", "live", ""),
	("flag:--title", "live", ""),
	("flag:--done-when", "live", ""),
	("flag:--path", "live", ""),
	("flag:--mine", "live", ""),
	("flag:--follow", "live", ""),
	("flag:--thread", "live", ""),
	("flag:--kind", "live", ""),
	("flag:--at", "live", ""),
	("flag:--project", "live", ""),
	("flag:--date", "live", ""),
	("flag:--when", "live", ""),
	("flag:--rule", "live", ""),
	("flag:--source", "live", ""),
	("flag:--retire-when", "live", ""),
	("flag:--whenever", "live", ""),
	("flag:--from", "live", ""),
	("flag:--set", "live", ""),
	("flag:--md", "live", ""),
	("flag:--n", "live", ""),
	(
		"setting:sketch.maxCostUsd",
		"presence",
		"read by the running service when a sketch's omp starts; its effect needs a real sketch and spend; the binary carries the name",
	),
	(
		"setting:sketch.keepDays",
		"presence",
		"read by the running service's refresh tick; its effect needs a sketch days old; the binary carries the name",
	),
	(
		"setting:attention.maxPullsPerHour",
		"presence",
		"read by the running service when it raises a notification; its effect needs a window to notify; the binary carries the name",
	),
	(
		"setting:day.closingTime",
		"presence",
		"read by the running service's queue and refresh tick; its effect needs the clock past it; the binary carries the name",
	),
	(
		"setting:threads.quotaHoldAt",
		"presence",
		"read by the running service when a start is admitted; its effect needs real accounts' quota; the binary carries the name",
	),
	(
		"setting:budget.dayUsd",
		"presence",
		"read by the running service when a start is admitted; its effect needs a day's real spend; the binary carries the name",
	),
	(
		"setting:budget.projectUsd",
		"presence",
		"read by the running service when a start is admitted; its effect needs a project's real spend; the binary carries the name",
	),
	(
		"setting:threads.maxWallMinutes",
		"presence",
		"read by the running service at a thread's turn end and on its refresh tick; its effect needs a thread that runs that long; the binary carries the name",
	),
	("flag:--window", "presence", "hidden flag of `board`: running it opens the board window"),
	(
		"flag:--out",
		"presence",
		"a flag of `jocasta brief export` (asserted with that command) and of `jocasta-bench` scripts that parse their own argv; the binaries carry it",
	),
	(
		"flag:--runs",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--dry-run",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--guard",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--corpus",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--reps",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--timeout",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--variant",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--study",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--dir",
		"presence",
		"a flag of a `jocasta-bench` script that parses its own argv; the bench binary carries it",
	),
	(
		"flag:--asleep",
		"presence",
		"a flag of `jocasta-bench h6-memory` (0743), which parses its own argv; its effect needs a sandbox Jocasta whose threads report; the bench binary carries it",
	),
	(
		"flag:--due",
		"presence",
		"a flag of `jocasta-bench bets`, which parses its own argv; the bench binary carries it",
	),
	("flag:--mode", "presence", "omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it"),
	(
		"flag:--config",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	(
		"flag:--continue",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	(
		"flag:--restore",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	("flag:--tools", "presence", "omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it"),
	(
		"flag:--thinking",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	(
		"flag:--max-cost",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	(
		"flag:--append-system-prompt",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	(
		"flag:--profile",
		"presence",
		"omp's flag, in the argv Jocasta builds for a pane or a trial; the binary carries it",
	),
	("exit:0", "live", ""),
	("exit:1", "live", ""),
	("exit:2", "live", ""),
	("exit:3", "live", ""),
	(
		"exit:4",
		"presence",
		"the A7 spend limit stops `jocasta-bench evals bench` after $150 of real spend; the key and the spend are not tested",
	),
	("env:JOCASTA_DATA_DIR", "live", ""),
	("env:JOCASTA_CODING_AGENT_DIR", "live", ""),
	(
		"env:JOCASTA_A7_ANTHROPIC_API_KEY",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_BENCH_FENCE",
		"presence",
		"read once at the service's start; its effect is a thread pane's command line, which needs a pane; the artefact carries the name",
	),
	(
		"env:JOCASTA_BOSS_KEY",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_BRIDGE",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_CALENDAR_ICAL_SECRET",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_DIFF",
		"presence",
		"set by the running service on a project's `mutants` task after a thread's report (0753), which needs a thread; the binary carries the name",
	),
	(
		"env:JOCASTA_EVALS_REAL",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_FOOTPRINT_EXE",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_FOOTPRINT_KEEP",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_FOOTPRINT_SANDBOX",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_GMAIL_APP_PASSWORD",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_HOSTS",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_INSTALL_DIR",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_INSTALL_FROM",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_INSTALL_NO_PATH",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_JIRA_TOKEN",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_LAYER",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_NOTE_BODY",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_NOTE_TITLE",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_PANE_KEY",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_PATH_ENTRY",
		"presence",
		"Windows only: set by `jocasta uninstall` on the PowerShell it runs; the Windows artefact carries the name",
	),
	(
		"env:JOCASTA_PORT_OFFSET",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_REDUCED_MOTION",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_SHOTS_DIR",
		"presence",
		"read by the ignored `*_shots` tests, which `mise run shots` points at target/shots; mise.toml carries it",
	),
	(
		"env:JOCASTA_THREAD",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_UNINSTALL_DIR",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_UNINSTALL_ENTRIES",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_UNINSTALL_PID",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_UNINSTALL_SCRIPT",
		"presence",
		"read where the effect needs a window, a pane, a credential or a real install; the artefact carries the name",
	),
	(
		"env:JOCASTA_HERDR_SMOKE",
		"presence",
		"read by `mise run smoke` (the live smoke test), not by a binary; mise.toml carries it",
	),
	(
		"env:HTTPS_PROXY",
		"presence",
		"set in a pane's environment by the running service (0729), read nowhere; the binary carries the name",
	),
	(
		"env:HTTP_PROXY",
		"presence",
		"set in a pane's environment by the running service (0729), read nowhere; the binary carries the name",
	),
	(
		"env:https_proxy",
		"presence",
		"set in a pane's environment by the running service (0729), read nowhere; the binary carries the name",
	),
	(
		"env:http_proxy",
		"presence",
		"set in a pane's environment by the running service (0729), read nowhere; the binary carries the name",
	),
	(
		"env:PI_PROXY",
		"presence",
		"set in a pane's environment by the running service (0729), read by omp, not by Jocasta; the binary carries the name",
	),
	(
		"env:NO_PROXY",
		"presence",
		"set in a pane's environment by the running service (0729), read nowhere; the binary carries the name",
	),
	(
		"env:no_proxy",
		"presence",
		"set in a pane's environment by the running service (0729), read nowhere; the binary carries the name",
	),
	(
		"file:<data>/inventory.json",
		"presence",
		"written by the running service when he allows a changed file; the binary carries the name",
	),
	(
		"file:<thread dir>/opened.json",
		"presence",
		"written by the running service when he opens a file's code on a thread's page; the binary carries the name",
	),
	(
		"file:<thread dir>/egress.jsonl",
		"presence",
		"written by the running service when a pane's proxy carries a connection; the binary carries the name",
	),
	(
		"file:<data>/egress/<pane>.jsonl",
		"presence",
		"written by the running service when a pane's proxy carries a connection; the binary carries the name",
	),
	(
		"file:config/egress.yml",
		"presence",
		"shipped in the install's config folder and read by the running service; the binary carries the name",
	),
	(
		"file:evals/bets.yml",
		"presence",
		"the bets (0754), read from the checkout by `jocasta-bench bets`; the bench binary carries the name",
	),
	(
		"file:~/.jocasta/agent/egress.yml",
		"presence",
		"his own file, read by the running service; the binary carries the name",
	),
	(
		"file:<thread dir>/egress.sock",
		"presence",
		"made by the running service for a fenced thread pane (0730); the binary carries the name",
	),
	(
		"file:<thread dir>/fence.json",
		"presence",
		"written by the running service at each launch of a thread's omp (0730); the binary carries the name",
	),
	(
		"file:<data>/gateway/clients.json",
		"presence",
		"written by the running service when the credential broker serves a fenced thread (0758); the binary carries the name",
	),
	(
		"file:<thread dir>/agent/models.yml",
		"presence",
		"written by the running service for a fenced thread the credential broker serves (0758); the binary carries the name",
	),
	(
		"env:PI_CODING_AGENT_DIR",
		"presence",
		"omp's agent folder: his or a test's; set by the service only inside a served thread's sandbox (0758); the binary carries the name",
	),
	("file:<data>/jocasta-service.json", "live", ""),
	("file:~/.jocasta/agent/projects.yaml", "live", ""),
	(
		"file:<data>/journal.jsonl",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	("file:<data>/panes.json", "presence", "written by the running service or by setup; the binary carries the name"),
	(
		"file:<data>/reviewed.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/thread-numbers.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/notifications.jsonl",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/spend-days.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/ntfy-sent.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	("file:<data>/service.lock", "presence", "written by the running service or by setup; the binary carries the name"),
	("file:<data>/board.lock", "presence", "written by the running service or by setup; the binary carries the name"),
	("file:<data>/watcher.json", "presence", "written by the running service or by setup; the binary carries the name"),
	(
		"file:<data>/checks/costs.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/checks/hits.log",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/checks/pruned-on",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/checks/<tree 12>/cleanroom-<hash 8>.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/exports/<id>.html",
		"presence",
		"written by `jocasta brief export`; the binary carries the name (the command is asserted by its effect)",
	),
	(
		"file:<data>/exports/<id>.md",
		"presence",
		"written by `jocasta brief export --md` (0760); the binary carries the name (the flag is asserted by its effect)",
	),
	(
		"file:<data>/weekly/<week>.json",
		"presence",
		"written by the running service when he picks a thread on the weekly brief (0760); the binary carries the name",
	),
	(
		"file:<data>/briefs/<id>.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/projects/<pid>/pending.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/projects/<pid>/train.json",
		"presence",
		"written by the running service when a finish joins its project's merge train (0751); the binary carries the name",
	),
	(
		"file:<data>/projects/<pid>/schedules.yml",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<data>/projects/<pid>/units/<name>.yml",
		"presence",
		"written by him and read by the running service when a start names it; the binary carries the name",
	),
	(
		"file:<thread dir>/review.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:<thread dir>/decisions.md",
		"presence",
		"written by the running service when he answers a question of a thread whose decisions are his; the binary carries the name",
	),
	(
		"file:<data>/logs/jocasta-YYYY-MM-DD.log",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:~/.jocasta/agent/jocasta.yaml",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:~/.jocasta/agent/palette.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	("file:~/.jocasta/agent/platform.json", "live", ""),
	(
		"file:~/.jocasta/agent/boss.yml",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:~/.jocasta/agent/HUMAN.md",
		"presence",
		"his own file, read by the running service when a thread starts and when a review starts; the binary carries the name",
	),
	(
		"file:<project>/HUMAN.md",
		"presence",
		"read from the project's trunk with `git show` by the running service when a thread or a review starts; the binary carries the name",
	),
	(
		"file:~/.jocasta/agent/setup/<NNNN>-<slug>.json",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
	(
		"file:~/.jocasta/agent/setup/omp-backup/<UTC %Y%m%dT%H%M%SZ>/",
		"presence",
		"written by the running service or by setup; the binary carries the name",
	),
];

/// A folder of the test's own, removed when it ends, with every root of Jocasta's in it and a PATH holding nothing.
struct Sandbox(PathBuf);

impl Sandbox {
	fn new() -> Self {
		static COUNTER: AtomicU32 = AtomicU32::new(0);
		let base = if cfg!(unix) { PathBuf::from("/tmp") } else { std::env::temp_dir() };
		let dir = base.join(format!("js-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
		std::fs::create_dir_all(dir.join("bin")).expect("making the sandbox");
		Self(dir)
	}

	fn data(&self) -> PathBuf {
		self.0.join("data")
	}

	fn config(&self) -> PathBuf {
		self.0.join("config")
	}

	/// The binary at `exe` with every root in the sandbox and nothing else of the environment.
	fn command(&self, exe: &str, args: &[&str]) -> Command {
		let root = &self.0;
		let mut command = Command::new(exe);
		command
			.args(args)
			.env_clear()
			.env("PATH", root.join("bin"))
			.env("HOME", root)
			.env("USERPROFILE", root)
			.env("LOCALAPPDATA", root.join("local"))
			.env("APPDATA", root.join("roaming"))
			.env("MISE_CONFIG_DIR", root.join("mise"))
			.env("JOCASTA_DATA_DIR", self.data())
			.env("JOCASTA_CODING_AGENT_DIR", self.config())
			.env("PI_CODING_AGENT_DIR", root.join("omp").join("agent"))
			.env("PI_CONFIG_DIR", root.join("omp"))
			.envs(std::env::var_os("SystemRoot").map(|value| ("SystemRoot", value)))
			.stdin(Stdio::null());
		command
	}

	fn run_exe(&self, exe: &str, args: &[&str]) -> Out {
		let output = self.command(exe, args).output().expect("starting the binary");
		Out {
			code: output.status.code(),
			stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
			stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
		}
	}

	fn jocasta(&self, args: &[&str]) -> Out {
		self.run_exe(env!("CARGO_BIN_EXE_jocasta"), args)
	}

	fn bench(&self, args: &[&str]) -> Out {
		self.run_exe(env!("CARGO_BIN_EXE_jocasta-bench"), args)
	}
}

impl Drop for Sandbox {
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.0);
	}
}

struct Out {
	code: Option<i32>,
	stdout: String,
	stderr: String,
}

/// Every run of four or more printable bytes in both binaries, the installers and `mise.toml`: what the artefacts
/// carry by name.
fn carried() -> &'static str {
	static TEXT: OnceLock<String> = OnceLock::new();
	TEXT.get_or_init(|| {
		let root = Path::new(env!("CARGO_MANIFEST_DIR"));
		let mut text = String::new();
		let files = [
			PathBuf::from(env!("CARGO_BIN_EXE_jocasta")),
			PathBuf::from(env!("CARGO_BIN_EXE_jocasta-bench")),
			root.join("scripts").join("install.ps1"),
			root.join("scripts").join("install.sh"),
			root.join("mise.toml"),
		];
		for file in files {
			let bytes = std::fs::read(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
			let mut start = None;
			for (at, byte) in bytes.iter().enumerate() {
				let printable = (0x20..0x7f).contains(byte) || *byte == b'\t';
				match (printable, start) {
					(true, None) => start = Some(at),
					(false, Some(from)) => {
						if at - from >= 4 {
							text.push_str(&String::from_utf8_lossy(&bytes[from..at]));
							text.push('\n');
						}
						start = None;
					}
					_ => {}
				}
			}
		}
		text
	})
}

/// What the artefacts must carry for seam `id`: a flag, variable or setting by its name, a file by its last literal
/// name (`jocasta-` for `jocasta-YYYY-MM-DD.log`); commands, exit codes and the rest are asserted by their effect.
/// A live flag is asserted by its effect: clap keeps its long name without the dashes.
fn carried_name(id: &str, status: &str) -> Option<String> {
	let (kind, rest) = id.split_once(':')?;
	match kind {
		"flag" if status == "live" => None,
		"flag" | "env" | "setting" => Some(rest.to_string()),
		"exit" if rest == "4" => Some("JOCASTA_A7_ANTHROPIC_API_KEY".to_string()),
		"file" => rest.rsplit('/').filter(|part| !part.is_empty()).find_map(file_name),
		_ => None,
	}
}

/// A path component's literal part, cut where a placeholder starts; `None` for a component that is all placeholder.
fn file_name(part: &str) -> Option<String> {
	let end = ["<", "*", "{", "YYYY"].iter().filter_map(|mark| part.find(mark)).min().unwrap_or(part.len());
	(end > 0).then(|| part[..end].to_string())
}

fn rows(kind: &str) -> impl Iterator<Item = &'static str> {
	SEAMS.iter().filter(move |(id, _, _)| id.starts_with(kind)).map(|(id, _, _)| *id)
}

fn contains(out: &Out, text: &str) -> bool {
	out.stdout.contains(text) || out.stderr.contains(text)
}

#[test]
fn the_table_is_well_formed_and_every_name_it_gives_is_carried_by_an_artefact() {
	let mut seen = std::collections::HashSet::new();
	for (id, status, note) in SEAMS {
		assert!(seen.insert(*id), "{id} is listed twice");
		assert!(matches!(*status, "live" | "presence"), "{id}: status {status}");
		assert!(*status == "live" || !note.is_empty(), "{id}: a presence row says why");
		let elsewhere = !cfg!(windows) && note.starts_with("Windows only:");
		if let Some(name) = carried_name(id, status).filter(|_| !elsewhere) {
			assert!(carried().contains(&name), "{id}: no artefact carries `{name}`");
		}
	}
}

#[test]
fn every_command_row_is_a_word_of_its_binary() {
	let sandbox = Sandbox::new();
	for id in rows("command:") {
		let words = &id["command:".len()..];
		match words {
			"jocasta" => {
				let out = sandbox.jocasta(&["--help"]);
				assert!(out.stdout.contains("Open the work surface"), "{id}: {}", out.stdout);
			}
			"jocasta project" | "jocasta thread" | "jocasta worktree" => {
				let word = &words["jocasta ".len()..];
				let out = sandbox.jocasta(&[word]);
				assert_eq!(out.code, Some(2), "{id}");
				assert!(out.stderr.starts_with(&format!("usage: jocasta {word}")), "{id}: {}", out.stderr);
			}
			"jocasta thread pause" | "jocasta thread resume" => {
				// Take the wheel (0759): the thread is required, and the word reaches the service (exit 3 without one).
				let verb = &words["jocasta thread ".len()..];
				let out = sandbox.jocasta(&["thread", verb]);
				assert_eq!(out.code, Some(2), "{id}");
				assert!(out.stderr.contains(&format!("jocasta thread {verb} <thread>")), "{id}: {}", out.stderr);
				assert_eq!(sandbox.jocasta(&["thread", verb, "Work"]).code, Some(3), "{id}");
			}
			"jocasta push-hook" => assert_eq!(sandbox.jocasta(&["push-hook", "origin", "url"]).code, Some(0), "{id}"),
			"jocasta fence-bridge" => {
				let out = sandbox.jocasta(&["fence-bridge"]);
				assert_eq!(out.code, Some(2), "{id}");
				assert!(
					out.stderr.contains("usage: jocasta fence-bridge --socket <path> --port <n> --"),
					"{id}: {}",
					out.stderr
				);
			}
			"jocasta brief open" => {
				let out = sandbox.jocasta(&["brief", "open", "--help"]);
				assert_eq!(out.code, Some(0), "{id}");
				assert!(out.stdout.contains("Usage: jocasta brief open"), "{id}: {}", out.stdout);
			}
			"jocasta brief export" => {
				let out = sandbox.jocasta(&["brief", "export", "--help"]);
				assert_eq!(out.code, Some(0), "{id}");
				assert!(out.stdout.contains("Usage: jocasta brief export"), "{id}: {}", out.stdout);
				assert!(out.stdout.contains("--out <FILE>"), "{id}: {}", out.stdout);
				let missing = sandbox.jocasta(&["brief", "export", "thread-none"]);
				assert_eq!(missing.code, Some(1), "{id}");
				assert!(missing.stderr.contains("no brief thread-none is stored"), "{id}: {}", missing.stderr);
			}
			"jocasta-bench" => {
				let out = sandbox.bench(&["--help"]);
				assert_eq!(out.code, Some(0), "{id}");
				assert!(out.stdout.contains("Usage: jocasta-bench"), "{id}: {}", out.stdout);
			}
			_ => assert_other_command(&sandbox, id, words),
		}
	}
}

/// The words clap lists: `jocasta <word> --help` for the product's, the parent's listing for the bench's.
fn assert_other_command(sandbox: &Sandbox, id: &str, words: &str) {
	if let Some(word) = words.strip_prefix("jocasta-bench evals ") {
		let out = sandbox.bench(&["evals", "--help"]);
		assert!(out.stdout.contains(&format!("  {word} ")), "{id}: {}", out.stdout);
	} else if let Some(word) = words.strip_prefix("jocasta-bench ") {
		let out = sandbox.bench(&["--help"]);
		assert!(out.stdout.contains(&format!("  {word} ")), "{id}: {}", out.stdout);
	} else {
		let word = words.strip_prefix("jocasta ").unwrap_or_else(|| panic!("{id}: no assertion"));
		let out = sandbox.jocasta(&[word, "--help"]);
		assert_eq!(out.code, Some(0), "{id}: {}", out.stderr);
		assert!(out.stdout.contains(&format!("Usage: jocasta {word}")), "{id}: {}", out.stdout);
	}
}

#[test]
fn the_words_the_product_dropped_are_unrecognized_with_exit_2() {
	let sandbox = Sandbox::new();
	for word in ["mcp", "service", "plugin", "server", "pane-sleep", "pane-check", "harness", "guard"] {
		let out = sandbox.jocasta(&[word]);
		assert_eq!(out.code, Some(2), "{word}");
		assert!(out.stderr.starts_with(&format!("error: unrecognized subcommand '{word}'")), "{word}: {}", out.stderr);
	}
}

#[test]
fn every_live_flag_row_does_what_appendix_i_says() {
	let sandbox = Sandbox::new();
	for id in rows("flag:").filter(|id| SEAMS.iter().any(|(row, status, _)| row == id && *status == "live")) {
		match &id["flag:".len()..] {
			"--version" => {
				let out = sandbox.jocasta(&["--version"]);
				assert_eq!(out.code, Some(0), "{id}");
				assert!(
					out.stdout.starts_with(&format!("jocasta {} (omp ", env!("CARGO_PKG_VERSION"))),
					"{id}: {}",
					out.stdout
				);
			}
			"--help" => assert!(sandbox.jocasta(&["--help"]).stdout.contains("Usage: jocasta"), "{id}"),
			"--refresh" => {
				let out = sandbox.jocasta(&["setup", "--refresh", "nope.json"]);
				assert_eq!(out.code, Some(2), "{id}");
				assert!(out.stderr.contains("isn't a file setup refreshes"), "{id}: {}", out.stderr);
			}
			"--yes" => {
				let out = sandbox.jocasta(&["setup", "--yes", "--refresh", "jocasta.json"]);
				assert_eq!(out.code, Some(2), "{id}");
				assert!(out.stderr.contains("cannot be used with"), "{id}: {}", out.stderr);
			}
			"--json" => {
				assert_eq!(sandbox.jocasta(&["status"]).code, Some(2), "{id}: required");
				assert_eq!(sandbox.jocasta(&["status", "--json"]).stdout.trim(), r#"{"running":false}"#, "{id}");
			}
			flag @ ("--socket" | "--port") => {
				// Each is required: the role without it, or with a port that is no number, is a usage error.
				let args = if flag == "--socket" {
					["fence-bridge", "--port", "3128", "--", "sh"]
				} else {
					["fence-bridge", "--socket", "s.sock", "--port", "many"]
				};
				let out = sandbox.jocasta(&args);
				assert_eq!(out.code, Some(2), "{id}");
				assert!(out.stderr.contains(flag), "{id}: {}", out.stderr);
			}
			flag
			@ ("--heavy" | "--title" | "--done-when" | "--whenever" | "--path" | "--mine" | "--from" | "--set") => {
				let out = sandbox.jocasta(&["thread", "new"]);
				assert!(out.stderr.contains(flag), "{id}: {}", out.stderr);
			}
			"--md" => {
				// A stored brief written as Markdown to `<data>/exports/<id>.md` (0760).
				let briefs = sandbox.data().join("briefs");
				std::fs::create_dir_all(&briefs).expect("the briefs folder");
				let brief = r#"{"id":"show-md","kind":"show","title":"A <b>page</b>","generated_at_ms":0,"sections":[{"type":"text","body":"Hello *there*"}]}"#;
				std::fs::write(briefs.join("show-md.json"), brief).expect("a stored brief");
				let out = sandbox.jocasta(&["brief", "export", "show-md", "--md"]);
				assert_eq!(out.code, Some(0), "{id}: {}", out.stderr);
				let file = sandbox.data().join("exports").join("show-md.md");
				assert!(out.stdout.trim().ends_with("show-md.md"), "{id}: {}", out.stdout);
				let text = std::fs::read_to_string(&file).expect("the Markdown file");
				assert!(
					text.starts_with("# A &lt;b&gt;page&lt;/b&gt;") && text.contains("Hello \\*there\\*"),
					"{id}: {text}"
				);
			}
			other => assert_word_flag(&sandbox, id, other),
		}
	}
}

/// The flags of 0741's words. `log`'s are asserted on a journal in the sandbox (it needs no service); the others reach
/// the service, so with one the word exits 3 (Jocasta isn't running), and an empty value or a missing required one is
/// clap's exit 2 naming the flag.
fn assert_word_flag(sandbox: &Sandbox, id: &str, flag: &str) {
	let journal = sandbox.data().join("journal.jsonl");
	let lines = [r#"{"at":1,"kind":"queued","thread":"q-0001"}"#, r#"{"at":2,"kind":"report","thread":"t-1"}"#];
	std::fs::create_dir_all(sandbox.data()).expect("the data folder");
	std::fs::write(&journal, format!("{}\n{}\n", lines[0], lines[1])).expect("a journal");
	let lesson = ["lesson", "acme", "--title", "Retries", "--when", "adding a call", "--rule", "Retry twice."];
	let (with, without): (Vec<&str>, Vec<&str>) = match flag {
		"--follow" => {
			let exe = env!("CARGO_BIN_EXE_jocasta");
			let mut child = sandbox.command(exe, &["log", "--follow"]).stdout(Stdio::piped()).spawn().expect("log -f");
			std::thread::sleep(std::time::Duration::from_millis(1_500));
			assert!(matches!(child.try_wait(), Ok(None)), "{id}: it follows instead of ending");
			let _ = child.kill();
			let printed = child.wait_with_output().expect("its output");
			assert!(String::from_utf8_lossy(&printed.stdout).contains(lines[1]), "{id}: the lines so far");
			return;
		}
		"--thread" | "--kind" => {
			let value = if flag == "--thread" { "t-1" } else { "report" };
			let out = sandbox.jocasta(&["log", flag, value]);
			assert_eq!((out.code, out.stdout.as_str()), (Some(0), format!("{}\n", lines[1]).as_str()), "{id}");
			(vec!["log", flag, value], vec!["log", flag])
		}
		"--at" => (vec!["remind", "Stand-up", "--at", "09:30"], vec!["remind", "Stand-up"]),
		"--project" | "--date" => {
			let value = if flag == "--project" { "acme" } else { "2026-12-01" };
			(vec!["worklog", flag, value], vec!["worklog", flag, ""])
		}
		"--when" | "--rule" => {
			let at = lesson.iter().position(|word| *word == flag).expect("the flag");
			let without = lesson.iter().enumerate().filter(|(i, _)| *i != at && *i != at + 1).map(|(_, word)| *word);
			(lesson.to_vec(), without.collect())
		}
		"--source" | "--retire-when" => {
			let mut with = lesson.to_vec();
			with.extend([flag, "acme/Retry"]);
			let mut without = lesson.to_vec();
			without.extend([flag, ""]);
			(with, without)
		}
		"--n" => (vec!["try", "acme", "What if?", "--n", "2"], vec!["try", "acme", "What if?", "--n", "4"]),
		other => panic!("{id}: no assertion for {other}"),
	};
	let out = sandbox.jocasta(&with);
	let code = if with[0] == "log" { 0 } else { 3 };
	assert_eq!(out.code, Some(code), "{id}: {with:?}: {}", out.stderr);
	let out = sandbox.jocasta(&without);
	assert_eq!(out.code, Some(2), "{id}: {without:?}");
	assert!(out.stderr.contains(flag), "{id}: {}", out.stderr);
}

#[test]
fn the_exit_codes_come_back_for_their_conditions() {
	let sandbox = Sandbox::new();
	for id in rows("exit:").filter(|id| *id != "exit:4") {
		let (args, text): (&[&str], &str) = match id {
			"exit:0" => (&["--version"], "jocasta "),
			"exit:1" => (&["view", "thread-x"], "no brief thread-x is stored"),
			"exit:2" => (&["threads", "list"], "unrecognized subcommand"),
			"exit:3" => (&["status", "--json"], r#"{"running":false}"#),
			other => panic!("{other}: no assertion"),
		};
		let out = sandbox.jocasta(args);
		let want = id["exit:".len()..].parse::<i32>().expect("a code");
		assert_eq!(out.code, Some(want), "{id}: {}{}", out.stdout, out.stderr);
		assert!(contains(&out, text), "{id}: {}{}", out.stdout, out.stderr);
	}
}

#[test]
fn the_roots_the_environment_names_are_the_ones_jocasta_uses() {
	let sandbox = Sandbox::new();
	assert_eq!(sandbox.jocasta(&["project", "list"]).code, Some(0));
	assert!(sandbox.data().join("catalog.db").is_file(), "JOCASTA_DATA_DIR: no catalog under the data folder");
	assert!(!sandbox.0.join("local").exists() && !sandbox.0.join(".jocasta").exists());
}

#[test]
fn platform_json_is_read_by_diagnose_and_a_bad_one_is_none() {
	let sandbox = Sandbox::new();
	std::fs::create_dir_all(sandbox.config()).expect("the config folder");
	let file = sandbox.config().join("platform.json");
	let out = sandbox.jocasta(&["diagnose"]);
	assert!(out.stdout.contains("platform: none (devices are not possible here)"), "{}", out.stdout);
	let sample = r#"{"version": 1, "platform": "acme", "platformVersion": "1.2", "extra": 1,
		"devices": {"presence": {"command": ["acme", "info", "--json"], "field": "presence"},
		"secrets": {"command": ["acme", "secret"]}, "swap": {"compressed": true}, "bench": {"command": []}}}"#;
	std::fs::write(&file, sample).expect("a sample");
	let out = sandbox.jocasta(&["diagnose"]);
	assert!(out.stdout.contains("platform: acme 1.2 (presence, secrets, swap)"), "{}", out.stdout);
	std::fs::write(&file, r#"{"version": 2, "platform": "acme"}"#).expect("a newer sample");
	let out = sandbox.jocasta(&["diagnose"]);
	assert!(out.stdout.contains("platform: none (devices are not possible here)"), "{}", out.stdout);
}

#[test]
fn projects_yaml_parses_a_written_sample_and_names_the_line_of_a_bad_one() {
	let sandbox = Sandbox::new();
	let file = sandbox.config().join("projects.yaml");
	std::fs::create_dir_all(sandbox.config()).expect("the config folder");
	let root = sandbox.0.join("code").to_string_lossy().replace('\\', "/");
	std::fs::write(&file, format!("version: 1\nroots:\n  - path: {root}\n")).expect("a sample");
	assert_eq!(sandbox.jocasta(&["project", "list"]).code, Some(0), "the sample parses");
	std::fs::write(&file, "version: 1\nroots: x\n").expect("a bad sample");
	let out = sandbox.jocasta(&["project", "list"]);
	assert_eq!(out.code, Some(1));
	assert!(out.stderr.contains("projects.yaml:2: roots must be array"), "{}", out.stderr);
}

#[test]
fn jocasta_service_json_is_read_and_a_stale_or_broken_one_means_not_running() {
	let sandbox = Sandbox::new();
	std::fs::create_dir_all(sandbox.data()).expect("the data folder");
	let file = sandbox.data().join("jocasta-service.json");
	for text in [r#"{"port":1,"token":"t","pid":4294967294}"#, "not json"] {
		std::fs::write(&file, text).expect("a sample");
		let out = sandbox.jocasta(&["status", "--json"]);
		assert_eq!(out.code, Some(3), "{text}: {}", out.stderr);
		assert_eq!(out.stdout.trim(), r#"{"running":false}"#, "{text}");
	}
}
