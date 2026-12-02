//! A thread's wall time (0750): at `threads.maxWallMinutes` from its start it stops as an over-budget thread does.

use std::fs;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;
use crate::frontier::server::helpers::{ThreadOptions, demo_project, start_thread, until, with_server};
use crate::frontier::server::popups::Popup;
use crate::frontier::server::server::ServerOptions;
use crate::shared::paths::{config_dir, data_dir};
use crate::shared::testing::temp_jocasta;

const MINUTE: i64 = 60_000;

#[test]
fn a_thread_is_over_time_from_its_cap_in_whole_minutes() {
	assert_eq!(over_time(0, 125 * MINUTE + 30_000, 120.0), Some(("over time: 125 min of 120 min".to_owned(), 125.0)));
	assert_eq!(over_time(0, 120 * MINUTE, 120.0).map(|(_, spent)| spent), Some(120.0));
	assert_eq!(over_time(0, 120 * MINUTE - 1, 120.0), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_working_thread_at_its_wall_time_is_stuck_journalled_and_asked_once_and_more_time_lets_it_go_on() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	fs::write(config_dir().join("jocasta.yaml"), "threads:\n  maxWallMinutes: 60\n").unwrap();
	let shown: Arc<Mutex<Vec<Popup>>> = Arc::default();
	let told = Arc::clone(&shown);
	let options = ServerOptions {
		agent_wait_ms: Some(10_000),
		on_question: Some(Arc::new(move |popup| told.lock().unwrap().push(popup.clone()))),
		..ServerOptions::default()
	};
	with_server(options, |server| async move {
		let ctx = server.service.context().clone();
		let started = start_thread(&server, ThreadOptions::default()).await;
		let thread = ctx.threads.get(&started.pane_id).expect("the thread");
		thread.with(|t| {
			t.task.as_mut().expect("its task").created_at = now_ms() - 90 * MINUTE;
			t.state = AgentState::Working;
		});
		wall_tick(&ctx);
		wall_tick(&ctx);
		until(|| !shown.lock().unwrap().is_empty()).await;
		let popup = shown.lock().unwrap()[0].clone();
		assert_eq!(popup.view().choices, ["Give it 60 minutes more", "Stop the thread"]);
		assert_eq!(popup.view().detail.as_deref(), Some("over time: 90 min of 60 min"));
		assert_eq!(thread.with(|t| t.stuck.clone()).as_deref(), Some("over time: 90 min of 60 min"));
		let journal = fs::read_to_string(data_dir().join("journal.jsonl")).unwrap();
		let lines: Vec<Value> = journal
			.lines()
			.filter_map(|line| serde_json::from_str::<Value>(line).ok())
			.filter(|l| l["kind"] == "over_time")
			.collect();
		assert_eq!(lines.len(), 1, "asked once");
		assert_eq!((lines[0]["spent_min"].clone(), lines[0]["cap_min"].clone()), (json!(90.0), json!(60.0)));

		server.answer(popup.code(), &json!({ "choice": "Give it 60 minutes more" }));
		until(|| thread.with(|t| t.stuck.is_none())).await;
		wall_tick(&ctx);
		assert_eq!(thread.with(|t| (t.wall_asked, t.wall_more_minutes)), (false, 60.0), "90 of 120 minutes");
	})
	.await;
}
