//! `jocasta why` (0741): each wait as its reason and its move, and a start queued over the running limit says it waits
//! for room through the service's own `thread why`.

use serde_json::json;

use crate::frontier::server::helpers::{ThreadOptions, call, demo_project, start_thread, with_server};
use crate::frontier::server::pending::{After, Hold, Pending, PendingArgs};
use crate::frontier::server::server::ServerOptions;
use crate::frontier::server::why::{Wait, pending_phase, pending_wait, why_text};
use crate::shared::testing::temp_jocasta;

fn pending(blocked: bool, after: Vec<After>) -> Pending {
	Pending {
		id: "q-0001".to_owned(),
		project_id: "p".to_owned(),
		title: "Retry login".to_owned(),
		args: PendingArgs {
			project: "acme".to_owned(),
			title: "Retry login".to_owned(),
			brief: "Do it.".to_owned(),
			done_when: Vec::new(),
			heavy: false,
			budget: None,
			door: "cli".to_owned(),
			start_at: None,
			pr: None,
			priority: Default::default(),
			paths: Vec::new(),
			mine: Vec::new(),
			when: None,
			kind: None,
		},
		after,
		queued_at_ms: 0,
		blocked,
	}
}

fn parent(name: &str, met: bool) -> After {
	After { thread: format!("t-{name}"), name: name.to_owned(), met, pr: None }
}

#[test]
fn a_waiting_start_waits_on_its_unmet_parents_then_for_room_and_a_blocked_one_says_so() {
	let waits = |item: &Pending| pending_wait(item, 4, 4, None);
	assert_eq!(waits(&pending(false, vec![parent("A", false), parent("B", true)])), Wait::Parents(vec!["A".into()]));
	assert_eq!(waits(&pending(false, vec![parent("A", true)])), Wait::Room { running: 4, most: 4 });
	assert_eq!(waits(&pending(true, vec![parent("A", false)])), Wait::Blocked);
	assert_eq!(pending_phase(&Wait::Parents(Vec::new())), "waiting");
	assert_eq!(pending_phase(&Wait::Room { running: 0, most: 0 }), "queued");
	assert_eq!(pending_phase(&Wait::Blocked), "blocked");
}

#[test]
fn the_text_is_the_phase_the_reason_and_the_move_with_a_spaced_title_quoted() {
	let room = why_text("acme/Retry login", "queued", &Wait::Room { running: 4, most: 4 }, "Retry login");
	assert_eq!(
		room,
		"acme/Retry login: queued\nwaits for room (4 running, threads.maxRunning 4)\nTo move it: finish or stop a running thread (jocasta thread finish|stop <thread>), or raise threads.maxRunning"
	);
	let stuck = why_text("acme/Retry", "stuck", &Wait::Stopped("stuck: quick failed 3×".into()), "Retry");
	assert!(stuck.contains("\nstuck: quick failed 3×\nTo move it: jocasta thread send Retry \"<text>\""), "{stuck}");
	let over = why_text("acme/Retry", "stuck", &Wait::Stopped("over budget: $5.10 of $5".into()), "Retry");
	assert!(over.contains("\nover budget: $5.10 of $5\nTo move it: raise its budget"), "{over}");
	let parents = why_text("acme/B", "waiting", &Wait::Parents(vec!["A".into(), "C".into()]), "B");
	assert!(parents.contains("\nwaits on A, C\n"), "{parents}");
	let review = why_text("acme/Retry login", "done", &Wait::Review, "Retry login");
	assert!(review.contains("jocasta thread finish \"Retry login\" merge|pr"), "{review}");
	for (wait, reason) in [
		(Wait::Asleep, "asleep"),
		(Wait::Frozen, "frozen"),
		(Wait::Plan, "awaiting your plan approval"),
		(Wait::Answer, "awaiting your answer"),
		(Wait::Review, "awaiting your review"),
	] {
		assert_eq!(why_text("acme/T", "idle", &wait, "T").lines().nth(1), Some(reason), "{wait:?}");
	}
}

#[test]
fn a_spent_budget_and_an_over_time_stop_say_what_moves_them_0750() {
	let day = Wait::Held(Hold::DayBudget { spent: 41.2, budget: 40.0 });
	assert_eq!(
		why_text("acme/T", "queued", &day, "T"),
		"acme/T: queued\nwaits: today's budget is spent ($41.20 of $40)\nTo move it: answer today's budget question with its raise, raise budget.dayUsd, or wait for tomorrow"
	);
	let project = Wait::Held(Hold::ProjectBudget { project: "acme".into(), spent: 5.0, budget: 5.0 });
	assert!(
		why_text("acme/T", "queued", &project, "T")
			.contains("\nwaits: acme's budget for today is spent ($5.00 of $5)\nTo move it: answer the project's")
	);
	let late = why_text("acme/T", "stuck", &Wait::Stopped("over time: 125 min of 120 min".into()), "T");
	assert!(late.contains("\nover time: 125 min of 120 min\nTo move it: give it more time"), "{late}");
}

#[tokio::test(flavor = "multi_thread")]
async fn why_on_a_start_queued_over_the_running_limit_prints_waits_for_room() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	std::fs::write(crate::shared::paths::config_dir().join("jocasta.yaml"), "threads:\n  maxRunning: 1\n").unwrap();
	let options = ServerOptions { agent_wait_ms: Some(10_000), ..ServerOptions::default() };
	with_server(options, |server| async move {
		start_thread(&server, ThreadOptions::default()).await;
		let start = json!({ "project": "demo", "title": "Second", "brief": "Do more.", "after": [] });
		let queued = call(&server, "thread_start", &start).await;
		assert!(queued.text.starts_with("Queued: Second"), "{}", queued.text);
		let args = json!({ "thread": "Second" });
		let why = server.service.cli_call("thread why", args.as_object().unwrap()).await;
		assert_eq!(why.is_error, None, "{}", why.text);
		assert!(why.text.starts_with("demo/Second: queued\nwaits for room (1 running"), "{}", why.text);
		assert!(why.text.contains("\nTo move it: "), "{}", why.text);
	})
	.await;
}
