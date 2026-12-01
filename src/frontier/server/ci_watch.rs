//! Delivered results (0734): after a thread's pane pushes a branch to a GitHub remote, the service asks `gh run list` for
//! that branch every minute (on the refresh tick, for at most an hour) and, when the run has concluded, sends the thread
//! one prompt with the conclusion and, for a failure, the failing jobs and the end of their log. The thread is told what
//! happened; it doesn't poll. A watch ends with its conclusion, its hour, or its thread.
//!
//! Only GitHub remotes: Azure DevOps and other hosts are not watched. A PR Jocasta opens itself closes its thread at
//! once, so no one is left to tell; the PR's own CI shows on the dock (0668). A pull request an agent opens in its pane
//! goes through the push, and is watched like any push.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::frontier::server::bridge::Deliver;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::thread::ThreadRef;
use crate::frontier::server::wording::fence_external;
use crate::shared::log::{LogLevel, log};
use crate::shared::pathkey::same_dir;

/// How long a watch waits before it asks `gh` again.
const ASK_EVERY_MS: i64 = 60_000;
/// How long a watch lasts.
const WATCH_FOR_MS: i64 = 60 * 60_000;
/// How many lines of a failing run's log the prompt carries.
const LOG_LINES: usize = 40;

/// One branch pushed from a thread's worktree.
#[derive(Clone)]
struct Watch {
	/// The worktree the push ran in (and `gh` runs in).
	path: PathBuf,
	branch: String,
	/// The pushed commit: only a run on it counts.
	sha: String,
	started: i64,
	next_at: i64,
}

/// What one ask came to.
enum Asked {
	/// No run on the pushed commit yet, or it is still running, or gh didn't answer: ask again in a minute.
	Waiting,
	/// gh isn't installed: nothing to ask.
	NoGh,
	/// The run concluded: its id and conclusion.
	Concluded(u64, String),
}

/// The pushes being watched.
#[derive(Default)]
pub struct CiWatch {
	watches: Mutex<Vec<Watch>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The run `gh run list --json status,conclusion,databaseId,headSha --limit 1` printed, when it is the pushed commit's and
/// has concluded: its id and conclusion.
fn concluded(text: &str, sha: &str) -> Option<(u64, String)> {
	let runs: Value = serde_json::from_str(text).ok()?;
	let run = runs.as_array()?.first()?;
	let head = run.get("headSha").and_then(Value::as_str).unwrap_or_default();
	if !head.is_empty() && !head.starts_with(sha) && !sha.starts_with(head) {
		return None;
	}
	if run.get("status").and_then(Value::as_str) != Some("completed") {
		return None;
	}
	let conclusion = run.get("conclusion").and_then(Value::as_str).filter(|text| !text.is_empty()).unwrap_or("unknown");
	Some((run.get("databaseId")?.as_u64()?, conclusion.to_owned()))
}

/// The jobs named in `gh run view --log-failed`'s lines (`<job>\t<step>\t<text>`), each once, in order.
fn failing_jobs(log: &str) -> Vec<&str> {
	let mut jobs: Vec<&str> = Vec::new();
	for line in log.lines() {
		let Some((job, _)) = line.split_once('\t') else { continue };
		let job = job.trim();
		if !job.is_empty() && !jobs.contains(&job) {
			jobs.push(job);
		}
	}
	jobs
}

/// The prompt a thread gets at the run's conclusion; a failure carries its failing jobs and the end of the log as outside
/// text (`fence_external`).
fn prompt_text(branch: &str, conclusion: &str, failed_log: Option<&str>) -> String {
	let head = format!("CI for {branch}: {conclusion}.");
	let Some(log) = failed_log else { return head };
	let lines: Vec<&str> = log.lines().collect();
	let tail = lines[lines.len().saturating_sub(LOG_LINES)..].join("\n");
	let jobs = failing_jobs(log);
	let named = if jobs.is_empty() { String::new() } else { format!("\nFailing jobs: {}", jobs.join(", ")) };
	format!("{head}{named}\nThe end of the failing log:\n{}", fence_external("ci-log", &tail, LOG_LINES))
}

impl CiWatch {
	/// `branch`, pushed at `sha` from `thread`'s worktree, is watched from `now`; a push of the same branch from the same
	/// worktree starts its watch again.
	pub fn watch(&self, thread: &ThreadRef, branch: &str, sha: &str, now: i64) {
		let path = thread.with(|t| t.path.clone());
		let mut watches = locked(&self.watches);
		watches.retain(|watch| !(same_dir(&watch.path, &path) && watch.branch == branch));
		watches.push(Watch {
			path,
			branch: branch.to_owned(),
			sha: sha.to_owned(),
			started: now,
			next_at: now + ASK_EVERY_MS,
		});
	}

	/// How many watches are open.
	pub fn open(&self) -> usize {
		locked(&self.watches).len()
	}

	fn end(&self, path: &Path, branch: &str) {
		locked(&self.watches).retain(|watch| !(same_dir(&watch.path, path) && watch.branch == branch));
	}

	/// The watches due now, asked again a minute from now at the soonest; those past their hour end.
	fn due(&self, now: i64) -> Vec<Watch> {
		let mut watches = locked(&self.watches);
		watches.retain(|watch| now - watch.started < WATCH_FOR_MS || now < watch.started);
		let mut due = Vec::new();
		for watch in watches.iter_mut().filter(|watch| watch.next_at <= now) {
			watch.next_at = now + ASK_EVERY_MS;
			due.push(watch.clone());
		}
		due
	}

	async fn ask(&self, c: &ServiceContext, watch: &Watch) -> Asked {
		let args = [
			"run",
			"list",
			"--branch",
			&watch.branch,
			"--json",
			"status,conclusion,databaseId,headSha",
			"--limit",
			"1",
		];
		match c.finisher.gh(&args, &watch.path).await {
			None => Asked::NoGh,
			Some(run) if run.code == Some(0) => concluded(&run.out, &watch.sha)
				.map_or(Asked::Waiting, |(id, conclusion)| Asked::Concluded(id, conclusion)),
			Some(_) => Asked::Waiting,
		}
	}

	/// Asks about each watch that is due; a concluded run is told to its thread once, journaled as `ci`
	/// `{branch, conclusion}` and ends its watch. Called on the refresh tick.
	pub async fn tick(&self, c: &ServiceContext) {
		for watch in self.due(c.day.now_ms()) {
			let Some(thread) =
				c.threads.all().into_iter().find(|thread| same_dir(&thread.with(|t| t.path.clone()), &watch.path))
			else {
				self.end(&watch.path, &watch.branch);
				continue;
			};
			match self.ask(c, &watch).await {
				Asked::Waiting => {}
				Asked::NoGh => self.end(&watch.path, &watch.branch),
				Asked::Concluded(id, conclusion) => {
					if self.tell(c, &thread, &watch, (id, &conclusion)).await {
						self.end(&watch.path, &watch.branch);
					}
				}
			}
		}
	}

	/// The one prompt of a concluded run; whether the thread took it (when not, the next ask tries again).
	async fn tell(&self, c: &ServiceContext, thread: &ThreadRef, watch: &Watch, run: (u64, &str)) -> bool {
		let (id, conclusion) = run;
		let failed = if conclusion == "success" || conclusion == "skipped" || conclusion == "neutral" {
			None
		} else {
			let id = id.to_string();
			let run = c.finisher.gh(&["run", "view", &id, "--log-failed"], &watch.path).await;
			Some(run.filter(|run| run.code == Some(0)).map(|run| run.out).unwrap_or_default())
		};
		let log_text = failed.as_deref().filter(|log| !log.is_empty());
		let text = prompt_text(&watch.branch, conclusion, log_text);
		// The log is outside text (0742): from now the thread reads it, before a wake launches its omp again.
		if log_text.is_some()
			&& let Some((project, task)) =
				thread.with(|t| t.task.as_ref().map(|task| (t.project.id.clone(), task.id.clone())))
		{
			c.fences.handed_outside(&project, &task);
		}
		if let Err(error) = c.sleep.wake_thread(thread).await {
			log(LogLevel::Warn, "ci", &format!("couldn't wake the thread on {}: {error}", watch.branch), None);
		}
		let pane = thread.with(|t| t.pane_id.clone());
		if let Err(error) = c.bridge.prompt(&pane, c.bridge.seal(&text), Deliver::FollowUp).await {
			log(LogLevel::Warn, "ci", &format!("the CI result of {} wasn't delivered: {error}", watch.branch), None);
			return false;
		}
		thread.with(|t| c.journal.thread("ci", t, json!({ "branch": watch.branch, "conclusion": conclusion })));
		true
	}
}

#[cfg(test)]
#[path = "ci_watch_tests.rs"]
mod tests;
