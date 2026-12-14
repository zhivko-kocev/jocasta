//! A thread whose turn the provider's rate limit ended waits for quota and goes on (0769).

use std::fs;

use chrono::{Local, TimeZone};
use serde_json::{Value, json};

use super::*;
use crate::frontier::protocol::{QuotaSpan, QuotaWindow};
use crate::frontier::server::helpers::{ThreadOptions, demo_project, start_thread, until, with_server};
use crate::frontier::server::server::ServerOptions;
use crate::kernel::why::{Wait, thread_wait, why_text};
use crate::shared::paths::data_dir;
use crate::shared::testing::{temp_dir, temp_jocasta};

const LIMIT_MESSAGE: &str = "429 {\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"This request would exceed your account's rate limit. Please try again later.\"}}";

/// A session whose last assistant message ended with `stop` and `error`, followed by a custom entry.
fn session(dir: &Path, stop: &str, error: Option<&str>) -> PathBuf {
	let mut assistant = json!({ "role": "assistant", "content": [], "stopReason": stop });
	if let Some(error) = error {
		assistant["errorMessage"] = json!(error);
	}
	let lines = [
		json!({ "type": "message", "message": { "role": "user", "content": "Fix it" } }),
		json!({ "type": "message", "message": assistant }),
		json!({ "type": "custom_message", "customType": "plan-mode-reference" }),
	];
	let file = dir.join(format!("session-{stop}.jsonl"));
	fs::write(&file, lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
	file
}

#[test]
fn only_a_429_or_a_rate_limit_error_is_a_limit_stop() {
	assert!(is_limit_stop("error", LIMIT_MESSAGE));
	assert!(!is_limit_stop("error", "Connection error."));
	assert!(!is_limit_stop("error", "Anthropic stream error (overloaded_error): Overloaded"));
	assert!(!is_limit_stop("stop", ""));
}

#[test]
fn the_last_assistant_stop_is_read_past_a_trailing_custom_entry() {
	let dir = temp_dir("limit");
	let file = session(dir.path(), "error", Some(LIMIT_MESSAGE));
	assert_eq!(last_assistant_stop(&file), Some(("error".to_owned(), LIMIT_MESSAGE.to_owned())));
	assert!(ended_on_limit(&file));
	assert_eq!(last_assistant_stop(&session(dir.path(), "stop", None)), Some(("stop".to_owned(), String::new())));
	assert_eq!(last_assistant_stop(&dir.path().join("none.jsonl")), None);
}

#[test]
fn the_next_try_is_a_minute_after_a_spent_windows_reset_and_never_sooner_than_five_minutes() {
	let window = |used: f64, resets: &str| QuotaAccount {
		name: "ab*".to_owned(),
		five_h: Some(QuotaWindow { window: QuotaSpan::FiveHours, used, resets_at: Some(resets.to_owned()) }),
		seven_d: None,
	};
	let accounts =
		[window(1.0, "2026-12-14T16:30:00Z"), window(0.4, "2026-12-14T15:00:00Z"), window(1.2, "2026-12-14T17:00:00Z")];
	let reset = DateTime::parse_from_rfc3339("2026-12-14T16:30:00Z").unwrap().timestamp_millis();
	assert_eq!(spent_window_reset(&accounts), Some(reset), "the earliest spent window; one with room doesn't count");
	assert_eq!(next_try(Some(reset), reset - 3_600_000), reset + 60_000);
	assert_eq!(next_try(Some(reset), reset), reset + LIMIT_RETRY_MS);
	assert_eq!(next_try(None, 0), LIMIT_RETRY_MS);
}

#[test]
fn why_says_when_the_window_resets_or_when_it_is_tried_again() {
	let at = |h: u32, m: u32| Local.with_ymd_and_hms(2026, 12, 14, h, m, 0).unwrap().timestamp_millis();
	let text = why_text("acme/T", "waits for quota", &Wait::Limited { resets_at: Some(at(16, 30)), next_try: 0 }, "T");
	assert_eq!(
		text,
		"acme/T: waits for quota\nwaits for quota: the provider's rate limit ended its turn; the 5h window resets at 16:30\nTo move it: it goes on by itself; jocasta thread send T \"<text>\" to go on now"
	);
	let text = why_text("acme/T", "waits for quota", &Wait::Limited { resets_at: None, next_try: at(16, 35) }, "T");
	assert!(text.contains("; it is tried again at 16:35\n"), "{text}");
}

fn journal(kind: &str) -> Vec<Value> {
	fs::read_to_string(data_dir().join("journal.jsonl"))
		.unwrap_or_default()
		.lines()
		.filter_map(|line| serde_json::from_str::<Value>(line).ok())
		.filter(|line| line["kind"] == kind)
		.collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_the_limit_stopped_waits_is_prompted_once_when_due_and_a_fourth_stop_leaves_it_stuck() {
	let j = temp_jocasta();
	demo_project(j.root(), "demo").await;
	with_server(ServerOptions { agent_wait_ms: Some(10_000), ..ServerOptions::default() }, |server| async move {
		let ctx = server.service.context().clone();
		let started = start_thread(&server, ThreadOptions::default()).await;
		let pane = started.pane_id.clone();
		let thread = ctx.threads.get(&pane).expect("the thread");
		let dir = temp_dir("limit");
		let limited = session(dir.path(), "error", Some(LIMIT_MESSAGE)).display().to_string();
		ctx.bridge.record(|recording| recording.sessions.insert(pane.clone(), limited)).unwrap();
		let prompts =
			|| server.herdr.of("prompt").into_iter().filter(|args| args.get(1) == Some(&json!(RESUME_TEXT))).count();

		after_turn(&ctx, &pane).await.unwrap();
		let waiting = thread.with(|t| t.limited).expect("it waits");
		assert_eq!(waiting.tries, 1);
		assert_eq!(journal("limited").len(), 1);
		assert!(matches!(thread.with(|t| thread_wait(t, false)), Wait::Limited { .. }));

		// Not yet due: nothing is sent. Due, idle, no account at its limit: one prompt and a `resumed` line.
		thread.with(|t| t.state = AgentState::Idle);
		tick(&ctx, waiting.next_try - 1);
		tick(&ctx, waiting.next_try);
		tick(&ctx, waiting.next_try + 1);
		until(|| prompts() == 1).await;
		assert_eq!(journal("resumed").len(), 1);

		// The fourth limit stop in a row: stuck for his word, and no prompt.
		thread.with(|t| t.limited.as_mut().unwrap().tries = LIMIT_TRIES);
		after_turn(&ctx, &pane).await.unwrap();
		assert_eq!(
			thread.with(|t| (t.stuck.clone(), t.limited)),
			(Some("stuck: the provider's rate limit ended its turn 3×".to_owned()), None)
		);
		tick(&ctx, i64::MAX / 2);
		assert_eq!(prompts(), 1);

		// A turn that ends otherwise clears the wait.
		thread.with(|t| t.limited = Some(waiting));
		let fine = session(dir.path(), "stop", None).display().to_string();
		ctx.bridge.record(|recording| recording.sessions.insert(pane.clone(), fine)).unwrap();
		after_turn(&ctx, &pane).await.unwrap();
		assert_eq!(thread.with(|t| t.limited), None);
	})
	.await;
}
