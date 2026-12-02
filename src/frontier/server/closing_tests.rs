//! Closing time (0757): the boss's one line, each open thread's `## Tomorrow`, and what the morning lists.

use std::fs;

use serde_json::Value;

use super::*;
use crate::frontier::server::helpers::{
	Msg, ThreadOptions, boss_pane, demo_project, session_file, start_thread, until, with_server,
};
use crate::frontier::server::server::ServerOptions;
use crate::frontier::server::task_file::{NewTask, new_task, task_file};
use crate::shared::paths::config_dir;
use crate::shared::testing::temp_jocasta;

const HOUR: i64 = 3_600_000;

fn record(created_at: i64) -> TaskRecord {
	new_task(
		NewTask { project_id: "p-1".into(), project: "acme".into(), title: "Retry".into(), ..NewTask::default() },
		Some(created_at),
	)
}

#[test]
fn the_morning_lists_a_tomorrow_of_the_day_before_on_an_open_thread_and_what_the_night_shift_started() {
	let now = 100 * HOUR;
	let mut open = record(now - 30 * HOUR);
	open.tomorrow = Some(Tomorrow { at: now - 12 * HOUR, line: "The retries back off now.".into() });
	assert_eq!(left_off(&open, now), Some("The retries back off now."));
	assert_eq!(left_off(&open, now + 13 * HOUR), None, "a day old");
	let closed = TaskRecord { closed: true, ..open.clone() };
	assert_eq!(left_off(&closed, now), None);
	let night = TaskRecord { when: Some(When::Away), ..record(now - 5 * HOUR) };
	assert!(night_shift(&night, now));
	assert!(!night_shift(&night, now + 20 * HOUR));
	assert!(!night_shift(&record(now - 5 * HOUR), now), "not a night-shift start");
}

#[tokio::test(flavor = "multi_thread")]
async fn past_closing_time_the_boss_hears_it_once_and_each_open_thread_gets_the_first_line_of_its_last_answer() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	with_server(ServerOptions { agent_wait_ms: Some(10_000), ..ServerOptions::default() }, |server| async move {
		let started = start_thread(&server, ThreadOptions::default()).await;
		let ctx = server.service.context().clone();
		let thread = ctx.threads.get(&started.pane_id).unwrap();
		let session = session_file(&started.path, &[Msg::new("The retries back off now.\nNext: the jitter.", 0.1)]);
		thread.with(|t| t.session_path = Some(session));
		tick(&ctx).await.unwrap();
		assert!(thread.with(|t| t.task.as_ref().unwrap().tomorrow.is_none()), "no closing time set");
		fs::write(config_dir().join("jocasta.yaml"), "day:\n  closingTime: \"00:00\"\n").unwrap();
		tick(&ctx).await.unwrap();
		tick(&ctx).await.unwrap();
		let tomorrow = thread.with(|t| t.task.as_ref().unwrap().tomorrow.clone()).expect("its tomorrow");
		assert_eq!(tomorrow.line, "The retries back off now.");
		let (project, id) = thread.with(|t| (t.project.id.clone(), t.task.as_ref().unwrap().id.clone()));
		until(|| {
			fs::read_to_string(task_file(&project, &id))
				.is_ok_and(|text| text.ends_with("## Tomorrow\nThe retries back off now.\n"))
		})
		.await;
		let boss = boss_pane(&server.herdr).expect("the boss pane");
		let told = || {
			server
				.herdr
				.of("prompt")
				.into_iter()
				.filter(|args| args.first().and_then(Value::as_str) == Some(boss.as_str()))
				.filter(|args| args.get(1).and_then(Value::as_str).is_some_and(|text| text.contains(CLOSING_LINE)))
				.count()
		};
		// A normal line waits for the boss to be idle.
		ctx.events.boss_changed(crate::frontier::server::surface::AgentState::Idle).await;
		until(|| told() == 1).await;
		assert_eq!(told(), 1, "once a day");
	})
	.await;
}
