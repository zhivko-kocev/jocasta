//! The journal (0688): one append-only file of the orchestrator's events, `<data>/journal.jsonl`, a JSON line each:
//! `{"at": <ms>, "kind": …, "project": <id>, "thread": <id, when one>, …fields}`. The weekly numbers read from it.
//! No prompt text and no private text goes in: the fields are counts, names of gates, outcomes and ids. A line about a
//! thread whose session is known points into it (`session`, `offset`; 0749). A write that fails is logged and never
//! fails the caller.

use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde_json::{Map, Value};

use crate::frontier::server::thread::Thread;
use crate::shared::clock::now_ms;
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::data_dir;

/// The journal's file name in the data folder.
pub const JOURNAL_FILE: &str = "journal.jsonl";

/// Who an event is about: the project, and the thread when there is one.
#[derive(Debug, Clone, Copy, Default)]
pub struct About<'a> {
	pub project: &'a str,
	pub thread: Option<&'a str>,
}

impl<'a> About<'a> {
	/// An event about the project alone.
	pub fn project(project: &'a str) -> Self {
		Self { project, thread: None }
	}
}

/// The thread's project id and task id, as the journal names them.
pub fn about_thread(thread: &Thread) -> (String, Option<String>) {
	(thread.project.id.clone(), thread.task.as_ref().map(|task| task.id.clone()))
}

/// What a thread waited on him for (0749): the `for` of a `waited` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitedFor {
	Plan,
	Question,
	Allow,
	Review,
}

impl WaitedFor {
	/// Its name in a `waited` line's `for`.
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Plan => "plan",
			Self::Question => "question",
			Self::Allow => "allow",
			Self::Review => "review",
		}
	}
}

/// A `waited` line's fields: `{ms, for}`, `ms` from `since` to now (0749).
fn waited_fields(what: WaitedFor, since: i64) -> Value {
	serde_json::json!({ "ms": (now_ms() - since).max(0), "for": what.as_str() })
}

/// Where the journal points into a thread's session (0749): the session file's name and its size now; none while its
/// session isn't known or can't be read.
fn session_pointer(path: &Path) -> Option<(String, u64)> {
	let name = path.file_name()?.to_string_lossy().into_owned();
	let offset = std::fs::metadata(path).ok()?.len();
	Some((name, offset))
}

/// Appends events; one writer at a time, so two lines never interleave.
#[derive(Default)]
pub struct Journal {
	writing: Mutex<()>,
}

/// One journal line ("journal 1" in `docs/abi.md`, 0739): `at`, `kind`, `project`, `thread` when there is one, then
/// `fields`' own keys (a JSON object; anything else adds nothing). The format has no version field per line.
pub fn journal_line(at: i64, kind: &str, about: About<'_>, fields: Value) -> Value {
	let mut line = Map::new();
	line.insert("at".to_owned(), Value::from(at));
	line.insert("kind".to_owned(), Value::from(kind));
	line.insert("project".to_owned(), Value::from(about.project));
	if let Some(thread) = about.thread {
		line.insert("thread".to_owned(), Value::from(thread));
	}
	if let Value::Object(fields) = fields {
		line.extend(fields);
	}
	Value::Object(line)
}

impl Journal {
	/// Appends one line of `kind` about `about`, with `fields` (a JSON object; anything else adds nothing). A write
	/// failure is logged, never returned.
	pub fn append(&self, kind: &str, about: About<'_>, fields: Value) {
		let text = format!("{}\n", journal_line(now_ms(), kind, about, fields));
		let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
		let written = std::fs::create_dir_all(data_dir())
			.and_then(|()| std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join(JOURNAL_FILE)))
			.and_then(|mut file| file.write_all(text.as_bytes()));
		if let Err(error) = written {
			log(LogLevel::Warn, "journal", &format!("a {kind} line wasn't written: {error}"), None);
		}
	}

	/// [`Journal::append`] about `thread`; with its session known, the line points into it (`session`, `offset`).
	pub fn thread(&self, kind: &str, thread: &Thread, fields: Value) {
		let (project, task) = about_thread(thread);
		let mut fields = fields;
		if let (Some((session, offset)), Value::Object(map)) =
			(thread.session_path.as_deref().and_then(session_pointer), &mut fields)
		{
			map.insert("session".to_owned(), Value::from(session));
			map.insert("offset".to_owned(), Value::from(offset));
		}
		self.append(kind, About { project: &project, thread: task.as_deref() }, fields);
	}

	/// A `waited` line about `thread` (0749): he answered what it had waited on since `since`.
	pub fn waited(&self, thread: &Thread, what: WaitedFor, since: i64) {
		self.thread("waited", thread, waited_fields(what, since));
	}

	/// A `waited` line about `about` (0749), for a wait the caller holds no thread for (an Allow box about a thread).
	pub fn waited_about(&self, about: About<'_>, what: WaitedFor, since: i64) {
		self.append("waited", about, waited_fields(what, since));
	}
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
