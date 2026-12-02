//! Sketches (0756): `jocasta try <project> "<what if>" [--n 1..3]` and the boss's `sketch_start`. A sketch is a thread
//! of kind `sketch` on branch `sketch/<slug>`: no plan mode and no review, on his `smol` role (`config/sketch.yml`),
//! capped at `sketch.maxCostUsd`, fenced and counted by the running limit as any thread. Finish refuses it
//! (`finish.rs`); `jocasta try graduate <sketch>` starts a proper thread from it. After `sketch.keepDays` the refresh
//! tick removes its worktree and branch (`sketch_removed`). The weekly brief counts them.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::{Value, json};

use crate::frontier::server::allow::Confirmation;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::journal::About;
use crate::frontier::server::pending::ThreadKind;
use crate::frontier::server::task_file::{CloseFacts, CloseHow, TaskRecord, close_task, project_tasks, save_task};
use crate::frontier::server::thread_start::StartOptions;
use crate::frontier::server::tools::{Args, Tools};
use crate::frontier::server::wording::{Door, asker, brief_title};
use crate::frontier::server::worktrees::{GIT_MS, force_remove_checkout, git_out};
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};
use crate::shared::git::{GitOptions, git_async};
use crate::shared::projects::Project;
use crate::shared::settings::{read_sketch_keep_days, read_sketch_max_cost_usd};

const DAY_MS: f64 = 24.0 * 3_600_000.0;
/// How often the refresh tick looks for sketches past their days.
const SWEEP_MS: i64 = 10 * 60_000;
/// The state a removed sketch's record is left in, so it is removed once.
const REMOVED_STATE: &str = "sketch removed";
/// What each of several sketches of one idea is told besides it.
const OWN_WAY: &str = "take your own approach; the others try theirs.";

/// The titles of `n` sketches of `title`: the title itself for one, `<title> (k of n)` for several.
pub fn sketch_titles(title: &str, n: u8) -> Vec<String> {
	if n <= 1 {
		return vec![title.to_owned()];
	}
	(1..=n).map(|k| format!("{title} ({k} of {n})")).collect()
}

/// Sketch `k` of `n`'s brief: the idea, and with several, that it takes its own way.
pub fn sketch_brief(what_if: &str, k: u8, n: u8) -> String {
	if n <= 1 { what_if.to_owned() } else { format!("{what_if}\n\nSketch {k} of {n}: {OWN_WAY}") }
}

/// The idea of a sketch's brief, without the line [`sketch_brief`] adds for one of several.
pub fn idea_of(brief: &str) -> &str {
	match brief.rsplit_once("\n\nSketch ") {
		Some((idea, rest)) if rest.ends_with(OWN_WAY) => idea,
		_ => brief,
	}
}

/// A sketch's title without the ` (k of n)` [`sketch_titles`] adds.
pub fn title_of(title: &str) -> &str {
	match title.rsplit_once(" (") {
		Some((base, rest)) if rest.ends_with(')') && rest.contains(" of ") => base,
		_ => title,
	}
}

/// The brief of the thread a sketch graduates into: its idea, then where to start from.
pub fn graduate_brief(brief: &str, branch: &str) -> String {
	format!("{}\n\nStart from sketch {branch}: read its diff and build it properly.", idea_of(brief).trim_end())
}

/// `n` as given: absent is 1, else a whole number from 1 to 3; anything else is a refusal named by `prefix`.
pub fn count_of(value: Option<&Value>, prefix: &str) -> Result<u8> {
	let Some(value) = value.filter(|value| !value.is_null()) else { return Ok(1) };
	value
		.as_u64()
		.and_then(|n| u8::try_from(n).ok())
		.filter(|n| (1..=3).contains(n))
		.ok_or_else(|| Error::user(format!("{prefix}: n is 1, 2 or 3.")))
}

/// Whether `record` is a sketch past `keep_ms` at `now` that is not removed yet.
pub fn due(record: &TaskRecord, now: i64, keep_ms: i64) -> bool {
	record.kind == Some(ThreadKind::Sketch) && now - record.created_at >= keep_ms && record.state != REMOVED_STATE
}

/// The week's sketches in `records`: how many were made in `from..to`, how many of those graduated, and their cost.
pub fn sketch_week<'a>(records: impl IntoIterator<Item = &'a TaskRecord>, from: i64, to: i64) -> (usize, usize, f64) {
	records
		.into_iter()
		.filter(|record| record.kind == Some(ThreadKind::Sketch) && (from..to).contains(&record.created_at))
		.fold((0, 0, 0.0), |(made, graduated, cost), record| {
			(made + 1, graduated + usize::from(record.graduated_at.is_some()), cost + record.spend.unwrap_or(0.0))
		})
}

/// The weekly brief's fact: `<n> made, <m> graduated, $<x>`.
pub fn sketch_fact((made, graduated, cost): (usize, usize, f64)) -> String {
	format!("{made} made, {graduated} graduated, ${cost:.2}")
}

impl Tools {
	/// `sketch_start` and, after his Allow, `jocasta try`: `n` sketches of one idea, each through the normal start.
	pub(crate) async fn sketch_tool(&self, args: &Args<'_>, door: Door) -> Result<String> {
		let prefix = if door == Door::Cli { "jocasta try" } else { "sketch_start" };
		let project = args.text("project")?;
		let what_if = args.text("what_if")?;
		let n = count_of(args.count("n").as_ref(), prefix)?;
		let mut said = Vec::new();
		for (k, title) in (1..=n).zip(sketch_titles(&brief_title(&what_if), n)) {
			let options = StartOptions { kind: Some(ThreadKind::Sketch), ..StartOptions::new(door) };
			let started = self.c.starts.start_with(&project, &title, &sketch_brief(&what_if, k, n), options).await?;
			said.push(started.text);
		}
		Ok(said.join("\n"))
	}

	/// `jocasta try` (0756): his Allow first, since a sketch has no plan to wait at and spends at once (0741's rule).
	pub(crate) async fn sketch_word(&self, args: &Args<'_>) -> Result<String> {
		self.c.places.sync().await;
		let project = self.c.places.find(&args.text("project")?)?;
		let what_if = args.text("what_if")?;
		let n = count_of(args.count("n").as_ref(), "jocasta try")?;
		let many = if n == 1 { "a sketch".to_owned() } else { format!("{n} sketches") };
		let cap = read_sketch_max_cost_usd();
		let ask = Confirmation {
			message: format!("Start {many} of \"{}\" in {}?", brief_title(&what_if), project.name),
			detail: format!(
				"{} asks to try an idea with no plan and no review, up to ${cap} each:\n\n{}",
				asker(Door::Cli, "try"),
				what_if.trim()
			),
		};
		self.c.allow.ask(&ask, "no sketch was started", Door::Cli).await?;
		self.sketch_tool(args, Door::Cli).await
	}

	/// `jocasta try graduate <sketch>` (0756): a thread from an open sketch, in its project, with its idea and where to
	/// start from; it plans first, as any thread his words start. The sketch stays until its days are up.
	pub(crate) async fn graduate_word(&self, args: &Args<'_>) -> Result<String> {
		let sketch = self.c.threads.find(&args.text("thread")?)?;
		let (project, title, brief, branch, is_sketch) = sketch.with(|t| {
			let task = t.task.as_ref();
			(
				t.project.name.clone(),
				t.title.clone(),
				task.map(|task| task.brief.clone()).unwrap_or_default(),
				t.branch.clone(),
				task.is_some_and(|task| task.kind == Some(ThreadKind::Sketch)),
			)
		});
		if !is_sketch {
			return Err(Error::user(format!("jocasta try graduate: {title} isn't a sketch; only a sketch graduates.")));
		}
		let options = StartOptions::new(Door::Cli);
		let started =
			self.c.starts.start_with(&project, title_of(&title), &graduate_brief(&brief, &branch), options).await?;
		sketch.with(|t| {
			if let Some(task) = t.task.as_mut() {
				task.graduated_at = Some(now_ms());
			}
		});
		self.c.status.write_task(&sketch);
		Ok(format!("Graduated {title}. {}", started.text))
	}
}

/// When the sweep last ran.
static SWEPT_AT: AtomicI64 = AtomicI64::new(0);

/// The refresh tick's step: [`remove_old`] at most every 10 minutes.
pub async fn tick(c: &Arc<ServiceContext>) -> Result<()> {
	let now = now_ms();
	if now - SWEPT_AT.load(Ordering::Relaxed) < SWEEP_MS {
		return Ok(());
	}
	SWEPT_AT.store(now, Ordering::Relaxed);
	remove_old(c).await
}

/// Every sketch older than `sketch.keepDays`, open or closed: its workspace closed, its worktree and branch removed,
/// its record closed as removed, and a `sketch_removed {branch, days}` journal line. What couldn't go is said once in
/// the log and tried again on the next sweep.
pub async fn remove_old(c: &Arc<ServiceContext>) -> Result<()> {
	#[allow(clippy::cast_possible_truncation)]
	let keep_ms = (read_sketch_keep_days() * DAY_MS) as i64;
	let now = c.day.now_ms();
	for project in c.places.listed() {
		for record in project_tasks(&project.id).into_iter().filter(|record| due(record, now, keep_ms)) {
			let open = c
				.threads
				.entries()
				.into_iter()
				.map(|(_, thread)| thread)
				.find(|thread| thread.with(|t| t.task.as_ref().is_some_and(|task| task.id == record.id)));
			let stays = match open {
				Some(thread) => c.finisher.remove_sketch(&thread).await?,
				None => remove_closed(&project, &record).await,
			};
			if let Some(stays) = stays {
				c.warn(format!("the sketch {} of {} isn't removed yet: {stays}", record.title, project.name));
				continue;
			}
			removed(&project, &record.id)?;
			let days = (now - record.created_at) / 86_400_000;
			let about = About { project: &project.id, thread: Some(&record.id) };
			c.journal.append("sketch_removed", about, json!({ "branch": record.branch, "days": days }));
		}
	}
	Ok(())
}

/// A sketch no open thread holds: its folder removed whatever it holds, then its branch; why not, when something stays.
async fn remove_closed(project: &Project, record: &TaskRecord) -> Option<String> {
	let path = Path::new(&record.path);
	if !record.path.is_empty()
		&& path.exists()
		&& let Some(failed) = force_remove_checkout(&project.main_path, path).await
	{
		return Some(failed);
	}
	let reference = format!("refs/heads/{}", record.branch);
	let exists = git_out(&project.main_path, &["rev-parse", "--verify", "-q", &reference]).await.ok().flatten();
	if record.branch.is_empty() || exists.is_none_or(|found| found.is_empty()) {
		return None;
	}
	match git_async(&project.main_path, &["branch", "-D", &record.branch], GIT_MS, GitOptions::default()).await {
		Ok(run) if run.code == Some(0) => None,
		Ok(run) => Some(format!("its branch {} couldn't be deleted ({})", record.branch, run.stderr.trim())),
		Err(error) => Some(error.to_string()),
	}
}

/// The removed sketch's record, read again: closed as removed (a record closed before keeps its close) and marked so
/// the sweep leaves it.
fn removed(project: &Project, id: &str) -> Result<()> {
	let Some(mut record) = project_tasks(&project.id).into_iter().find(|record| record.id == id) else { return Ok(()) };
	let mut failed = None;
	close_task(&mut record, CloseFacts { how: CloseHow::Removed, commit: None }, |error| failed = Some(error), None);
	if let Some(error) = failed {
		return Err(error);
	}
	record.state = REMOVED_STATE.to_owned();
	save_task(&record)
}

#[cfg(test)]
#[path = "sketches_tests.rs"]
mod tests;
