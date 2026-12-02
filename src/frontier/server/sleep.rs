//! Panes that sleep (0676): a project's omp that has idled for `service.paneIdleMinutes`, or a thread's omp that has
//! reported and awaits his review, ends; its pane becomes a sleeping pane the shell draws, running nothing (0689), and
//! a key, a `thread_send`, a review fix or a finish brings the same session back with `--restore`.
//!
//! The pane id changes with every respawn, so the sleeper's and the wake's registry updates run under one claim of the
//! pane (`busy`), which keeps the refresh tick from reading the gap as a crash (`omp_ended`) or a closed thread.
//!
//! Frozen threads (0743, Linux): with `threads.idle: freeze`, a thread the rule would put to sleep whose omp runs in a
//! live scope (0730), on a machine with swap, is frozen instead: its scope's processes stop where they are and their
//! memory goes out to swap. The pane keeps its id and its omp; it counts as `busy` while frozen, so its silence is no
//! crash. Every wake thaws it first; frozen past `threads.frozenMaxMinutes`, it is thawed and put to sleep.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use serde_json::json;

use crate::frontier::server::context::{Link, ServiceContext};
use crate::frontier::server::fences::CGROUP_ROOT;
use crate::frontier::server::journal::About;
use crate::frontier::server::pane_launch::Respawn;
use crate::frontier::server::pending::Priority;
use crate::frontier::server::surface::{PaneInfo, SurfaceSnapshot};
use crate::frontier::server::thread::{Phase, ThreadRef, subject};
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};
use crate::shared::fence::{freezable, freeze, reclaim, swap_present, thaw};
use crate::shared::pollers::machine::available_memory_bytes;
use crate::shared::proctree::{OmpProcesses, end_processes, omp_processes, process_id_of};
use crate::shared::settings::{
	ThreadIdle, read_check_reserve_gb, read_frozen_max_minutes, read_pane_idle_minutes, read_thread_idle,
};

#[cfg(test)]
#[path = "sleep_tests.rs"]
mod tests;

/// How long the omp that was asked to shut down is waited for before its process tree is ended.
const SHUTDOWN_WAIT_MS: u64 = 10_000;
/// How long a second wake of a pane waits for the first one to finish.
const WAKE_WAIT_MS: u64 = 30_000;

/// A pane under way to sleep or wake: its ids are `busy` until this is dropped.
pub struct Claim<'a> {
	sleeps: &'a PaneSleeps,
	ids: Vec<String>,
}

impl Claim<'_> {
	/// The pane has a new id (every respawn gives one): it is claimed too.
	fn also(&mut self, pane_id: &str) {
		self.sleeps.busy_set().insert(pane_id.to_owned());
		self.ids.push(pane_id.to_owned());
	}
}

impl Drop for Claim<'_> {
	fn drop(&mut self) {
		let mut busy = self.sleeps.busy_set();
		for id in &self.ids {
			busy.remove(id);
		}
	}
}

/// A pane the sleep rule may put to sleep.
struct Candidate {
	pane_id: String,
	/// Since when its omp has been idle (epoch ms).
	idle_since: i64,
	/// A thread that has reported and awaits his review sleeps at once, not after the idle minutes.
	at_once: bool,
	focused: bool,
	/// A thread started `whenever` (0744): memory pressure puts it to sleep before any other.
	whenever: bool,
}

/// A thread's scope cgroup by project id and task id.
pub type ScopeGroup = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// Where the freeze (0743) reads and writes, and what it was told to do; the machine's own and the settings by default.
#[derive(Clone)]
pub struct FreezeHost {
	/// The cgroup file system's root.
	pub cgroup_root: PathBuf,
	/// `/proc`, whose `swaps` says whether the machine has swap.
	pub proc_root: PathBuf,
	/// `threads.idle`; the setting when `None`.
	pub idle: Option<ThreadIdle>,
	/// `threads.frozenMaxMinutes`; the setting when `None`.
	pub frozen_max_minutes: Option<f64>,
	/// A thread's scope cgroup; `Fences::control_group` when `None`.
	pub group: Option<ScopeGroup>,
}

impl Default for FreezeHost {
	fn default() -> Self {
		Self {
			cgroup_root: PathBuf::from(CGROUP_ROOT),
			proc_root: PathBuf::from("/proc"),
			idle: None,
			frozen_max_minutes: None,
			group: None,
		}
	}
}

/// What the sleep rule does to a pane that is due (0743).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rest {
	/// Its omp ends and the pane shows the sleeper (0676).
	Sleep,
	/// Its scope, the cgroup named, is frozen.
	Freeze(String),
}

/// The decision: a thread's pane is frozen when `threads.idle` is `freeze`, its scope's cgroup can be frozen (`group`,
/// none without a live scope) and the machine has swap; anything else sleeps.
pub fn rest_for(idle: ThreadIdle, group: Option<String>, swap: bool) -> Rest {
	match (idle, group, swap) {
		(ThreadIdle::Freeze, Some(group), true) => Rest::Freeze(group),
		_ => Rest::Sleep,
	}
}

/// Whether a due pane may be frozen (the sleep rule) or only sleeps (one thawed past `threads.frozenMaxMinutes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum May {
	Freeze,
	OnlySleep,
}

/// A frozen pane: its scope's cgroup and since when.
struct Frozen {
	group: String,
	since_ms: i64,
}

/// Puts panes to sleep and wakes them (0676), freezes and thaws them (0743); the panes under way, and the frozen ones,
/// are `busy`.
pub struct PaneSleeps {
	link: Link,
	busy: Mutex<HashSet<String>>,
	frozen: Mutex<HashMap<String, Frozen>>,
}

impl PaneSleeps {
	/// The sleep rule's state for the context behind `link`.
	pub fn new(link: Link) -> Self {
		Self { link, busy: Mutex::new(HashSet::new()), frozen: Mutex::new(HashMap::new()) }
	}

	fn busy_set(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
		self.busy.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn frozen_set(&self) -> std::sync::MutexGuard<'_, HashMap<String, Frozen>> {
		self.frozen.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Whether `pane_id` is being put to sleep or woken now, or is frozen (0743).
	pub fn busy(&self, pane_id: &str) -> bool {
		self.busy_set().contains(pane_id) || self.frozen(pane_id)
	}

	/// Whether `pane_id`'s processes are frozen (0743).
	pub fn frozen(&self, pane_id: &str) -> bool {
		let frozen = self.frozen_set();
		frozen.contains_key(pane_id)
	}

	pub(crate) fn claim(&self, pane_id: &str) -> Option<Claim<'_>> {
		self.busy_set().insert(pane_id.to_owned()).then(|| Claim { sleeps: self, ids: vec![pane_id.to_owned()] })
	}

	fn host(&self, c: &ServiceContext) -> FreezeHost {
		c.options.freeze.clone().unwrap_or_default()
	}

	/// What the rule does to `thread`'s pane (a project pane always sleeps): [`rest_for`] over the setting, the
	/// thread's live scope and the machine's swap.
	fn rest_of(&self, c: &ServiceContext, thread: Option<&ThreadRef>) -> Rest {
		let Some(thread) = thread else { return Rest::Sleep };
		let host = self.host(c);
		let idle = host.idle.unwrap_or_else(read_thread_idle);
		if idle == ThreadIdle::Sleep {
			return Rest::Sleep;
		}
		let group = thread
			.with(|t| t.task.as_ref().map(|task| (t.project.id.clone(), task.id.clone())))
			.and_then(|(project, task)| match &host.group {
				Some(group) => group(&project, &task),
				None => c.fences.control_group(&project, &task),
			})
			.filter(|group| freezable(&host.cgroup_root, group));
		rest_for(idle, group, swap_present(&host.proc_root))
	}

	/// What a pane's omp reports as idle enough to end: its turn ended with nothing running, no dialog of omp's open,
	/// and it said it can report running jobs (0684: without `jobs`, a pane never sleeps by itself). `Some(since)`.
	fn idle_since(&self, c: &ServiceContext, pane_id: &str) -> Option<i64> {
		let agent = c.bridge.agent(pane_id)?;
		let idle = agent.idle_reported && !agent.working && !agent.input_open && agent.jobs == Some(0);
		(idle && c.bridge.can(pane_id, "jobs")).then_some(agent.active_at)
	}

	/// The sleep rule, on the refresh tick (0676): project panes idle for `service.paneIdleMinutes` sleep; a thread
	/// that has reported sleeps at once; and while the machine's free memory is under `checks.memoryReserveGb` one more
	/// idle pane sleeps per tick: a `whenever` thread's first (0744), else the longest idle. The boss never sleeps, an
	/// omp at work is never ended, and neither is the pane he has focused (he may be reading it, or typing a prompt omp
	/// hasn't been sent): a thread that reported sleeps once he looks elsewhere.
	pub async fn tick(&self, snapshot: &SurfaceSnapshot) -> Result<()> {
		let c = self.link.ctx();
		if c.stopping() {
			return Ok(());
		}
		// A question of Jocasta's waits for him (an Allow box; they carry no pane, so any one counts): nothing sleeps,
		// by the idle limit or by memory, until it is answered.
		if c.allow.open() > 0 {
			return Ok(());
		}
		self.tend_frozen(&c, snapshot).await;
		let minutes = c.options.pane_idle_minutes.unwrap_or_else(read_pane_idle_minutes);
		let boss_id = c.boss().map(|boss| boss.with(|boss| boss.pane_id.clone()));
		let mut candidates = Vec::new();
		for pane in &snapshot.panes {
			if let Some(candidate) = self.candidate(&c, pane, boss_id.as_deref()).await? {
				candidates.push(candidate);
			}
		}
		let now = now_ms();
		let due: Vec<String> = candidates
			.iter()
			.filter(|candidate| {
				!candidate.focused
					&& minutes > 0.0
					&& (candidate.at_once || (now - candidate.idle_since) as f64 >= minutes * 60_000.0)
			})
			.map(|candidate| candidate.pane_id.clone())
			.collect();
		for outcome in join_all(due.iter().map(|pane_id| self.sleep(pane_id))).await {
			if let Err(error) = outcome {
				c.warn(format!("a pane didn't go to sleep: {error}"));
			}
		}
		if !self.short_of_memory(&c) {
			return Ok(());
		}
		let squeezed = candidates
			.iter()
			.filter(|candidate| !candidate.focused && !due.contains(&candidate.pane_id))
			.min_by_key(|candidate| (!candidate.whenever, candidate.idle_since));
		if let Some(candidate) = squeezed {
			self.sleep(&candidate.pane_id).await?;
		}
		Ok(())
	}

	/// Whether free memory is under the check queue's reserve (`checks.memoryReserveGb`, 0 = off).
	fn short_of_memory(&self, c: &ServiceContext) -> bool {
		let reserve = read_check_reserve_gb();
		if reserve <= 0.0 {
			return false;
		}
		let available = match &c.options.available_memory {
			Some(read) => read(),
			None => available_memory_bytes(),
		};
		available.is_some_and(|bytes| (bytes as f64) < reserve * 1024.0 * 1024.0 * 1024.0)
	}

	async fn candidate(&self, c: &ServiceContext, pane: &PaneInfo, boss_id: Option<&str>) -> Result<Option<Candidate>> {
		let pane_id = pane.pane_id.as_str();
		if Some(pane_id) == boss_id
			|| !c.launched.has(pane_id)
			|| c.launched.asleep(pane_id)
			|| self.busy(pane_id)
			|| c.finishing(&pane.workspace_id).is_some()
			|| c.lifecycle.busy(pane_id)
		{
			return Ok(None);
		}
		let Some(idle_since) = self.idle_since(c, pane_id) else { return Ok(None) };
		let (at_once, whenever) = match c.threads.get(pane_id) {
			Some(thread) => {
				let (flagged, phase, planning, whenever) = thread.with(|t| {
					(
						t.sleep_when_idle,
						t.phase,
						t.plan.as_ref().is_some_and(|p| p.awaiting.as_deref().is_some_and(|text| !text.is_empty())),
						t.task.as_ref().is_some_and(|task| task.priority == Some(Priority::Whenever)),
					)
				});
				// Its handoff is written (a thread in its Handoff phase counts once the session holds the entry).
				let handed = match phase {
					Phase::Task => true,
					Phase::Handoff => c.lifecycle.handed_off(&thread).await,
					Phase::Review | Phase::Finish => false,
				};
				if !flagged || planning || !handed {
					return Ok(None);
				}
				(true, whenever)
			}
			None => {
				let Some(cwd) = pane.cwd.as_deref().filter(|cwd| !cwd.as_os_str().is_empty()) else { return Ok(None) };
				if c.places.project_pane_at(cwd)?.is_none() {
					return Ok(None);
				}
				(false, false)
			}
		};
		Ok(Some(Candidate { pane_id: pane_id.to_owned(), idle_since, at_once, focused: pane.focused, whenever }))
	}

	/// Where `pane_id` runs (its folder), the words its sleeper shows, and its thread when it is one's.
	fn place_of(&self, c: &ServiceContext, pane_id: &str) -> Result<(PathBuf, String, Option<ThreadRef>)> {
		if let Some(thread) = c.threads.get(pane_id) {
			let (path, name) = thread.with(|t| (t.path.clone(), subject(t)));
			return Ok((path, format!("{name} · asleep"), Some(thread)));
		}
		let cwd = c
			.launched
			.cwd_of(pane_id)
			.map(PathBuf::from)
			.ok_or_else(|| Error::other(format!("{pane_id} isn't Jocasta's")))?;
		let name = c.places.project_pane_at(&cwd)?.map_or_else(
			|| cwd.file_name().map_or_else(|| "project".to_owned(), |name| name.to_string_lossy().into_owned()),
			|project| project.name,
		);
		Ok((cwd, format!("{name} · asleep"), None))
	}

	/// Puts the omp in `pane_id` to sleep: its session is kept, its omp asked to end (its process tree ended when it
	/// can't be asked, 0684, or didn't go within 10 s), what it left ended, and the pane starts the sleeper. A thread
	/// the setting and the machine allow is frozen instead (0743).
	pub async fn sleep(&self, pane_id: &str) -> Result<()> {
		self.rest(pane_id, May::Freeze).await
	}

	/// One sleep check now, on a fresh snapshot, once the state changes being handled are done: a thread that just
	/// became due (its review ready and its handoff written or refused) sleeps at once (0676), not at the next full
	/// refresh up to a minute later.
	pub async fn now(&self) -> Result<()> {
		let c = self.link.ctx();
		c.lifecycle.settled().await;
		let snapshot = c.herdr.snapshot().await?;
		self.tick(&snapshot).await
	}

	async fn rest(&self, pane_id: &str, may: May) -> Result<()> {
		let c = self.link.ctx();
		let Some(mut claim) = self.claim(pane_id) else { return Ok(()) };
		if c.launched.asleep(pane_id) || self.frozen(pane_id) {
			return Ok(());
		}
		let (cwd, text, thread) = self.place_of(&c, pane_id)?;
		if may == May::Freeze
			&& let (Rest::Freeze(group), Some(thread)) = (self.rest_of(&c, thread.as_ref()), thread.as_ref())
		{
			match self.freeze_pane(&c, pane_id, &group, thread).await {
				Ok(()) => return Ok(()),
				Err(error) => c.warn(format!("{pane_id} wasn't frozen, so it sleeps: {error}")),
			}
		}
		// A thread's session is the one herdr's integration reported (it follows a handoff); a project's, the one its
		// omp said last.
		let session = thread
			.as_ref()
			.and_then(|thread| thread.with(|t| t.session_path.clone()))
			.map(|path| path.display().to_string())
			.or_else(|| c.bridge.session(pane_id))
			.or_else(|| c.launched.paused(pane_id));
		let processes = self.processes_of(&c, pane_id, thread.as_ref()).await;
		// Its omp's clean end would otherwise close the tab the sleeper is started in.
		c.herdr.keep_on_exit(pane_id);
		self.end_omp(&c, pane_id, processes).await;
		let new_pane = c.panes.respawn_asleep(pane_id, &cwd, &text, session.as_deref()).await?;
		claim.also(&new_pane);
		Self::journal(&c, "slept", &cwd, thread.as_ref(), json!({ "pane": new_pane }));
		if let Some(thread) = thread {
			c.threads.drop_pane(pane_id);
			thread.with(|t| {
				t.pane_id = new_pane.clone();
				t.state = crate::frontier::server::surface::AgentState::Unknown;
				t.host = None;
				t.omp = None;
			});
			c.threads.add(thread);
		}
		// A sleeping thread isn't running: room for a start that waits (0687).
		c.pending.tick_soon();
		Ok(())
	}

	/// Freezes the thread's scope (`1` into `cgroup.freeze`), then asks its memory back (`memory.reclaim`), and journals
	/// `frozen {before_mb, after_mb, pane}` (0743). The pane is marked so his first key in it asks for the wake.
	async fn freeze_pane(&self, c: &ServiceContext, pane_id: &str, group: &str, thread: &ThreadRef) -> Result<()> {
		let (root, named) = (self.host(c).cgroup_root, group.to_owned());
		// A reclaim of hundreds of megabytes takes the kernel a while: not on the runtime's threads.
		let (before, after) = tokio::task::spawn_blocking(move || {
			freeze(&root, &named)?;
			Ok::<_, std::io::Error>(reclaim(&root, &named).unwrap_or_default())
		})
		.await
		.map_err(|error| Error::other(format!("the freeze didn't run: {error}")))?
		.map_err(|error| Error::other(format!("{group} wasn't frozen: {error}")))?;
		self.frozen_set().insert(pane_id.to_owned(), Frozen { group: group.to_owned(), since_ms: now_ms() });
		c.herdr.mark_frozen(pane_id, c.launched.key_of(pane_id).as_deref());
		let fields = json!({ "before_mb": megabytes(before), "after_mb": megabytes(after), "pane": pane_id });
		thread.with(|t| c.journal.thread("frozen", t, fields));
		// A frozen thread isn't running: room for a start that waits (0687), as a sleeping one.
		c.pending.tick_soon();
		Ok(())
	}

	/// Thaws `pane_id` when it is frozen (`0` into its scope's `cgroup.freeze`); with `thread`, journals `woke {from:
	/// "frozen", ms}`. Whether it was frozen.
	fn thaw_pane(&self, c: &ServiceContext, pane_id: &str, thread: Option<&ThreadRef>) -> bool {
		let Some(frozen) = self.frozen_set().remove(pane_id) else { return false };
		let started = Instant::now();
		if let Err(error) = thaw(&self.host(c).cgroup_root, &frozen.group) {
			c.warn(format!("{pane_id}'s scope {} wasn't thawed: {error}", frozen.group));
		}
		c.herdr.mark_frozen(pane_id, None);
		let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
		if let Some(thread) = thread {
			thread.with(|t| c.journal.thread("woke", t, json!({ "from": "frozen", "ms": ms })));
		}
		true
	}

	/// Every frozen scope thawed, with no journal line: the service is stopping, and a frozen process takes no signal but
	/// SIGKILL (0743).
	pub fn thaw_all(&self) {
		let root = self.host(&self.link.ctx()).cgroup_root;
		for (pane_id, frozen) in self.frozen_set().drain() {
			if let Err(error) = thaw(&root, &frozen.group) {
				crate::shared::log::log(
					crate::shared::log::LogLevel::Warn,
					"sleep",
					&format!("{pane_id}'s scope {} wasn't thawed: {error}", frozen.group),
					None,
				);
			}
		}
	}

	/// On the tick (0743): a frozen pane that is gone is thawed (what it left can end); one frozen longer than
	/// `threads.frozenMaxMinutes` is thawed and put to sleep.
	async fn tend_frozen(&self, c: &ServiceContext, snapshot: &SurfaceSnapshot) {
		let max_ms = self.host(c).frozen_max_minutes.unwrap_or_else(read_frozen_max_minutes) * 60_000.0;
		let now = now_ms();
		let (gone, due): (Vec<String>, Vec<String>) = {
			let frozen = self.frozen_set();
			let gone = frozen
				.keys()
				.filter(|pane_id| !snapshot.panes.iter().any(|pane| &pane.pane_id == *pane_id))
				.cloned()
				.collect();
			let due = frozen
				.iter()
				.filter(|(_, frozen)| (now - frozen.since_ms) as f64 >= max_ms)
				.map(|(pane_id, _)| pane_id.clone())
				.collect();
			(gone, due)
		};
		for pane_id in gone {
			self.thaw_pane(c, &pane_id, None);
		}
		for pane_id in due {
			if self.thaw_pane(c, &pane_id, None)
				&& let Err(error) = self.rest(&pane_id, May::OnlySleep).await
			{
				c.warn(format!("a thawed pane didn't go to sleep: {error}"));
			}
		}
	}

	/// What runs under the omp in `pane_id`: a thread's as it was remembered, else read from the pane's process now.
	async fn processes_of(
		&self,
		c: &ServiceContext,
		pane_id: &str,
		thread: Option<&ThreadRef>,
	) -> Option<OmpProcesses> {
		if let Some(known) =
			thread.and_then(|thread| thread.with(|t| t.omp.as_ref().and_then(|omp| omp.processes.clone())))
		{
			return Some(known);
		}
		let root = c.herdr.pane_root(pane_id, None).await.ok().flatten().and_then(process_id_of)?;
		omp_processes(&[root]).into_iter().next()
	}

	/// Asks the omp to end and waits for its pipe to close; one that can't be asked, or doesn't go, has its tree ended.
	/// Its leftovers (the memory workers it started) end after it (0490).
	async fn end_omp(&self, c: &ServiceContext, pane_id: &str, processes: Option<OmpProcesses>) {
		let asked = c.bridge.shutdown(pane_id).unwrap_or(false);
		let gone = asked && c.bridge.gone(pane_id, SHUTDOWN_WAIT_MS).await;
		if !gone && let Some(processes) = &processes {
			end_processes(&processes.tree, &[]).await;
		}
		if let Some(processes) = processes {
			c.omps.end(processes).await;
		}
	}

	/// Brings a sleeping thread's omp back with `--restore` (the session the pane kept), before anything is sent to it;
	/// a frozen one is thawed (0743). A thread that is awake only stops being due for sleep. Returns once the new pane
	/// runs omp; what is sent to it waits in the bridge for its hello.
	pub async fn wake_thread(&self, thread: &ThreadRef) -> Result<()> {
		let c = self.link.ctx();
		thread.with(|t| t.sleep_when_idle = false);
		let pane_id = thread.with(|t| t.pane_id.clone());
		if self.thaw_pane(&c, &pane_id, Some(thread)) {
			c.pending.tick_soon();
			return Ok(());
		}
		if !c.launched.asleep(&pane_id) && !self.busy(&pane_id) {
			return Ok(());
		}
		let Some(_claim) = self.claim_waiting(&pane_id).await else { return Ok(()) };
		let pane_id = thread.with(|t| t.pane_id.clone());
		// Frozen while this waited for the claim (a sleep under way chose the freeze): thawed now.
		if self.thaw_pane(&c, &pane_id, Some(thread)) {
			c.pending.tick_soon();
			return Ok(());
		}
		if !c.launched.asleep(&pane_id) {
			return Ok(());
		}
		c.lifecycle.relaunch(thread).await?;
		thread.with(|t| c.journal.thread("woke", t, json!({})));
		Ok(())
	}

	/// Brings a sleeping project pane's omp back (`--restore <session>`, `--continue` when none was kept).
	pub async fn wake_project(&self, pane_id: &str) -> Result<()> {
		let c = self.link.ctx();
		let Some(_claim) = self.claim_waiting(pane_id).await else { return Ok(()) };
		if !c.launched.asleep(pane_id) {
			return Ok(());
		}
		let (cwd, _, _) = self.place_of(&c, pane_id)?;
		let project = c
			.places
			.project_pane_at(&cwd)?
			.ok_or_else(|| Error::user(format!("{} isn't a project folder", cwd.display())))?;
		let restore = c.launched.paused(pane_id).map(PathBuf::from);
		let how = Respawn { cwd: &cwd, project_id: &project.id, env: None, restore: restore.as_deref(), thread: None };
		c.panes.respawn(pane_id, how).await?;
		Self::journal(&c, "woke", &cwd, None, json!({}));
		Ok(())
	}

	/// The journal's `slept` or `woke` (0688) with `fields`, for the thread, or the project at `cwd`.
	fn journal(c: &ServiceContext, kind: &str, cwd: &Path, thread: Option<&ThreadRef>, fields: serde_json::Value) {
		if let Some(thread) = thread {
			thread.with(|t| c.journal.thread(kind, t, fields));
		} else if let Ok(Some(project)) = c.places.project_pane_at(cwd) {
			c.journal.append(kind, About::project(&project.id), fields);
		}
	}

	/// A key was pressed in a sleeper, or in a frozen pane (its pane key, 0578): its omp starts again, or is thawed. A
	/// key for a pane that is awake, or not known, is nothing to do (the sleeper is gone with its pane).
	pub async fn wake_by_key(&self, key: &str) -> Result<String> {
		let c = self.link.ctx();
		let Some(pane_id) = c.launched.pane_of_key(Some(key)) else { return Ok("not asleep".to_owned()) };
		if !c.launched.asleep(&pane_id) && !self.frozen(&pane_id) {
			return Ok("not asleep".to_owned());
		}
		match c.threads.get(&pane_id) {
			Some(thread) => self.wake_thread(&thread).await?,
			None => self.wake_project(&pane_id).await?,
		}
		Ok("woke".to_owned())
	}

	/// A sleeper herdr restored as a plain shell (a restart): it starts the sleeper again, with the session it kept.
	pub async fn resleep(&self, pane_id: &str) -> Result<()> {
		let c = self.link.ctx();
		let Some(mut claim) = self.claim(pane_id) else { return Ok(()) };
		let (cwd, text, thread) = self.place_of(&c, pane_id)?;
		let session = c.launched.paused(pane_id);
		let new_pane = c.panes.respawn_asleep(pane_id, &cwd, &text, session.as_deref()).await?;
		claim.also(&new_pane);
		if let Some(thread) = thread {
			c.threads.drop_pane(pane_id);
			thread.with(|t| {
				t.pane_id = new_pane.clone();
				t.omp = None;
			});
			c.threads.add(thread);
		}
		Ok(())
	}

	/// The claim of `pane_id`, waiting for another wake or sleep of it to end first.
	async fn claim_waiting(&self, pane_id: &str) -> Option<Claim<'_>> {
		let mut waited = 0;
		loop {
			if let Some(claim) = self.claim(pane_id) {
				return Some(claim);
			}
			if waited >= WAKE_WAIT_MS {
				return None;
			}
			tokio::time::sleep(Duration::from_millis(50)).await;
			waited += 50;
		}
	}
}

/// Bytes as whole megabytes, for the journal.
fn megabytes(bytes: u64) -> u64 {
	(bytes + 524_288) / 1_048_576
}
