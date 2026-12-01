//! Tests of `timeline.rs` (0735): the rows from a fixture journal, and the section of a thread that kept turns.

use std::fs;

use serde_json::json;

use super::*;
use crate::frontier::server::turns::tests::world;

fn line(at: i64, kind: &str, thread: &str, rest: serde_json::Value) -> String {
	let mut value = json!({ "at": at, "kind": kind, "project": "p-demo", "thread": thread });
	value.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
	value.to_string()
}

fn journal() -> String {
	[
		line(1, "thread_started", "t-1", json!({})),
		line(2, "setup", "t-1", json!({ "step": "install", "exit": 0, "ms": 5 })),
		line(3, "plan_approved", "t-1", json!({})),
		line(4, "turn", "t-1", json!({ "n": 1, "tree": "bbb", "base": "aaa", "files": 3, "added": 41, "deleted": 7 })),
		line(5, "gate", "t-1", json!({ "depth": "quick", "command": "mise run quick", "exit": 0 })),
		line(6, "gate", "t-1", json!({ "depth": "full", "command": "mise run verify", "exit": 1 })),
		line(7, "report", "t-1", json!({ "outcome": "done" })),
		line(8, "review_ready", "t-1", json!({ "notes": 2, "blocking": 1 })),
		line(9, "sent_back", "t-1", json!({})),
		line(10, "turn", "t-1", json!({ "n": 2, "tree": "ccc", "base": "bbb", "files": 1, "added": 1, "deleted": 0 })),
		line(11, "review_ready", "t-1", json!({ "notes": 1, "blocking": 0 })),
		line(12, "door", "t-1", json!({ "door": "push", "tree": "ccc", "verdict": "passed" })),
		line(13, "allow", "t-1", json!({ "what": "merge", "answer": "allow" })),
		line(14, "ci", "t-1", json!({ "branch": "feature/x", "conclusion": "success" })),
		// Another thread's, another project's, a kind the page doesn't show and a line that isn't one.
		line(15, "turn", "t-2", json!({ "n": 1, "tree": "x", "base": "y", "files": 1, "added": 1, "deleted": 1 })),
		line(16, "woke", "t-1", json!({})),
		"not json".to_owned(),
		json!({ "at": 17, "kind": "report", "project": "p-other", "thread": "t-1" }).to_string(),
	]
	.join("\n")
}

#[test]
fn the_rows_are_the_threads_events_in_the_journals_order_in_the_pages_words() {
	let found = events(&journal(), "p-demo", "t-1");
	let texts: Vec<&str> = found.iter().map(|event| event.text.as_str()).collect();
	assert_eq!(
		texts,
		[
			"started",
			"setup install: ok",
			"plan approved",
			"turn 1 \u{b7} 3 files +41 \u{2212}7",
			"verify failed",
			"report",
			"review round 1: 2 findings",
			"sent back",
			"turn 2 \u{b7} 1 file +1 \u{2212}0",
			"review round 2: 1 finding",
			"door push: passed",
			"Allow: merge",
			"CI feature/x: success",
		]
	);
	assert_eq!(found[3].turn, Some((1, "aaa".to_owned(), "bbb".to_owned())));
	assert_eq!(found[0].at_ms, 1);
	assert!(found.iter().filter(|event| event.turn.is_some()).count() == 2);
}

#[test]
fn a_checkpoint_before_a_rewind_a_denied_allow_a_failed_setup_and_the_ends_are_said() {
	let text = [
		line(
			1,
			"turn",
			"t-1",
			json!({ "n": 3, "tree": "c", "base": "b", "files": 1, "added": 2, "deleted": 0, "before_rewind": true }),
		),
		line(2, "rewound", "t-1", json!({ "to": 1 })),
		line(3, "allow", "t-1", json!({ "what": "pr", "answer": "deny" })),
		line(4, "setup", "t-1", json!({ "step": "setup", "exit": 3, "ms": 1 })),
		line(5, "setup", "t-1", json!({ "step": "install", "exit": null, "ms": 1 })),
		line(6, "stuck", "t-1", json!({ "gate": "mise run quick" })),
		line(7, "finished", "t-1", json!({ "mode": "merge" })),
	]
	.join("\n");
	let texts: Vec<String> = events(&text, "p-demo", "t-1").into_iter().map(|event| event.text).collect();
	assert_eq!(
		texts,
		[
			"turn 3 \u{b7} 1 file +2 \u{2212}0 (kept before a rewind)",
			"rewound to turn 1",
			"Deny: pr",
			"setup setup: failed (exit 3)",
			"setup install: ran past its limit",
			"stuck: quick failed",
			"finished (merge)",
		]
	);
}

#[tokio::test]
async fn the_section_gives_a_kept_turn_its_files_and_no_row_without_events() {
	let w = world(true);
	assert!(section(&w.thread.get()).await.is_none());
	w.turn("a.txt", "one\ntwo\n").await;
	fs::write(w.path.join("README.md"), "demo\nmore\n").unwrap();
	w.turn("b.txt", "x\n").await;
	let Some(Section::Timeline { heading, rows }) = section(&w.thread.get()).await else { panic!("no timeline") };
	assert_eq!(heading.as_deref(), Some("Timeline"));
	assert_eq!(rows.len(), 2);
	let first = rows[0].turn.as_ref().unwrap();
	assert_eq!((first.n, first.files.clone()), (1, vec!["a.txt +2 \u{2212}0".to_owned()]));
	let second = rows[1].turn.as_ref().unwrap();
	assert_eq!(second.n, 2);
	assert_eq!(second.files, ["README.md +1 \u{2212}0", "b.txt +1 \u{2212}0"]);
	assert!(rows[1].text.starts_with("turn 2 \u{b7} 2 files +2 \u{2212}0"), "{}", rows[1].text);
	// A turn the thread no longer keeps is a row without the button.
	let id = w.id();
	crate::frontier::server::turns::forget(&w.main, &id).await;
	let Some(Section::Timeline { rows, .. }) = section(&w.thread.get()).await else { panic!("no timeline") };
	assert!(rows.iter().all(|row| row.turn.is_none()));
	assert_eq!(rows.len(), 2);
}
