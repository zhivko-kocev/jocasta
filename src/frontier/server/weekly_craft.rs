//! The weekly brief's end (0760): `Three you'd talk about`, the week's landed and removed threads with the ones he
//! picked first (the brief action `pick {thread}`, at most three, kept in `<data>/weekly/<yyyy>-W<ww>.json`), and
//! `Craft`, counts of his own part of the week (decisions he made, lines he wrote by hand, reviews in his words, his
//! calls on a thread's size and first review). Nothing is scored and nothing has a target.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::frontier::brief::model::{Fact, ListRow, PICK_URL};
use crate::frontier::brief::store;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::day::weekly_monday;
use crate::frontier::server::day_briefs::weekly_id_of;
use crate::frontier::server::task_file::{CloseHow, TaskRecord, project_tasks};
use crate::frontier::server::weekly_brief::{WEEK_MS, refresh};
use crate::shared::day::weekday;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::paths::data_dir;

#[cfg(test)]
#[path = "weekly_craft_tests.rs"]
mod tests;

/// The most threads he picks a week.
pub const MAX_PICKS: usize = 3;

/// The section's heading; its rows' links are [`PICK_URL`] and the thread's key.
pub const THREE: &str = "Three you'd talk about";

/// A size call's bounds in changed lines (0760): small up to 60, medium up to 400, large above.
pub const SMALL_LINES: u64 = 60;
/// A medium call is up to this many changed lines; more is large.
pub const MEDIUM_LINES: u64 = 400;

/// `<data>/weekly/<yyyy>-W<ww>.json`: the week's picks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picks {
	pub version: u32,
	/// `<project id>/<task id>`, in the order picked.
	pub picks: Vec<String>,
}

impl Default for Picks {
	fn default() -> Self {
		Self { version: 1, picks: Vec::new() }
	}
}

/// The file of the week `week` (`2026-W49`).
pub fn picks_file(week: &str) -> PathBuf {
	data_dir().join("weekly").join(format!("{week}.json"))
}

impl Picks {
	/// The week's picks; none when the file is missing or isn't one.
	pub fn load(week: &str) -> Self {
		std::fs::read_to_string(picks_file(week))
			.ok()
			.and_then(|text| serde_json::from_str::<Self>(&text).ok())
			.filter(|picks| picks.version == 1)
			.unwrap_or_default()
	}

	/// Writes the week's file.
	pub fn save(&self, week: &str) -> Result<()> {
		let text = serde_json::to_string_pretty(self).map_err(|error| Error::other(error.to_string()))?;
		write_atomically(&picks_file(week), format!("{text}\n"), None)
	}

	/// `thread` picked when it isn't, taken back when it is; a fourth pick and a thread not in `listed` are refused.
	pub fn toggle(&mut self, thread: &str, listed: &[Candidate]) -> Result<()> {
		if let Some(at) = self.picks.iter().position(|pick| pick == thread) {
			self.picks.remove(at);
			return Ok(());
		}
		if !listed.iter().any(|candidate| candidate.key == thread) {
			return Err(Error::user("pick: that thread didn't land or go this week."));
		}
		if self.picks.len() >= MAX_PICKS {
			return Err(Error::user("pick: three are picked already; take one back first."));
		}
		self.picks.push(thread.to_owned());
		Ok(())
	}
}

/// A thread that landed (merged or sent as a PR) or was removed in the week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
	/// `<project id>/<task id>`.
	pub key: String,
	pub project: String,
	pub title: String,
	pub landed: bool,
	pub at: i64,
}

/// The threads of `records` (each project's id and its records) that closed in `from_ms..to_ms`, oldest first.
pub fn candidates(records: &[(String, String, Vec<TaskRecord>)], from_ms: i64, to_ms: i64) -> Vec<Candidate> {
	let mut out: Vec<Candidate> = records
		.iter()
		.flat_map(|(project_id, project, tasks)| {
			tasks.iter().filter_map(move |record| {
				let close = record.close.as_ref().filter(|close| (from_ms..to_ms).contains(&close.at))?;
				Some(Candidate {
					key: format!("{project_id}/{}", record.id),
					project: project.clone(),
					title: record.title.clone(),
					landed: close.how != CloseHow::Removed,
					at: close.at,
				})
			})
		})
		.collect();
	out.sort_by_key(|candidate| candidate.at);
	out
}

/// The section's rows: the picked threads in the order picked, then the others oldest first; each `<project>/<title>`
/// with `landed <day>` or `removed <day>`, a picked one `picked · …`, its link the pick's.
pub fn three_rows(candidates: &[Candidate], picks: &Picks) -> Vec<ListRow> {
	let row = |candidate: &Candidate, picked: bool| {
		let how = if candidate.landed { "landed" } else { "removed" };
		let mark = if picked { "picked · " } else { "" };
		ListRow {
			text: format!("{}/{}", candidate.project, candidate.title),
			url: Some(format!("{PICK_URL}{}", candidate.key)),
			note: Some(format!("{mark}{how} {}", weekday(candidate.at))),
		}
	};
	let mut rows: Vec<ListRow> = picks
		.picks
		.iter()
		.filter_map(|pick| candidates.iter().find(|candidate| &candidate.key == pick))
		.map(|candidate| row(candidate, true))
		.collect();
	rows.extend(candidates.iter().filter(|candidate| !picks.picks.contains(&candidate.key)).map(|c| row(c, false)));
	rows
}

/// His calls over the week's finished threads: sizes right of sizes called, first reviews right of those called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Calls {
	pub sizes_right: usize,
	pub sizes: usize,
	pub first_right: usize,
	pub firsts: usize,
}

/// His part of the week as the journal tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Craft {
	/// `decision` lines (the questions he answered on a thread's decision classes).
	pub decisions: usize,
	/// The lines of the `by_hand` lines: `lines`, or `added` and `deleted`.
	pub by_hand_lines: u64,
	/// `sent_back` lines and `published` lines of `what: "review"`.
	pub reviews: usize,
	pub calls: Calls,
}

impl Craft {
	/// The facts as the brief shows them, in this order.
	pub fn rows(&self) -> Vec<Fact> {
		let fact = |label: &str, value: String| Fact { label: label.to_owned(), value, url: None };
		let c = self.calls;
		vec![
			fact("Decisions you made", self.decisions.to_string()),
			fact("Lines you wrote by hand", self.by_hand_lines.to_string()),
			fact("Reviews in your words", self.reviews.to_string()),
			fact(
				"Your calls",
				format!("{} of {} sizes, {} of {} first-pass", c.sizes_right, c.sizes, c.first_right, c.firsts),
			),
		]
	}
}

/// The size a count of changed lines is: `small`, `medium` or `large`.
pub fn size_of(lines: u64) -> &'static str {
	if lines <= SMALL_LINES {
		"small"
	} else if lines <= MEDIUM_LINES {
		"medium"
	} else {
		"large"
	}
}

/// A thread's calls and what came of it, as the journal has them.
#[derive(Default)]
struct Called {
	size: Option<String>,
	first_pass: Option<bool>,
	sent_back: bool,
	reviewed: bool,
	/// `changed_lines` of its `finished` line in the window, when it finished there.
	finished: Option<Option<u64>>,
}

/// The week's craft from the journal's `lines` whose `at` is in `from_ms..to_ms`; a call counts for a thread that
/// finished in the window, whenever it was made (a `sent_back` after the finish doesn't count against it).
pub fn craft<S: AsRef<str>>(lines: impl IntoIterator<Item = S>, from_ms: i64, to_ms: i64) -> Craft {
	let mut craft = Craft::default();
	let mut threads: HashMap<String, Called> = HashMap::new();
	for line in lines {
		let Ok(value) = serde_json::from_str::<Value>(line.as_ref()) else { continue };
		let Some(at) = value.get("at").and_then(Value::as_i64) else { continue };
		if at >= to_ms {
			continue;
		}
		let in_week = at >= from_ms;
		let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
		let number = |key: &str| value.get(key).and_then(Value::as_u64);
		let key = format!("{}/{}", text("project"), text("thread"));
		let called = threads.entry(key).or_default();
		let open = called.finished.is_none();
		match text("kind") {
			"decision" if in_week => craft.decisions += 1,
			"by_hand" if in_week => {
				craft.by_hand_lines += match value.get("lines") {
					Some(Value::Array(lines)) => lines.len() as u64,
					Some(lines) => lines.as_u64().unwrap_or(0),
					None => number("added").unwrap_or(0) + number("deleted").unwrap_or(0),
				};
			}
			"published" if in_week && text("what") == "review" => craft.reviews += 1,
			"sent_back" => {
				craft.reviews += usize::from(in_week);
				called.sent_back |= open;
			}
			"review_ready" => called.reviewed |= open,
			"call" => {
				if let Some(size) = value.get("size").and_then(Value::as_str) {
					called.size = Some(size.to_owned());
				}
				if let Some(first_pass) = value.get("first_pass").and_then(Value::as_bool) {
					called.first_pass = Some(first_pass);
				}
			}
			"finished" if in_week && open => called.finished = Some(number("changed_lines")),
			_ => {}
		}
	}
	for called in threads.values() {
		let Some(changed) = called.finished else { continue };
		if let (Some(size), Some(lines)) = (&called.size, changed) {
			craft.calls.sizes += 1;
			craft.calls.sizes_right += usize::from(size == size_of(lines));
		}
		if let Some(first_pass) = called.first_pass.filter(|_| called.reviewed) {
			craft.calls.firsts += 1;
			craft.calls.first_right += usize::from(first_pass == !called.sent_back);
		}
	}
	craft
}

/// The records of his projects as `(id, name, records)`.
pub fn project_records(c: &Arc<ServiceContext>) -> Vec<(String, String, Vec<TaskRecord>)> {
	c.places
		.listed()
		.into_iter()
		.map(|project| (project.id.clone(), project.name, project_tasks(&project.id)))
		.collect()
}

/// Whether `id` is the weekly brief of the week now is in: only its picks can change.
pub fn current_week(c: &Arc<ServiceContext>, id: &str) -> bool {
	weekly_id_of(&weekly_monday(c.day.now_ms())).as_deref() == Some(id)
}

/// The weekly brief's `pick {thread}` (0760): on the current week's brief only, a listed thread picked or taken back;
/// the brief built again with it, whole.
pub async fn pick(c: &Arc<ServiceContext>, id: &str, action: &Value) -> Result<Value> {
	if action.get("op").and_then(Value::as_str) != Some("pick") {
		let op = action.get("op").and_then(Value::as_str).unwrap_or("");
		return Err(Error::user(format!("The brief has no action `{op}`.")));
	}
	let thread = action.get("thread").and_then(Value::as_str).unwrap_or("").trim();
	if thread.is_empty() {
		return Err(Error::user("pick: name the thread as <project id>/<task id>."));
	}
	if !current_week(c, id) {
		return Err(Error::user("pick: that week is over; its picks stay as they were."));
	}
	let now = c.day.now_ms();
	let monday = weekly_monday(now);
	let week = id.trim_start_matches("weekly-");
	let listed = candidates(&project_records(c), now - WEEK_MS, now + 1);
	let mut picks = Picks::load(week);
	picks.toggle(thread, &listed)?;
	picks.save(week)?;
	refresh(c, &monday).await?;
	let brief = store::load(id).ok_or_else(|| Error::user("That brief is gone."))?;
	serde_json::to_value(brief).map_err(|error| Error::other(error.to_string()))
}
