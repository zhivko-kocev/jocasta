//! What he opened on a thread's page (0735): the files whose code he opened are kept in `<thread dir>/opened.json`
//! `{version: 1, files: [<path>…]}`, and the finish says how many of the changed files that was (`You opened <a> of <b>
//! changed files.`; the `finished` journal line carries the counts). Paths only: nothing he read is kept.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::task_file::task_dir;
use crate::frontier::server::thread::Thread;
use crate::frontier::server::turns::parse_numstat;
use crate::frontier::server::worktrees::git_out;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::{read_json_object, write_atomically};

/// The file's name in a thread's folder.
pub const OPENED_FILE: &str = "opened.json";

/// The most files one thread keeps; a path longer than [`MAX_PATH`] isn't one.
const MAX_FILES: usize = 5_000;
const MAX_PATH: usize = 500;

fn opened_path(t: &Thread) -> Option<std::path::PathBuf> {
	t.task.as_ref().map(|task| task_dir(&t.project.id, &task.id).join(OPENED_FILE))
}

/// The files he opened on `t`'s page, as kept.
pub fn opened_of(t: &Thread) -> BTreeSet<String> {
	let Some(object) = opened_path(t).and_then(|path| read_json_object(&path)) else { return BTreeSet::new() };
	object
		.get("files")
		.and_then(Value::as_array)
		.map(|files| files.iter().filter_map(|file| file.as_str().map(str::to_owned)).collect())
		.unwrap_or_default()
}

/// Notes that he opened `file` on `t`'s page; a file already noted changes nothing.
pub fn note_opened(t: &Thread, file: &str) -> Result<()> {
	let file = file.trim();
	if file.is_empty() || file.len() > MAX_PATH || file.contains(['\0', '\n', '\r']) {
		return Err(Error::user("opened: that is not a file path."));
	}
	let Some(path) = opened_path(t) else { return Err(Error::user("opened: the thread has no task record.")) };
	let mut files = opened_of(t);
	if files.len() >= MAX_FILES || !files.insert(file.to_owned()) {
		return Ok(());
	}
	let body = json!({ "version": 1, "files": files });
	write_atomically(&path, format!("{body}\n"), None)
}

/// How much of the change he opened: the changed files and lines of the branch against trunk, and which of them he opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
	pub opened_files: usize,
	pub changed_files: usize,
	pub opened_lines: usize,
	pub changed_lines: usize,
}

impl Reading {
	/// The Allow box's line: `You opened 2 of 5 changed files.`
	pub fn line(&self) -> String {
		let plural = if self.changed_files == 1 { "" } else { "s" };
		format!("You opened {} of {} changed file{plural}.", self.opened_files, self.changed_files)
	}

	/// The reading of `numstat` lines `(added, removed, path)` when `opened` is what he opened.
	pub fn of(numstat: &[(String, usize, usize)], opened: &BTreeSet<String>) -> Self {
		let mut reading = Self { opened_files: 0, changed_files: numstat.len(), opened_lines: 0, changed_lines: 0 };
		for (path, added, removed) in numstat {
			reading.changed_lines += added + removed;
			if opened.contains(path) {
				reading.opened_files += 1;
				reading.opened_lines += added + removed;
			}
		}
		reading
	}

	/// The fields the `finished` journal line carries.
	pub fn fields(&self) -> Map<String, Value> {
		let counts = [
			("opened_files", self.opened_files),
			("changed_files", self.changed_files),
			("opened_lines", self.opened_lines),
			("changed_lines", self.changed_lines),
		];
		counts.into_iter().map(|(name, count)| (name.to_owned(), Value::from(count))).collect()
	}
}

/// What he opened of `t`'s change against trunk; `None` without a trunk, a branch or a change.
pub async fn reading(c: &Arc<ServiceContext>, t: &Thread) -> Option<Reading> {
	let trunk = c.places.trunk(&t.project).await.ok().flatten().filter(|trunk| !trunk.is_empty())?;
	let range = format!("{trunk}...{}", t.branch);
	let numstat = git_out(&t.path, &["diff", "--numstat", "--no-renames", &range]).await.ok().flatten()?;
	let files = parse_numstat(&numstat);
	(!files.is_empty()).then(|| Reading::of(&files, &opened_of(t)))
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
