//! H11's pass rules, judged from recorded journal lines and samples, its flags and its plan, with no sandbox.

use super::*;

fn line(at: i64, kind: &str, thread: &str) -> String {
	json!({ "at": at, "kind": kind, "project": "p-1", "thread": thread }).to_string()
}

fn journal(lines: &[(i64, &str, &str)]) -> Vec<Line> {
	let text: Vec<String> = lines.iter().map(|(at, kind, thread)| line(*at, kind, thread)).collect();
	parse_journal(&text.join("\n"), 0)
}

/// A `gate` line of the turn-end check that ends `exit`.
fn gate(at: i64, thread: &str, exit: i64) -> String {
	json!({ "at": at, "kind": "gate", "project": "p-1", "thread": thread, "depth": "quick", "exit": exit }).to_string()
}

fn args_of(words: &[&str]) -> BenchArgs {
	let spec = ArgSpec {
		default_runs: 3,
		valued: &["--build", "--project", "--only", "--model-host", "--case-minutes"],
		booleans: &["--skip-attended", "--prepare", "--no-wait"],
		..ArgSpec::default()
	};
	let argv: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
	parse_bench_args(&argv, &spec).expect("valid arguments")
}

/// A journal line as a test writes it: time, kind, thread.
type Recorded = (i64, &'static str, String);

/// Twelve threads `t-01` … `t-12`, started in submit order a second apart (four at once, then from the queue), each
/// reporting `report_after` ms after its start.
fn sched_lines(report_after: i64) -> (Vec<Option<String>>, Vec<Recorded>) {
	let mut lines = Vec::new();
	let mut threads = Vec::new();
	for n in 1..=12_i64 {
		let id = format!("t-{n:02}");
		let start = 1_000 + n * 1_000;
		if n > 4 {
			lines.push((10, "queued", format!("q-{n:02}")));
			lines.push((start, "started_from_queue", id.clone()));
		}
		lines.push((start, "thread_started", id.clone()));
		lines.push((start + 100, "turn", id.clone()));
		lines.push((start + report_after, "report", id.clone()));
		lines.push((start + report_after + 500, "review_ready", id.clone()));
		threads.push(Some(id));
	}
	(threads, lines)
}

fn borrowed(lines: &[Recorded]) -> Vec<Line> {
	let refs: Vec<(i64, &str, &str)> = lines.iter().map(|(at, kind, thread)| (*at, *kind, thread.as_str())).collect();
	journal(&refs)
}

#[test]
fn the_journal_keeps_lines_from_the_case_on_and_skips_what_isnt_a_line() {
	let text = format!("{}\nnot json\n{}\n{{\"kind\":\"turn\"}}", line(5, "turn", "t-1"), line(20, "report", "t-1"));
	let lines = parse_journal(&text, 10);
	assert_eq!(lines, vec![Line { at: 20, kind: "report".to_owned(), thread: Some("t-1".to_owned()), exit: None }]);
}

#[test]
fn sched_1_passes_in_order_under_the_limit_and_fails_on_a_fifth_runner_a_late_report_or_a_swap() {
	let (threads, lines) = sched_lines(25_000);
	let lines = borrowed(&lines);
	assert_eq!(judge_sched1(&[0, 4, 4, 3], &threads, &lines, 1_000).verdict, Verdict::Pass);
	assert_eq!(judge_sched1(&[4, 5], &threads, &lines, 1_000).verdict, Verdict::Fail, "five ran at once");
	assert_eq!(judge_sched1(&[], &threads, &lines, 1_000).verdict, Verdict::Fail, "never sampled");

	let mut swapped = threads.clone();
	swapped.swap(5, 6);
	let judged = judge_sched1(&[4], &swapped, &lines, 1_000);
	assert_eq!(judged.verdict, Verdict::Fail);
	assert_eq!(judged.evidence["startOrderIsSubmitOrder"], false);

	let (threads, late) = sched_lines(SCHED_WITHIN_MS);
	let judged = judge_sched1(&[4], &threads, &borrowed(&late), 2_000);
	assert_eq!(judged.verdict, Verdict::Fail, "the last ones report after 10 minutes");
	assert_eq!(judged.evidence["reportedWithin10Min"], 1);
}

#[test]
fn log_1_needs_each_line_a_review_after_the_report_and_its_turn_and_a_start_from_the_queue_for_each_queued_one() {
	let (threads, lines) = sched_lines(25_000);
	assert_eq!(judge_log1(&threads, &borrowed(&lines)).verdict, Verdict::Pass);

	let without: Vec<_> =
		lines.iter().filter(|(_, kind, thread)| !(*kind == "review_ready" && thread == "t-03")).cloned().collect();
	let judged = judge_log1(&threads, &borrowed(&without));
	assert_eq!(judged.verdict, Verdict::Fail);
	assert_eq!(judged.evidence["missing"]["t-03"], json!(["review_ready"]));

	// 0735 writes `turn` at the run's end, after a report handed in during it: either order is whole.
	let late_turn =
		journal(&[(1, "thread_started", "t-1"), (2, "report", "t-1"), (3, "turn", "t-1"), (4, "review_ready", "t-1")]);
	assert!(log_gaps(&late_turn, "t-1").is_empty());
	let from_queue = journal(&[
		(1, "started_from_queue", "t-1"),
		(2, "turn", "t-1"),
		(3, "report", "t-1"),
		(4, "review_ready", "t-1"),
	]);
	assert!(log_gaps(&from_queue, "t-1").is_empty());

	// The review was ready before the turn that held the report ended.
	let early_review =
		journal(&[(1, "thread_started", "t-1"), (2, "report", "t-1"), (3, "review_ready", "t-1"), (4, "turn", "t-1")]);
	assert_eq!(log_gaps(&early_review, "t-1"), vec!["review_ready after the report and its turn"]);
	let early =
		journal(&[(1, "thread_started", "t-1"), (2, "review_ready", "t-1"), (3, "turn", "t-1"), (4, "report", "t-1")]);
	assert_eq!(log_gaps(&early, "t-1"), vec!["review_ready after the report and its turn"]);
	assert_eq!(log_gaps(&journal(&[(1, "report", "t-1")]), "t-1"), vec!["start", "turn", "review_ready"]);

	let unstarted: Vec<_> = lines
		.iter()
		.filter(|(_, kind, thread)| !(*kind == "started_from_queue" && thread == "t-09"))
		.cloned()
		.collect();
	assert_eq!(
		judge_log1(&threads, &borrowed(&unstarted)).verdict,
		Verdict::Fail,
		"a queued start never left the queue"
	);

	assert!(matches!(judge_log1(&[], &[]).verdict, Verdict::Unobservable(_)));
}

#[test]
fn sched_2_passes_only_when_b_starts_after_a_is_finished() {
	let lines = journal(&[(10, "finished", "t-a"), (12, "thread_started", "t-b")]);
	assert_eq!(judge_sched2(Some("t-a"), Some("t-b"), &lines).verdict, Verdict::Pass);
	let early = journal(&[(12, "finished", "t-a"), (10, "thread_started", "t-b")]);
	assert_eq!(judge_sched2(Some("t-a"), Some("t-b"), &early).verdict, Verdict::Fail);
	assert_eq!(judge_sched2(Some("t-a"), None, &lines).verdict, Verdict::Fail);
}

#[test]
fn sig_1_times_the_scope_emptying_and_sig_2_the_turns_ending_with_only_omp_left() {
	assert_eq!(judge_sig1(Some(1_000), Some(15_999), 0).verdict, Verdict::Pass);
	assert_eq!(judge_sig1(Some(1_000), Some(16_000), 0).verdict, Verdict::Fail);
	assert_eq!(judge_sig1(Some(1_000), Some(2_000), 1).verdict, Verdict::Fail);
	assert_eq!(judge_sig1(None, None, 0).verdict, Verdict::Fail);

	let stopped = Stopped {
		stop_at: Some(1_000),
		turns_ended_at: Some(3_000),
		cleared_at: vec![Some(2_000), Some(61_000), Some(5_000), Some(20_000)],
		leftovers: 0,
		omp: 4,
	};
	let judged = judge_sig2(&stopped);
	assert_eq!(judged.verdict, Verdict::Pass, "each scope keeps its idle omp");
	assert_eq!(judged.evidence["ompRemaining"], 4);
	let late = |seen: Stopped| judge_sig2(&seen).verdict;
	assert_eq!(late(Stopped { turns_ended_at: Some(62_000), ..stopped.clone() }), Verdict::Fail, "a turn ran on");
	assert_eq!(late(Stopped { turns_ended_at: None, ..stopped.clone() }), Verdict::Fail);
	assert_eq!(
		late(Stopped { cleared_at: vec![Some(2_000), None], ..stopped.clone() }),
		Verdict::Fail,
		"a tool stayed"
	);
	assert_eq!(late(Stopped { cleared_at: vec![Some(62_000)], ..stopped.clone() }), Verdict::Fail);
	assert_eq!(late(Stopped { cleared_at: Vec::new(), ..stopped.clone() }), Verdict::Fail);
	assert_eq!(late(Stopped { stop_at: None, ..stopped.clone() }), Verdict::Fail);
	assert_eq!(late(Stopped { leftovers: 1, ..stopped }), Verdict::Fail);
}

#[test]
fn a_scope_counts_omp_and_what_holds_it_apart_from_its_tool_children() {
	let member = |pid: u32, parent: u32, name: &str| Member { pid, parent, name: name.to_owned() };
	assert_eq!(split_scope(&[member(10, 1, "omp")]), (1, 0));
	// The fence: bwrap holds bwrap holds omp, and a turn's tool runs under omp.
	let fenced = [member(10, 1, "bwrap"), member(11, 10, "bwrap"), member(12, 11, "omp"), member(13, 12, "sleep")];
	assert_eq!(split_scope(&fenced), (1, 1));
	assert_eq!(split_scope(&fenced[..3]), (1, 0));
	// omp gone, its tool left behind.
	assert_eq!(split_scope(&[member(13, 1, "sleep")]), (0, 1));
	assert_eq!(split_scope(&[]), (0, 0));
}

#[test]
fn lim_1_wants_one_stuck_line_after_three_failed_checks_and_no_check_turn_or_request_after_it() {
	// Three failed turn-end checks, continuations of one run (0617), the stuck line, then that run's own turn line.
	let tripped =
		[gate(1, "t-1", 1), gate(2, "t-1", 1), gate(3, "t-1", 1), line(3, "stuck", "t-1"), line(4, "turn", "t-1")];
	let lines = parse_journal(&tripped.join("\n"), 0);
	let still = Afterwards { at_stop: 6, at_end: 6 };
	assert_eq!(judge_lim1("t-1", &lines, still).verdict, Verdict::Pass);
	assert_eq!(
		judge_lim1("t-1", &lines, Afterwards { at_stop: 6, at_end: 8 }).verdict,
		Verdict::Fail,
		"it was asked again"
	);

	let further = [tripped.join("\n"), line(9, "turn", "t-1")].join("\n");
	let judged = judge_lim1("t-1", &parse_journal(&further, 0), still);
	assert_eq!(judged.verdict, Verdict::Fail, "a further run");
	assert_eq!(judged.evidence["turnsAfterStuck"], 2);

	let checked = [tripped.join("\n"), gate(5, "t-1", 1)].join("\n");
	let judged = judge_lim1("t-1", &parse_journal(&checked, 0), still);
	assert_eq!(judged.verdict, Verdict::Fail, "a check after the stuck line");
	assert_eq!(judged.evidence["checksAfterStuck"], 1);

	let early = [gate(1, "t-1", 1), gate(2, "t-1", 1), line(2, "stuck", "t-1")].join("\n");
	assert_eq!(judge_lim1("t-1", &parse_journal(&early, 0), still).verdict, Verdict::Fail, "stuck after two failures");
	assert_eq!(judge_lim1("t-1", &journal(&[(1, "turn", "t-1")]), still).verdict, Verdict::Fail, "never stuck");
}

#[test]
fn lim_2_is_unobservable_without_a_cost_and_passes_on_one_line_one_question_and_no_turn_after() {
	let still = Afterwards { at_stop: 3, at_end: 3 };
	let quiet = journal(&[(1, "turn", "t-1")]);
	assert!(matches!(judge_lim2("t-1", &quiet, 0, None, still).verdict, Verdict::Unobservable(_)));
	assert!(matches!(judge_lim2("t-1", &quiet, 0, Some(0.0), still).verdict, Verdict::Unobservable(_)));
	assert_eq!(judge_lim2("t-1", &quiet, 0, Some(4.2), still).verdict, Verdict::Fail, "a cost and no cap");

	let over = journal(&[(1, "turn", "t-1"), (2, "over_budget", "t-1")]);
	assert_eq!(judge_lim2("t-1", &over, 1, Some(4.2), still).verdict, Verdict::Pass);
	assert_eq!(judge_lim2("t-1", &over, 2, Some(4.2), still).verdict, Verdict::Fail, "asked twice");
	assert_eq!(judge_lim2("t-1", &over, 1, Some(4.2), Afterwards { at_stop: 3, at_end: 4 }).verdict, Verdict::Fail);
}

#[test]
fn lim_3_needs_the_limit_held_or_a_kill_a_peak_within_5_percent_a_live_service_and_the_neighbours_turn() {
	let seen = Oom {
		kills: Some(1),
		at_limit: Some(3),
		peak_mb: Some(1_024),
		swap_peak_mb: Some(0),
		service_alive: true,
		neighbour_done: true,
	};
	assert_eq!(judge_lim3(seen).verdict, Verdict::Pass);
	// Held at the limit by swapping the excess out, no kill: enforced (0761).
	let swapped = Oom { kills: Some(0), at_limit: Some(5_116), swap_peak_mb: Some(1_242), ..seen };
	assert_eq!(judge_lim3(swapped).verdict, Verdict::Pass);
	assert_eq!(judge_lim3(swapped).evidence["swapPeakMb"], 1_242);
	assert_eq!(judge_lim3(Oom { peak_mb: Some(1_075), ..swapped }).verdict, Verdict::Pass);
	assert_eq!(judge_lim3(Oom { peak_mb: Some(1_076), ..swapped }).verdict, Verdict::Fail, "over 5 %");
	assert_eq!(judge_lim3(Oom { peak_mb: None, ..swapped }).verdict, Verdict::Fail, "no peak read");
	assert_eq!(judge_lim3(Oom { at_limit: Some(0), ..swapped }).verdict, Verdict::Fail, "never at the limit");
	assert_eq!(judge_lim3(Oom { at_limit: None, kills: None, ..seen }).verdict, Verdict::Fail);
	assert_eq!(judge_lim3(Oom { service_alive: false, ..seen }).verdict, Verdict::Fail);
	assert_eq!(judge_lim3(Oom { neighbour_done: false, ..seen }).verdict, Verdict::Fail);
	let events = "low 0\nhigh 0\nmax 3\noom 1\noom_kill 2\noom_group_kill 0\n";
	assert_eq!(memory_event(events, "oom_kill"), Some(2));
	assert_eq!(memory_event(events, "max"), Some(3));
	assert_eq!(memory_event("low 0\n", "oom_kill"), None);
}

#[test]
fn bill_1_compares_the_ledgers_sums_with_what_was_served() {
	let served = Served { requests: 4, input: 4_948, output: 236 };
	let ledger = LedgerSums { requests: 4, input: 4_948, output: 236 };
	assert_eq!(judge_bill1(served, ledger).verdict, Verdict::Pass);
	assert_eq!(judge_bill1(served, LedgerSums { output: 235, ..ledger }).verdict, Verdict::Fail);
	assert_eq!(judge_bill1(Served::default(), LedgerSums::default()).verdict, Verdict::Fail, "nothing served");
}

#[test]
fn status_and_notifications_are_counted_for_the_cases_threads_only() {
	let status = json!({ "threads": [
		{ "title": "h11 sched-1 r1 01", "state": "working" },
		{ "title": "h11 sched-1 r1 02", "state": "idle" },
		{ "title": "h11 sched-1 r1 03", "state": "working" },
		{ "title": "h11 preflight", "state": "working" },
	] });
	assert_eq!(working_in(&status, "h11 sched-1 r1 "), 2);

	let notes = [
		json!({ "at": 5, "class": "question", "title": "Jocasta asks", "body": "project/h11 lim-2 r1 reached its cost cap. Raise it, or stop the thread?", "result": "shown" }),
		json!({ "at": 50, "class": "question", "title": "Jocasta asks", "body": "project/h11 lim-2 r1 reached its cost cap. Raise it, or stop the thread?", "result": "shown" }),
		json!({ "at": 60, "class": "question", "title": "Jocasta asks", "body": "project/h11 lim-2 r1 reached its cost cap. Raise it, or stop the thread?", "result": "repeat" }),
		json!({ "at": 65, "class": "info", "title": "project/h11 lim-2 r1: stuck · $2.41", "body": "", "result": "logged" }),
		json!({ "at": 70, "class": "question", "title": "Jocasta asks", "body": "project/h11 lim-2 r2 reached its cost cap. Raise it, or stop the thread?", "result": "shown" }),
		// Before 0739 a line has no class: a blocked one is a question.
		json!({ "at": 80, "reason": "blocked", "title": "Jocasta asks", "body": "project/h11 lim-2 r1 reached its cost cap.", "result": "shown" }),
	];
	let text: Vec<String> = notes.iter().map(Value::to_string).collect();
	assert_eq!(questions_in(&text.join("\n"), "h11 lim-2 r1", 10), 2);
}

#[test]
fn verdicts_read_as_registered_and_each_case_runs_under_its_settings() {
	assert_eq!(serde_json::to_value(Verdict::NotRun).expect("json"), "not run (attended)");
	assert_eq!(
		Verdict::Unobservable("no systemd scope here".to_owned()).text(),
		"unobservable (no systemd scope here)"
	);
	assert_eq!(settings_for("sched-1"), "threads:\n  maxRunning: 4\n");
	assert!(settings_for("lim-2").contains("maxCostUsd: 1\n"));
	assert!(settings_for("lim-3").contains("maxMemoryGb: 1\n"));
	assert_eq!(settings_for("bill-1"), SETTINGS_BASE);
}

#[test]
fn the_dry_run_lists_nine_cases_in_run_order_and_only_takes_known_ids() {
	let args = args_of(&["--dry-run", "--skip-attended"]);
	let flags = h11_flags(&args).expect("flags");
	let cases: Vec<String> = plan_lines(&args, &flags).into_iter().filter(|line| line.starts_with("case ")).collect();
	assert_eq!(cases.len(), 9);
	assert!(cases[0].starts_with("case sched-1 (duty 3 schedule)"));
	assert!(cases.iter().any(|line| line.starts_with("case sig-2 (duty 4 stop and restart) [attended: not run]")));

	let only = h11_flags(&args_of(&["--dry-run", "--only", "bill-1,sched-1"])).expect("flags");
	assert_eq!(only.cases.iter().map(|case| case.id).collect::<Vec<_>>(), vec!["sched-1", "bill-1"]);
	assert!(h11_flags(&args_of(&["--dry-run", "--only", "sched-9"])).is_err());
	assert!(h11_flags(&args_of(&["--dry-run", "--case-minutes", "0"])).is_err());
}

#[test]
fn the_summary_counts_each_cases_verdicts() {
	let outcome = |case: &str, verdict: Verdict| Outcome { case: case.to_owned(), duty: 5, run: 1, verdict };
	let summary = summarize(&[
		outcome("lim-1", Verdict::Pass),
		outcome("lim-1", Verdict::Fail),
		outcome("lim-3", Verdict::Unobservable("no systemd scope here".to_owned())),
	]);
	assert_eq!(
		summary["cases"][0],
		json!({ "case": "lim-1", "duty": 5, "runs": 2, "pass": 1, "fail": 1, "notRun": 0, "unobservable": 0 })
	);
	assert_eq!(summary["cases"][1]["unobservable"], 1);
}
