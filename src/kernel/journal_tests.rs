use serde_json::json;

use super::*;
use crate::shared::testing::temp_jocasta;

fn lines() -> Vec<serde_json::Value> {
	std::fs::read_to_string(data_dir().join(JOURNAL_FILE))
		.unwrap_or_default()
		.lines()
		.map(|line| serde_json::from_str(line).expect("a JSON line"))
		.collect()
}

#[test]
fn each_event_is_one_json_line_with_time_kind_and_who() {
	let _jocasta = temp_jocasta();
	let journal = Journal::default();
	journal.append("stuck", About { project: "p1", thread: Some("t-0001") }, json!({"gate": "quick"}));
	journal.append("slept", About::project("p1"), json!(null));
	let written = lines();
	assert_eq!(written.len(), 2);
	assert_eq!(written[0]["kind"], "stuck");
	assert_eq!(written[0]["project"], "p1");
	assert_eq!(written[0]["thread"], "t-0001");
	assert_eq!(written[0]["gate"], "quick");
	assert!(written[0]["at"].as_i64().unwrap() > 0);
	assert_eq!(written[1]["kind"], "slept");
	assert!(written[1].get("thread").is_none());
}

#[test]
fn a_write_that_fails_is_logged_and_never_returned() {
	let jocasta = temp_jocasta();
	// A file where the data folder should be: nothing can be appended below it.
	let blocked = jocasta.root().join("blocked");
	std::fs::write(&blocked, "x").unwrap();
	let mut jocasta = jocasta;
	jocasta.set_var("JOCASTA_DATA_DIR", Some(&blocked.join("data").display().to_string()));
	Journal::default().append("gate", About::project("p1"), json!({}));
}

fn thread_in(project: &str) -> Thread {
	let project = crate::shared::projects::Project {
		id: project.to_owned(),
		identity: String::new(),
		name: "acme".to_owned(),
		main_path: std::path::PathBuf::from("/code/acme"),
		git: true,
		paths: Vec::new(),
	};
	Thread::new("1-1", "w1", project, "Readme line", "feature/readme")
}

#[test]
fn a_line_about_a_thread_whose_session_is_known_points_into_it_by_name_and_size_0749() {
	let jocasta = temp_jocasta();
	let session = jocasta.root().join("2026-12-01_abc.jsonl");
	let (header, entry) = ("{\"type\":\"session\"}\n", "{\"type\":\"message\"}\n");
	std::fs::write(&session, format!("{header}{entry}")).unwrap();
	let mut thread = thread_in("p1");
	let journal = Journal::default();
	// Before its session is known, nothing points anywhere.
	journal.thread("turn", &thread, json!({ "n": 1 }));
	thread.session_path = Some(session.clone());
	journal.thread("turn", &thread, json!({ "n": 2 }));
	std::fs::write(&session, format!("{header}{entry}{entry}")).unwrap();
	journal.thread("plan_rejected", &thread, json!({}));
	// A session that is gone points nowhere rather than failing.
	thread.session_path = Some(jocasta.root().join("gone.jsonl"));
	journal.thread("turn", &thread, json!({ "n": 3 }));
	let written = lines();
	assert!(written[0].get("session").is_none() && written[0].get("offset").is_none());
	assert_eq!(written[1]["session"], "2026-12-01_abc.jsonl");
	assert_eq!(written[1]["offset"], header.len() + entry.len());
	assert_eq!(written[1]["n"], 2);
	assert_eq!(written[2]["kind"], "plan_rejected");
	assert_eq!(written[2]["offset"], header.len() + 2 * entry.len());
	assert!(written[3].get("session").is_none());
}

#[test]
fn a_waited_line_says_what_for_and_how_long_since_the_wait_began_0749() {
	let _jocasta = temp_jocasta();
	let journal = Journal::default();
	let thread = thread_in("p1");
	journal.waited(&thread, WaitedFor::Plan, now_ms() - 5_000);
	journal.waited_about(About { project: "p1", thread: Some("t-1") }, WaitedFor::Allow, now_ms() - 1_000);
	// A wait that began after now (a clock step) is never negative.
	journal.waited(&thread, WaitedFor::Review, now_ms() + 60_000);
	let written = lines();
	assert_eq!(written[0]["kind"], "waited");
	assert_eq!(written[0]["for"], "plan");
	assert!((5_000..60_000).contains(&written[0]["ms"].as_i64().unwrap()), "{}", written[0]);
	assert_eq!(written[1]["for"], "allow");
	assert_eq!(written[1]["thread"], "t-1");
	assert_eq!(written[2]["for"], "review");
	assert_eq!(written[2]["ms"], 0);
	let names: Vec<&str> =
		[WaitedFor::Plan, WaitedFor::Question, WaitedFor::Allow, WaitedFor::Review].map(WaitedFor::as_str).to_vec();
	assert_eq!(names, ["plan", "question", "allow", "review"]);
}

#[test]
fn a_threads_wait_on_him_keeps_its_first_start_and_ends_only_by_an_answer_to_it_0749() {
	let mut thread = thread_in("p1");
	assert_eq!(thread.answered(&[WaitedFor::Question]), None);
	thread.wait_on_him(WaitedFor::Review);
	let since = thread.waits_on_him.unwrap().1;
	// A second wait while one is open keeps the first.
	thread.wait_on_him(WaitedFor::Question);
	assert_eq!(thread.waits_on_him, Some((WaitedFor::Review, since)));
	// An answer to a plan or a question doesn't end a review's wait.
	assert_eq!(thread.answered(&[WaitedFor::Plan, WaitedFor::Question]), None);
	assert_eq!(thread.answered(&[WaitedFor::Review]), Some((WaitedFor::Review, since)));
	assert_eq!(thread.waits_on_him, None);
}
