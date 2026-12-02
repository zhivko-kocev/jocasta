//! The attention budget (0757): what is held at the budget, what a release lets go and how it is told.

use super::*;

const MIN: i64 = 60_000;

fn toast(reason: ToastReason, pane: Option<&str>) -> Toast {
	Toast { pane_id: pane.map(str::to_owned), ..Toast::new(reason, ToastLevel::Info, "acme/Retry — done") }
}

fn held(at: i64, toast: Toast) -> Held {
	Held { at, class: NoteClass::of(&toast), toast }
}

#[test]
fn under_the_budget_everything_shows_at_it_it_waits_and_0_is_no_budget() {
	assert_eq!(verdict(5, 6), Verdict::Show);
	assert_eq!(verdict(6, 6), Verdict::Hold);
	assert_eq!(verdict(60, 0), Verdict::Show);
	assert!(is_pull(NoteClass::Approve) && is_pull(NoteClass::Question));
	assert!(!is_pull(NoteClass::Done) && !is_pull(NoteClass::Info));
}

#[test]
fn with_room_a_release_tells_plans_as_one_visit_and_done_and_info_as_one_line() {
	let plan = toast(ToastReason::Blocked, Some("p1")).approval();
	let items = vec![
		held(0, plan.clone()),
		held(0, toast(ToastReason::Blocked, Some("p2")).approval()),
		held(0, toast(ToastReason::Done, Some("p3"))),
		held(0, toast(ToastReason::Done, Some("p3"))),
		held(0, toast(ToastReason::Failed, Some("p4"))),
		held(0, toast(ToastReason::Event, None)),
		held(0, toast(ToastReason::Blocked, Some("p5"))),
	];
	let (released, kept) = release(items, MIN, 2, 6, |_| true);
	assert!(kept.is_empty());
	assert_eq!((released.plans, released.threads, released.others, released.questions.len()), (2, 2, 1, 1));
	assert_eq!(released.plans_line().as_deref(), Some("2 plans wait for your approval"));
	assert_eq!(released.ready_line().as_deref(), Some("2 threads are ready for you (and 1 other notice)"));
	let toasts = released.toasts();
	assert_eq!(toasts.len(), 3);
	assert_eq!(NoteClass::of(&toasts[0]), NoteClass::Approve, "the plans' visit is a pull");
	assert_eq!(NoteClass::of(&toasts[1]), NoteClass::Done);
	assert_eq!(NoteClass::of(&toasts[2]), NoteClass::Question);
}

#[test]
fn without_room_only_a_question_held_15_minutes_goes_and_what_no_longer_stands_is_dropped() {
	let items = vec![
		held(0, toast(ToastReason::Blocked, Some("q1"))),
		held(5 * MIN, toast(ToastReason::Blocked, Some("q2"))),
		held(0, toast(ToastReason::Blocked, Some("p1")).approval()),
		held(0, toast(ToastReason::Done, Some("d1"))),
		held(0, toast(ToastReason::Blocked, Some("gone"))),
	];
	let (released, kept) = release(items, 15 * MIN, 6, 6, |item| item.toast.pane_id.as_deref() != Some("gone"));
	assert_eq!(released.questions.iter().map(|t| t.pane_id.as_deref()).collect::<Vec<_>>(), vec![Some("q1")]);
	assert_eq!((released.plans, released.threads), (0, 0));
	assert_eq!(kept.len(), 3, "q2, the plan and the done one wait for room");
	assert_eq!(
		Released { threads: 1, ..Released::default() }.ready_line().as_deref(),
		Some("1 thread is ready for you")
	);
	assert_eq!(Released { others: 2, ..Released::default() }.ready_line().as_deref(), Some("2 notices waited for you"));
	assert_eq!(Released::default().ready_line(), None);
	assert_eq!(
		Released { plans: 1, ..Released::default() }.plans_line().as_deref(),
		Some("1 plan waits for your approval")
	);
}

#[test]
fn pulls_count_for_an_hour_a_held_one_waits_for_room_and_reaching_a_pane_says_how_long_after() {
	let attention = Attention::default();
	for at in 0..6 {
		attention.pulled(NoteClass::Question, Some("p1"), at * MIN);
	}
	let done = toast(ToastReason::Done, Some("p2"));
	assert!(attention.hold(&done, 10 * MIN, 6), "six pulls in the hour: held");
	assert_eq!(attention.release(30 * MIN, 6, |_| true), Released::default(), "still no room");
	let released = attention.release(61 * MIN, 6, |_| true);
	assert_eq!(released.threads, 1, "the first pull left the hour");
	assert_eq!(attention.reached("p1", 7 * MIN), Some((2 * MIN, NoteClass::Question)), "from the last pull on it");
	assert_eq!(attention.reached("p1", 8 * MIN), None);
	assert!(attention.first_closing("2026-12-01") && !attention.first_closing("2026-12-01"));
	assert!(attention.first_closing("2026-12-02"));
}
