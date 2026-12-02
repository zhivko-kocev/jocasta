//! Tests of `calls.rs` (0760).

use serde_json::Value;

use super::*;
use crate::frontier::server::context::test_context;
use crate::frontier::server::journal::JOURNAL_FILE;
use crate::frontier::server::task_file::{TaskPlan, TaskRecord};
use crate::shared::paths::data_dir;

#[test]
fn the_row_asks_the_size_then_the_first_review_for_two_minutes_after_the_approval_0760() {
	let none = ThreadCall::default();
	let sized = ThreadCall { size: Some(CallAnswer::Small), first_pass: None };
	let both = ThreadCall { size: Some(CallAnswer::Small), first_pass: Some(true) };
	assert_eq!(offer(Some(1_000), none, 1_000), Some(CallOffer { ask: CallAsk::Size, until: 1_000 + CALL_MS }));
	assert_eq!(offer(Some(1_000), sized, 60_000).map(|offer| offer.ask), Some(CallAsk::FirstPass));
	assert_eq!(offer(Some(1_000), both, 2_000), None, "both answered");
	assert_eq!(offer(Some(1_000), none, 1_000 + CALL_MS), None, "the two minutes are over");
	assert_eq!(offer(None, none, 0), None, "no plan approved");
}

fn journal() -> Vec<Value> {
	std::fs::read_to_string(data_dir().join(JOURNAL_FILE))
		.unwrap_or_default()
		.lines()
		.filter_map(|line| serde_json::from_str(line).ok())
		.collect()
}

#[tokio::test]
async fn an_answer_is_kept_on_the_thread_and_journaled_as_call_0760() {
	let t = test_context(|_| {});
	let thread = t.with_thread("p1", "Retry");
	thread.with(|t| {
		let plan = TaskPlan { approved_at: now_ms(), title: "Retry".to_owned(), file: None };
		t.task = Some(TaskRecord { id: "t-0001".to_owned(), plan: Some(plan), ..TaskRecord::default() });
	});
	let wrong = answer(&t.ctx, "p1", CallAnswer::Yes).unwrap_err();
	assert_eq!(wrong.to_string(), "call: it asks for 1, 2 or 3 now.");
	assert_eq!(answer(&t.ctx, "p1", CallAnswer::Large).unwrap(), "Your call: large.");
	assert_eq!(answer(&t.ctx, "p1", CallAnswer::No).unwrap(), "Your call: it needs another round.");
	assert_eq!(thread.get().call, ThreadCall { size: Some(CallAnswer::Large), first_pass: Some(false) });
	let over = answer(&t.ctx, "p1", CallAnswer::Yes).unwrap_err();
	assert_eq!(over.to_string(), "call: its two minutes are over.");
	let lines = journal();
	let calls: Vec<(Option<&str>, Option<bool>)> = lines
		.iter()
		.filter(|line| line["kind"] == "call")
		.map(|line| (line["size"].as_str(), line["first_pass"].as_bool()))
		.collect();
	assert_eq!(calls, [(Some("large"), None), (None, Some(false))]);
	assert!(lines.iter().all(|line| line["kind"] != "call" || line["thread"] == "t-0001"));
	let gone = answer(&t.ctx, "p9", CallAnswer::Small).unwrap_err();
	assert_eq!(gone.to_string(), "call: that thread isn't open any more.");
}
