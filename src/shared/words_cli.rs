//! The command-line words of 0741: a word for every boss tool but `history_search`, so no model is in charge of what he
//! can do himself. `today`, `ps`, `why`, `note`, `remind`, `inbox done`, `worklog`, `review big-picture` and `lesson`
//! go to the running service over its bridge pipe as `jocasta thread` does (`thread_cli::run_cli_command`, `EXIT`);
//! the changes ask his Allow, since a pane could run them as him. `top` is `board`; `log` reads the journal itself and
//! needs no service. `try` and `try graduate` (0756) are the sketches' words.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::shared::thread_cli::{CliRequest, EXIT};

/// Every boss tool and the `jocasta` word that does the same (0741). A new boss tool needs its row here, or a reason in
/// [`BOSS_ONLY`].
pub const BOSS_TOOL_WORDS: &[(&str, &str)] = &[
	("projects", "thread list"),
	("thread_start", "thread new"),
	("sketch_start", "sketch start"),
	("thread_status", "thread status"),
	("thread_send", "thread send"),
	("thread_stop", "thread stop"),
	("thread_finish", "thread finish"),
	("show", "brief open"),
	("today", "today"),
	("note", "note"),
	("remind", "remind"),
	("inbox_done", "inbox done"),
	("worklog", "worklog"),
	("lesson", "lesson"),
	("big_picture_review", "review big-picture"),
	("worktree_remove", "worktree remove"),
];

/// The boss tools with no word, each with the reason (0741).
pub const BOSS_ONLY: &[(&str, &str)] =
	&[("history_search", "a word would let a pane search another project's history")];

/// A word that goes to the running service, with its arguments as clap read them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordCall {
	Today,
	/// Where the spend went (0770), over the last `days` days.
	Usage {
		days: u32,
	},
	Ps,
	Why {
		thread: String,
	},
	Note {
		project: String,
		text: String,
	},
	Remind {
		text: String,
		at: String,
		project: Option<String>,
	},
	InboxDone {
		id: u64,
	},
	Worklog {
		project: Option<String>,
		date: Option<String>,
	},
	BigPicture {
		project: String,
	},
	Lesson(LessonWords),
	/// `jocasta try <project> "<what if>" [--n 1..3]` (0756): asks his Allow, as a sketch has no plan to wait at.
	Try {
		project: String,
		what_if: String,
		n: Option<u8>,
	},
	/// `jocasta try graduate <sketch>` (0756): a thread from a sketch; it plans first, so nothing is asked.
	Graduate {
		sketch: String,
	},
}

/// `jocasta lesson`'s arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonWords {
	pub project: String,
	pub title: String,
	pub applies_when: String,
	pub rule: String,
	pub source: Option<String>,
	pub retire_when: Option<String>,
}

/// The arguments as an object; an absent optional one is left out.
fn object(pairs: &[(&str, Option<&str>)]) -> Map<String, Value> {
	pairs.iter().filter_map(|(key, value)| value.map(|value| ((*key).to_owned(), json!(value)))).collect()
}

impl WordCall {
	/// The service command it is: its name, its arguments as the boss's tool names them, and whether it asks his Allow.
	pub fn request(&self) -> CliRequest {
		let (command, args, asks) = match self {
			Self::Today => ("today", Map::new(), false),
			Self::Usage { days } => {
				let mut args = Map::new();
				args.insert("days".to_owned(), json!(days));
				("usage", args, false)
			}
			Self::Ps => ("thread list", Map::new(), false),
			Self::Why { thread } => ("thread why", object(&[("thread", Some(thread))]), false),
			Self::Note { project, text } => ("note", object(&[("project", Some(project)), ("text", Some(text))]), true),
			Self::Remind { text, at, project } => {
				("remind", object(&[("text", Some(text)), ("at", Some(at)), ("project", project.as_deref())]), true)
			}
			Self::InboxDone { id } => {
				let mut args = Map::new();
				args.insert("id".to_owned(), json!(id));
				("inbox done", args, true)
			}
			Self::Worklog { project, date } => {
				("worklog", object(&[("project", project.as_deref()), ("date", date.as_deref())]), true)
			}
			Self::BigPicture { project } => ("review big-picture", object(&[("project", Some(project))]), true),
			Self::Lesson(lesson) => (
				"lesson",
				object(&[
					("project", Some(&lesson.project)),
					("title", Some(&lesson.title)),
					("applies_when", Some(&lesson.applies_when)),
					("rule", Some(&lesson.rule)),
					("source", lesson.source.as_deref()),
					("retire_when", lesson.retire_when.as_deref()),
				]),
				true,
			),
			Self::Try { project, what_if, n } => {
				let mut args = object(&[("project", Some(project)), ("what_if", Some(what_if))]);
				if let Some(n) = n {
					args.insert("n".to_owned(), json!(n));
				}
				("sketch start", args, true)
			}
			Self::Graduate { sketch } => ("sketch graduate", object(&[("thread", Some(sketch))]), false),
		};
		CliRequest { command: command.to_owned(), args, asks }
	}
}

/// `jocasta log`'s flags: follow the file, and keep only one thread's or one kind's lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogWords {
	pub follow: bool,
	pub thread: Option<String>,
	pub kind: Option<String>,
}

impl LogWords {
	/// Whether a journal line passes the filters: its `thread` and `kind` fields equal the ones given. With no filter
	/// every line passes, one that isn't JSON too.
	pub fn keeps(&self, line: &str) -> bool {
		if self.thread.is_none() && self.kind.is_none() {
			return true;
		}
		let Ok(value) = serde_json::from_str::<Value>(line) else { return false };
		let field = |key: &str, wanted: &Option<String>| {
			wanted.as_deref().is_none_or(|wanted| value.get(key).and_then(Value::as_str) == Some(wanted))
		};
		field("thread", &self.thread) && field("kind", &self.kind)
	}
}

/// How often `jocasta log -f` looks for new lines.
const FOLLOW_EVERY: Duration = Duration::from_millis(500);

/// The whole lines of `path` from byte `from` on, and the offset after the last one; a line still being written stays
/// for the next read. A file shorter than `from` was replaced, so it is read from its start. A missing file is no line.
pub fn lines_from(path: &Path, from: u64) -> std::io::Result<(Vec<String>, u64)> {
	let mut file = match std::fs::File::open(path) {
		Ok(file) => file,
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
		Err(error) => return Err(error),
	};
	let from = if file.metadata()?.len() < from { 0 } else { from };
	file.seek(SeekFrom::Start(from))?;
	let mut bytes = Vec::new();
	file.read_to_end(&mut bytes)?;
	let whole = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
	let lines = String::from_utf8_lossy(&bytes[..whole])
		.lines()
		.filter(|line| !line.trim().is_empty())
		.map(str::to_owned)
		.collect();
	Ok((lines, from + whole as u64))
}

/// `jocasta log` (0741): prints `journal`'s lines that pass the filters, then with `follow` every new one as it is
/// written, until he stops it. A journal that doesn't exist yet is said on stderr; followed, it is waited for.
pub async fn run_log(words: &LogWords, journal: &Path, print: impl Fn(&str), print_error: impl Fn(&str)) -> i32 {
	if !words.follow && !journal.exists() {
		print_error(&format!("jocasta: the journal is empty: {} doesn't exist yet.", journal.display()));
		return EXIT.done;
	}
	let mut offset = 0;
	loop {
		match lines_from(journal, offset) {
			Ok((lines, next)) => {
				lines.iter().filter(|line| words.keeps(line)).for_each(|line| print(line));
				offset = next;
			}
			Err(error) => {
				print_error(&format!("jocasta: the journal can't be read: {}: {error}", journal.display()));
				return EXIT.refused;
			}
		}
		if !words.follow {
			return EXIT.done;
		}
		tokio::time::sleep(FOLLOW_EVERY).await;
	}
}

#[cfg(test)]
#[path = "words_cli_tests.rs"]
mod tests;
