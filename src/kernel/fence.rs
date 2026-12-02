//! The fence (0730): what a thread pane's command is wrapped in on Linux. `bwrap` (bubblewrap) gives the pane a private
//! network and a file system that is read-only but for the thread's own folders, with the secret folders blanked; the
//! internal role `fence-bridge` ([`crate::kernel::fence_bridge`]) is the only way out, over a Unix socket to the pane's
//! proxy in the service. Where `systemd-run --user` works the command also runs in a scope of its own, which can carry a
//! memory limit and is what the board reads the thread's memory from.
//!
//! Everything here builds argv and reads the system; nothing starts the pane. A system without `bwrap` or without
//! working namespaces gets [`Fence::Unavailable`] with the reason, and its panes run open, as they did before.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::kernel::process::{RunOptions, on_path, run_program_sync};

/// The internal word of the `jocasta` command that runs inside the sandbox in front of omp; not in the usage text.
pub const BRIDGE_ROLE: &str = "fence-bridge";

/// The port the bridge listens on inside the private network, and the one the pane's proxy variables name there.
pub const BRIDGE_PORT: u16 = 3128;

/// The socket's file name in the thread's folder.
pub const SOCKET_FILE: &str = "egress.sock";

/// What a Unix socket's path may be at most, a little under `sun_path`'s 108 bytes.
const SOCKET_PATH_MAX: usize = 100;

/// The folders under home a pane may write: caches and toolchains.
const CACHE_DIRS: [&str; 7] = [".cache", ".cargo", ".rustup", ".bun", ".npm", ".local/share/mise", ".local/state/mise"];

/// The folders under home that hold credentials; each one that exists is blanked inside the sandbox.
const SECRET_DIRS: [&str; 11] = [
	".ssh",
	".gnupg",
	".aws",
	".azure",
	".kube",
	".docker",
	".config/gh",
	".config/gcloud",
	".local/share/keyrings",
	".password-store",
	".mozilla",
];

/// The credential files under home; each one that exists is replaced by an empty file.
const SECRET_FILES: [&str; 2] = [".netrc", ".git-credentials"];

/// The variables that reach other programs outside the sandbox; they are removed from a fenced pane.
const SCRUBBED_ENV: [&str; 2] = ["SSH_AUTH_SOCK", "DBUS_SESSION_BUS_ADDRESS"];

/// The variable that names omp's agent folder; a served pane's names its own (0758).
pub const AGENT_DIR_ENV: &str = "PI_CODING_AGENT_DIR";

/// Whether this system can fence a pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fence {
	/// `bwrap` runs here and made its namespaces; its version as `bwrap --version` says it.
	Bubblewrap { version: String },
	/// Why not: no `bwrap`, no namespaces, or not Linux.
	Unavailable(String),
}

impl Fence {
	/// `jocasta diagnose`'s line: `fence: bubblewrap <version>` or `fence: not possible (<why>)`.
	pub fn line(&self) -> String {
		match self {
			Self::Bubblewrap { version } => format!("fence: bubblewrap {version}"),
			Self::Unavailable(why) => format!("fence: not possible ({why})"),
		}
	}
}

/// What a probe command answers: its exit code and its output.
type Answer = Option<(i32, String)>;

/// The fence this system allows, from `run` (a program and its words, answered or not started). `missing` is why the
/// system can't fence before any program is asked (not Linux, no `bwrap`). Pure over its arguments.
pub fn probe_with(missing: Option<&str>, run: impl Fn(&[&str]) -> Answer) -> Fence {
	if let Some(why) = missing {
		return Fence::Unavailable(why.to_owned());
	}
	let Some((0, text)) = run(&["bwrap", "--version"]) else {
		return Fence::Unavailable("bwrap didn't answer --version".to_owned());
	};
	let version = text.split_whitespace().last().unwrap_or("unknown").to_owned();
	match run(&["bwrap", "--unshare-net", "--ro-bind", "/", "/", "true"]) {
		Some((0, _)) => Fence::Bubblewrap { version },
		Some((_, text)) => {
			let first = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("it failed").trim();
			Fence::Unavailable(format!("bwrap can't create its namespaces: {first}"))
		}
		None => Fence::Unavailable("bwrap didn't run".to_owned()),
	}
}

/// Runs `argv` for a probe: the exit code and the output, or none when it didn't start or finish in time.
fn run_probe(argv: &[&str]) -> Answer {
	let options = RunOptions { timeout_ms: Some(10_000), ..RunOptions::default() };
	let done = run_program_sync(argv, options).ok().filter(|done| !done.timed_out)?;
	Some((done.code?, format!("{}{}", done.stdout, done.stderr)))
}

/// The fence of this system, probed once per run of the process.
pub fn probe() -> &'static Fence {
	static FENCE: LazyLock<Fence> = LazyLock::new(|| {
		let missing = if !cfg!(target_os = "linux") {
			Some("the fence is Linux only")
		} else if on_path("bwrap", None).is_none() {
			Some("bwrap is not installed; install bubblewrap")
		} else {
			None
		};
		probe_with(missing, run_probe)
	});
	&FENCE
}

/// Whether `systemd-run --user --scope` works here, probed once per run of the process.
pub fn scopes_work() -> bool {
	static SCOPES: LazyLock<bool> = LazyLock::new(|| {
		cfg!(target_os = "linux")
			&& on_path("systemd-run", None).is_some()
			&& matches!(run_probe(&["systemd-run", "--user", "--scope", "--quiet", "true"]), Some((0, _)))
	});
	*SCOPES
}

/// The places a thread's sandbox is built from.
#[derive(Debug, Clone)]
pub struct Places {
	/// The user's home: the caches and the secret folders are under it.
	pub home: PathBuf,
	/// The thread's worktree: its writable place.
	pub worktree: PathBuf,
	/// The main checkout's `.git` folder, which the worktree's git writes to.
	pub git_dir: PathBuf,
	/// The thread's own folder in the data folder (task, review, log, socket), read-only inside.
	pub thread_dir: PathBuf,
	/// omp's agent folder: its settings, sessions and login store. Bound for writing unless `served` is set.
	pub agent_dir: PathBuf,
	/// omp's runtime folder (session locks, his daemon's socket), existing: a fresh tmpfs over it unless `served` is set
	/// (whose blanked config root covers it), so the pane's omp can lock its session to start, never reaching his daemon.
	pub agent_run: PathBuf,
	/// The agent folder a credential broker's gateway serves the pane from (0758), in place of his own; none: his own.
	pub served: Option<Served>,
	/// The folder of the bridge socket the pane's omp and its push hook connect to.
	pub bridge_dir: Option<PathBuf>,
	/// `$XDG_RUNTIME_DIR`: blanked, since the session's buses and agents are sockets in it.
	pub runtime_dir: Option<PathBuf>,
}

/// The pane's own agent folder when the credential broker serves it (0758): his logins stay outside the sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
	/// `<thread dir>/agent`: the pane's `PI_CODING_AGENT_DIR`, bound for writing after the thread's folder.
	pub dir: PathBuf,
	/// The names in his agent folder the pane's omp loads (settings, skills…), each that exists bound read-only at the
	/// same name in `dir`.
	pub settings: Vec<String>,
	/// The name of the worktree's own folder under `sessions/`: the one session folder bound in, at its own path and at
	/// `dir`'s, so a session path the service hands the pane still holds.
	pub sessions: String,
	/// omp's config root (its login store's folder and the broker's and gateway's tokens): blanked.
	pub config_root: PathBuf,
	/// The variables that carry a model provider's key: removed.
	pub unset: Vec<String>,
}

fn word(path: &Path) -> String {
	path.display().to_string()
}

/// `--bind <path> <path>` for each of `paths`.
fn binds(paths: impl IntoIterator<Item = PathBuf>, out: &mut Vec<String>) {
	for path in paths {
		out.extend(["--bind".to_owned(), word(&path), word(&path)]);
	}
}

/// The socket the thread's pane reaches its proxy by: `<thread dir>/egress.sock`, or a file of the bridge's folder named
/// for the thread's folder when that path is too long for a Unix socket.
pub fn socket_path(thread_dir: &Path, bridge_dir: Option<&Path>) -> PathBuf {
	let own = thread_dir.join(SOCKET_FILE);
	match bridge_dir {
		Some(dir) if word(&own).len() > SOCKET_PATH_MAX => {
			let name = thread_dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
			dir.join(format!("egress-{name}.sock"))
		}
		_ => own,
	}
}

/// `bwrap`'s whole argv for a fenced pane: the private network and process space, the file system read-only but for
/// the worktree, the main checkout's `.git`, omp's agent folder (its own one instead when the broker serves the pane,
/// 0758), the caches and the bridge's folder (the thread's folder is there to read); the secret folders blanked; then
/// `inside`, which runs in there.
pub fn bwrap_argv(places: &Places, inside: &[String]) -> Vec<String> {
	let mut argv: Vec<String> = [
		"bwrap",
		"--unshare-net",
		"--unshare-pid",
		"--die-with-parent",
		"--ro-bind",
		"/",
		"/",
		"--dev",
		"/dev",
		"--proc",
		"/proc",
		"--tmpfs",
		"/tmp",
	]
	.map(str::to_owned)
	.to_vec();
	if let Some(runtime) = places.runtime_dir.as_ref().filter(|dir| dir.exists()) {
		argv.extend(["--tmpfs".to_owned(), word(runtime)]);
	}
	// The folders of the thread itself are bound whether or not they exist yet: the worktree is made after the command
	// is built, and the caller makes the others.
	binds(
		[places.worktree.clone(), places.git_dir.clone()]
			.into_iter()
			.chain(places.served.is_none().then(|| places.agent_dir.clone()))
			.chain(places.bridge_dir.clone())
			.chain(CACHE_DIRS.iter().filter_map(|dir| real(&places.home.join(dir)))),
		&mut argv,
	);
	if places.served.is_none() {
		argv.extend(["--tmpfs".to_owned(), word(&places.agent_run)]);
	}
	// Read-only: connecting to the socket in it needs no write access, and the pane can't rewrite its own network log or
	// its task record.
	argv.extend(["--ro-bind".to_owned(), word(&places.thread_dir), word(&places.thread_dir)]);
	for dir in SECRET_DIRS.iter().filter_map(|dir| real(&places.home.join(dir))) {
		argv.extend(["--tmpfs".to_owned(), word(&dir)]);
	}
	for file in SECRET_FILES.iter().filter_map(|file| real(&places.home.join(file))) {
		argv.extend(["--ro-bind".to_owned(), "/dev/null".to_owned(), word(&file)]);
	}
	if let Some(served) = &places.served {
		served_args(places, served, &mut argv);
	}
	for name in SCRUBBED_ENV {
		argv.extend(["--unsetenv".to_owned(), name.to_owned()]);
	}
	argv.push("--".to_owned());
	argv.extend(inside.iter().cloned());
	argv
}

/// The served pane's agent folder (0758): omp's config root and his agent folder blanked (his login store and the
/// broker's and gateway's tokens are there), the thread's own agent folder bound for writing with his settings read-only
/// in it and the worktree's one session folder at both paths; `PI_CODING_AGENT_DIR` names it, the provider key variables
/// are removed.
fn served_args(places: &Places, served: &Served, argv: &mut Vec<String>) {
	let mut blanked = vec![served.config_root.clone()];
	if !places.agent_dir.starts_with(&served.config_root) {
		blanked.push(places.agent_dir.clone());
	}
	for dir in blanked.iter().filter_map(|dir| real(dir)) {
		argv.extend(["--tmpfs".to_owned(), word(&dir)]);
	}
	argv.extend(["--bind".to_owned(), word(&served.dir), word(&served.dir)]);
	for name in &served.settings {
		if let Some(from) = real(&places.agent_dir.join(name)) {
			argv.extend(["--ro-bind".to_owned(), word(&from), word(&served.dir.join(name))]);
		}
	}
	let his = places.agent_dir.join("sessions").join(&served.sessions);
	let from = word(&real(&his).unwrap_or_else(|| his.clone()));
	argv.extend(["--bind".to_owned(), from.clone(), word(&his)]);
	argv.extend(["--bind".to_owned(), from, word(&served.dir.join("sessions").join(&served.sessions))]);
	argv.extend(["--setenv".to_owned(), AGENT_DIR_ENV.to_owned(), word(&served.dir)]);
	for name in &served.unset {
		argv.extend(["--unsetenv".to_owned(), name.clone()]);
	}
}

/// `path` when it exists, with a symlink followed to what it points at: bubblewrap can't mount over a symlink, and a
/// home folder that links to another place (WSL's `~/.aws` into Windows's) is blanked or bound at its target.
fn real(path: &Path) -> Option<PathBuf> {
	let linked = std::fs::symlink_metadata(path).ok()?.is_symlink();
	if linked { std::fs::canonicalize(path).ok() } else { path.exists().then(|| path.to_path_buf()) }
}

/// What runs inside the sandbox: `jocasta fence-bridge --socket <socket> --port 3128 -- <command>`; `jocasta` is how
/// Jocasta starts itself.
pub fn inside_argv(jocasta: &[String], socket: &Path, command: &[String]) -> Vec<String> {
	let mut argv = jocasta.to_vec();
	argv.extend([
		BRIDGE_ROLE.to_owned(),
		"--socket".to_owned(),
		word(socket),
		"--port".to_owned(),
		BRIDGE_PORT.to_string(),
		"--".to_owned(),
	]);
	argv.extend(command.iter().cloned());
	argv
}

/// A unit name systemd takes for `id`: its letters, digits and `:_.\-` kept, anything else an underscore.
pub fn sanitize_unit(id: &str) -> String {
	let name: String =
		id.chars().map(|c| if c.is_ascii_alphanumeric() || ":_.-".contains(c) { c } else { '_' }).collect();
	format!("jocasta-{name}")
}

/// The words that start `command` in a scope of its own: `systemd-run --user --scope --quiet --unit <unit> --`, with
/// `-p MemoryMax=<n>G` when a limit is set.
pub fn scope_argv(unit: &str, max_memory_gb: Option<f64>, command: Vec<String>) -> Vec<String> {
	let mut argv: Vec<String> =
		["systemd-run", "--user", "--scope", "--quiet", "--unit", unit].map(str::to_owned).to_vec();
	if let Some(gb) = max_memory_gb {
		argv.extend(["-p".to_owned(), format!("MemoryMax={gb}G")]);
	}
	argv.push("--".to_owned());
	argv.extend(command);
	argv
}

/// The memory the cgroup at `control_group` (`systemctl show -p ControlGroup`'s value) uses now, in gigabytes.
pub fn cgroup_memory_gb(root: &Path, control_group: &str) -> Option<f64> {
	let text = std::fs::read_to_string(root.join(control_group.trim_start_matches('/')).join("memory.current")).ok()?;
	Some(text.trim().parse::<f64>().ok()? / 1_073_741_824.0)
}

/// The folder of the cgroup at `control_group` under the cgroup file system's `root`.
fn group_dir(root: &Path, control_group: &str) -> PathBuf {
	root.join(control_group.trim_start_matches('/'))
}

/// Freezes every process of the cgroup at `control_group` (0743): `1` into its `cgroup.freeze`.
pub fn freeze(root: &Path, control_group: &str) -> std::io::Result<()> {
	std::fs::write(group_dir(root, control_group).join("cgroup.freeze"), "1")
}

/// Thaws the cgroup at `control_group` (0743): `0` into its `cgroup.freeze`.
pub fn thaw(root: &Path, control_group: &str) -> std::io::Result<()> {
	std::fs::write(group_dir(root, control_group).join("cgroup.freeze"), "0")
}

/// Whether the cgroup at `control_group` can be frozen: it exists and has `cgroup.freeze` (cgroup v2).
pub fn freezable(root: &Path, control_group: &str) -> bool {
	group_dir(root, control_group).join("cgroup.freeze").is_file()
}

/// Pushes the cgroup's memory out (0743): its `memory.current` written to its `memory.reclaim`. The kernel refuses a
/// reclaim it could only do in part, which is fine: what went out went. The bytes before and after; none when the
/// cgroup's `memory.current` can't be read.
pub fn reclaim(root: &Path, control_group: &str) -> Option<(u64, u64)> {
	let dir = group_dir(root, control_group);
	let read = || std::fs::read_to_string(dir.join("memory.current")).ok()?.trim().parse::<u64>().ok();
	let before = read()?;
	let _partial = std::fs::write(dir.join("memory.reclaim"), before.to_string());
	Some((before, read().unwrap_or(before)))
}

/// Whether `<proc>/swaps` lists a swap device: a line under its header.
pub fn swap_present(proc_root: &Path) -> bool {
	std::fs::read_to_string(proc_root.join("swaps"))
		.is_ok_and(|text| text.lines().skip(1).any(|line| !line.trim().is_empty()))
}

/// Why this system has no scope for a thread to freeze, before the cgroup tree is read: not Linux, or no user scopes
/// ([`scopes_work`]); none when it has them.
pub fn freeze_missing() -> Option<&'static str> {
	if !cfg!(target_os = "linux") {
		Some("freezing is Linux only")
	} else if !scopes_work() {
		Some("systemd-run --user --scope doesn't work here, so a thread has no scope")
	} else {
		None
	}
}

/// Whether this system can freeze a thread (0743): `missing` is why not before anything is read
/// ([`freeze_missing`]), then cgroup v2 at `root` and a swap device in `proc_root`; `Err` says why not.
pub fn freeze_possible(missing: Option<&str>, root: &Path, proc_root: &Path) -> Result<(), String> {
	if let Some(why) = missing {
		return Err(why.to_owned());
	}
	if !root.join("cgroup.controllers").is_file() {
		return Err(format!("no cgroup v2 at {}", root.display()));
	}
	if !swap_present(proc_root) {
		return Err(format!("{} lists no swap device; add zram or a swap file", proc_root.join("swaps").display()));
	}
	Ok(())
}

/// `jocasta diagnose`'s line: `freeze: possible (threads.idle: <idle>)` or `freeze: not possible (<why>)`.
pub fn freeze_line(possible: &Result<(), String>, idle: &str) -> String {
	match possible {
		Ok(()) => format!("freeze: possible (threads.idle: {idle})"),
		Err(why) => format!("freeze: not possible ({why})"),
	}
}

/// The cgroup a scope unit runs in, from systemd's user manager; none while the unit isn't there.
pub fn scope_control_group(unit: &str) -> Option<String> {
	let (code, text) =
		run_probe(&["systemctl", "--user", "show", "-p", "ControlGroup", "--value", &format!("{unit}.scope")])?;
	let group = text.trim();
	(code == 0 && !group.is_empty()).then(|| group.to_owned())
}

/// Whether the scope unit `unit` is running now.
pub fn scope_active(unit: &str) -> bool {
	matches!(run_probe(&["systemctl", "--user", "is-active", "--quiet", &format!("{unit}.scope")]), Some((0, _)))
}

#[cfg(test)]
#[path = "fence_tests.rs"]
mod tests;
