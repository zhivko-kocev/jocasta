//! A thread's timeline (0735): the `Timeline` section of its page, one row per event of the thread in the journal
//! (`<data>/journal.jsonl`, 0688), oldest first. A turn the thread still keeps (`turns.rs`) opens to its files and
//! offers `Rewind to here`. Nothing here asks a model.

use std::path::Path;

use futures_util::future::join_all;
use serde_json::Value;

use crate::frontier::brief::model::{Section, TimelineRow, TimelineTurn};
use crate::kernel::journal::JOURNAL_FILE;
use crate::kernel::thread::Thread;
use crate::kernel::turns::{self, Change};
use crate::shared::paths::data_dir;

/// The section's heading on a thread's page.
pub const TIMELINE: &str = "Timeline";

/// One event of a thread as the journal tells it: when, the words, and for a turn its number and trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
	pub at_ms: i64,
	pub text: String,
	/// `(n, base tree, tree)` of a `turn` line.
	pub turn: Option<(usize, String, String)>,
}

/// `3 files +41 −7`.
fn change_said(files: u64, added: u64, deleted: u64) -> String {
	let plural = if files == 1 { "" } else { "s" };
	format!("{files} file{plural} +{added} \u{2212}{deleted}")
}

/// A gate's command as the row names it: `mise run verify` is `verify`.
fn gate_name(command: &str) -> &str {
	command.strip_prefix("mise run ").unwrap_or(command).trim()
}

/// The events of thread `task` of `project` in the journal's `text`, oldest first. A line that isn't JSON, is another
/// thread's or is a kind the page doesn't show is skipped.
pub fn events(text: &str, project: &str, task: &str) -> Vec<Event> {
	let mut found = Vec::new();
	let mut reviews = 0_u64;
	for line in text.lines() {
		let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
		let said = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
		if said("thread") != task || said("project") != project {
			continue;
		}
		let number = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
		let mut turn = None;
		let words = match said("kind") {
			"thread_started" => "started".to_owned(),
			"plan_approved" => "plan approved".to_owned(),
			"turn" => {
				let n = number("n") as usize;
				turn = Some((n, said("base").to_owned(), said("tree").to_owned()));
				let after = if value.get("before_rewind").and_then(Value::as_bool) == Some(true) {
					" (kept before a rewind)"
				} else {
					""
				};
				format!("turn {n} \u{b7} {}{after}", change_said(number("files"), number("added"), number("deleted")))
			}
			"gate" => {
				let passed = value.get("exit").and_then(Value::as_i64) == Some(0);
				// A turn's quick check that passes is every turn's; the rest are said either way.
				if passed && said("depth") == "quick" {
					continue;
				}
				format!("{} {}", gate_name(said("command")), if passed { "passed" } else { "failed" })
			}
			"report" => "report".to_owned(),
			"review_ready" => {
				reviews += 1;
				let notes = number("notes");
				format!("review round {reviews}: {notes} finding{}", if notes == 1 { "" } else { "s" })
			}
			"sent_back" => "sent back".to_owned(),
			"allow" => {
				let answer = if said("answer") == "allow" { "Allow" } else { "Deny" };
				format!("{answer}: {}", said("what"))
			}
			"door" => format!("door {}: {}", said("door"), said("verdict")),
			"setup" => match value.get("exit").and_then(Value::as_i64) {
				Some(0) => format!("setup {}: ok", said("step")),
				Some(code) => format!("setup {}: failed (exit {code})", said("step")),
				None => format!("setup {}: ran past its limit", said("step")),
			},
			"ci" => format!("CI {}: {}", said("branch"), said("conclusion")),
			"stuck" if value.get("limit").is_some() => "stuck: the provider's rate limit ended its turn 3×".to_owned(),
			"stuck" => format!("stuck: {} failed", gate_name(said("gate"))),
			"limited" => "waits for quota".to_owned(),
			"resumed" => "went on after the quota reset".to_owned(),
			"over_budget" => "over budget".to_owned(),
			"over_time" => "over time".to_owned(),
			"rewound" => format!("rewound to turn {}", number("to")),
			"finished" => format!("finished ({})", said("mode")),
			"published" => "PR opened".to_owned(),
			_ => continue,
		};
		found.push(Event { at_ms: value.get("at").and_then(Value::as_i64).unwrap_or(0), text: words, turn });
	}
	found
}

/// `path +3 −1`, a turn's file as its row opens to it.
fn file_said((file, added, deleted): &(String, usize, usize)) -> String {
	format!("{file} +{added} \u{2212}{deleted}")
}

/// The events as rows: a turn the thread still keeps (`kept`) carries its files, read from git in `dir`.
async fn rows(dir: &Path, events: Vec<Event>, kept: &[usize]) -> Vec<TimelineRow> {
	let changes = join_all(events.iter().map(|event| async {
		match &event.turn {
			Some((n, base, tree)) if kept.contains(n) && !base.is_empty() => turns::change(dir, base, tree).await,
			_ => Change::default(),
		}
	}))
	.await;
	events
		.into_iter()
		.zip(changes)
		.map(|(event, change)| TimelineRow {
			at_ms: event.at_ms,
			text: event.text,
			turn: event
				.turn
				.filter(|(n, _, _)| kept.contains(n))
				.map(|(n, _, _)| TimelineTurn { n, files: change.files.iter().map(file_said).collect() }),
		})
		.collect()
}

/// The `Timeline` section of `t`'s page; `None` for a thread with no task record or no event yet.
pub async fn section(t: &Thread) -> Option<Section> {
	let task = t.task.as_ref()?;
	let journal = std::fs::read_to_string(data_dir().join(JOURNAL_FILE)).unwrap_or_default();
	let found = events(&journal, &t.project.id, &task.id);
	if found.is_empty() {
		return None;
	}
	let kept = turns::kept(&t.path, &task.id).await;
	Some(Section::Timeline { heading: Some(TIMELINE.to_owned()), rows: rows(&t.path, found, &kept).await })
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
