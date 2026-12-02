//! The service's side of the fence (0730): what a thread pane's command becomes on a system where `bwrap` works and where
//! `systemd-run --user` works, the hooks a fenced pane's refusals go through (the journal and his question), and what the
//! board and the thread's page say of the pane: `fenced` or `open`, its class, and the memory its scope uses.
//!
//! The decision is made at each launch of a thread's omp (its start, a relaunch, a wake) and written to
//! `<thread dir>/fence.json`, so a service that restarted still says what its panes' omps run in.
//!
//! A thread's class (0742) is three facts computed here, never by a model: whether it reads outside text, whether its
//! omp holds his logins, and the network it reaches (`open`, `list`, or `model` for a fenced thread that reads outside
//! text, which passes only the model providers). It is kept in memory and in `fence.json`. A fenced thread the
//! credential broker serves (0758, `broker.rs`) holds none of his logins.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::frontier::server::task_file::{TaskRecord, task_dir};
use crate::frontier::server::wording::Door;
use crate::kernel::allow::{Confirmation, his_answer};
use crate::kernel::context::Link;
use crate::kernel::egress::Subject;
use crate::kernel::egress_fence::FenceHooks;
use crate::kernel::egress_list::{EGRESS_FILE, allow_host};
use crate::kernel::fence::{
	Fence, Places, Served, bwrap_argv, cgroup_memory_gb, inside_argv, sanitize_unit, scope_active, scope_argv,
	scope_control_group, socket_path,
};
use crate::kernel::journal::{About, WaitedFor};
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::install::self_command;
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::{config_dir, data_dir, default_data_dir, omp_agent_dir, omp_config_root};
use crate::shared::projects::Project;
use crate::shared::settings::read_max_memory_gb;

/// Whether this system can fence a pane, and whether it has user scopes: probed once per run.
fn system() -> (bool, bool) {
	(matches!(crate::kernel::fence::probe(), Fence::Bubblewrap { .. }), crate::kernel::fence::scopes_work())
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
pub const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// What `fence.json` holds: `fenced` or `open`, the scope's unit when the omp runs in one, and the thread's class (0742;
/// absent in files written before it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launched {
	pub fence: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub unit: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub class: Option<ThreadClass>,
}

/// The network a thread reaches (0742).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
	/// Not fenced: everything.
	Open,
	/// Fenced: the hosts of `egress.yml`'s two lists.
	List,
	/// Fenced and reading outside text: the hosts under `model:` alone.
	Model,
}

/// A thread's class (0742): what it reads, what it holds and what it reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadClass {
	/// It reads text written outside: a pull-request review, a `Fix CI` thread, or a thread handed a `fence_external`
	/// block. Once true it stays true.
	pub outside: bool,
	/// Its omp holds his logins: true unless the credential broker serves it (0758).
	pub logins: bool,
	pub network: Network,
}

impl ThreadClass {
	/// The class of a thread that reads outside text or not, launched fenced or not.
	pub fn of(outside: bool, fenced: bool) -> Self {
		let network = match (fenced, outside) {
			(false, _) => Network::Open,
			(true, false) => Network::List,
			(true, true) => Network::Model,
		};
		Self { outside, logins: true, network }
	}

	/// The class as the page and the board say it: the true facts, then the network (`outside · logins · model`).
	pub fn said(&self) -> String {
		let network = match self.network {
			Network::Open => "open",
			Network::List => "list",
			Network::Model => "model",
		};
		let facts = [(self.outside, "outside"), (self.logins, "logins"), (true, network)];
		facts.iter().filter(|(on, _)| *on).map(|(_, word)| *word).collect::<Vec<_>>().join(" · ")
	}

	/// Outside text, his logins and an open network together: the NEEDS YOU line's case.
	pub fn exposed(&self) -> bool {
		self.outside && self.logins && self.network == Network::Open
	}
}

/// The start of a `Fix CI` thread's title (0680).
pub const FIX_CI: &str = "Fix CI: ";

/// Whether a thread reads outside text by its kind: a pull-request review (its record holds `pr`), or a `Fix CI` thread.
pub fn outside_by_kind(title: &str, task: Option<&TaskRecord>) -> bool {
	title.starts_with(FIX_CI) || task.is_some_and(|task| task.pr.is_some())
}

/// The NEEDS YOU line of a thread that reads outside text with his logins on an open network (0742).
pub fn exposed_line(title: &str) -> String {
	format!("{title} reads outside text with your logins and an open network; the fence can't run here.")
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
	/// It reads outside text by its kind ([`outside_by_kind`]).
	pub outside: bool,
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
	/// Each thread's class by project id and task id, as last decided (0742).
	classes: Mutex<HashMap<(String, String), ThreadClass>>,
	/// Whether a pane can be fenced and put in a scope, when not the system's (probed on first use). Tests start with
	/// both off: a Linux machine with bubblewrap or systemd would change every test pane's command line.
	fixed: Option<(bool, bool)>,
	/// `JOCASTA_BENCH_FENCE=off` honoured in a bench sandbox: no pane is fenced; scopes stay as the system has them.
	bench_open: bool,
}

impl Default for Fences {
	fn default() -> Self {
		Self {
			cache: Mutex::default(),
			classes: Mutex::default(),
			fixed: cfg!(test).then_some((false, false)),
			bench_open: bench_fence_off(),
		}
	}
}

/// A fenced pane's refusals: journaled, and asked about once per host (0730) unless it reads outside text (0742).
struct Hooks {
	link: Link,
	project: String,
	task: String,
	title: String,
}

impl FenceHooks for Hooks {
	fn model_only(&self) -> bool {
		self.link.ctx().fences.class(&self.project, &self.task).is_some_and(|class| class.network == Network::Model)
	}

	fn denied(&self, host: &str, outside: bool) {
		let about = About { project: &self.project, thread: Some(&self.task) };
		let line = if outside { json!({ "host": host, "class": "outside" }) } else { json!({ "host": host }) };
		self.link.ctx().journal.append("egress_denied", about, line);
	}

	fn ask(&self, host: &str) -> BoxFuture<'static, ()> {
		let (link, title, host) = (self.link.clone(), self.title.clone(), host.to_owned());
		let (project, task) = (self.project.clone(), self.task.clone());
		Box::pin(async move {
			let file = config_dir().join(EGRESS_FILE);
			let ask = Confirmation {
				message: format!("{title} wants {host}"),
				detail: format!(
					"Its network is fenced and {host} is not in the allowlist. Allow adds {host} to {}; Deny leaves it refused.",
					file.display()
				),
			};
			let since = now_ms();
			let asked = link.ctx().allow.ask(&ask, "the host stays refused", Door::Key).await;
			// His answer about the thread's host is a wait it had on him (0749).
			if his_answer(&asked) {
				let about = About { project: &project, thread: Some(&task) };
				link.ctx().journal.waited_about(about, WaitedFor::Allow, since);
			}
			if asked.is_ok()
				&& let Err(error) = allow_host(&file, &host)
			{
				log(LogLevel::Warn, "fence", &format!("{host} wasn't added to {}: {error}", file.display()), None);
			}
		})
	}

	fn gateway(&self) -> Option<u16> {
		let ctx = self.link.ctx();
		let served = ctx.fences.class(&self.project, &self.task).is_some_and(|class| !class.logins);
		served.then(|| ctx.broker.gateway_port()).flatten()
	}
}

impl Fences {
	/// `command` as the thread's pane starts it: in `bwrap` with the bridge in front of it when the system can fence
	/// (0730), its omp served by the credential broker when the broker can (0758), in a systemd scope when the system has
	/// them; as it is otherwise. What was decided goes to the thread's `fence.json`. Needs the service's runtime.
	pub async fn wrap(&self, link: &Link, spot: &Spot<'_>, command: Vec<String>) -> Vec<String> {
		let mut argv = command.clone();
		let (mut fenced, mut served) = (false, false);
		let (can_fence, has_scopes) = self.fixed.unwrap_or_else(system);
		let can_fence = can_fence && !self.bench_open;
		if let (true, Some(task)) = (can_fence, spot.task) {
			let agent = Box::pin(served_agent(link, spot, task)).await;
			let has_agent = agent.is_some();
			match fenced_argv(link, spot, task, &command, agent) {
				Ok(wrapped) => {
					argv = wrapped;
					(fenced, served) = (true, has_agent);
				}
				Err(error) => {
					if has_agent {
						link.ctx().broker.forget(&spot.project.id, task);
					}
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
			// Outside once means outside for good: a relaunch keeps what a CI log handed to it made it.
			let outside = spot.outside || self.class(&spot.project.id, task).is_some_and(|class| class.outside);
			let class = ThreadClass { logins: !served, ..ThreadClass::of(outside, fenced) };
			self.remember(&spot.project.id, task, class);
			let launched =
				Launched { fence: if fenced { "fenced" } else { "open" }.to_owned(), unit, class: Some(class) };
			if let Err(error) = write_launched(&task_dir(&spot.project.id, task), &launched) {
				log(LogLevel::Warn, "fence", &format!("{FENCE_FILE} wasn't written: {error}"), None);
			}
		}
		argv
	}

	/// The thread's class as last decided: from memory, else from its `fence.json`; none before a launch wrote it.
	pub fn class(&self, project_id: &str, task: &str) -> Option<ThreadClass> {
		let key = (project_id.to_owned(), task.to_owned());
		if let Some(class) = self.classes.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
			return Some(*class);
		}
		let class = read_launched(&task_dir(project_id, task))?.class?;
		self.classes.lock().unwrap_or_else(PoisonError::into_inner).insert(key, class);
		Some(class)
	}

	fn remember(&self, project_id: &str, task: &str, class: ThreadClass) {
		self.classes
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.insert((project_id.to_owned(), task.to_owned()), class);
	}

	/// The thread was handed a `fence_external` block (0742): it reads outside text from now on. A fenced one reaches
	/// only the model providers from its next connection; the class is kept in memory and in its `fence.json`. Its
	/// class now.
	pub fn handed_outside(&self, project_id: &str, task: &str) -> ThreadClass {
		let dir = task_dir(project_id, task);
		let launched = read_launched(&dir);
		let known = self.class(project_id, task);
		let fenced = match known {
			Some(known) => known.network != Network::Open,
			None => launched.as_ref().is_some_and(|launched| launched.fence == "fenced"),
		};
		let class = ThreadClass { logins: known.is_none_or(|known| known.logins), ..ThreadClass::of(true, fenced) };
		self.remember(project_id, task, class);
		if let Some(launched) = launched {
			let launched = Launched { class: Some(class), ..launched };
			if let Err(error) = write_launched(&dir, &launched) {
				log(LogLevel::Warn, "fence", &format!("{FENCE_FILE} wasn't written: {error}"), None);
			}
		}
		class
	}

	/// The scope's memory use in gigabytes, for the thread's row on the board; none without a scope.
	pub fn memory_gb(&self, project_id: &str, task: &str) -> Option<f64> {
		cgroup_memory_gb(Path::new(CGROUP_ROOT), &self.control_group(project_id, task)?)
	}

	/// The cgroup of the thread's scope (`fence.json`'s unit, asked of systemd once and kept); none without a scope or
	/// while systemd doesn't know the unit.
	pub fn control_group(&self, project_id: &str, task: &str) -> Option<String> {
		let unit = read_launched(&task_dir(project_id, task))?.unit?;
		let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
		if let Some(group) = cache.groups.get(&unit) {
			return Some(group.clone());
		}
		if cache.missed.get(&unit).is_some_and(|at| at.elapsed() < MISS_WAIT) {
			return None;
		}
		let Some(found) = scope_control_group(&unit) else {
			cache.missed.insert(unit, Instant::now());
			return None;
		};
		cache.groups.insert(unit, found.clone());
		Some(found)
	}
}

/// How the thread's omp last started: `fenced` or `open`; none before a launch wrote it.
pub fn fence_label(project_id: &str, task: &str) -> Option<String> {
	read_launched(&task_dir(project_id, task)).map(|launched| launched.fence)
}

/// The thread's class as its `fence.json` says it (`outside · logins · model`); none before a launch wrote it.
pub fn class_label(project_id: &str, task: &str) -> Option<String> {
	read_launched(&task_dir(project_id, task))?.class.map(|class| class.said())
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

/// The agent folder the credential broker serves the thread's omp from (0758); none when it can't (said in the log:
/// the thread then holds his logins, as before the broker).
async fn served_agent(link: &Link, spot: &Spot<'_>, task: &str) -> Option<Served> {
	let ctx = link.ctx();
	let thread_dir = task_dir(&spot.project.id, task);
	match ctx.broker.serve(ctx.panes.omp(), (&spot.project.id, task), &thread_dir, spot.worktree).await {
		Ok(served) => Some(served),
		Err(error) => {
			let line = format!("{} holds your logins: the credential broker can't serve it ({error})", spot.title);
			log(LogLevel::Warn, "fence", &line, None);
			None
		}
	}
}

/// The whole argv of the fenced pane: its proxy listens on the socket, and `bwrap` runs the bridge, which runs `command`;
/// with `served`, its omp runs from its own agent folder (0758).
fn fenced_argv(
	link: &Link,
	spot: &Spot<'_>,
	task: &str,
	command: &[String],
	served: Option<Served>,
) -> Result<Vec<String>> {
	let ctx = link.ctx();
	let thread_dir = task_dir(&spot.project.id, task);
	std::fs::create_dir_all(&thread_dir)?;
	let agent_dir = omp_agent_dir(None);
	std::fs::create_dir_all(&agent_dir)?;
	let agent_run = omp_config_root().join("run");
	std::fs::create_dir_all(&agent_run)?;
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
		agent_run,
		served,
		bridge_dir,
		runtime_dir: crate::shared::env::var_nonempty("XDG_RUNTIME_DIR").map(Into::into),
	};
	let jocasta: Vec<String> = self_command(None).iter().map(|word| word.display().to_string()).collect();
	Ok(bwrap_argv(&places, &inside_argv(&jocasta, &socket, command)))
}
