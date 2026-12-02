//! A thread's turns (0735): at each turn's end where the worktree's tree changed, the service keeps the tree alive with
//! `git commit-tree` under `refs/jocasta/<task id>/turn/<n>` in the project's repository and writes a `turn` line to the
//! journal. The newest [`KEPT`] stay; all go when the thread's worktree is removed; a push never carries them (the
//! push door refuses a `refs/jocasta/` ref). A rewind (`rewind`) puts a turn's tree back in the worktree after
//! keeping the present one as a turn of its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::frontier::server::allow::Confirmation;
use crate::frontier::server::bridge::Deliver;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::thread::{Phase, Thread, ThreadRef, is_idle, subject};
use crate::frontier::server::thread_lifecycle::Awaiting;
use crate::frontier::server::wording::Door;
use crate::frontier::server::worktrees::{GIT_MS, git_out};
use crate::shared::errors::{Error, Result};
use crate::shared::git::{GitOptions, git_async};
use crate::shared::log::{LogLevel, log};

/// How many turns a thread keeps; the oldest go first.
pub const KEPT: usize = 100;

/// What the pane is told after a rewind to turn `n` (0735).
pub fn told(n: usize) -> String {
	format!("He rewound the worktree to turn {n}. Files on disk changed; re-read before editing.")
}

/// A thread's turn refs live under this prefix: `refs/jocasta/<task id>/turn/`.
fn prefix(task_id: &str) -> String {
	format!("refs/jocasta/{task_id}/turn/")
}

/// The ref of turn `n` of the thread `task_id`.
pub fn turn_ref(task_id: &str, n: usize) -> String {
	format!("{}{n}", prefix(task_id))
}

/// Why a turn is being kept: its end, or the checkpoint of what a rewind is about to replace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
	TurnEnd,
	BeforeRewind,
}

/// The numbers of the turns `task_id` keeps in the repository `dir` belongs to, oldest first.
pub async fn kept(dir: &Path, task_id: &str) -> Vec<usize> {
	let prefix = prefix(task_id);
	let listed = git_out(dir, &["for-each-ref", "--format=%(refname)", &prefix]).await.ok().flatten();
	let mut numbers: Vec<usize> = listed
		.unwrap_or_default()
		.lines()
		.filter_map(|name| name.strip_prefix(prefix.as_str())?.parse().ok())
		.collect();
	numbers.sort_unstable();
	numbers
}

/// The tree turn `n` of `task_id` kept, or `None` when it isn't kept.
pub async fn tree_of(dir: &Path, task_id: &str, n: usize) -> Option<String> {
	let spec = format!("{}^{{tree}}", turn_ref(task_id, n));
	git_out(dir, &["rev-parse", "--verify", "-q", &spec]).await.ok().flatten().filter(|tree| !tree.is_empty())
}

/// What a turn changed: its files and the lines added and removed, from `git diff --numstat <base> <tree>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
	pub files: Vec<(String, usize, usize)>,
}

impl Change {
	/// Lines added over all files.
	pub fn added(&self) -> usize {
		self.files.iter().map(|(_, added, _)| added).sum()
	}

	/// Lines removed over all files.
	pub fn deleted(&self) -> usize {
		self.files.iter().map(|(_, _, deleted)| deleted).sum()
	}
}

/// The `(file, added, deleted)` of each line of `git diff --numstat`.
pub fn parse_numstat(text: &str) -> Vec<(String, usize, usize)> {
	text.lines()
		.filter_map(|line| {
			let mut parts = line.splitn(3, '\t');
			let (added, deleted, file) = (parts.next()?, parts.next()?, parts.next()?);
			// A binary file's counts are `-`.
			Some((file.to_owned(), added.parse().unwrap_or(0), deleted.parse().unwrap_or(0)))
		})
		.collect()
}

/// The change from tree `base` to tree `tree`; empty when git can't tell (a tree that is gone).
pub async fn change(dir: &Path, base: &str, tree: &str) -> Change {
	let numstat = git_out(dir, &["diff", "--numstat", "--no-renames", base, tree]).await.ok().flatten();
	Change { files: numstat.map(|text| parse_numstat(&text)).unwrap_or_default() }
}

/// The tree a thread started from: its branch point on trunk, else `HEAD`'s.
async fn started_from(c: &Arc<ServiceContext>, t: &Thread) -> Option<String> {
	let trunk = c.places.trunk(&t.project).await.ok().flatten().filter(|trunk| !trunk.is_empty());
	if let Some(trunk) = trunk
		&& let Some(base) = git_out(&t.path, &["merge-base", "HEAD", &trunk]).await.ok().flatten()
		&& let Some(tree) = git_out(&t.path, &["rev-parse", &format!("{base}^{{tree}}")]).await.ok().flatten()
	{
		return Some(tree);
	}
	git_out(&t.path, &["rev-parse", "HEAD^{tree}"]).await.ok().flatten()
}

/// The environment of the commit that keeps a tree: git needs an identity, and these commits are Jocasta's own.
fn identity() -> HashMap<String, String> {
	let mut env: HashMap<String, String> = crate::shared::env::vars()
		.into_iter()
		.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
		.collect();
	for (key, value) in [
		("GIT_AUTHOR_NAME", "Jocasta"),
		("GIT_AUTHOR_EMAIL", "jocasta@localhost"),
		("GIT_COMMITTER_NAME", "Jocasta"),
		("GIT_COMMITTER_EMAIL", "jocasta@localhost"),
	] {
		env.insert(key.to_owned(), value.to_owned());
	}
	env
}

/// A turn's end (0735): when the worktree's tree differs from the last kept turn's (the first turn: from the tree the
/// thread started from), keeps it as the next turn and journals it. Never fails: a problem is said in the log.
pub async fn turn_ended(c: &Arc<ServiceContext>, thread: &ThreadRef) {
	let t = thread.get();
	if t.task.as_ref().is_none_or(|task| task.pr.is_some()) {
		return;
	}
	if let Err(error) = keep(c, &t, Why::TurnEnd).await {
		log(LogLevel::Warn, "turns", &format!("{}: a turn wasn't kept: {error}", subject(&t)), None);
	}
}

/// Keeps the worktree's present tree as the next turn of `t` when it differs from the last one; whether it did.
async fn keep(c: &Arc<ServiceContext>, t: &Thread, why: Why) -> Result<bool> {
	let Some(task) = &t.task else { return Ok(false) };
	let Some(tree) = c.checks.tree_key(&t.path).await? else { return Ok(false) };
	let turns = kept(&t.path, &task.id).await;
	let base = match turns.last() {
		Some(last) => tree_of(&t.path, &task.id, *last).await,
		None => started_from(c, t).await,
	};
	if base.as_deref() == Some(tree.as_str()) {
		return Ok(false);
	}
	let n = turns.last().map_or(1, |last| last + 1);
	let message = format!("jocasta turn {n}");
	let commit = git_async(
		&t.path,
		&["-c", "commit.gpgsign=false", "commit-tree", &tree, "-m", &message],
		GIT_MS,
		GitOptions { env: Some(identity()), stdin: None },
	)
	.await?;
	let commit = commit.stdout.trim();
	if commit.is_empty() {
		return Err(Error::other("git commit-tree gave no commit"));
	}
	let name = turn_ref(&task.id, n);
	let updated = git_async(&t.path, &["update-ref", &name, commit], GIT_MS, GitOptions::default()).await?;
	if updated.code != Some(0) {
		return Err(Error::other(format!("git update-ref {name} failed: {}", updated.stderr.trim())));
	}
	let changed = match &base {
		Some(base) => change(&t.path, base, &tree).await,
		None => Change::default(),
	};
	let mut fields = json!({
		"n": n,
		"tree": tree,
		"base": base,
		"files": changed.files.len(),
		"added": changed.added(),
		"deleted": changed.deleted(),
	});
	if why == Why::BeforeRewind {
		fields["before_rewind"] = json!(true);
	}
	c.journal.thread("turn", t, fields);
	// The oldest go once there are more than KEPT.
	let all: Vec<usize> = turns.into_iter().chain([n]).collect();
	for old in &all[..all.len().saturating_sub(KEPT)] {
		git_async(&t.path, &["update-ref", "-d", &turn_ref(&task.id, *old)], GIT_MS, GitOptions::default()).await?;
	}
	Ok(true)
}

/// Removes every turn ref of `task_id` from the repository at `dir`: the thread's worktree is gone. Never fails.
pub async fn forget(dir: &Path, task_id: &str) {
	let listed = git_out(dir, &["for-each-ref", "--format=%(refname)", &format!("refs/jocasta/{task_id}/")]).await;
	for name in listed.ok().flatten().unwrap_or_default().lines() {
		if let Err(error) = git_async(dir, &["update-ref", "-d", name], GIT_MS, GitOptions::default()).await {
			log(LogLevel::Warn, "turns", &format!("{name} wasn't removed: {error}"), None);
		}
	}
}

/// Why a thread can't be rewound now, or `None` when it is idle: not while it works, awaits him, or is in a review, a
/// handoff or a finish.
async fn busy(c: &Arc<ServiceContext>, thread: &ThreadRef) -> Result<Option<String>> {
	let waits = c.lifecycle.awaiting_him(thread).await?;
	let t = thread.get();
	let why = match waits {
		Some(Awaiting::Plan) => "its plan waits on you".to_owned(),
		Some(Awaiting::Question) => "it awaits your answer".to_owned(),
		None if t.phase != Phase::Task => "it is in its review or handoff".to_owned(),
		None if !is_idle(t.state) => format!("it is {}", t.state.as_str()),
		None => return Ok(None),
	};
	Ok(Some(format!("Rewind: {} can't be rewound, {why}; rewind it when it is idle.", subject(&t))))
}

/// Rewinds `thread`'s worktree to turn `n` (0735), on his word from the thread's page: only while it is idle; his Allow
/// (`Rewind <thread> to turn <n>?`), then the present tree is kept as a turn of its own when it differs from the last
/// one, `git add -A`, `git read-tree --reset -u <tree>` and `git reset -q` make the worktree the turn's tree (commits
/// stay; what differs from `HEAD` is uncommitted), a `rewound` line goes to the journal and the pane is told.
pub async fn rewind(c: &Arc<ServiceContext>, thread: &ThreadRef, n: usize) -> Result<String> {
	let name = thread.with(|t| subject(t));
	if let Some(why) = busy(c, thread).await? {
		return Err(Error::user(why));
	}
	let (path, task_id) = thread.with(|t| (t.path.clone(), t.task.as_ref().map(|task| task.id.clone())));
	let task_id = task_id.ok_or_else(|| Error::user(format!("Rewind: {name} has no turns.")))?;
	let Some(tree) = tree_of(&path, &task_id, n).await else {
		return Err(Error::user(format!("Rewind: {name} doesn't keep turn {n} (the newest {KEPT} are kept).")));
	};
	let ask = Confirmation {
		message: format!("Rewind {name} to turn {n}?"),
		detail: "Later turns' changes leave the worktree; commits stay.".to_owned(),
	};
	c.allow.ask(&ask, "nothing was rewound", Door::Key).await?;
	// His Allow can take minutes: the thread may have closed or started a run meanwhile.
	if !c.threads.current(thread) {
		return Err(Error::user(format!("{name} closed meanwhile; nothing was rewound.")));
	}
	if let Some(why) = busy(c, thread).await? {
		return Err(Error::user(why));
	}
	let t = thread.get();
	keep(c, &t, Why::BeforeRewind).await?;
	for args in [vec!["add", "-A"], vec!["read-tree", "--reset", "-u", tree.as_str()], vec!["reset", "-q"]] {
		let run = git_async(&path, &args, GIT_MS, GitOptions::default()).await?;
		if run.code != Some(0) {
			let said = run.stderr.trim();
			return Err(Error::user(format!("Rewind: git {} failed ({said}); check {name}'s worktree.", args[0])));
		}
	}
	c.journal.thread("rewound", &t, json!({ "to": n }));
	let pane_id = thread.with(|t| t.pane_id.clone());
	// A paused thread is told nothing now; its resume names the files that changed (0759).
	if c.bridge.holds().contains(&pane_id) {
		return Ok(format!("Rewound {name} to turn {n}."));
	}
	c.sleep.wake_thread(thread).await?;
	c.bridge.prompt(&pane_id, c.bridge.seal(&told(n)), Deliver::Steer).await?;
	Ok(format!("Rewound {name} to turn {n}."))
}

#[cfg(test)]
#[path = "turns_tests.rs"]
pub(crate) mod tests;
