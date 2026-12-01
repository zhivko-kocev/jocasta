use jocasta::shared::testing::temp_dir;

use super::*;

fn class(command: &str) -> (bool, bool, bool) {
	let c = shell_class(command);
	(c.search_or_read, c.env_setup, c.ci_poll)
}

#[test]
fn a_command_that_only_looks_is_search_or_read_after_any_leading_cd() {
	assert_eq!(class("rg -n foo src"), (true, false, false));
	assert_eq!(class("cd D:/jocasta && git log --oneline -5"), (true, false, false));
	assert_eq!(class("cd /x; cd y\nls -la | head"), (true, false, false));
	assert_eq!(class("git -C /repo status --short"), (true, false, false));
	assert_eq!(class("C:/tools/rg.exe pattern"), (true, false, false));
}

#[test]
fn a_command_that_changes_something_is_not_search_or_read() {
	assert!(!class("git commit -m x").0);
	assert!(!class("cargo build").0);
	assert!(!class("cat a > b").0);
	assert!(!class("echo x >> notes.txt").0);
	assert!(!class("sed -i s/a/b/ f").0);
	assert!(!class("ls && rm -rf x").0);
	assert!(!class("grep x f; mv a b").0);
	assert!(!class("cp a b").0);
}

#[test]
fn a_redirect_to_the_null_device_or_into_a_stream_does_not_count_as_a_write() {
	assert!(class("rg x 2>/dev/null").0);
	assert!(class("rg x 2>&1 | head").0);
	assert!(class("rg x > /dev/null").0);
	assert!(class("rg 'a->b' src").0);
}

#[test]
fn a_command_that_begins_by_setting_the_environment_up_is_env_setup() {
	assert_eq!(class("export A=1 && cargo test"), (false, true, false));
	assert_eq!(class("cd x && . ./env.sh; cargo test"), (false, true, false));
	assert_eq!(class("source env && make"), (false, true, false));
	assert!(!class("cargo test && export A=1").1);
}

#[test]
fn a_ci_poll_is_found_anywhere_in_the_command() {
	assert!(shell_class("gh run view 123 --log-failed").ci_poll);
	assert!(shell_class("sleep 30 && gh pr  checks 4").ci_poll);
	assert!(shell_class("gh run list").ci_poll);
	assert!(!shell_class("gh pr create").ci_poll);
}

#[test]
fn a_read_path_loses_its_selector_and_the_projects_folder() {
	assert_eq!(read_target("D:/jocasta/docs/plan.md:100-120", "d:/jocasta"), "docs/plan.md");
	assert_eq!(read_target("D:\\jocasta\\src\\a.rs:raw", "d:/jocasta"), "src/a.rs");
	assert_eq!(read_target("src/a.rs:5,9-12", "d:/jocasta"), "src/a.rs");
	assert_eq!(read_target("./AGENTS.md", "d:/jocasta"), "AGENTS.md");
	assert_eq!(read_target("D:/other/x.md", "d:/jocasta"), "D:/other/x.md");
	assert_eq!(read_target("D:/jocasta-old/x.md", "d:/jocasta"), "D:/jocasta-old/x.md");
}

#[test]
fn a_session_is_in_the_project_when_its_cwd_is_the_folder_or_inside_it() {
	assert!(in_project("D:\\jocasta", "d:/jocasta"));
	assert!(in_project("D:/jocasta/bench", "d:/jocasta"));
	assert!(!in_project("D:/jocasta.wt/x", "d:/jocasta"));
	assert!(!in_project("D:/jocasta2", "d:/jocasta"));
}

#[test]
fn percentages_have_one_decimal_and_an_empty_whole_is_zero() {
	assert_eq!(percent(2968, 4957), 59.9);
	assert_eq!(percent(1, 3), 33.3);
	assert_eq!(percent(0, 0), 0.0);
}

fn call(at: &str, id: &str, name: &str, arguments: &str) -> String {
	format!(
		r#"{{"type":"message","id":"{id}","timestamp":"{at}","message":{{"role":"assistant","content":[{{"type":"toolCall","id":"{id}","name":"{name}","arguments":{arguments}}}]}}}}"#
	)
}

fn failure(at: &str, tool: &str) -> String {
	format!(
		r#"{{"type":"message","id":"r","timestamp":"{at}","message":{{"role":"toolResult","toolName":"{tool}","isError":true,"content":[]}}}}"#
	)
}

#[test]
fn a_tally_counts_calls_failures_and_reads_inside_its_window_only() {
	let since = date_parse("2026-11-10T00:00:00Z").expect("a date");
	let text = [
		r#"{"type":"session","id":"s","timestamp":"2026-11-01T00:00:00Z","cwd":"D:/p"}"#.to_owned(),
		call("2026-11-01T01:00:00Z", "old", "bash", r#"{"command":"rg x"}"#),
		call("2026-11-11T01:00:00Z", "a", "bash", r#"{"command":"cd D:/p && rg x"}"#),
		call("2026-11-11T01:00:01Z", "b", "bash", r#"{"command":"export A=1 && gh run view 1"}"#),
		call("2026-11-11T01:00:02Z", "c", "read", r#"{"path":"D:/p/docs/plan.md:1-9"}"#),
		call("2026-11-11T01:00:03Z", "d", "read", r#"{"path":"docs/plan.md"}"#),
		call("2026-11-11T01:00:04Z", "e", "wait", r#"{}"#),
		failure("2026-11-11T01:00:05Z", "bash"),
		failure("2026-11-01T01:00:05Z", "bash"),
		"not json".to_owned(),
	]
	.join("\n");
	let mut tally = Tally::default();
	tally.add_session(&text, "d:/p", since);
	assert_eq!(tally.shell, 2);
	assert_eq!((tally.search_or_read, tally.env_setup, tally.ci_polls), (1, 1, 1));
	assert_eq!(tally.most_read(5), vec![("docs/plan.md".to_owned(), 2)]);
	assert_eq!(tally.by_tool(), vec![("bash".to_owned(), 2, 1), ("read".to_owned(), 2, 0), ("wait".to_owned(), 1, 0)]);
	let value = summary(&tally, "D:/p", 21, since);
	assert_eq!(value["waitCalls"], 1);
	assert_eq!(value["failed"], 1);
	assert_eq!(value["shellOnlySearchOrReadPct"], 50.0);
}

#[test]
fn only_the_sessions_of_the_project_are_read_and_the_summary_is_written() {
	let root = temp_dir("friction");
	let sessions = root.path().join("sessions");
	let write = |dir: &str, name: &str, cwd: &str| {
		let folder = sessions.join(dir);
		fs::create_dir_all(&folder).expect("a folder");
		let header = format!(r#"{{"type":"session","id":"s","timestamp":"2026-11-11T00:00:00Z","cwd":"{cwd}"}}"#);
		let body = call("2026-11-11T01:00:00Z", "a", "wait", "{}");
		fs::write(folder.join(name), format!("{header}\n{body}\n")).expect("a session");
	};
	write("--p--", "a.jsonl", "D:/p");
	write("--p-sub--", "b.jsonl", "D:/p/sub");
	write("--q--", "c.jsonl", "D:/q");
	let tally = read_project(&sessions, "d:/p", 0).expect("read");
	assert_eq!(tally.sessions, 2);
	assert_eq!(tally.calls.get("wait"), Some(&2));
}
