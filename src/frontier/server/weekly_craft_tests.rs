//! Tests of `weekly_craft.rs` (0760): the week's three, their picks and file, and the craft counts.

use serde_json::json;

use super::*;
use crate::frontier::server::context::test_context;
use crate::frontier::server::task_file::{CloseFacts, NewTask, close_task, new_task};
use crate::shared::paths::projects_file;
use crate::shared::testing::{temp_dir, temp_jocasta};

const HOUR: i64 = 3_600_000;

fn record(project_id: &str, id: &str, title: &str, close: Option<(i64, CloseHow)>) -> TaskRecord {
	let mut record = new_task(
		NewTask {
			project_id: project_id.to_owned(),
			project: "acme-api".to_owned(),
			title: title.to_owned(),
			..NewTask::default()
		},
		Some(0),
	);
	record.id = id.to_owned();
	record.close = close.map(|(at, how)| crate::frontier::server::task_file::TaskClose { at, how, commit: None });
	record
}

fn week() -> Vec<(String, String, Vec<TaskRecord>)> {
	let tasks = vec![
		record("p1", "t-0001", "Retry", Some((50 * HOUR, CloseHow::Merged))),
		record("p1", "t-0002", "Old", Some((HOUR, CloseHow::Merged))),
		record("p1", "t-0003", "Spike", Some((40 * HOUR, CloseHow::Removed))),
		record("p1", "t-0004", "Open", None),
		record("p1", "t-0005", "Sent", Some((60 * HOUR, CloseHow::Pr))),
	];
	vec![("p1".to_owned(), "acme-api".to_owned(), tasks)]
}

#[test]
fn the_three_list_the_weeks_landed_and_removed_threads_the_picked_first_0760() {
	let listed = candidates(&week(), 10 * HOUR, 100 * HOUR);
	let keys: Vec<&str> = listed.iter().map(|candidate| candidate.key.as_str()).collect();
	assert_eq!(keys, ["p1/t-0003", "p1/t-0001", "p1/t-0005"], "closed in the window, oldest first");
	assert_eq!(listed.iter().map(|c| c.landed).collect::<Vec<_>>(), [false, true, true]);
	let picks = Picks { version: 1, picks: vec!["p1/t-0005".to_owned(), "p1/t-9999".to_owned()] };
	let rows = three_rows(&listed, &picks);
	let shown: Vec<(&str, &str, &str)> =
		rows.iter().map(|row| (row.text.as_str(), row.url.as_deref().unwrap(), row.note.as_deref().unwrap())).collect();
	let day = |at: i64| weekday(at);
	assert_eq!(
		shown,
		[
			("acme-api/Sent", "jocasta:pick/p1/t-0005", format!("picked · landed {}", day(60 * HOUR)).as_str()),
			("acme-api/Spike", "jocasta:pick/p1/t-0003", format!("removed {}", day(40 * HOUR)).as_str()),
			("acme-api/Retry", "jocasta:pick/p1/t-0001", format!("landed {}", day(50 * HOUR)).as_str()),
		]
	);
}

#[test]
fn a_pick_toggles_and_a_fourth_or_an_unlisted_one_is_refused_0760() {
	let listed: Vec<Candidate> = (1..=4)
		.map(|n| Candidate {
			key: format!("p1/t-000{n}"),
			project: "acme-api".to_owned(),
			title: format!("T{n}"),
			landed: true,
			at: n,
		})
		.collect();
	let mut picks = Picks::default();
	for n in 1..=3 {
		picks.toggle(&format!("p1/t-000{n}"), &listed).unwrap();
	}
	let fourth = picks.toggle("p1/t-0004", &listed).unwrap_err();
	assert_eq!(fourth.to_string(), "pick: three are picked already; take one back first.");
	let unlisted = picks.toggle("p1/t-0009", &listed).unwrap_err();
	assert_eq!(unlisted.to_string(), "pick: that thread didn't land or go this week.");
	picks.toggle("p1/t-0002", &listed).unwrap();
	picks.toggle("p1/t-0004", &listed).unwrap();
	assert_eq!(picks.picks, ["p1/t-0001", "p1/t-0003", "p1/t-0004"]);
	// A pick taken back needs no listing: a thread that left the window can still go.
	picks.toggle("p1/t-0001", &[]).unwrap();
	assert_eq!(picks.picks, ["p1/t-0003", "p1/t-0004"]);
}

#[test]
fn the_picks_are_kept_in_the_weeks_file_and_a_bad_one_reads_as_none_0760() {
	let _j = temp_jocasta();
	let picks = Picks { version: 1, picks: vec!["p1/t-0001".to_owned()] };
	picks.save("2026-W49").unwrap();
	let file = data_dir().join("weekly").join("2026-W49.json");
	assert_eq!(picks_file("2026-W49"), file);
	let written: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
	assert_eq!(written, json!({"version": 1, "picks": ["p1/t-0001"]}));
	assert_eq!(Picks::load("2026-W49"), picks);
	assert_eq!(Picks::load("2026-W50"), Picks::default());
	std::fs::write(&file, r#"{"version": 2, "picks": ["x"]}"#).unwrap();
	assert_eq!(Picks::load("2026-W49"), Picks::default());
}

fn line(at: i64, kind: &str, thread: &str, rest: Value) -> String {
	let mut value = json!({ "at": at, "kind": kind, "project": "p1", "thread": thread });
	value.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
	value.to_string()
}

#[test]
fn craft_counts_his_decisions_lines_reviews_and_calls_0760() {
	let (from, to) = (100 * HOUR, 200 * HOUR);
	let at = 150 * HOUR;
	let lines = [
		line(at, "decision", "t-1", json!({})),
		line(at, "decision", "t-1", json!({})),
		line(10 * HOUR, "decision", "t-1", json!({})),
		line(at, "by_hand", "t-1", json!({ "name": "retry", "lines": 12 })),
		line(at, "by_hand", "t-2", json!({ "files": ["a.rs"], "added": 5, "deleted": 2 })),
		line(at, "published", "t-3", json!({ "what": "review" })),
		line(at, "published", "t-3", json!({ "what": "pr" })),
		// t-1: called small and first-pass, finished with 40 lines and no send back: both right.
		line(90 * HOUR, "call", "t-1", json!({ "size": "small" })),
		line(90 * HOUR, "call", "t-1", json!({ "first_pass": true })),
		line(at, "review_ready", "t-1", json!({})),
		line(at + 1, "finished", "t-1", json!({ "changed_lines": 40 })),
		line(at + 2, "sent_back", "t-1", json!({})),
		// t-2: called medium and first-pass; 900 lines, sent back once: both wrong.
		line(at, "call", "t-2", json!({ "size": "medium" })),
		line(at, "call", "t-2", json!({ "first_pass": true })),
		line(at, "review_ready", "t-2", json!({})),
		line(at, "sent_back", "t-2", json!({})),
		line(at + 1, "finished", "t-2", json!({ "changed_lines": 900 })),
		// t-4: a call, not finished in the week: not counted.
		line(at, "call", "t-4", json!({ "size": "large" })),
		"not json".to_owned(),
	];
	let craft = craft(&lines, from, to);
	assert_eq!(craft.decisions, 2);
	assert_eq!(craft.by_hand_lines, 19);
	assert_eq!(craft.reviews, 3, "two send-backs and one review of his published");
	assert_eq!(craft.calls, Calls { sizes_right: 1, sizes: 2, first_right: 1, firsts: 2 });
	let rows: Vec<(String, String)> = craft.rows().into_iter().map(|fact| (fact.label, fact.value)).collect();
	assert_eq!(
		rows,
		[
			("Decisions you made".to_owned(), "2".to_owned()),
			("Lines you wrote by hand".to_owned(), "19".to_owned()),
			("Reviews in your words".to_owned(), "3".to_owned()),
			("Your calls".to_owned(), "1 of 2 sizes, 1 of 2 first-pass".to_owned()),
		]
	);
}

#[test]
fn a_size_is_small_to_60_lines_medium_to_400_and_large_above_0760() {
	let sizes: Vec<&str> = [0, 60, 61, 400, 401].into_iter().map(size_of).collect();
	assert_eq!(sizes, ["small", "small", "medium", "medium", "large"]);
}

#[tokio::test]
async fn pick_on_this_weeks_brief_keeps_it_and_builds_the_page_again_0760() {
	let dir = temp_dir("craft");
	let code = crate::shared::pathkey::real_path(dir.path()).join("code");
	let main = code.join("demo");
	std::fs::create_dir_all(&main).unwrap();
	let git = |args: &[&str]| {
		let mut command = std::process::Command::new("git");
		command.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(&main);
		crate::shared::env::apply_to(&mut command);
		assert!(command.output().unwrap().status.success(), "git {args:?}");
	};
	git(&["init", "-q", "-b", "main"]);
	std::fs::write(main.join("README.md"), "demo\n").unwrap();
	git(&["add", "."]);
	git(&["commit", "-q", "-m", "init"]);
	let t = test_context(|_| {});
	std::fs::create_dir_all(projects_file().parent().unwrap()).unwrap();
	let roots =
		format!("version: 1\nroots:\n  - path: {}\n    depth: 2\n", code.display().to_string().replace('\\', "/"));
	std::fs::write(projects_file(), roots).unwrap();
	t.ctx.places.sync().await;
	let project = t.ctx.places.find("demo").unwrap();
	let mut landed = record(&project.id, "t-0001", "Retry", None);
	landed.project.clone_from(&project.name);
	close_task(
		&mut landed,
		CloseFacts { how: CloseHow::Merged, commit: None },
		|_| {},
		Some(t.ctx.day.now_ms() - HOUR),
	);
	let id = weekly_id_of(&weekly_monday(t.ctx.day.now_ms())).unwrap();
	let thread = format!("{}/t-0001", project.id);
	let brief = pick(&t.ctx, &id, &json!({"op": "pick", "thread": thread})).await.unwrap();
	assert_eq!(Picks::load(id.trim_start_matches("weekly-")).picks, std::slice::from_ref(&thread));
	let three = brief["sections"].as_array().unwrap().iter().find(|section| section["heading"] == THREE).unwrap();
	assert_eq!(three["rows"][0]["text"], "demo/Retry");
	assert!(three["rows"][0]["note"].as_str().unwrap().starts_with("picked · landed "), "{three}");
	assert!(current_week(&t.ctx, &id));
	// Taken back, then refusals: another thread, a past week, another op.
	pick(&t.ctx, &id, &json!({"op": "pick", "thread": thread})).await.unwrap();
	assert!(Picks::load(id.trim_start_matches("weekly-")).picks.is_empty());
	let other = pick(&t.ctx, &id, &json!({"op": "pick", "thread": "p9/t-9"})).await.unwrap_err();
	assert_eq!(other.to_string(), "pick: that thread didn't land or go this week.");
	let past = pick(&t.ctx, "weekly-2020-W01", &json!({"op": "pick", "thread": thread})).await.unwrap_err();
	assert_eq!(past.to_string(), "pick: that week is over; its picks stay as they were.");
	assert!(!current_week(&t.ctx, "weekly-2020-W01"));
	let op = pick(&t.ctx, &id, &json!({"op": "finish"})).await.unwrap_err();
	assert_eq!(op.to_string(), "The brief has no action `finish`.");
}
