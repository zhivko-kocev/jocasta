//! Sketches (0756): their titles and briefs, `n`, when one is due for removal and the week's count. A sketch's start,
//! its Finish refusal, its missing review, its graduation and its removal run end to end in `thread_start_tests.rs`.

use serde_json::json;

use super::*;
use crate::frontier::server::task_file::{NewTask, new_task};

const DAY: i64 = 86_400_000;

fn record(kind: Option<ThreadKind>, created_at: i64) -> TaskRecord {
	new_task(
		NewTask {
			project_id: "p-1".into(),
			project: "acme".into(),
			title: "Backoff".into(),
			kind,
			..NewTask::default()
		},
		Some(created_at),
	)
}

#[test]
fn several_sketches_of_one_idea_are_numbered_and_each_told_to_take_its_own_way_which_graduation_takes_off() {
	assert_eq!(sketch_titles("Backoff", 1), ["Backoff"]);
	assert_eq!(sketch_titles("Backoff", 3), ["Backoff (1 of 3)", "Backoff (2 of 3)", "Backoff (3 of 3)"]);
	assert_eq!(sketch_brief("What if retries backed off?", 1, 1), "What if retries backed off?");
	let second = sketch_brief("What if retries backed off?", 2, 3);
	assert_eq!(second, "What if retries backed off?\n\nSketch 2 of 3: take your own approach; the others try theirs.");
	assert_eq!(idea_of(&second), "What if retries backed off?");
	assert_eq!(idea_of("Sketch the logo.\n\nSketch it in SVG."), "Sketch the logo.\n\nSketch it in SVG.");
	assert_eq!(
		(title_of("Backoff (2 of 3)"), title_of("Backoff"), title_of("Pay (in cash)")),
		("Backoff", "Backoff", "Pay (in cash)")
	);
	assert_eq!(
		graduate_brief(&second, "sketch/backoff-2-of-3"),
		"What if retries backed off?\n\nStart from sketch sketch/backoff-2-of-3: read its diff and build it properly."
	);
}

#[test]
fn n_is_1_when_left_out_else_a_whole_number_from_1_to_3() {
	assert_eq!(count_of(None, "jocasta try").unwrap(), 1);
	assert_eq!(count_of(Some(&json!(3)), "jocasta try").unwrap(), 3);
	for bad in [json!(0), json!(4), json!(1.5), json!("two")] {
		assert_eq!(count_of(Some(&bad), "sketch_start").unwrap_err().to_string(), "sketch_start: n is 1, 2 or 3.");
	}
}

#[test]
fn a_sketch_is_due_once_its_days_are_up_and_never_again_once_removed_and_an_ordinary_thread_never() {
	let keep = 7 * DAY;
	let sketch = record(Some(ThreadKind::Sketch), 0);
	assert!(!due(&sketch, keep - 1, keep));
	assert!(due(&sketch, keep, keep));
	assert!(!due(&record(None, 0), 30 * DAY, keep));
	let removed = TaskRecord { state: "sketch removed".into(), ..sketch };
	assert!(!due(&removed, 30 * DAY, keep));
}

#[test]
fn the_week_counts_the_sketches_made_in_it_those_graduated_and_their_cost() {
	let mut first = record(Some(ThreadKind::Sketch), 2 * DAY);
	first.spend = Some(1.25);
	first.graduated_at = Some(3 * DAY);
	let mut second = record(Some(ThreadKind::Sketch), 4 * DAY);
	second.spend = Some(0.5);
	let earlier = record(Some(ThreadKind::Sketch), 0);
	let thread = record(None, 2 * DAY);
	let week = sketch_week([&first, &second, &earlier, &thread], DAY, 8 * DAY);
	assert_eq!(week, (2, 1, 1.75));
	assert_eq!(sketch_fact(week), "2 made, 1 graduated, $1.75");
}
