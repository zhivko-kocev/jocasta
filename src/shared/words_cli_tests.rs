use std::cell::RefCell;
use std::io::Write;

use serde_json::json;

use super::*;
use crate::kernel::bridge::Role;
use crate::kernel::tool_specs::tools_for;
use crate::shared::route::{Route, route};
use crate::shared::testing::temp_dir;
use crate::shared::thread_cli::{CliWord, cli_request};

/// An argv that runs `word` with placeholder arguments. A word without one fails [`parity`], so a new row brings its own.
fn sample(word: &str) -> Vec<&'static str> {
	match word {
		"thread list" => vec!["thread", "list"],
		"thread new" => vec!["thread", "new", "acme", "Retry the login"],
		"sketch start" => vec!["try", "acme", "What if retries backed off?"],
		"thread status" => vec!["thread", "status", "Retry"],
		"thread send" => vec!["thread", "send", "Retry", "Go on."],
		"thread stop" => vec!["thread", "stop", "Retry"],
		"thread finish" => vec!["thread", "finish", "Retry", "merge"],
		"brief open" => vec!["brief", "open", "-"],
		"today" => vec!["today"],
		"note" => vec!["note", "acme", "Check the retries."],
		"remind" => vec!["remind", "Stand-up", "--at", "09:30"],
		"inbox done" => vec!["inbox", "done", "3"],
		"worklog" => vec!["worklog"],
		"lesson" => vec!["lesson", "acme", "--title", "Retries", "--when", "adding a call", "--rule", "Retry twice."],
		"review big-picture" => vec!["review", "big-picture", "acme"],
		"worktree remove" => vec!["worktree", "remove", "/tmp/acme-retry"],
		other => panic!("the word {other} has no sample argv here"),
	}
}

/// The service command an argv reaches; a brief opens through the service's `brief open`.
fn service_command(argv: &[&str]) -> String {
	let args: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
	let routed = route(&args).unwrap_or_else(|error| panic!("{argv:?} doesn't route: {error}"));
	match routed {
		Route::Thread { args } => cli_request(CliWord::Thread, &args).expect("a thread request").command,
		Route::Worktree { args } => cli_request(CliWord::Worktree, &args).expect("a worktree request").command,
		Route::Word(call) => call.request().command,
		Route::BriefOpen { .. } => "brief open".to_owned(),
		other => panic!("{argv:?} routed to {other:?}, which reaches no service command"),
	}
}

/// K2 (0741): every boss tool has a word, and every word routes to the service command of its name.
///
/// Why it catches a boss-only tool: `tools_for(Role::Boss, _)` is the list the boss pane's omp is given. A tool added to
/// it in `tool_specs.rs` without a row in [`BOSS_TOOL_WORDS`] (or a reason in [`BOSS_ONLY`]) is a name the first loop
/// finds in neither table, and the test fails naming it. A row whose word is renamed or dropped from `route.rs` fails
/// the second loop: its argv no longer routes, or reaches another command.
#[test]
fn parity() {
	for layer in [false, true] {
		for tool in tools_for(Role::Boss, layer) {
			let worded = BOSS_TOOL_WORDS.iter().any(|(name, _)| *name == tool.name);
			let excepted = BOSS_ONLY.iter().any(|(name, _)| *name == tool.name);
			assert!(
				worded != excepted,
				"the boss tool {} needs exactly one: a word, or a reason it has none",
				tool.name
			);
		}
	}
	let boss: Vec<&str> = tools_for(Role::Boss, true).iter().map(|tool| tool.name).collect();
	for (tool, word) in BOSS_TOOL_WORDS.iter().chain(BOSS_ONLY) {
		assert!(boss.contains(tool), "{tool} is no boss tool any more; drop its row");
		if BOSS_ONLY.iter().any(|(name, _)| name == tool) {
			continue;
		}
		assert_eq!(service_command(&sample(word)), *word, "the word of {tool}");
	}
}

#[test]
fn the_reads_go_at_once_and_every_change_asks_his_allow() {
	let lesson = LessonWords {
		project: "acme".into(),
		title: "Retries".into(),
		applies_when: "adding a call".into(),
		rule: "Retry twice.".into(),
		source: None,
		retire_when: Some("the client retries".into()),
	};
	let reads = [WordCall::Today, WordCall::Usage { days: 30 }, WordCall::Ps, WordCall::Why { thread: "Retry".into() }];
	assert_eq!(serde_json::Value::Object(reads[1].request().args), json!({ "days": 30 }));
	assert_eq!(reads[1].request().command, "usage");
	let changes = [
		WordCall::Note { project: "acme".into(), text: "x".into() },
		WordCall::Remind { text: "x".into(), at: "09:30".into(), project: None },
		WordCall::InboxDone { id: 3 },
		WordCall::Worklog { project: None, date: None },
		WordCall::BigPicture { project: "acme".into() },
		WordCall::Lesson(lesson),
		WordCall::Try { project: "acme".into(), what_if: "What if?".into(), n: Some(2) },
	];
	assert!(reads.iter().all(|call| !call.request().asks));
	assert!(changes.iter().all(|call| call.request().asks));
	let request = changes[5].request();
	assert_eq!(
		serde_json::Value::Object(request.args),
		json!({ "project": "acme", "title": "Retries", "applies_when": "adding a call", "rule": "Retry twice.", "retire_when": "the client retries" })
	);
	let remind = changes[1].request();
	assert_eq!(serde_json::Value::Object(remind.args), json!({ "text": "x", "at": "09:30" }), "no project key");
	assert_eq!(serde_json::Value::Object(changes[2].request().args), json!({ "id": 3 }));
}

#[test]
fn try_asks_and_takes_n_from_1_to_3_and_try_graduate_routes_to_its_own_command_0756() {
	let routed = |argv: &[&str]| route(&argv.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>());
	let Ok(Route::Word(call)) = routed(&["try", "acme", "What if retries backed off?", "--n", "3"]) else {
		panic!("try doesn't route")
	};
	let request = call.request();
	assert_eq!((request.command.as_str(), request.asks), ("sketch start", true));
	assert_eq!(
		serde_json::Value::Object(request.args),
		json!({ "project": "acme", "what_if": "What if retries backed off?", "n": 3 })
	);
	let Ok(Route::Word(call)) = routed(&["try", "graduate", "Backoff"]) else { panic!("try graduate doesn't route") };
	let request = call.request();
	assert_eq!((request.command.as_str(), request.asks), ("sketch graduate", false));
	assert_eq!(serde_json::Value::Object(request.args), json!({ "thread": "Backoff" }));
	for bad in [&["try", "acme"][..], &["try", "acme", "x", "--n", "4"], &["try", "acme", "x", "--n", "0"], &["try"]] {
		assert_eq!(routed(bad).map(|_| ()).unwrap_err().exit_code(), 2, "{bad:?}");
	}
}

#[test]
fn log_filters_by_thread_and_kind_and_without_one_keeps_every_line() {
	let line = r#"{"at":1,"kind":"queued","project":"p","thread":"q-0001"}"#;
	assert!(LogWords::default().keeps(line));
	assert!(LogWords::default().keeps("not json"));
	let kind = |kind: &str| LogWords { kind: Some(kind.into()), ..LogWords::default() };
	let thread = |thread: &str| LogWords { thread: Some(thread.into()), ..LogWords::default() };
	assert!(kind("queued").keeps(line));
	assert!(!kind("report").keeps(line));
	assert!(thread("q-0001").keeps(line));
	assert!(!thread("q-0002").keeps(line));
	assert!(!kind("queued").keeps("not json"));
	let both = LogWords { thread: Some("q-0001".into()), kind: Some("report".into()), follow: false };
	assert!(!both.keeps(line));
}

#[test]
fn lines_are_read_whole_from_the_offset_and_a_replaced_file_from_its_start() {
	let dir = temp_dir("log");
	let file = dir.path().join("journal.jsonl");
	assert_eq!(lines_from(&file, 0).unwrap(), (Vec::new(), 0), "no file yet is no line");
	std::fs::write(&file, "a\nb\npart").unwrap();
	let (lines, offset) = lines_from(&file, 0).unwrap();
	assert_eq!((lines, offset), (vec!["a".to_owned(), "b".to_owned()], 4));
	std::fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(b"ial\nc\n").unwrap();
	assert_eq!(lines_from(&file, 4).unwrap(), (vec!["partial".to_owned(), "c".to_owned()], 14));
	assert_eq!(lines_from(&file, 14).unwrap(), (Vec::new(), 14));
	std::fs::write(&file, "new\n").unwrap();
	assert_eq!(lines_from(&file, 14).unwrap(), (vec!["new".to_owned()], 4));
}

#[tokio::test]
async fn log_prints_the_kept_lines_and_says_when_there_is_no_journal_yet() {
	let dir = temp_dir("log");
	let file = dir.path().join("journal.jsonl");
	let (printed, errors) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
	let print = |line: &str| printed.borrow_mut().push(line.to_owned());
	let print_error = |line: &str| errors.borrow_mut().push(line.to_owned());
	assert_eq!(run_log(&LogWords::default(), &file, print, print_error).await, EXIT.done);
	assert!(errors.borrow()[0].starts_with("jocasta: the journal is empty: "), "{:?}", errors.borrow());
	std::fs::write(&file, "{\"kind\":\"queued\"}\n{\"kind\":\"report\"}\n").unwrap();
	let words = LogWords { kind: Some("report".into()), ..LogWords::default() };
	assert_eq!(run_log(&words, &file, print, print_error).await, EXIT.done);
	assert_eq!(*printed.borrow(), vec![r#"{"kind":"report"}"#.to_owned()]);
}
