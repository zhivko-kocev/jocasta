//! Thread dependencies and the running limit (0687): a start with `after` or over `threads.maxRunning` creates nothing and
//! is stored; it starts by code, from trunk as it is then, once its parents are in trunk and there is room. A heavy start
//! waits while every account's 5h window is at `threads.quotaHoldAt`, and `now` starts go before `whenever` ones (0744).

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::frontier::protocol::{QuotaAccount, QuotaSpan, QuotaWindow};
use crate::frontier::server::day::DayOptions;
use crate::frontier::server::helpers::{
	TestServer, ThreadOptions, boss_pane, call, commit_in, demo_project, sh, start_thread, until, with_server,
};
use crate::frontier::server::pending::{After, Hold, Pending, PendingArgs, budget_hold, quota_hold};
use crate::frontier::server::popups::Popup;
use crate::frontier::server::server::ServerOptions;
use crate::frontier::server::surface::AgentState;
use crate::shared::paths::{config_dir, data_dir, project_dir};
use crate::shared::projects::Project;
use crate::shared::testing::temp_jocasta;

fn wait_options() -> ServerOptions {
	ServerOptions { agent_wait_ms: Some(10_000), ..ServerOptions::default() }
}

fn git_config(project: &Project) {
	sh(&project.main_path, &["config", "user.name", "Test"]);
	sh(&project.main_path, &["config", "user.email", "test@example.com"]);
}

fn pending_file(project: &Project) -> PathBuf {
	project_dir(&project.id).join("pending.json")
}

fn read_json(file: &PathBuf) -> Value {
	serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn prompts_to(server: &TestServer, pane: &str) -> Vec<String> {
	server
		.herdr
		.of("prompt")
		.into_iter()
		.filter(|args| args.first().and_then(Value::as_str) == Some(pane))
		.map(|args| args.get(1).and_then(Value::as_str).unwrap_or_default().to_owned())
		.collect()
}

fn journal_kinds() -> Vec<String> {
	fs::read_to_string(data_dir().join("journal.jsonl"))
		.unwrap_or_default()
		.lines()
		.filter_map(|line| serde_json::from_str::<Value>(line).ok())
		.filter_map(|line| line["kind"].as_str().map(str::to_owned))
		.collect()
}

fn start_args(title: &str, after: &[&str]) -> Value {
	json!({ "project": "demo", "title": title, "brief": "Do more.", "after": after })
}

fn pending(blocked: bool, after: Vec<After>) -> Pending {
	Pending {
		id: "q-0001".to_owned(),
		project_id: "p".to_owned(),
		title: "B".to_owned(),
		args: PendingArgs {
			project: "demo".to_owned(),
			title: "B".to_owned(),
			brief: "Do it.".to_owned(),
			done_when: Vec::new(),
			heavy: false,
			budget: None,
			door: "boss".to_owned(),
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

fn after(name: &str, met: bool) -> After {
	After { thread: format!("t-{name}"), name: name.to_owned(), met, pr: None }
}

#[test]
fn a_waiting_starts_line_names_what_it_waits_for_or_that_it_only_waits_for_room_or_is_blocked() {
	assert_eq!(pending(false, vec![after("A", false), after("C", true)]).line(), "waiting: B · after A");
	assert_eq!(pending(false, vec![after("A", false), after("C", false)]).line(), "waiting: B · after A, C");
	assert_eq!(pending(false, vec![after("A", true)]).line(), "queued: B");
	assert_eq!(pending(false, Vec::new()).line(), "queued: B");
	assert_eq!(pending(true, vec![after("A", false)]).line(), "blocked: B");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_after_reference_is_the_tools_error_and_nothing_is_stored() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	with_server(wait_options(), |server| async move {
		let reply = call(&server, "thread_start", &start_args("Follow up", &["nope"])).await;
		assert_eq!(reply.is_error, Some(true));
		assert_eq!(reply.text, "thread_start: after: no thread nope.");
		assert!(!pending_file(&project).exists());
		assert!(server.herdr.of("createWorktree").is_empty());
		let bad =
			call(&server, "thread_start", &json!({ "project": "demo", "title": "T", "brief": "b", "after": "A" }))
				.await;
		assert_eq!(bad.text, "thread_start: after is a list of threads.");
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_thread_waits_for_its_merge_then_starts_from_trunk_with_no_prompt_to_the_boss() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	git_config(&project);
	with_server(wait_options(), |server| async move {
		let started = start_thread(&server, ThreadOptions::default()).await;
		commit_in(&started.path, "demo\nA line.\n", "Add a README line");
		let reply = call(&server, "thread_start", &start_args("Follow up", &["Readme line"])).await;
		assert_eq!(reply.is_error, None, "{}", reply.text);
		assert_eq!(reply.text, "Waiting: Follow up starts after Readme line.");
		assert_eq!(server.herdr.of("createWorktree").len(), 1, "nothing is created while it waits");
		let stored = read_json(&pending_file(&project));
		assert_eq!(stored[0]["title"], "Follow up");
		assert_eq!(stored[0]["blocked"], false);
		assert_eq!(stored[0]["after"][0]["met"], false);
		// Both lists say so.
		let waiting = "waiting: Follow up · after Readme line";
		assert!(call(&server, "thread_status", &json!({})).await.text.ends_with(waiting));
		assert_eq!(call(&server, "thread_status", &json!({ "thread": "Follow up" })).await.text, waiting);
		assert!(call(&server, "today", &json!({})).await.text.contains(waiting));
		// A tick with its parent unmerged starts nothing.
		let ctx = server.service.context().clone();
		ctx.pending.tick().await;
		assert_eq!(server.herdr.of("createWorktree").len(), 1);

		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		let merged = call(&server, "thread_finish", &json!({ "thread": "Readme line", "how": "merge" })).await;
		assert_eq!(merged.is_error, None, "{}", merged.text);
		until(|| ctx.threads.find("Follow up").is_ok()).await;
		let follow = ctx.threads.find("Follow up").unwrap();
		let path = follow.with(|t| t.path.clone());
		// It branched from trunk as it is then: the merged line is in its checkout.
		assert!(fs::read_to_string(path.join("README.md")).unwrap().replace("\r\n", "\n").contains("A line."));
		until(|| !pending_file(&project).exists()).await;
		assert_eq!(server.herdr.of("createWorktree").len(), 2);
		let boss = boss_pane(&server.herdr).expect("the boss pane");
		assert!(
			prompts_to(&server, &boss).iter().all(|text| !text.contains("Follow up")),
			"the boss took no turn for it"
		);
		let both = |kinds: Vec<String>| {
			kinds.contains(&"queued".to_owned()) && kinds.contains(&"started_from_queue".to_owned())
		};
		until(|| both(journal_kinds())).await;
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fifth_start_with_four_running_is_queued_and_starts_when_one_thread_sleeps() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	with_server(wait_options(), |server| async move {
		let mut first = None;
		for title in ["One", "Two", "Three", "Four"] {
			let started = start_thread(&server, ThreadOptions { title: Some(title), ..ThreadOptions::default() }).await;
			first.get_or_insert(started.pane_id);
		}
		assert_eq!(server.herdr.of("createWorktree").len(), 4);
		let reply = call(&server, "thread_start", &start_args("Five", &[])).await;
		assert_eq!(reply.is_error, None, "{}", reply.text);
		assert_eq!(reply.text, "Queued: Five (4 running); it starts when one finishes or sleeps.");
		assert_eq!(server.herdr.of("createWorktree").len(), 4);
		assert_eq!(read_json(&pending_file(&project))[0]["after"], json!([]));
		assert!(call(&server, "thread_status", &json!({})).await.text.ends_with("queued: Five"));
		let ctx = server.service.context().clone();
		ctx.pending.tick().await;
		assert_eq!(server.herdr.of("createWorktree").len(), 4, "no room yet");

		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		ctx.sleep.sleep(&first.unwrap()).await.unwrap();
		until(|| ctx.threads.find("Five").is_ok()).await;
		assert_eq!(server.herdr.of("createWorktree").len(), 5);
		until(|| !pending_file(&project).exists()).await;
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_running_limit_is_the_setting_and_zero_is_no_limit() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	std::fs::write(crate::shared::paths::config_dir().join("jocasta.yaml"), "threads:\n  maxRunning: 1\n").unwrap();
	with_server(wait_options(), |server| async move {
		start_thread(&server, ThreadOptions::default()).await;
		let queued = call(&server, "thread_start", &start_args("Second", &[])).await;
		assert_eq!(queued.text, "Queued: Second (1 running); it starts when one finishes or sleeps.");
		std::fs::write(crate::shared::paths::config_dir().join("jocasta.yaml"), "threads:\n  maxRunning: 0\n").unwrap();
		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		let ctx = server.service.context().clone();
		ctx.pending.tick().await;
		assert!(ctx.threads.find("Second").is_ok(), "no limit: it starts");
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_parent_that_is_stopped_blocks_what_waits_for_it_and_he_hears_it_once() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	git_config(&project);
	with_server(wait_options(), |server| async move {
		let started = start_thread(&server, ThreadOptions::default()).await;
		call(&server, "thread_start", &start_args("Follow up", &["Readme line"])).await;
		let again = call(&server, "thread_start", &start_args("Last", &["Follow up"])).await;
		assert_eq!(again.text, "Waiting: Last starts after Follow up.", "a waiting start is a valid reference");
		let stopped = call(&server, "thread_stop", &json!({ "thread": "Readme line" })).await;
		assert_eq!(stopped.is_error, None, "{}", stopped.text);
		let stored = read_json(&pending_file(&project));
		assert_eq!(stored[0]["blocked"], true);
		assert_eq!(stored[1]["blocked"], true, "what waits for a blocked start is blocked in turn");
		let status = call(&server, "thread_status", &json!({})).await.text;
		assert!(status.ends_with("blocked: Follow up\nblocked: Last"), "{status}");
		let boss = boss_pane(&server.herdr).expect("the boss pane");
		let said = prompts_to(&server, &boss);
		let told = |wanted: &str| said.iter().filter(|text| text.contains(wanted)).count();
		assert_eq!(told("Follow up waits on Readme line, which was stopped"), 1, "{said:?}");
		assert_eq!(told("Last waits on Follow up, which was stopped"), 1, "{said:?}");

		// Its parent merging later starts nothing: a blocked start never goes by itself.
		commit_in(&started.path, "demo\nA line.\n", "Add a README line");
		let ctx = server.service.context().clone();
		ctx.pending.tick().await;
		assert_eq!(server.herdr.of("createWorktree").len(), 1);

		// Stopping a waiting start removes it.
		let removed = call(&server, "thread_stop", &json!({ "thread": "Last" })).await;
		assert_eq!(removed.text, "Removed the waiting start Last.");
		assert_eq!(read_json(&pending_file(&project)).as_array().unwrap().len(), 1);
		call(&server, "thread_stop", &json!({ "thread": "Follow up" })).await;
		assert!(!pending_file(&project).exists());
		let unknown = call(&server, "thread_stop", &json!({ "thread": "Follow up" })).await;
		assert_eq!(unknown.text, "no thread Follow up.");
	})
	.await;
}

// ---- quota-aware admission and priority (0744) ----

fn account(name: &str, five_h: Option<f64>) -> QuotaAccount {
	let window = |used| QuotaWindow { window: QuotaSpan::FiveHours, used, resets_at: None };
	QuotaAccount { name: name.to_owned(), five_h: five_h.map(window), seven_d: None }
}

#[test]
fn the_quota_holds_only_while_every_accounts_5h_window_is_at_the_hold_and_0_is_off() {
	let held = Some(Hold::Quota { percent: 85 });
	assert_eq!(quota_hold(&[account("ab*", Some(0.85)), account("cd*", Some(1.2))], 0.85), held);
	assert_eq!(quota_hold(&[account("ab*", Some(0.9)), account("cd*", Some(0.84))], 0.85), None, "one has room");
	assert_eq!(quota_hold(&[account("ab*", Some(0.9)), account("cd*", None)], 0.85), None, "one is unknown");
	assert_eq!(quota_hold(&[], 0.85), None, "nothing read yet");
	assert_eq!(quota_hold(&[account("ab*", Some(1.0))], 0.0), None, "0 is off");
	assert_eq!(
		Hold::Quota { percent: 85 }.line("Migrate"),
		"Migrate waits for quota: every account's 5h window is at 85% or more"
	);
}

/// `omp usage --json` with two accounts whose 5h windows are used this much.
fn usage(first: f64, second: f64) -> String {
	let report = |email: &str, used: f64| {
		json!({
			"provider": "anthropic",
			"metadata": { "email": email },
			"limits": [{ "id": "anthropic:5h", "window": { "id": "5h" }, "amount": { "usedFraction": used } }],
		})
	};
	json!({ "reports": [report("ab*", first), report("cd*", second)] }).to_string()
}

/// A server whose `omp usage --json` answers what `cell` holds; nothing polls it but the test.
fn quota_options(cell: &Arc<Mutex<String>>) -> ServerOptions {
	let seen = Arc::clone(cell);
	let day = DayOptions {
		pollers: Some(false),
		usage: Some(Arc::new(move || {
			let text = seen.lock().unwrap().clone();
			Box::pin(async move { Ok(text) })
		})),
		..DayOptions::default()
	};
	ServerOptions { day: Some(day), ..wait_options() }
}

fn journal_line(kind: &str) -> Value {
	fs::read_to_string(data_dir().join("journal.jsonl"))
		.unwrap_or_default()
		.lines()
		.filter_map(|line| serde_json::from_str::<Value>(line).ok())
		.find(|line| line["kind"] == kind)
		.unwrap_or_else(|| panic!("no {kind} line"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_heavy_start_waits_for_quota_while_every_window_is_at_the_hold_other_starts_go_and_it_starts_once_one_falls()
{
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	let cell = Arc::new(Mutex::new(usage(0.9, 0.85)));
	with_server(quota_options(&cell), |server| async move {
		let ctx = server.service.context().clone();
		ctx.day.read_quota().await;
		let heavy = json!({ "project": "demo", "title": "Migrate", "brief": "Do more.", "heavy": true });
		let reply = call(&server, "thread_start", &heavy).await;
		assert_eq!(reply.is_error, None, "{}", reply.text);
		let line = "Migrate waits for quota: every account's 5h window is at 85% or more";
		assert_eq!(reply.text, format!("Queued: {line}; it starts when one falls under it."));
		assert!(server.herdr.of("createWorktree").is_empty());
		assert_eq!(ctx.pending.rows(), [line]);
		assert_eq!(journal_line("queued")["reason"], "quota");
		let args = json!({ "thread": "Migrate" });
		let why = server.service.cli_call("thread why", args.as_object().unwrap()).await;
		assert!(why.text.starts_with(&format!("demo/Migrate: queued\n{}\nTo move it: ", &line[8..])), "{}", why.text);

		// A start that isn't heavy goes, and the tick leaves the heavy one waiting.
		start_thread(&server, ThreadOptions { title: Some("Light"), ..ThreadOptions::default() }).await;
		ctx.pending.tick().await;
		assert!(ctx.threads.find("Migrate").is_err(), "still held");

		*cell.lock().unwrap() = usage(0.9, 0.5);
		ctx.day.read_quota().await;
		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		ctx.pending.tick().await;
		until(|| ctx.threads.find("Migrate").is_ok()).await;
		until(|| !pending_file(&project).exists()).await;
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quota_hold_of_0_never_holds_a_heavy_start() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	fs::write(config_dir().join("jocasta.yaml"), "threads:\n  quotaHoldAt: 0\n").unwrap();
	let cell = Arc::new(Mutex::new(usage(1.0, 1.0)));
	with_server(quota_options(&cell), |server| async move {
		server.service.context().day.read_quota().await;
		let started = start_thread(&server, ThreadOptions { heavy: Some(true), ..ThreadOptions::default() }).await;
		assert!(started.reply.starts_with("Started"), "{}", started.reply);
		assert_eq!(server.herdr.of("createWorktree").len(), 1);
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_now_start_goes_before_an_older_whenever_one() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	fs::write(config_dir().join("jocasta.yaml"), "threads:\n  maxRunning: 1\n").unwrap();
	with_server(wait_options(), |server| async move {
		let first = start_thread(&server, ThreadOptions::default()).await;
		let later = json!({ "project": "demo", "title": "Later", "brief": "Tidy.", "priority": "whenever" });
		assert!(call(&server, "thread_start", &later).await.text.starts_with("Queued: Later"));
		let sooner = json!({ "project": "demo", "title": "Sooner", "brief": "Fix." });
		assert!(call(&server, "thread_start", &sooner).await.text.starts_with("Queued: Sooner"));
		let stored = read_json(&pending_file(&project));
		assert_eq!(
			(stored[0]["args"]["priority"].clone(), stored[1]["args"].get("priority")),
			(json!("whenever"), None)
		);
		let bad = json!({ "project": "demo", "title": "Odd", "brief": "Odd.", "priority": "soon" });
		let refused = call(&server, "thread_start", &bad).await;
		assert_eq!((refused.is_error, refused.text.ends_with("priority is now or whenever.")), (Some(true), true));

		let ctx = server.service.context().clone();
		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		ctx.sleep.sleep(&first.pane_id).await.unwrap();
		until(|| ctx.threads.find("Sooner").is_ok() && ctx.pending.list(None).len() == 1).await;
		ctx.pending.tick().await;
		assert!(ctx.threads.find("Later").is_err(), "one room, and the now start took it");
		assert_eq!(ctx.pending.list(None)[0].title, "Later");
	})
	.await;
}

// ---- budgets in a tree (0750) ----

#[test]
fn a_spent_day_budget_holds_before_a_projects_and_none_is_off() {
	let day = |spent, budget| Some(Hold::DayBudget { spent, budget });
	assert_eq!(budget_hold(10.0, Some(10.0), "acme", 9.0, Some(5.0)), day(10.0, 10.0));
	let project = Hold::ProjectBudget { project: "acme".to_owned(), spent: 5.5, budget: 5.0 };
	assert_eq!(budget_hold(9.0, Some(10.0), "acme", 5.5, Some(5.0)), Some(project.clone()));
	assert_eq!(budget_hold(9.0, Some(10.0), "acme", 4.0, Some(5.0)), None, "neither is spent");
	assert_eq!(budget_hold(99.0, None, "acme", 99.0, None), None, "none set");
	let held = budget_hold(12.0, Some(10.0), "acme", 0.0, None).unwrap();
	assert_eq!(held.line("Fix"), "Fix waits: today's budget is spent ($12.00 of $10)");
	assert_eq!(held.raise_question(), Some(("Today's budget is spent. Raise it by $2.5?".to_owned(), 2.5)));
	let held = project;
	assert_eq!(held.line("Fix"), "Fix waits: acme's budget for today is spent ($5.50 of $5)");
	assert_eq!(held.raise_question(), Some(("acme's budget for today is spent. Raise it by $1.25?".to_owned(), 1.25)));
	assert_eq!(Hold::DayBudget { spent: 3.0, budget: 2.0 }.raise_question().unwrap().1, 1.0, "$1 at least");
	assert_eq!(Hold::Quota { percent: 85 }.raise_question(), None);
}

/// A server that keeps every question it shows.
fn asking_options(shown: &Arc<Mutex<Vec<Popup>>>) -> ServerOptions {
	let told = Arc::clone(shown);
	ServerOptions {
		on_question: Some(Arc::new(move |popup| told.lock().unwrap().push(popup.clone()))),
		..wait_options()
	}
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spent_day_budget_holds_every_start_asks_once_to_raise_it_and_a_raise_lets_them_go() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	fs::write(config_dir().join("jocasta.yaml"), "budget:\n  dayUsd: 10\n").unwrap();
	let shown: Arc<Mutex<Vec<Popup>>> = Arc::default();
	with_server(asking_options(&shown), |server| async move {
		let ctx = server.service.context().clone();
		ctx.status.counted(12.0, &[]);
		let reply = call(&server, "thread_start", &start_args("Fix", &[])).await;
		let line = "Fix waits: today's budget is spent ($12.00 of $10)";
		assert_eq!(reply.text, format!("Queued: {line}; it starts tomorrow, or once you raise the budget."));
		assert!(server.herdr.of("createWorktree").is_empty());
		assert_eq!(ctx.pending.rows(), [line]);
		assert_eq!(journal_line("queued")["reason"], "day_budget");
		let over = journal_line("over_budget");
		assert_eq!(
			(over["scope"].clone(), over["spent"].clone(), over["budget"].clone()),
			(json!("day"), json!(12.0), json!(10.0))
		);
		let why = server.service.cli_call("thread why", json!({ "thread": "Fix" }).as_object().unwrap()).await;
		assert!(
			why.text.starts_with(&format!("demo/Fix: queued\n{}\nTo move it: answer today's", &line[4..])),
			"{}",
			why.text
		);

		// A second start waits too, and he is asked once.
		assert!(call(&server, "thread_start", &start_args("Docs", &[])).await.text.starts_with("Queued: Docs waits"));
		ctx.pending.tick().await;
		until(|| !shown.lock().unwrap().is_empty()).await;
		let popup = shown.lock().unwrap()[0].clone();
		assert_eq!(popup.view().message, "Today's budget is spent. Raise it by $2.5?");
		assert_eq!(popup.view().choices, ["Raise by $2.5", "Keep it"]);
		assert_eq!(shown.lock().unwrap().len(), 1);
		assert_eq!(journal_kinds().iter().filter(|kind| *kind == "over_budget").count(), 1);

		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		server.answer(popup.code(), &json!({ "choice": "Raise by $2.5" }));
		until(|| ctx.threads.find("Fix").is_ok() && ctx.threads.find("Docs").is_ok()).await;
		until(|| !pending_file(&project).exists()).await;
	})
	.await;
}

// ---- closing time and the night shift (0757) ----

#[test]
fn closing_time_holds_every_start_but_the_night_shift_which_waits_for_away_then_for_quota() {
	use crate::frontier::server::pending::{Moment, When};
	let hold_of = |heavy, when, quota, closing, seen| Moment { quota, closing, seen }.hold(heavy, when);
	use crate::shared::platform::Presence;
	let quota = Some(Hold::Quota { percent: 85 });
	let away = Some(When::Away);
	let no_platform = Hold::NightShift { presence: false };
	let not_away = Hold::NightShift { presence: true };
	assert_eq!(hold_of(false, None, None, true, None), Some(Hold::Closing));
	assert_eq!(hold_of(false, away, None, true, Some(Some(Presence::Away))), None, "away after closing time: it goes");
	assert_eq!(hold_of(false, away, None, false, None), Some(no_platform.clone()));
	assert_eq!(hold_of(false, away, None, false, Some(None)), Some(not_away.clone()), "unknown is never away");
	assert_eq!(hold_of(false, away, None, false, Some(Some(Presence::Here))), Some(not_away.clone()));
	assert_eq!(hold_of(false, away, None, false, Some(Some(Presence::Focus))), Some(not_away.clone()));
	assert_eq!(hold_of(false, away, None, false, Some(Some(Presence::Away))), None);
	assert_eq!(
		hold_of(false, away, quota.clone(), false, Some(Some(Presence::Away))),
		quota.clone(),
		"a light one waits for quota too"
	);
	assert_eq!(hold_of(false, None, quota.clone(), false, None), None);
	assert_eq!(hold_of(true, None, quota.clone(), false, None), quota);
	assert_eq!(Hold::Closing.line("Late"), "Late waits: closing time");
	assert_eq!(no_platform.why(), "waits: night shift needs a platform that reports presence");
	assert_eq!(not_away.why(), "waits: night shift, until you're away");
	assert_eq!((Hold::Closing.reason(), not_away.reason()), ("closing", "night"));
}

#[test]
fn closing_time_runs_from_its_minute_to_midnight() {
	use chrono::{Local, TimeZone};

	use crate::frontier::server::pending::after_closing;
	let at = |hour, minute| Local.with_ymd_and_hms(2026, 12, 1, hour, minute, 0).unwrap().timestamp_millis();
	assert!(!after_closing(at(18, 29), Some((18, 30))));
	assert!(after_closing(at(18, 30), Some((18, 30))));
	assert!(after_closing(at(23, 59), Some((18, 30))));
	assert!(!after_closing(at(0, 5), Some((18, 30))), "a new day");
	assert!(!after_closing(at(23, 59), None));
}

#[tokio::test(flavor = "multi_thread")]
async fn past_closing_time_a_start_waits_and_says_why() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	fs::write(config_dir().join("jocasta.yaml"), "day:\n  closingTime: \"00:00\"\n").unwrap();
	with_server(wait_options(), |server| async move {
		let late = json!({ "project": "demo", "title": "Late", "brief": "Do more." });
		assert_eq!(call(&server, "thread_start", &late).await.text, "Queued: Late waits: closing time.");
		let ctx = server.service.context().clone();
		ctx.pending.tick().await;
		assert!(server.herdr.of("createWorktree").is_empty());
		assert_eq!(ctx.pending.rows(), ["Late waits: closing time"]);
		assert_eq!(journal_line("queued")["reason"], "closing");
		let why = server.service.cli_call("thread why", json!({ "thread": "Late" }).as_object().unwrap()).await;
		assert!(why.text.starts_with("demo/Late: queued\nwaits: closing time\nTo move it: "), "{}", why.text);
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spent_project_budget_holds_only_that_projects_starts() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	fs::write(config_dir().join("jocasta.yaml"), "budget:\n  projectUsd:\n    demo: 4\n    other: 100\n").unwrap();
	with_server(wait_options(), |server| async move {
		let ctx = server.service.context().clone();
		ctx.status.counted(30.0, &[("demo", 4.5)]);
		let reply = call(&server, "thread_start", &start_args("Fix", &[])).await;
		assert!(
			reply.text.starts_with("Queued: Fix waits: demo's budget for today is spent ($4.50 of $4);"),
			"{}",
			reply.text
		);
		assert_eq!(journal_line("queued")["reason"], "project_budget");
		assert_eq!(journal_line("over_budget")["scope"], "project");
		ctx.status.counted(30.0, &[("demo", 3.0)]);
		server.herdr.state().omp_up_on_create = Some(AgentState::Idle);
		ctx.pending.tick().await;
		until(|| ctx.threads.find("Fix").is_ok()).await;
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_night_shift_start_waits_in_the_queue_and_without_a_platform_says_it_needs_one_and_today_counts_it() {
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	with_server(wait_options(), |server| async move {
		let night = json!({ "project": "demo", "title": "Overnight", "brief": "Do more.", "when": "away" });
		let line = "Overnight waits: night shift needs a platform that reports presence";
		assert_eq!(call(&server, "thread_start", &night).await.text, format!("Queued: {line}."));
		let ctx = server.service.context().clone();
		ctx.pending.tick().await;
		assert!(server.herdr.of("createWorktree").is_empty());
		assert_eq!(ctx.pending.rows(), ["tonight: 1", line]);
		assert_eq!(journal_line("queued")["reason"], "night");
		assert_eq!(read_json(&pending_file(&project))[0]["args"]["when"], "away");
		let bad = json!({ "project": "demo", "title": "Odd", "brief": "Odd.", "when": "tonight" });
		assert!(
			call(&server, "thread_start", &bad).await.text.ends_with("when is away (the night shift), or left out.")
		);
		let word = json!({ "project": "demo", "brief": "Tidy the docs.", "when": "away" });
		let queued = crate::frontier::server::helpers::cli(&server, "thread new", &word).await;
		assert!(queued.text.starts_with("Queued: Tidy the docs waits: night shift"), "{}", queued.text);
		assert_eq!(ctx.pending.rows()[0], "tonight: 2");
	})
	.await;
}
