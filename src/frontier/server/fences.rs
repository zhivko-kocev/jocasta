//! The service's side of the fence (0730): what a thread pane's command becomes on a system where `bwrap` works and where
//! `systemd-run --user` works, the hooks a fenced pane's refusals go through (the journal and his question), and what the
//! board and the thread's page say of the pane: `fenced` or `open`, and the memory its scope uses.
//!
//! The decision is made at each launch of a thread's omp (its start, a relaunch, a wake) and written to
//! `<thread dir>/fence.json`, so a service that restarted still says what its panes' omps run in.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::frontier::server::allow::Confirmation;
use crate::frontier::server::context::Link;
use crate::frontier::server::egress::Subject;
use crate::frontier::server::egress_fence::FenceHooks;
use crate::frontier::server::egress_list::{EGRESS_FILE, allow_host};
use crate::frontier::server::journal::About;
use crate::frontier::server::task_file::task_dir;
use crate::frontier::server::wording::Door;
use crate::shared::errors::{Error, Result};
use crate::shared::fence::{
	Fence, Places, bwrap_argv, cgroup_memory_gb, inside_argv, sanitize_unit, scope_active, scope_argv,
	scope_control_group, socket_path,
};
use crate::shared::fsx::write_atomically;
use crate::shared::install::self_command;
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::{config_dir, data_dir, default_data_dir, omp_agent_dir};
use crate::shared::projects::Project;
use crate::shared::settings::read_max_memory_gb;

/// Whether this system can fence a pane, and whether it has user scopes: probed once per run.
fn system() -> (bool, bool) {
	(matches!(crate::shared::fence::probe(), Fence::Bubblewrap { .. }), crate::shared::fence::scopes_work())
}

/// The bench-only switch of 0738: `off` starts every thread pane without the fence, for H10's `--fence off` run.
pub const BENCH_FENCE: &str = "JOCASTA_BENCH_FENCE";

/// What the service makes of `JOCASTA_BENCH_FENCE`: whether its thread panes start without the fence, and the log
/// line that says so. `value` is the variable's, `data` the data folder when `JOCASTA_DATA_DIR` set it, `default` the
/// data folder without it. Only `off`, in a data folder other than the default one (a bench sandbox), is honoured.
fn bench_fence(value: Option<&str>, data: Option<&Path>, default: &Path) -> (bool, Option<(LogLevel, String)>) {
	let Some(value) = value else { return (false, None) };
	if value != "off" {
		return (false, Some((LogLevel::Warn, format!("{BENCH_FENCE}={value} is ignored: only off is read"))));
	}
	let same = |a: &Path, b: &Path| {
		a.canonicalize().unwrap_or_else(|_| a.to_path_buf()) == b.canonicalize().unwrap_or_else(|_| b.to_path_buf())
	};
	match data {
		Some(data) if !same(data, default) => (
			true,
			Some((
				LogLevel::Info,
				format!("{BENCH_FENCE}=off: thread panes start without the fence in the sandbox {}", data.display()),
			)),
		),
		_ => (
			false,
			Some((
				LogLevel::Warn,
				format!(
					"{BENCH_FENCE}=off is ignored: it is read only with JOCASTA_DATA_DIR set to a folder other than {}",
					default.display()
				),
			)),
		),
	}
}

/// Reads `JOCASTA_BENCH_FENCE` once, at the service's start, and logs what was made of it.
fn bench_fence_off() -> bool {
	let value = crate::shared::env::var_nonempty(BENCH_FENCE);
	let data = crate::shared::env::var_nonempty("JOCASTA_DATA_DIR").map(|_| data_dir());
	let (off, line) = bench_fence(value.as_deref(), data.as_deref(), &default_data_dir());
	if let Some((level, message)) = line {
		log(level, "fence", &message, None);
	}
	off
}

#[cfg(test)]
#[path = "fences_tests.rs"]
mod tests;

/// The file in a thread's folder that says how its omp was last started.
pub const FENCE_FILE: &str = "fence.json";

/// How long a scope that wasn't there is left alone before the board asks systemd for it again.
const MISS_WAIT: Duration = Duration::from_secs(15);

/// The cgroup file system's root.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// What `fence.json` holds: `fenced` or `open`, and the scope's unit when the omp runs in one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launched {
	pub fence: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub unit: Option<String>,
}

/// The thread a command is wrapped for.
pub struct Spot<'a> {
	pub project: &'a Project,
	/// The thread's worktree.
	pub worktree: &'a Path,
	/// The thread's task id, which names its folder; a thread without one runs open.
	pub task: Option<&'a str>,
	/// The thread's title, as his question names it.
	pub title: &'a str,
}

/// The cgroups found for scope units, and when a unit was last missed.
#[derive(Default)]
struct Cache {
	groups: HashMap<String, String>,
	missed: HashMap<String, Instant>,
}

/// The fence's state in the service.
pub struct Fences {
	cache: Mutex<Cache>,
	/// Whether a pane can be fenced and put in a scope, when not the system's (probed on first use). Tests start with
	/// both off: a Linux machine with bubblewrap or systemd would change every test pane's command line.
	fixed: Option<(bool, bool)>,
	/// `JOCASTA_BENCH_FENCE=off` honoured in a bench sandbox: no pane is fenced; scopes stay as the system has them.
	bench_open: bool,
}

impl Default for Fences {
	fn default() -> Self {
		Self { cache: Mutex::default(), fixed: cfg!(test).then_some((false, false)), bench_open: bench_fence_off() }
	}
}

/// A fenced pane's refusals: journaled, and asked about once per host (0730).
struct Hooks {
	link: Link,
	project: String,
	task: String,
	title: String,
}

impl FenceHooks for Hooks {
	fn denied(&self, host: &str) {
		let about = About { project: &self.project, thread: Some(&self.task) };
		self.link.ctx().journal.append("egress_denied", about, json!({ "host": host }));
	}

	fn ask(&self, host: &str) -> BoxFuture<'static, ()> {
		let (link, title, host) = (self.link.clone(), self.title.clone(), host.to_owned());
		Box::pin(async move {
			let file = config_dir().join(EGRESS_FILE);
			let ask = Confirmation {
				message: format!("{title} wants {host}"),
				detail: format!(
					"Its network is fenced and {host} is not in the allowlist. Allow adds {host} to {}; Deny leaves it refused.",
					file.display()
				),
			};
			if link.ctx().allow.ask(&ask, "the host stays refused", Door::Key).await.is_ok()
				&& let Err(error) = allow_host(&file, &host)
			{
				log(LogLevel::Warn, "fence", &format!("{host} wasn't added to {}: {error}", file.display()), None);
			}
		})
	}
}

impl Fences {
	/// `command` as the thread's pane starts it: in `bwrap` with the bridge in front of it when the system can fence
	/// (0730), in a systemd scope when the system has them; as it is otherwise. What was decided goes to the thread's
	/// `fence.json`. Needs the service's runtime.
	pub fn wrap(&self, link: &Link, spot: &Spot<'_>, command: Vec<String>) -> Vec<String> {
		let mut argv = command.clone();
		let mut fenced = false;
		let (can_fence, has_scopes) = self.fixed.unwrap_or_else(system);
		let can_fence = can_fence && !self.bench_open;
		if let (true, Some(task)) = (can_fence, spot.task) {
			match fenced_argv(link, spot, task, &command) {
				Ok(wrapped) => {
					argv = wrapped;
					fenced = true;
				}
				Err(error) => {
					log(LogLevel::Warn, "fence", &format!("{} runs open: {error}", spot.title), None);
				}
			}
		}
		let mut unit = None;
		if has_scopes {
			let name = free_unit(&sanitize_unit(spot.task.unwrap_or(spot.title)));
			argv = scope_argv(&name, read_max_memory_gb(), argv);
			unit = Some(name);
		}
		if let Some(task) = spot.task {
			let launched = Launched { fence: if fenced { "fenced" } else { "open" }.to_owned(), unit };
			if let Err(error) = write_launched(&task_dir(&spot.project.id, task), &launched) {
				log(LogLevel::Warn, "fence", &format!("{FENCE_FILE} wasn't written: {error}"), None);
			}
		}
		argv
	}

	/// The scope's memory use in gigabytes, for the thread's row on the board; none without a scope.
	pub fn memory_gb(&self, project_id: &str, task: &str) -> Option<f64> {
		let unit = read_launched(&task_dir(project_id, task))?.unit?;
		let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
		let group = match cache.groups.get(&unit) {
			Some(group) => group.clone(),
			None => {
				if cache.missed.get(&unit).is_some_and(|at| at.elapsed() < MISS_WAIT) {
					return None;
				}
				let Some(found) = scope_control_group(&unit) else {
					cache.missed.insert(unit, Instant::now());
					return None;
				};
				cache.groups.insert(unit, found.clone());
				found
			}
		};
		cgroup_memory_gb(Path::new(CGROUP_ROOT), &group)
	}
}

/// How the thread's omp last started: `fenced` or `open`; none before a launch wrote it.
pub fn fence_label(project_id: &str, task: &str) -> Option<String> {
	read_launched(&task_dir(project_id, task)).map(|launched| launched.fence)
}

fn read_launched(dir: &Path) -> Option<Launched> {
	serde_json::from_str(&std::fs::read_to_string(dir.join(FENCE_FILE)).ok()?).ok()
}

fn write_launched(dir: &Path, launched: &Launched) -> Result<()> {
	write_atomically(&dir.join(FENCE_FILE), format!("{}\n", serde_json::to_string(launched)?), None)
}

/// `unit`, or `unit-2`, `unit-3`… when a scope of that name still runs (an earlier omp's leftovers hold it).
fn free_unit(unit: &str) -> String {
	let mut name = unit.to_owned();
	for n in 2..20 {
		if !scope_active(&name) {
			break;
		}
		name = format!("{unit}-{n}");
	}
	name
}

/// The whole argv of the fenced pane: its proxy listens on the socket, and `bwrap` runs the bridge, which runs `command`.
fn fenced_argv(link: &Link, spot: &Spot<'_>, task: &str, command: &[String]) -> Result<Vec<String>> {
	let ctx = link.ctx();
	let thread_dir = task_dir(&spot.project.id, task);
	std::fs::create_dir_all(&thread_dir)?;
	let agent_dir = omp_agent_dir(None);
	std::fs::create_dir_all(&agent_dir)?;
	let bridge_dir = ctx.bridge.address().and_then(|address| Path::new(&address).parent().map(Path::to_path_buf));
	let socket = socket_path(&thread_dir, bridge_dir.as_deref());
	let subject = Subject::Thread { project: &spot.project.id, task: Some(task), path: spot.worktree };
	let hooks = Hooks {
		link: link.clone(),
		project: spot.project.id.clone(),
		task: task.to_owned(),
		title: spot.title.to_owned(),
	};
	ctx.egress.fence(&subject, &socket, Arc::new(hooks))?;
	let home = std::env::home_dir().ok_or_else(|| Error::other("no home folder"))?;
	let places = Places {
		home,
		worktree: spot.worktree.to_path_buf(),
		git_dir: spot.project.main_path.join(".git"),
		thread_dir,
		agent_dir,
		bridge_dir,
		runtime_dir: crate::shared::env::var_nonempty("XDG_RUNTIME_DIR").map(Into::into),
	};
	let jocasta: Vec<String> = self_command(None).iter().map(|word| word.display().to_string()).collect();
	Ok(bwrap_argv(&places, &inside_argv(&jocasta, &socket, command)))
}
