//! Take the wheel (0759): he pauses a thread to edit its worktree by hand and resumes it after. A pause asked while the
//! thread works or waits on him takes effect at its next turn end; on an idle thread, at once. Paused, the service keeps
//! the tree as a turn end does (0735), holds every prompt to the pane in the bridge, leaves what the turn's end would have
//! done until the resume, and opens the platform's bench on the worktree when the device file names one (0748). The
//! resume journals what he changed and tells the agent which files are his now.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::frontier::server::bridge::Deliver;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::thread::{Phase, Thread, ThreadRef, Wheel, is_idle, subject};
use crate::frontier::server::turns::{self, Change};
use crate::frontier::server::why::shell_word;
use crate::shared::errors::{Error, Result};
use crate::shared::log::{LogLevel, log};
use crate::shared::platform;

#[cfg(test)]
#[path = "wheel_tests.rs"]
mod tests;

/// How long the bench device may take to open its windows.
/// `jocasta thread pause` or `jocasta thread resume` (0759).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelWord {
	Pause,
	Resume,
}

/// When a pause takes effect: at once (the thread was idle, so its tree is kept here) or at its turn end (the turn end
/// kept it, and the end's own work waits for the resume).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PauseAt {
	Now,
	TurnEnd,
}

const BENCH_MS: i64 = 60_000;

/// What the agent is told at the resume when he edited `files` (0759).
pub fn told(files: &[String]) -> String {
	format!(
		"He edited these files by hand while you were paused: {}. Re-read them; don't undo his lines.",
		files.join(", ")
	)
}

/// The bench device's argv for a thread: `<command> <worktree> --brief thread-<task id>`, without `--brief` for a
/// thread with no task record (0748, 0759).
pub fn bench_argv(command: &[String], worktree: &Path, task_id: Option<&str>) -> Vec<String> {
	let mut argv = command.to_vec();
	argv.push(worktree.to_string_lossy().into_owned());
	if let Some(id) = task_id {
		argv.push("--brief".to_owned());
		argv.push(format!("thread-{id}"));
	}
	argv
}

/// How the commands name a thread when they tell him how to resume it.
fn resume_how(t: &Thread) -> String {
	format!("Ctrl+B Alt+W on its tab, or jocasta thread resume {}", shell_word(&t.title))
}

/// Pauses `thread` (his key, or `jocasta thread pause` after his Allow): at once when it is idle, else at its next turn
/// end. Refused outside its task phase.
pub async fn pause(c: &Arc<ServiceContext>, thread: &ThreadRef) -> Result<String> {
	let (name, wheel, phase, state, how) =
		thread.with(|t| (subject(t), t.wheel.clone(), t.phase, t.state, resume_how(t)));
	match wheel {
		Some(Wheel::Paused { .. }) => return Err(Error::user(format!("Pause: {name} is paused already; {how}."))),
		Some(Wheel::Asked) => return Ok(format!("{name} is paused at its next turn end already.")),
		None => {}
	}
	if phase != Phase::Task {
		return Err(Error::user(format!(
			"Pause: {name} is in its review, handoff or finish; pause it when it is back on its task."
		)));
	}
	if is_idle(state) {
		paused(c, thread, PauseAt::Now).await;
		return Ok(format!("Paused {name}: its worktree is yours. When you're done, {how}."));
	}
	thread.with(|t| t.wheel = Some(Wheel::Asked));
	Ok(format!("{name} is paused at its turn end; its worktree is yours then."))
}

/// A task turn's end, after its tree was kept: when a pause was asked, the thread is paused now and the end's own work
/// waits for the resume (`true`).
pub async fn at_turn_end(c: &Arc<ServiceContext>, thread: &ThreadRef) -> bool {
	if thread.with(|t| t.wheel != Some(Wheel::Asked)) {
		return false;
	}
	paused(c, thread, PauseAt::TurnEnd).await;
	true
}

/// Pauses `thread` now: the tree kept (0735), the pane held, `paused` journalled and the bench opened. `deferred` says
/// that a turn end's own work waits for the resume. Never fails: a tree git can't tell is compared as none.
async fn paused(c: &Arc<ServiceContext>, thread: &ThreadRef, at: PauseAt) {
	let deferred = at == PauseAt::TurnEnd;
	if at == PauseAt::Now {
		turns::turn_ended(c, thread).await;
	}
	let path = thread.with(|t| t.path.clone());
	let tree = c.checks.tree_key(&path).await.ok().flatten();
	let t = thread.with(|t| {
		t.wheel = Some(Wheel::Paused { tree: tree.clone(), deferred });
		t.clone()
	});
	c.bridge.holds().insert(t.pane_id.clone());
	c.journal.thread("paused", &t, json!({ "tree": tree }));
	open_bench(&t);
}

/// Starts the platform's bench device on the thread's worktree, when the device file names one; not waited for.
fn open_bench(t: &Thread) {
	let Some(device) = platform::current().and_then(|platform| platform.devices.bench.clone()) else { return };
	let argv = bench_argv(&device.command, &t.path, t.task.as_ref().map(|task| task.id.as_str()));
	tokio::task::spawn_blocking(move || {
		let Some(result) = platform::run_device(&argv, &[], None, BENCH_MS) else { return };
		if result.code != Some(0) {
			let end = if result.timed_out { "timed out".to_owned() } else { format!("exited {:?}", result.code) };
			log(LogLevel::Warn, "wheel", &format!("the bench device `{}` {end}", argv.join(" ")), None);
		}
	});
}

/// Resumes `thread` (his key, or `jocasta thread resume` after his Allow): a pause not yet taken is cancelled; a pause
/// ends with a `by_hand` line, the pane's prompts released and the agent told which files he edited, or, when he
/// changed nothing, the paused turn end's own work run now.
pub async fn resume(c: &Arc<ServiceContext>, thread: &ThreadRef) -> Result<String> {
	let (name, wheel, path, pane_id) =
		thread.with(|t| (subject(t), t.wheel.clone(), t.path.clone(), t.pane_id.clone()));
	let (kept, deferred) = match wheel {
		None => return Err(Error::user(format!("Resume: {name} isn't paused."))),
		Some(Wheel::Asked) => {
			thread.with(|t| t.wheel = None);
			return Ok(format!("{name} wasn't paused yet; its pause is cancelled."));
		}
		Some(Wheel::Paused { tree, deferred }) => (tree, deferred),
	};
	let now = c.checks.tree_key(&path).await.ok().flatten();
	let changed = match (&kept, &now) {
		(Some(kept), Some(now)) if kept != now => turns::change(&path, kept, now).await,
		_ => Change::default(),
	};
	let t = thread.with(|t| {
		t.wheel = None;
		t.clone()
	});
	c.bridge.holds().remove(&pane_id);
	let fields = json!({ "files": changed.files.len(), "added": changed.added(), "deleted": changed.deleted() });
	c.journal.thread("by_hand", &t, fields);
	if changed.files.is_empty() {
		if deferred {
			c.lifecycle.resumed(thread).await?;
		}
		return Ok(format!("Resumed {name}; you changed nothing."));
	}
	let files: Vec<String> = changed.files.iter().map(|(file, _, _)| file.clone()).collect();
	c.sleep.wake_thread(thread).await?;
	c.bridge.prompt(&pane_id, c.bridge.seal(&told(&files)), Deliver::Steer).await?;
	let count = if files.len() == 1 { "1 file".to_owned() } else { format!("{} files", files.len()) };
	Ok(format!("Resumed {name}; told it the {count} you edited."))
}

/// His `Ctrl+B Alt+W` on a thread's tab: pauses it, or resumes it (cancels a pause not yet taken).
pub async fn toggle(c: &Arc<ServiceContext>, thread: &ThreadRef) -> Result<String> {
	if thread.with(|t| t.wheel.is_some()) { resume(c, thread).await } else { pause(c, thread).await }
}
