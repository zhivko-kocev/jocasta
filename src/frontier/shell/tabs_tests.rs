use std::time::Duration;

use super::*;

#[tokio::test]
async fn a_change_wakes_every_waiter_even_one_that_starts_waiting_after_it() {
	let (ui, _rx) = std::sync::mpsc::channel();
	let hub = Hub::new(ui);
	let (refresh, watch) = (hub.changed(), hub.changed());
	hub.touched();
	for waiter in [&refresh, &watch] {
		tokio::time::timeout(Duration::from_secs(1), waiter.notified()).await.expect("each waiter is woken");
	}
	// A waiter that went is dropped from the list, not woken.
	drop(watch);
	hub.touched();
	assert_eq!(locked(&hub.changed).len(), 1);
}

#[test]
fn a_sleeping_tab_reads_asleep_in_the_sidebar_not_starting_0689() {
	let (ui, _rx) = std::sync::mpsc::channel();
	let hub = Hub::new(ui);
	let wake: Wake = Arc::new(|_done| {});
	let pane = hub.start_still("acme · asleep", wake);
	hub.add_workspace("acme", Path::new("."), pane);
	let rows = hub.rows(0);
	assert_eq!(
		rows.iter().map(|row| (row.label.as_str(), row.text.as_str())).collect::<Vec<_>>(),
		[("acme", "asleep")]
	);
}

#[test]
fn a_pane_whose_process_was_killed_keeps_its_tab_for_the_service_to_start_omp_again_one_that_exited_cleanly_closes_0521_0405()
 {
	let (ui, _rx) = std::sync::mpsc::channel();
	let hub = Hub::new(ui);
	let wake: Wake = Arc::new(|_done| {});
	let killed = hub.start_still("demo/Readme line", Arc::clone(&wake));
	let (_, _, killed_id) = hub.add_workspace("Readme line", Path::new("."), killed);
	let quit = hub.start_still("demo/Quiet one", wake);
	let (quit_uid, (_, _, quit_id)) = (quit.uid, hub.add_workspace("Quiet one", Path::new("."), quit));
	hub.touched();
	assert_eq!(hub.snapshot().panes.len(), 2);
	hub.exited(quit_uid);
	let panes: Vec<String> = hub.snapshot().panes.into_iter().map(|pane| pane.pane_id).collect();
	assert_eq!(panes, std::slice::from_ref(&killed_id));
	assert!(hub.pane(&killed_id).is_some() && hub.pane(&quit_id).is_none());
	assert_eq!(hub.workspaces().iter().map(|ws| ws.label.as_str()).collect::<Vec<_>>(), ["Readme line"]);
}

/// A pane the service ends on purpose to start the sleeper in (0676) keeps its tab through its clean exit; the next
/// clean exit of that tab's process closes it as before.
#[test]
fn a_pane_ended_to_sleep_keeps_its_tab_through_its_clean_exit() {
	let (ui, _rx) = std::sync::mpsc::channel();
	let hub = Hub::new(ui);
	let wake: Wake = Arc::new(|_done| {});
	let pane = hub.start_still("demo/Readme line", wake);
	let uid = pane.uid;
	let (_, _, pane_id) = hub.add_workspace("Readme line", Path::new("."), pane);
	hub.keep_on_exit(&pane_id);
	hub.exited(uid);
	assert!(hub.pane(&pane_id).is_some(), "the sleeping pane's tab went with its omp");
	hub.exited(uid);
	assert!(hub.pane(&pane_id).is_none());
}
