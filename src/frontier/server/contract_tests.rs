use std::path::Path;

use serde_json::json;

use super::*;
use crate::frontier::brief::model::Section;
use crate::frontier::server::decisions::*;
use crate::frontier::server::human_file::parse;
use crate::frontier::server::report::ReportedDecision;
use crate::frontier::server::thread_start::{mine_of, paths_of};
use crate::frontier::server::wording::Door;
use crate::shared::testing::temp_dir;

fn strings(items: &[&str]) -> Vec<String> {
	items.iter().map(|item| (*item).to_owned()).collect()
}

fn git(dir: &Path, args: &[&str]) {
	let mut command = std::process::Command::new("git");
	command.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(dir);
	crate::shared::env::apply_to(&mut command);
	let output = command.output().expect("running git");
	assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

/// A repository on `main` with one commit, and a branch `feature/x` checked out from it.
fn repo(dir: &Path) {
	git(dir, &["init", "-q", "-b", "main"]);
	std::fs::create_dir_all(dir.join("src/auth")).unwrap();
	std::fs::write(dir.join("README.md"), "demo\n").unwrap();
	git(dir, &["add", "."]);
	git(dir, &["commit", "-q", "-m", "init"]);
	git(dir, &["checkout", "-q", "-b", "feature/x"]);
}

const STUB: &str =
	"fn retry() {\n\t// JOCASTA-MINE-BEGIN retry\n\ttodo!() // JOCASTA-MINE-TODO\n\t// JOCASTA-MINE-END retry\n}\n";
const WRITTEN: &str =
	"fn retry() {\n\t// JOCASTA-MINE-BEGIN retry\n\tfor _ in 0..2 { call(); }\n\t// JOCASTA-MINE-END retry\n}\n";

fn of(files: &[(&str, &str)]) -> BTreeMap<String, Region> {
	let files: Vec<(String, String)> =
		files.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect();
	regions(&files, &strings(&["retry"]))
}

#[test]
fn paths_and_mine_are_lists_a_bad_glob_or_a_name_of_two_words_is_refused_by_the_door() {
	assert_eq!(paths_of(None, Door::Boss).unwrap(), Vec::<String>::new());
	assert_eq!(
		paths_of(Some(&json!([" src/** ", "docs/*.md"])), Door::Boss).unwrap(),
		strings(&["src/**", "docs/*.md"])
	);
	let bad = paths_of(Some(&json!(["src/[a"])), Door::Cli).unwrap_err().to_string();
	assert!(bad.contains("paths: src/[a isn't a glob"), "{bad}");
	assert!(paths_of(Some(&json!("src/**")), Door::Boss).is_err());
	assert_eq!(mine_of(Some(&json!(["retry"])), Door::Boss).unwrap(), strings(&["retry"]));
	let two = mine_of(Some(&json!(["the retry"])), Door::Boss).unwrap_err().to_string();
	assert!(two.ends_with("mine is a list of names, each one word."), "{two}");
	assert!(mine_of(Some(&json!([""])), Door::Boss).is_err());
}

#[test]
fn a_changed_file_outside_the_threads_paths_fails_the_gate_with_its_line() {
	let globs = strings(&["src/auth/**", "tests/*.rs"]);
	let files = strings(&["src/auth/login.rs", "tests/login.rs", "Cargo.toml", "src/main.rs"]);
	assert_eq!(outside(&files, &globs), strings(&["Cargo.toml", "src/main.rs"]));
	assert_eq!(outside(&files, &[]), Vec::<String>::new());
	assert_eq!(
		outside_said("Cargo.toml", &globs),
		"gate: Cargo.toml is outside this thread's paths (src/auth/**, tests/*.rs)"
	);
}

#[tokio::test]
async fn the_changed_files_are_the_branchs_committed_uncommitted_and_new_ones_since_trunk() {
	let dir = temp_dir("contract-changed");
	repo(dir.path());
	std::fs::write(dir.path().join("src/auth/login.rs"), "fn login() {}\n").unwrap();
	git(dir.path(), &["add", "."]);
	git(dir.path(), &["commit", "-q", "-m", "login"]);
	std::fs::write(dir.path().join("README.md"), "demo, changed\n").unwrap();
	std::fs::write(dir.path().join("notes.txt"), "new\n").unwrap();
	let files = changed_files(dir.path(), "main").await;
	assert_eq!(files, strings(&["README.md", "notes.txt", "src/auth/login.rs"]));
	let globs = strings(&["src/auth/**"]);
	let said: Vec<String> = outside(&files, &globs).iter().map(|file| outside_said(file, &globs)).collect();
	assert_eq!(
		said,
		[
			"gate: README.md is outside this thread's paths (src/auth/**)",
			"gate: notes.txt is outside this thread's paths (src/auth/**)"
		]
	);
}

#[test]
fn a_region_is_the_lines_between_its_markers_for_a_name_the_thread_was_given() {
	let text = "a\n// JOCASTA-MINE-BEGIN retry\nx\ny\n// JOCASTA-MINE-END retry\n# JOCASTA-MINE-BEGIN other\nz\n";
	assert_eq!(regions_in(text, &strings(&["retry"])), vec![("retry".to_owned(), strings(&["x", "y"]))]);
	// Unclosed, it runs to the file's end, so removing the end marker is a change too.
	assert_eq!(regions_in(text, &strings(&["other"])), vec![("other".to_owned(), strings(&["z"]))]);
	let stub = &of(&[("src/retry.rs", STUB)])["retry"];
	assert!(stub.todo);
	assert_eq!(stub.lines, 1);
	assert!(!of(&[("src/retry.rs", WRITTEN)])["retry"].todo);
	assert_ne!(stub.hash, of(&[("src/retry.rs", WRITTEN)])["retry"].hash);
}

#[test]
fn a_change_inside_a_region_in_the_agents_turn_after_it_first_existed_fails_with_lines_inside_name_are_his() {
	let mut state = ContractState::default();
	// The turn that made the stub: nothing is his yet, so nothing fails.
	assert!(state.changed(&of(&[("src/retry.rs", STUB)])).is_empty());
	state.turn_ended(&of(&[("src/retry.rs", STUB)]));
	// Its next turn edits inside the region.
	let filled = of(&[("src/retry.rs", WRITTEN)]);
	assert_eq!(state.changed(&filled), strings(&["retry"]));
	assert_eq!(reserved_said("retry"), "gate: lines inside retry are his (reserved work); revert them.");
	// The agent's own edit is not his: the next turn's start says nothing, and the change still fails.
	state.turn_ended(&filled);
	assert!(state.between_turns(&filled).is_empty());
	assert_eq!(state.changed(&filled), strings(&["retry"]));
	// Reverted, it passes; removing the region fails too.
	assert!(state.changed(&of(&[("src/retry.rs", STUB)])).is_empty());
	assert_eq!(state.changed(&BTreeMap::new()), strings(&["retry"]));
}

#[test]
fn a_change_between_turns_is_his_by_hand_with_its_lines_and_becomes_what_the_agent_must_keep() {
	let mut state = ContractState::default();
	state.turn_ended(&of(&[("src/retry.rs", STUB)]));
	let written = of(&[("src/retry.rs", WRITTEN)]);
	assert_eq!(state.between_turns(&written), vec![("retry".to_owned(), 1)]);
	// Once: a second look at the same lines says nothing, and they are his now.
	assert!(state.between_turns(&written).is_empty());
	assert!(state.changed(&written).is_empty());
	assert_eq!(state.changed(&of(&[("src/retry.rs", STUB)])), strings(&["retry"]));
	// He removes it by hand: 0 lines.
	state.turn_ended(&written);
	assert_eq!(state.between_turns(&BTreeMap::new()), vec![("retry".to_owned(), 0)]);
}

#[tokio::test]
async fn the_scan_finds_regions_in_tracked_and_new_files_and_leaves_ignored_ones_out() {
	let dir = temp_dir("contract-scan");
	repo(dir.path());
	std::fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
	std::fs::write(dir.path().join("src/retry.rs"), STUB).unwrap();
	std::fs::create_dir_all(dir.path().join("target")).unwrap();
	std::fs::write(dir.path().join("target/copy.rs"), WRITTEN).unwrap();
	let found = scan(dir.path(), &strings(&["retry"])).await;
	assert_eq!(found, of(&[("src/retry.rs", STUB)]));
	assert!(scan(dir.path(), &[]).await.is_empty());
}

#[test]
fn the_decision_classes_are_the_sections_lines_without_bullets_and_dependencies_is_found_in_them() {
	let human = parse(
		"## Decisions that are mine\n- Dependencies I add\n* the public API\nschema changes\n## Taste\n- small\n",
	);
	let classes = decision_classes(&human);
	assert_eq!(classes, strings(&["Dependencies I add", "the public API", "schema changes"]));
	assert!(decides_dependencies(&classes));
	assert!(!decides_dependencies(&strings(&["the public API"])));
	assert_eq!(
		decisions_line(&strings(&["dependencies", "the public API"])),
		"Decisions that are his: dependencies; the public API. When your work needs one, stop and ask with the ask tool: the facts, two to four options with one line each, your recommendation. Decide everything else yourself and list it in report_result's decisions."
	);
}

#[test]
fn a_report_that_adds_dependencies_he_decides_is_refused_once_and_never_after_a_question() {
	let classes = strings(&["dependencies"]);
	let added = strings(&["left-pad", "serde"]);
	assert_eq!(
		deps_refusal(&classes, &added, 0, false).as_deref(),
		Some("report: this change adds dependencies (left-pad, serde), which he decides. Ask him.")
	);
	// Once: refused before, it goes through.
	assert_eq!(deps_refusal(&classes, &added, 0, true), None);
	// It asked him: no refusal.
	assert_eq!(deps_refusal(&classes, &added, 1, false), None);
	// Nothing added, or dependencies not his.
	assert_eq!(deps_refusal(&classes, &[], 0, false), None);
	assert_eq!(deps_refusal(&strings(&["the public API"]), &added, 0, false), None);
}

/// A session where the thread asked `which` with a form and he answered `answer`.
fn session(id: &str, which: &str, answer: Option<&str>) -> String {
	let html = format!(
		"<form><p>{which}</p><label><input type=\"radio\" name=\"lib\" value=\"reqwest\">reqwest</label><label><input type=\"radio\" name=\"lib\" value=\"ureq\">ureq</label></form>"
	);
	let call = json!({"type": "message", "message": {"role": "assistant", "content": [
		{"type": "toolCall", "id": id, "name": "ask", "arguments": {"html": html}}]}});
	let mut lines = vec![call.to_string()];
	if let Some(answer) = answer {
		let result = json!({"type": "message", "message": {"role": "toolResult", "toolCallId": id, "toolName": "ask",
			"timestamp": 1_794_744_000_000_i64, "content": [{"type": "text", "text": answer}]}});
		lines.push(result.to_string());
	}
	lines.join("\n")
}

#[test]
fn an_answered_question_is_appended_to_decisions_md_once_with_its_options_and_his_answer() {
	let dir = temp_dir("contract-decisions");
	let file = dir.path().join("t-0001").join(DECISIONS_FILE);
	let text =
		format!("{}\n{}", session("c1", "Which HTTP client?", Some("lib: ureq")), session("c2", "Unanswered?", None));
	let answered = answered_in(&text);
	assert_eq!(answered.len(), 1, "only the question with its result");
	assert_eq!(answered[0].question, "Which HTTP client?");
	assert_eq!(answered[0].options, strings(&["reqwest", "ureq"]));
	assert_eq!(answered[0].answer, "lib: ureq");
	assert!(append_decision(&file, "Add sync", &answered[0]).unwrap());
	assert!(!append_decision(&file, "Add sync", &answered[0]).unwrap(), "kept once");
	let second = Answered {
		id: "c3".to_owned(),
		question: "Keep v1?".to_owned(),
		options: Vec::new(),
		answer: "yes".to_owned(),
		at: 0,
	};
	assert!(append_decision(&file, "Add sync", &second).unwrap());
	let kept = std::fs::read_to_string(&file).unwrap();
	assert!(kept.starts_with("# Decisions: Add sync\n\n## Which HTTP client?\n<!-- ask c1 -->\n- At: "), "{kept}");
	assert!(kept.contains("- Options: reqwest · ureq\n- His answer: lib: ureq\n"), "{kept}");
	assert!(kept.contains("- Options: none given\n- His answer: yes\n"), "{kept}");
	assert_eq!(
		his_decisions(&file),
		vec![("Which HTTP client?".to_owned(), "lib: ureq".to_owned()), ("Keep v1?".to_owned(), "yes".to_owned())]
	);
}

#[test]
fn the_pages_decisions_section_says_his_then_the_threads_and_is_absent_with_neither() {
	assert_eq!(decisions_section(&[], &[]), None);
	let his = vec![("Which HTTP client?".to_owned(), "ureq".to_owned())];
	let thread = vec![ReportedDecision {
		question: "Where the retry lives".to_owned(),
		choice: "client.rs".to_owned(),
		why: "one caller".to_owned(),
	}];
	let Some(Section::Text { heading, body }) = decisions_section(&his, &thread) else { panic!("a text section") };
	assert_eq!(heading.as_deref(), Some("Decisions"));
	assert_eq!(
		body,
		"You decided\n- Which HTTP client?: ureq\n\nThe thread decided\n- Where the retry lives: client.rs (one caller)"
	);
	let Some(Section::Text { body, .. }) = decisions_section(&[], &thread) else { panic!("a text section") };
	assert!(body.starts_with("You decided\n- nothing yet\n"), "{body}");
}

#[test]
fn the_part_ready_line_names_the_thread_and_the_part() {
	assert_eq!(
		part_ready_said("acme/Add retry", "retry"),
		"acme/Add retry: your part retry is ready; the checks are red until you write it."
	);
}
