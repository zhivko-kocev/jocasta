//! The decisions that are his (0746), the human's part of the contract block: the lines of `Decisions that are mine`
//! in the project's `HUMAN.md` on trunk (0745) become a thread's decision classes; each question of such a thread he
//! answers is journalled `decision` and kept in `<thread dir>/decisions.md`; with `dependencies` among them a report
//! that adds dependencies and asked him nothing is refused once; the thread's page shows them under `Decisions`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::frontier::brief::model::Section;
use crate::frontier::server::ask_question::ask_question;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::human_file::Human;
use crate::frontier::server::report::ReportedDecision;
use crate::frontier::server::task_file::task_dir;
use crate::frontier::server::thread::ThreadRef;
use crate::shared::clock::now_ms;
use crate::shared::day::{hhmm, local_day};
use crate::shared::errors::Result;
use crate::shared::log::{LogLevel, log};

/// The file of a thread's answered questions, in its folder.
pub const DECISIONS_FILE: &str = "decisions.md";

/// The index of `Decisions that are mine` in `human_file::SECTIONS`.
const DECISIONS_SECTION: usize = 4;

/// The characters of an answer kept in `decisions.md`.
const ANSWER_CHARS: usize = 500;

/// The report's refusal when the change adds dependencies he decides.
pub fn deps_said(names: &[String]) -> String {
	format!("report: this change adds dependencies ({}), which he decides. Ask him.", names.join(", "))
}

/// The classes of `Decisions that are mine` in a `HUMAN.md`: its lines without a list's bullet.
pub fn decision_classes(human: &Human) -> Vec<String> {
	human.0[DECISIONS_SECTION]
		.iter()
		.map(|line| {
			let line = line.trim();
			line.strip_prefix("- ")
				.or_else(|| line.strip_prefix("* "))
				.or_else(|| line.strip_prefix("+ "))
				.unwrap_or(line)
		})
		.map(|line| line.trim().to_owned())
		.filter(|line| !line.is_empty())
		.collect()
}

/// Whether the classes hold `dependencies`.
pub fn decides_dependencies(classes: &[String]) -> bool {
	classes.iter().any(|class| class.to_lowercase().contains("dependencies"))
}

/// The line of a thread's prompt that names his decisions.
pub fn decisions_line(classes: &[String]) -> String {
	format!(
		"Decisions that are his: {}. When your work needs one, stop and ask with the ask tool: the facts, two to four options with one line each, your recommendation. Decide everything else yourself and list it in report_result's decisions.",
		classes.join("; ")
	)
}

/// Whether the report is refused once for dependencies he decides: the classes hold them, the change adds some, the
/// thread asked him nothing and wasn't refused before. The refusal's text.
pub fn deps_refusal(classes: &[String], added: &[String], answered: usize, refused: bool) -> Option<String> {
	(decides_dependencies(classes) && !added.is_empty() && answered == 0 && !refused).then(|| deps_said(added))
}

/// A question of an `ask` call he answered: its call id, the question, its options, his answer and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
	pub id: String,
	pub question: String,
	pub options: Vec<String>,
	pub answer: String,
	pub at: i64,
}

/// The options an `ask` call offered: a form's `<option>` texts and radio or checkbox values, or an older call's
/// `questions[].options` labels.
fn ask_options(args: &Value) -> Vec<String> {
	if let Some(html) = args.get("html").and_then(Value::as_str) {
		let option = regex::Regex::new(r"(?is)<option\b[^>]*>(.*?)</option\s*>").expect("a fixed pattern");
		let choice = regex::Regex::new(r#"(?i)<input\b[^>]*\btype\s*=\s*["']?(?:radio|checkbox)[^>]*>"#)
			.expect("a fixed pattern");
		let value =
			regex::Regex::new(r#"(?i)\svalue\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#).expect("a fixed pattern");
		let mut options: Vec<String> = option
			.captures_iter(html)
			.filter_map(|found| found.get(1).map(|text| text.as_str().trim().to_owned()))
			.collect();
		for input in choice.find_iter(html) {
			if let Some(found) = value.captures(input.as_str()) {
				let text = found.get(1).or_else(|| found.get(2)).or_else(|| found.get(3));
				options.extend(text.map(|text| text.as_str().to_owned()));
			}
		}
		options.retain(|text| !text.is_empty());
		return options;
	}
	let questions = args.get("questions").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
	questions
		.iter()
		.flat_map(|question| question.get("options").and_then(Value::as_array).map_or(&[][..], Vec::as_slice))
		.filter_map(|option| option.as_str().or_else(|| option.get("label").and_then(Value::as_str)))
		.map(str::to_owned)
		.collect()
}

/// White space as single spaces, cut at `ANSWER_CHARS`.
fn flat(text: &str) -> String {
	text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(ANSWER_CHARS).collect()
}

/// The `ask` calls of a session file's text that have their result: what he answered, in order.
pub fn answered_in(session: &str) -> Vec<Answered> {
	let mut asked: HashMap<String, (String, Vec<String>)> = HashMap::new();
	let mut answered = Vec::new();
	for line in session.lines() {
		let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
		let Some(message) = entry.get("message") else { continue };
		match message.get("role").and_then(Value::as_str) {
			Some("assistant") => {
				for part in message.get("content").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
					if part.get("type").and_then(Value::as_str) != Some("toolCall")
						|| part.get("name").and_then(Value::as_str) != Some("ask")
					{
						continue;
					}
					let Some(id) = part.get("id").and_then(Value::as_str) else { continue };
					let args = part.get("arguments").unwrap_or(&Value::Null);
					let question = ask_question(args).unwrap_or_else(|| "(a question)".to_owned());
					asked.insert(id.to_owned(), (question, ask_options(args)));
				}
			}
			Some("toolResult") => {
				let Some(id) = message.get("toolCallId").and_then(Value::as_str) else { continue };
				let Some((question, options)) = asked.remove(id) else { continue };
				let text: Vec<&str> = message
					.get("content")
					.and_then(Value::as_array)
					.map_or(&[][..], Vec::as_slice)
					.iter()
					.filter_map(|part| part.get("text").and_then(Value::as_str))
					.collect();
				let at = message.get("timestamp").and_then(Value::as_i64).unwrap_or_else(now_ms);
				answered.push(Answered { id: id.to_owned(), question, options, answer: flat(&text.join(" ")), at });
			}
			_ => {}
		}
	}
	answered
}

/// The marker of an answered question in `decisions.md`: its call id, so a question is kept once.
fn marker(id: &str) -> String {
	format!("<!-- ask {id} -->")
}

/// Appends `answered` to the decisions file `file` of the thread `title` unless it is there already; whether it was
/// added.
pub fn append_decision(file: &Path, title: &str, answered: &Answered) -> Result<bool> {
	let text = std::fs::read_to_string(file).unwrap_or_default();
	let mark = marker(&answered.id);
	if text.contains(&mark) {
		return Ok(false);
	}
	let mut entry = if text.is_empty() { format!("# Decisions: {title}\n") } else { String::new() };
	let options = if answered.options.is_empty() { "none given".to_owned() } else { answered.options.join(" · ") };
	let _ = write!(
		entry,
		"\n## {}\n{mark}\n- At: {} {}\n- Options: {options}\n- His answer: {}\n",
		flat(&answered.question),
		local_day(answered.at),
		hhmm(answered.at),
		answered.answer
	);
	if let Some(dir) = file.parent() {
		std::fs::create_dir_all(dir)?;
	}
	use std::io::Write as _;
	let mut out = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
	out.write_all(entry.as_bytes())?;
	Ok(true)
}

/// The questions he answered as `decisions.md` holds them: each question and his answer, in order.
pub fn his_decisions(file: &Path) -> Vec<(String, String)> {
	let text = std::fs::read_to_string(file).unwrap_or_default();
	let mut found = Vec::new();
	let mut question: Option<String> = None;
	for line in text.lines() {
		if let Some(heading) = line.strip_prefix("## ") {
			question = Some(heading.to_owned());
		} else if let Some(answer) = line.strip_prefix("- His answer: ")
			&& let Some(asked) = question.take()
		{
			found.push((asked, answer.to_owned()));
		}
	}
	found
}

/// A thread's `decisions.md`.
pub fn decisions_file(project_id: &str, task_id: &str) -> PathBuf {
	task_dir(project_id, task_id).join(DECISIONS_FILE)
}

/// The questions of `thread`'s session he answered and `decisions.md` doesn't hold yet go there, each journalled
/// `decision {question, answer}`. Only for a thread with decisions that are his; how many it holds now.
pub fn questions_answered(c: &ServiceContext, thread: &ThreadRef) -> usize {
	let (session, file, title, classes) = thread.with(|t| {
		let task = t.task.as_ref();
		let classes = task.and_then(|task| task.contract.as_ref()).map(|c| c.decisions.clone()).unwrap_or_default();
		let file = task.map(|task| decisions_file(&t.project.id, &task.id));
		(t.session_path.clone(), file, t.title.clone(), classes)
	});
	let Some(file) = file.filter(|_| !classes.is_empty()) else { return 0 };
	if let Some(session) = session
		&& let Ok(text) = std::fs::read_to_string(&session)
	{
		for answered in answered_in(&text) {
			match append_decision(&file, &title, &answered) {
				Ok(true) => thread.with(|t| {
					let fields = json!({ "question": answered.question, "answer": answered.answer });
					c.journal.thread("decision", t, fields);
				}),
				Ok(false) => {}
				Err(error) => {
					log(LogLevel::Warn, "contract", &format!("{title}'s decision wasn't kept: {error}"), None)
				}
			}
		}
	}
	his_decisions(&file).len()
}

/// The page's `Decisions` section (0746): `You decided` from `decisions.md`, then `The thread decided` from its
/// report; none when both are empty.
pub fn decisions_section(his: &[(String, String)], thread: &[ReportedDecision]) -> Option<Section> {
	if his.is_empty() && thread.is_empty() {
		return None;
	}
	let mut body = vec!["You decided".to_owned()];
	if his.is_empty() {
		body.push("- nothing yet".to_owned());
	}
	body.extend(his.iter().map(|(question, answer)| format!("- {question}: {answer}")));
	body.extend([String::new(), "The thread decided".to_owned()]);
	if thread.is_empty() {
		body.push("- nothing in its report".to_owned());
	}
	body.extend(thread.iter().map(|d| format!("- {}: {} ({})", d.question, d.choice, d.why)));
	Some(Section::Text { heading: Some("Decisions".to_owned()), body: body.join("\n") })
}
