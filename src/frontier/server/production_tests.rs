use super::*;
use crate::frontier::server::task_file::{CloseFacts, TaskClose, TaskReview, close_task};

const HOUR: i64 = 3_600_000;
/// 2026-11-15T12:00:00Z.
const NOW: i64 = 1_794_744_000_000;

struct Fields {
	hours: f64,
	ago: f64,
	spend: Option<f64>,
	first_passed: Option<bool>,
}

fn fields(hours: f64) -> Fields {
	Fields { hours, ago: 1.0, spend: Some(1.0), first_passed: None }
}

/// A closed thread: started `hours` before it closed, `ago` hours before now.
fn thread(how: Option<CloseHow>, f: Fields) -> TaskRecord {
	let at = NOW - (f.ago * HOUR as f64) as i64;
	let review = |passed| TaskReview {
		at,
		passed,
		checks: Vec::new(),
		said: String::new(),
		notes: None,
		blocking: None,
		tests: None,
		proof: None,
	};
	TaskRecord {
		id: "t-0000".to_owned(),
		project_id: "p".to_owned(),
		project: "demo".to_owned(),
		title: "A thread".to_owned(),
		created_at: at - (f.hours * HOUR as f64) as i64,
		state: "finished".to_owned(),
		spend: f.spend,
		reviews: f.first_passed.map_or_else(Vec::new, |passed| vec![review(passed), review(true)]),
		closed: true,
		close: how.map(|how| TaskClose { at, how, commit: (how != CloseHow::Removed).then(|| "abc".to_owned()) }),
		..TaskRecord::default()
	}
}

fn lines(records: &[TaskRecord]) -> Vec<String> {
	production_lines(records, NOW).split('\n').map(str::to_owned).collect()
}

#[test]
fn a_weeks_finished_threads_merged_and_prs_counted_lead_time_and_spend_by_median_first_reviews_passed() {
	let records = [
		thread(Some(CloseHow::Merged), Fields { spend: Some(4.0), first_passed: Some(true), ..fields(3.0) }),
		thread(Some(CloseHow::Merged), Fields { spend: Some(2.0), first_passed: Some(false), ..fields(1.0) }),
		thread(Some(CloseHow::Pr), Fields { spend: Some(10.0), first_passed: Some(true), ..fields(50.0) }),
		// Not finished this week: removed, closed 8 days ago, closed before 0621 (no close), still open.
		thread(Some(CloseHow::Removed), fields(2.0)),
		thread(Some(CloseHow::Merged), Fields { ago: 8.0 * 24.0, ..fields(2.0) }),
		thread(None, fields(2.0)),
		TaskRecord { closed: false, ..thread(None, fields(2.0)) },
	];
	assert_eq!(
		lines(&records),
		[
			"Threads finished this week: 3 (2 merged, 1 PR)",
			"Lead time, median: 3 h (1 h to 2 d 2 h)",
			"Spend a finished thread, median: $4.00 (total $16.00)",
			"Passed the first review: 2 of 3",
		]
	);
}

#[test]
fn a_thread_with_no_spend_read_is_named_not_counted_as_free_a_week_with_none_finished_is_one_line() {
	let records = [
		thread(Some(CloseHow::Merged), Fields { spend: None, ..fields(0.5) }),
		thread(Some(CloseHow::Merged), Fields { spend: Some(3.0), ..fields(2.0) }),
	];
	assert_eq!(
		lines(&records)[1..],
		[
			"Lead time, median: 1 h 15 min (30 min to 2 h)",
			"Spend a finished thread, median: $3.00 (total $3.00; not known for 1)",
			"Passed the first review: 0 of 2",
		]
	);
	assert_eq!(
		production_lines(&[thread(Some(CloseHow::Removed), fields(1.0))], NOW),
		"Threads finished this week: none"
	);
}

#[test]
fn a_merged_thread_whose_folder_is_removed_later_stays_merged_and_counts_as_finished() {
	let mut record = TaskRecord { closed: false, state: "running".to_owned(), ..thread(None, fields(2.0)) };
	close_task(
		&mut record,
		CloseFacts { how: CloseHow::Merged, commit: Some("abc".to_owned()) },
		drop,
		Some(NOW - HOUR),
	);
	close_task(&mut record, CloseFacts { how: CloseHow::Removed, commit: None }, drop, Some(NOW));
	assert_eq!(record.close, Some(TaskClose { at: NOW - HOUR, how: CloseHow::Merged, commit: Some("abc".to_owned()) }));
	assert_eq!(record.state, "finished");
	assert_ne!(lines(&[record])[0], "Threads finished this week: none");
}

#[test]
fn a_spend_tie_rounds_up_as_javascripts_to_fixed_does() {
	assert_eq!(to_fixed(0.125), "0.13");
	assert_eq!(to_fixed(2.5), "2.50");
	assert_eq!(to_fixed(0.1), "0.10");
}

fn line(at: i64, kind: &str, thread: &str, rest: serde_json::Value) -> String {
	let mut value = serde_json::json!({ "at": at, "kind": kind, "project": "p1", "thread": thread });
	value.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
	value.to_string()
}

#[test]
fn the_weeks_numbers_come_from_the_journal_lines_inside_the_window_only() {
	let from = NOW - 7 * 24 * HOUR;
	let at = from + HOUR;
	let gate = |exit: serde_json::Value| line(at, "gate", "t-1", serde_json::json!({ "depth": "full", "exit": exit }));
	let lines = vec![
		line(
			at,
			"finished",
			"t-1",
			serde_json::json!({
				"mode": "merge", "cost_usd": 4.0, "wall_ms": 60_000, "changed_lines": 100, "opened_lines": 40
			}),
		),
		line(at, "finished", "t-2", serde_json::json!({ "mode": "pr", "cost_usd": 10.0, "wall_ms": 180_000 })),
		line(at, "finished", "t-3", serde_json::json!({ "mode": "pr", "cost_usd": null, "wall_ms": null })),
		gate(serde_json::json!(0)),
		gate(serde_json::json!(0)),
		gate(serde_json::json!(1)),
		gate(serde_json::json!(null)),
		line(at, "review_ready", "t-1", serde_json::json!({})),
		line(at, "review_ready", "t-2", serde_json::json!({})),
		line(at, "review_ready", "t-2", serde_json::json!({})),
		line(at, "sent_back", "t-2", serde_json::json!({})),
		line(at, "sent_back", "t-2", serde_json::json!({})),
		line(at, "stuck", "t-2", serde_json::json!({ "gate": "quick" })),
		line(at, "door", "t-1", serde_json::json!({ "door": "push", "verdict": "passed" })),
		line(at, "door", "t-1", serde_json::json!({ "door": "merge", "verdict": "no_checks" })),
		line(at, "door", "t-2", serde_json::json!({ "door": "pr", "verdict": "failed" })),
		line(at, "door", "t-2", serde_json::json!({ "door": "pr", "verdict": "secret" })),
		line(at, "door", "t-2", serde_json::json!({ "door": "pr", "verdict": "overridden" })),
		line(at, "over_budget", "t-3", serde_json::json!({})),
		line(at, "decision", "t-1", serde_json::json!({ "question": "Which client?", "answer": "ureq" })),
		line(at, "decision", "t-2", serde_json::json!({ "question": "Add serde?", "answer": "yes" })),
		line(at, "decision", "t-2", serde_json::json!({ "question": "Keep v1?", "answer": "no" })),
		// Outside the window, and not journal lines at all.
		line(from - 1, "finished", "t-9", serde_json::json!({ "cost_usd": 99.0 })),
		line(NOW + HOUR, "stuck", "t-9", serde_json::json!({})),
		"not json".to_owned(),
		"{\"kind\":\"stuck\"}".to_owned(),
	];
	let numbers = weekly_numbers(&lines, from, NOW);
	assert_eq!(
		numbers,
		WeeklyNumbers {
			finished: 3,
			gates_failed: 2,
			gates: 4,
			sent_back: 1,
			reviewed: 2,
			stuck: 1,
			over_budget: 1,
			cost_median: Some(7.0),
			cost_total: Some(14.0),
			wall_median_ms: Some(120_000.0),
			merged_cost_mean: Some(4.0),
			merged_lines: Some((100, 40)),
			doors_passed: 2,
			doors_refused: 2,
			doors_overridden: 1,
			plan_rejected: 0,
			top_cause: Some(("sent back", 2)),
			waited_median_ms: None,
			questions: 3,
			waited_total_ms: 0.0,
			pulls: 0,
			active_hours: 1,
			reached_median_ms: None,
		}
	);
	let rows = numbers.rows();
	assert_eq!(rows[1], ("Gate fail rate".to_owned(), "2 of 4 (50%)".to_owned()));
	assert_eq!(rows[2], ("Sent back after review".to_owned(), "1 of 2 (50%)".to_owned()));
	assert_eq!(rows[5].1, "$7.00");
	assert_eq!(rows[7], ("Lead time, median".to_owned(), "2 min".to_owned()));
	assert_eq!(rows[8], ("Cost per merged thread".to_owned(), "$4.00".to_owned()));
	assert_eq!(rows[9], ("Lines merged unread (on the page)".to_owned(), "60 of 100 (60%)".to_owned()));
	assert_eq!(rows[10], ("Doors".to_owned(), "2 passed, 2 refused, 1 overridden".to_owned()));
	assert_eq!(rows[13], ("Questions per thread".to_owned(), "1.5 (3 questions, 2 threads reviewed)".to_owned()));
	// A week with nothing in it says so instead of dividing by zero.
	let empty = weekly_numbers(Vec::<String>::new(), from, NOW);
	assert_eq!(empty.rows()[1].1, "none");
	assert_eq!(empty.rows()[5].1, "not known");
	assert_eq!(empty.rows()[9].1, "not known");
	assert_eq!(empty.rows()[10].1, "0 passed, 0 refused, 0 overridden");
	assert_eq!(empty.rows()[13].1, "none");
}

#[test]
fn the_top_cause_is_the_most_frequent_of_stuck_over_budget_sent_back_and_plan_rejected() {
	let from = NOW - 7 * 24 * HOUR;
	let at = from + HOUR;
	let lines = vec![
		line(at, "stuck", "t-1", serde_json::json!({ "gate": "quick" })),
		line(at, "plan_rejected", "t-1", serde_json::json!({})),
		line(at, "plan_rejected", "t-2", serde_json::json!({})),
		line(at, "plan_rejected", "t-2", serde_json::json!({})),
		line(at, "over_budget", "t-3", serde_json::json!({})),
		line(at, "over_budget", "t-3", serde_json::json!({})),
	];
	let numbers = weekly_numbers(&lines, from, NOW);
	assert_eq!(numbers.plan_rejected, 3);
	assert_eq!(numbers.top_cause, Some(("plan rejected", 3)));
	assert!(numbers.rows().contains(&("Top cause".to_owned(), "plan rejected (3)".to_owned())));
	// A tie goes to the first in the order stuck, over budget, sent back, plan rejected.
	let tied = [lines[0].clone(), lines[4].clone()];
	assert_eq!(weekly_numbers(&tied, from, NOW).top_cause, Some(("stuck", 1)));
	let empty = weekly_numbers(Vec::<String>::new(), from, NOW).rows();
	assert!(empty.contains(&("Top cause".to_owned(), "none".to_owned())));
}

#[test]
fn waited_on_you_is_the_median_of_the_weeks_waited_lines() {
	let from = NOW - 7 * 24 * HOUR;
	let at = from + HOUR;
	let waited = |ms: i64, what: &str| line(at, "waited", "t-1", serde_json::json!({ "ms": ms, "for": what }));
	let lines = vec![
		waited(30_000, "question"),
		waited(90_000, "plan"),
		waited(600_000, "review"),
		waited(5_000, "allow"),
		// Outside the window.
		line(NOW + HOUR, "waited", "t-9", serde_json::json!({ "ms": 99_000_000, "for": "plan" })),
	];
	let numbers = weekly_numbers(&lines, from, NOW);
	assert_eq!(numbers.waited_median_ms, Some(60_000.0));
	assert!(numbers.rows().contains(&("Waited on you, median".to_owned(), "1 min".to_owned())));
	let short = weekly_numbers(&lines[..1], from, NOW).rows();
	assert!(short.contains(&("Waited on you, median".to_owned(), "30 s".to_owned())));
	let empty = weekly_numbers(Vec::<String>::new(), from, NOW).rows();
	assert!(empty.contains(&("Waited on you, median".to_owned(), "none".to_owned())));
}

#[test]
fn pulls_count_per_hour_he_worked_and_the_reach_and_the_time_threads_waited_on_him_are_told_0757() {
	let from = NOW - 7 * 24 * HOUR;
	let class = |class: &str| serde_json::json!({ "class": class });
	let lines = vec![
		line(from + HOUR, "pull", "t-1", class("question")),
		line(from + HOUR + 60_000, "reached", "t-1", serde_json::json!({ "ms": 60_000, "class": "question" })),
		line(from + HOUR + 120_000, "pull", "t-2", class("approve")),
		line(from + 3 * HOUR, "pull", "t-3", class("approve")),
		line(from + 3 * HOUR, "reached", "t-3", serde_json::json!({ "ms": 180_000, "class": "approve" })),
		line(from + 5 * HOUR, "waited", "t-1", serde_json::json!({ "ms": 3_600_000, "for": "plan" })),
		line(from + 5 * HOUR, "waited", "t-2", serde_json::json!({ "ms": 1_800_000, "for": "question" })),
	];
	let numbers = weekly_numbers(&lines, from, NOW);
	assert_eq!((numbers.pulls, numbers.active_hours), (3, 3));
	let rows = numbers.rows();
	let said = |label: &str| rows.iter().find(|(name, _)| name == label).map(|(_, value)| value.clone()).unwrap();
	assert_eq!(said("Pulls per hour"), "1 (3 in 3 hours)");
	assert_eq!(said("Raise to reach, median"), "2 min");
	assert_eq!(said("Thread time waiting on you"), "1 h 30 min");
	let empty = weekly_numbers(Vec::<String>::new(), from, NOW).rows();
	let none = |label: &str| empty.iter().find(|(name, _)| name == label).map(|(_, value)| value.clone()).unwrap();
	assert_eq!((none("Pulls per hour"), none("Raise to reach, median")), ("none".to_owned(), "none".to_owned()));
}
