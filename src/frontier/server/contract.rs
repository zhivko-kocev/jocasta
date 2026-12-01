//! The contract block (0746), the kernel's part: what a thread may touch and what is his.
//!
//! - **Paths.** A thread started with `paths` fails the turn-end and the full gate on a changed file outside them
//!   (globs matched as the proof card's, `change_surface.rs`).
//! - **Reserved work.** A region is the lines between comment lines holding `JOCASTA-MINE-BEGIN <name>` and
//!   `JOCASTA-MINE-END <name>`, for a name the thread was started with (`mine`). The service hashes each region when a
//!   turn starts and when it ends: a change inside the agent's turn, once the region existed, fails the gate; a change
//!   between turns is his, journalled `by_hand`. A report while a region still holds `JOCASTA-MINE-TODO` waits for his
//!   part with no review.
//!
//! The decisions that are his (`decisions.rs`) are the human's part, outside the kernel.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::thread::ThreadRef;
use crate::frontier::server::worktrees::GIT_MS;
use crate::shared::git::{GitOptions, git_async};

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;

/// The comment that opens a region of his.
pub const MINE_BEGIN: &str = "JOCASTA-MINE-BEGIN";
/// The comment that closes it.
pub const MINE_END: &str = "JOCASTA-MINE-END";
/// What the agent's stub holds until he writes the part.
pub const MINE_TODO: &str = "JOCASTA-MINE-TODO";

/// A file the region scan reads at most; a bigger one is not his code.
const SCAN_BYTES: u64 = 1024 * 1024;

/// What a thread was started with beyond 0540's brief and `done_when`, kept in its `thread.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskContract {
	/// The globs its changes stay inside; empty: anywhere.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub paths: Vec<String>,
	/// The parts that are his (reserved work).
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub mine: Vec<String>,
	/// The decision classes that are his, from the project's `HUMAN.md` when the thread started.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub decisions: Vec<String>,
}

impl TaskContract {
	/// Nothing to keep.
	pub fn is_empty(&self) -> bool {
		self.paths.is_empty() && self.mine.is_empty() && self.decisions.is_empty()
	}
}

/// What the service holds of a thread's contract while it runs (memory only: after a restart the regions are read
/// again at the next turn).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractState {
	/// Each region's hash as he left it: a change in the agent's turn is measured against it.
	base: HashMap<String, String>,
	/// Each region's hash when the agent's last turn ended.
	end: HashMap<String, String>,
	/// The parts the thread reported ready for him while they still hold the TODO marker: it waits, with no review.
	pub his_part: Vec<String>,
	/// The dependencies refusal was said once.
	pub deps_refused: bool,
}

/// One region of his, over every file that holds its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
	pub hash: String,
	pub lines: usize,
	pub todo: bool,
}

impl ContractState {
	/// The regions whose lines changed since he left them, by name: one the agent removed counts too.
	pub fn changed(&self, now: &BTreeMap<String, Region>) -> Vec<String> {
		let mut names: Vec<String> = self
			.base
			.iter()
			.filter(|(name, hash)| now.get(*name).is_none_or(|region| &region.hash != *hash))
			.map(|(name, _)| name.clone())
			.collect();
		names.sort();
		names
	}

	/// A turn ended with `now`: what it left is noted, and a region that first appeared in it is his from here on.
	pub fn turn_ended(&mut self, now: &BTreeMap<String, Region>) {
		self.end = now.iter().map(|(name, region)| (name.clone(), region.hash.clone())).collect();
		for (name, region) in now {
			self.base.entry(name.clone()).or_insert_with(|| region.hash.clone());
		}
	}

	/// Before the agent's next turn: each region that differs from what the last turn left was changed by him (its
	/// name and its lines now; 0 when he removed it) and becomes the base; a region new since then is noted.
	pub fn between_turns(&mut self, now: &BTreeMap<String, Region>) -> Vec<(String, usize)> {
		let mut by_hand = Vec::new();
		for (name, region) in now {
			if self.end.get(name).is_some_and(|hash| hash != &region.hash) {
				by_hand.push((name.clone(), region.lines));
				self.base.insert(name.clone(), region.hash.clone());
			}
			self.base.entry(name.clone()).or_insert_with(|| region.hash.clone());
		}
		let gone: Vec<String> = self.end.keys().filter(|name| !now.contains_key(*name)).cloned().collect();
		for name in gone {
			by_hand.push((name.clone(), 0));
			self.base.remove(&name);
		}
		self.end = now.iter().map(|(name, region)| (name.clone(), region.hash.clone())).collect();
		by_hand.sort();
		by_hand
	}
}

/// The globs as one set, matched as the proof card's; `None` when one isn't a glob (refused at the start).
fn glob_set(globs: &[String]) -> Option<GlobSet> {
	let mut builder = GlobSetBuilder::new();
	for glob in globs {
		builder.add(Glob::new(glob).ok()?);
	}
	builder.build().ok()
}

/// The changed files outside `globs`, in order; none when `globs` is empty.
pub fn outside(files: &[String], globs: &[String]) -> Vec<String> {
	if globs.is_empty() {
		return Vec::new();
	}
	let Some(set) = glob_set(globs) else { return Vec::new() };
	files.iter().filter(|file| !set.is_match(file.as_str())).cloned().collect()
}

/// The gate's line for a file outside the thread's paths.
pub fn outside_said(file: &str, globs: &[String]) -> String {
	format!("gate: {file} is outside this thread's paths ({})", globs.join(", "))
}

/// The gate's line for a region of his the agent changed.
pub fn reserved_said(name: &str) -> String {
	format!("gate: lines inside {name} are his (reserved work); revert them.")
}

/// What he is told when the thread reports while his part still holds the TODO marker.
pub fn part_ready_said(thread: &str, name: &str) -> String {
	format!("{thread}: your part {name} is ready; the checks are red until you write it.")
}

/// The name a marker line gives after `marker`: the next word.
fn marker_name<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
	let at = line.find(marker)?;
	line[at + marker.len()..].split_whitespace().next()
}

/// The regions of `names` in one file's `text`: each name and its lines, in order. A region with no end runs to the
/// file's end.
pub fn regions_in(text: &str, names: &[String]) -> Vec<(String, Vec<String>)> {
	let mut found: Vec<(String, Vec<String>)> = Vec::new();
	let mut open: Option<(String, Vec<String>)> = None;
	for line in text.lines() {
		let line = line.strip_suffix('\r').unwrap_or(line);
		if let Some((name, lines)) = open.as_mut() {
			if marker_name(line, MINE_END) == Some(name.as_str()) {
				found.extend(open.take());
			} else {
				lines.push(line.to_owned());
			}
			continue;
		}
		if let Some(name) = marker_name(line, MINE_BEGIN).filter(|name| names.iter().any(|wanted| wanted == name)) {
			open = Some((name.to_owned(), Vec::new()));
		}
	}
	found.extend(open);
	found
}

/// The regions over `files` (path and text, read in path order): a name's lines over every file, hashed together.
pub fn regions(files: &[(String, String)], names: &[String]) -> BTreeMap<String, Region> {
	let mut ordered: Vec<&(String, String)> = files.iter().collect();
	ordered.sort_by(|a, b| a.0.cmp(&b.0));
	let mut parts: BTreeMap<String, (Sha256, usize, bool)> = BTreeMap::new();
	for (path, text) in ordered {
		for (name, lines) in regions_in(text, names) {
			let entry = parts.entry(name).or_insert_with(|| (Sha256::new(), 0, false));
			entry.0.update(path.as_bytes());
			entry.0.update([0]);
			for line in &lines {
				entry.0.update(line.as_bytes());
				entry.0.update(b"\n");
			}
			entry.1 += lines.len();
			entry.2 |= lines.iter().any(|line| line.contains(MINE_TODO));
		}
	}
	parts
		.into_iter()
		.map(|(name, (hash, lines, todo))| {
			let hash = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
			(name, Region { hash, lines, todo })
		})
		.collect()
}

/// The regions of `names` in the worktree `path`: the files git finds the opening marker in, tracked or not (ignored
/// files left out). None when git can't tell.
pub async fn scan(path: &Path, names: &[String]) -> BTreeMap<String, Region> {
	if names.is_empty() {
		return BTreeMap::new();
	}
	let args = ["-c", "core.quotePath=false", "grep", "-l", "-I", "--untracked", "-F", "-e", MINE_BEGIN];
	let Ok(run) = git_async(path, &args, GIT_MS, GitOptions::default()).await else { return BTreeMap::new() };
	let files: Vec<(String, String)> = run
		.stdout
		.lines()
		.filter(|line| !line.is_empty())
		.filter_map(|name| {
			let file = path.join(name);
			if std::fs::metadata(&file).ok()?.len() > SCAN_BYTES {
				return None;
			}
			Some((name.to_owned(), String::from_utf8_lossy(&std::fs::read(&file).ok()?).into_owned()))
		})
		.collect();
	regions(&files, names)
}

/// The files of the worktree `path` that differ from where it left `trunk`: committed, staged, unstaged and new
/// (ignored files left out).
pub async fn changed_files(path: &Path, trunk: &str) -> Vec<String> {
	let quiet = ["-c", "core.quotePath=false"];
	let Ok(base) = git_async(path, &["merge-base", "HEAD", trunk], GIT_MS, GitOptions::default()).await else {
		return Vec::new();
	};
	let base = base.stdout.trim().to_owned();
	if base.is_empty() {
		return Vec::new();
	}
	let mut diff: Vec<&str> = quiet.to_vec();
	diff.extend(["diff", "--name-only", "--no-renames", &base]);
	let mut untracked: Vec<&str> = quiet.to_vec();
	untracked.extend(["ls-files", "--others", "--exclude-standard"]);
	let (changed, new) = tokio::join!(
		git_async(path, &diff, GIT_MS, GitOptions::default()),
		git_async(path, &untracked, GIT_MS, GitOptions::default())
	);
	let mut files: Vec<String> = [changed, new]
		.into_iter()
		.flatten()
		.filter(|run| run.code == Some(0))
		.flat_map(|run| run.stdout.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect::<Vec<_>>())
		.collect();
	files.sort();
	files.dedup();
	files
}

/// What the gate says of a thread's contract now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
	/// The gate's lines: files outside its paths, regions of his it changed.
	pub breaches: Vec<String>,
	/// The parts that still hold the TODO marker.
	pub todo: Vec<String>,
}

/// The contract's gate on `thread` as it is now; nothing for a thread with no paths and no parts of his.
pub async fn check(c: &ServiceContext, thread: &ThreadRef) -> Checked {
	let t = thread.get();
	let Some(contract) = t.task.as_ref().and_then(|task| task.contract.clone()) else { return Checked::default() };
	if contract.paths.is_empty() && contract.mine.is_empty() {
		return Checked::default();
	}
	let mut checked = Checked::default();
	if !contract.paths.is_empty()
		&& let Some(trunk) = c.places.trunk(&t.project).await.ok().flatten().filter(|trunk| !trunk.is_empty())
	{
		let files = changed_files(&t.path, &trunk).await;
		checked
			.breaches
			.extend(outside(&files, &contract.paths).iter().map(|file| outside_said(file, &contract.paths)));
	}
	let now = scan(&t.path, &contract.mine).await;
	checked.breaches.extend(t.contract.changed(&now).iter().map(|name| reserved_said(name)));
	checked.todo = now.iter().filter(|(_, region)| region.todo).map(|(name, _)| name.clone()).collect();
	checked
}

/// The parts of his `thread` was started with; none without.
fn mine_of_thread(thread: &ThreadRef) -> (PathBuf, Vec<String>) {
	thread.with(|t| {
		let mine = t.task.as_ref().and_then(|task| task.contract.as_ref()).map(|c| c.mine.clone()).unwrap_or_default();
		(t.path.clone(), mine)
	})
}

/// Before the agent's turn (and before his word goes in): the regions he changed since the last turn are his,
/// journalled `by_hand {name, lines}`.
pub async fn turn_started(c: &ServiceContext, thread: &ThreadRef) {
	let (path, mine) = mine_of_thread(thread);
	if mine.is_empty() {
		return;
	}
	let now = scan(&path, &mine).await;
	thread.with(|t| {
		for (name, lines) in t.contract.between_turns(&now) {
			c.journal.thread("by_hand", t, json!({ "name": name, "lines": lines }));
		}
	});
}

/// A turn of the agent ended: what it left is noted.
pub async fn turn_ended(thread: &ThreadRef) {
	let (path, mine) = mine_of_thread(thread);
	if !mine.is_empty() {
		let now = scan(&path, &mine).await;
		thread.with(|t| t.contract.turn_ended(&now));
	}
}

/// The line of a thread's prompt that names his parts.
pub fn mine_line(names: &[String]) -> String {
	format!(
		"Parts that are his (reserved work): {}. Build around each: mark its place with comment lines holding `{MINE_BEGIN} <name>` and `{MINE_END} <name>`, leave between them a stub holding `{MINE_TODO}` and tests that fail until he writes it, and never fill it in.",
		names.join(", ")
	)
}

/// The line of a thread's prompt that names its paths.
pub fn paths_line(globs: &[String]) -> String {
	format!("Paths: change only files matching {}; the checks fail on any other.", globs.join(", "))
}
