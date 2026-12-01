//! Tests of `ci_watch.rs` (0734): the pure readings of `gh`'s answers, and the watch's state machine over a stand-in
//! `gh` (`stand_in_gh`, which answers `run list` and `run view --log-failed` from files in `ctl` beside the shim).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::Value;

use super::*;
use crate::frontier::server::context::{Shared, TestContext, test_context};
use crate::frontier::server::day::DayOptions;
use crate::frontier::server::helpers::demo_project;
use crate::frontier::server::mise::tests::{captured_shim, stand_in};
use crate::frontier::server::surface::AgentState;
use crate::frontier::server::thread::Thread;
use crate::shared::paths::data_dir;
use crate::shared::testing::{TempDir, temp_dir};

const STAND_IN: &str = "frontier::server::ci_watch::tests::stand_in_gh";
const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

/// A stand-in `gh`: `run list …` counts itself in `ctl/list-calls` and prints `ctl/list.json` (exit 1 when absent);
/// `run view <id> --log-failed` prints `ctl/log.txt`. The control folder is `ctl` beside the shim. Does nothing in a
/// normal test run.
#[test]
fn stand_in_gh() {
	stand_in(|args| {
		let ctl = crate::shared::env::var("FAKE_OUT")
			.and_then(|prefix| Path::new(&prefix).parent().map(|dir| dir.join("ctl")))
			.unwrap_or_default();
		let read = |name: &str| std::fs::read_to_string(ctl.join(name)).ok();
		if args.starts_with("run list") {
			use std::io::Write;
			let mut calls = std::fs::OpenOptions::new().create(true).append(true).open(ctl.join("list-calls")).unwrap();
			calls.write_all(format!("{args}\n").as_bytes()).unwrap();
			return match read("list.json") {
				Some(text) => (text, String::new(), 0),
				None => (String::new(), "no runs\n".to_owned(), 1),
			};
		}
		if args.starts_with("run view") {
			return (read("log.txt").unwrap_or_default(), String::new(), 0);
		}
		(String::new(), format!("stand-in gh: no answer for {args}\n"), 1)
	});
}

struct World {
	t: TestContext,
	dir: TempDir,
	clock: Arc<AtomicI64>,
	thread: ThreadRef,
}

impl World {
	async fn new() -> Self {
		let dir = temp_dir("ci-watch");
		let clock = Arc::new(AtomicI64::new(1_000_000));
		std::fs::create_dir_all(dir.path().join("ctl")).unwrap();
		let gh = vec![captured_shim(dir.path(), "gh", STAND_IN).to_string_lossy().into_owned()];
		let at = Arc::clone(&clock);
		let t = test_context(move |options| {
			options.gh = Some(gh);
			options.day = Some(DayOptions {
				pollers: Some(false),
				disk_free: Some(Arc::new(|| 0.5)),
				now: Some(Arc::new(move || at.load(Ordering::SeqCst))),
				..DayOptions::default()
			});
		});
		let project = demo_project(&dir.path().join("code"), "demo").await;
		let path = project.main_path.clone();
		let mut thread = Thread::new("t-1", "w-1", project, "Fix it", "feature/fix");
		thread.path.clone_from(&path);
		thread.state = AgentState::Idle;
		let thread = Shared::new(thread);
		t.ctx.threads.add(thread.clone());
		Self { t, dir, clock, thread }
	}

	fn control(&self, name: &str, text: &str) {
		std::fs::write(self.dir.path().join("ctl").join(name), text).unwrap();
	}

	/// The stand-in's `run list` answer: one run of `sha` with this status and conclusion.
	fn run(&self, sha: &str, status: &str, conclusion: &str) {
		self.control(
			"list.json",
			&format!(
				"[{{\"status\":\"{status}\",\"conclusion\":\"{conclusion}\",\"databaseId\":77,\"headSha\":\"{sha}\"}}]"
			),
		);
	}

	fn asked(&self) -> usize {
		std::fs::read_to_string(self.dir.path().join("ctl").join("list-calls")).map_or(0, |text| text.lines().count())
	}

	fn minutes(&self, n: i64) {
		self.clock.fetch_add(n * 60_000, Ordering::SeqCst);
	}

	fn watch(&self) {
		self.t.ctx.ci_watch.watch(&self.thread, "feature/fix", SHA, self.clock.load(Ordering::SeqCst));
	}

	async fn tick(&self) {
		self.t.ctx.ci_watch.tick(&self.t.ctx).await;
	}

	/// What the thread's pane was typed, in order.
	fn typed(&self) -> Vec<String> {
		let prompts = self.t.herdr.of("prompt");
		prompts.iter().filter(|args| args[0] == "t-1").map(|args| args[1].as_str().unwrap().to_owned()).collect()
	}

	fn journal(&self) -> Vec<Value> {
		std::fs::read_to_string(data_dir().join("journal.jsonl"))
			.unwrap_or_default()
			.lines()
			.filter_map(|line| serde_json::from_str::<Value>(line).ok())
			.filter(|line| line["kind"] == "ci")
			.collect()
	}
}

#[test]
fn a_concluded_run_is_read_only_when_it_is_the_pushed_commits() {
	let list = |sha: &str, status: &str, conclusion: &str| {
		format!("[{{\"status\":\"{status}\",\"conclusion\":\"{conclusion}\",\"databaseId\":9,\"headSha\":\"{sha}\"}}]")
	};
	assert_eq!(concluded(&list(SHA, "completed", "failure"), SHA), Some((9, "failure".to_owned())));
	assert_eq!(concluded(&list(SHA, "completed", "success"), &SHA[..7]), Some((9, "success".to_owned())));
	assert_eq!(concluded(&list(SHA, "in_progress", ""), SHA), None, "still running");
	assert_eq!(concluded(&list("ffffffffffffffffffffffffffffffffffffffff", "completed", "success"), SHA), None);
	assert_eq!(concluded(&list(SHA, "completed", ""), SHA), Some((9, "unknown".to_owned())));
	assert_eq!(concluded("[]", SHA), None);
	assert_eq!(concluded("not json", SHA), None);
}

#[test]
fn the_prompt_names_the_failing_jobs_and_fences_the_last_40_lines_of_the_log() {
	assert_eq!(prompt_text("feature/fix", "success", None), "CI for feature/fix: success.");
	let log: String =
		(1..=50).map(|n| format!("build\tstep\tline {n}\n")).chain(["lint\tstep\tbad\n".to_owned()]).collect();
	let text = prompt_text("feature/fix", "failure", Some(&log));
	assert!(text.starts_with("CI for feature/fix: failure.\nFailing jobs: build, lint\n"), "{text}");
	assert!(text.contains("<external source=\"ci-log\">") && text.ends_with("</external>"), "{text}");
	assert!(text.contains("lint\tstep\tbad") && text.contains("line 12") && !text.contains("line 11\n"), "{text}");
}

#[tokio::test]
async fn a_failed_run_is_told_to_the_thread_once_with_its_log_and_journaled() {
	let w = World::new().await;
	w.run(SHA, "completed", "failure");
	w.control("log.txt", "build\tTest\tassertion failed\n");
	w.watch();
	w.tick().await;
	assert_eq!(w.asked(), 0, "not before a minute has passed");
	w.minutes(1);
	w.tick().await;
	let typed = w.typed();
	assert_eq!(typed.len(), 1, "{typed:?}");
	assert!(typed[0].starts_with("CI for feature/fix: failure.\nFailing jobs: build\n"), "{}", typed[0]);
	assert!(typed[0].contains("assertion failed"), "{}", typed[0]);
	let journal = w.journal();
	assert_eq!(journal.len(), 1);
	assert_eq!(
		(journal[0]["branch"].as_str(), journal[0]["conclusion"].as_str()),
		(Some("feature/fix"), Some("failure"))
	);
	assert_eq!(journal[0]["thread"], Value::Null, "the thread has no task here, so the line names none");
	assert_eq!(w.t.ctx.ci_watch.open(), 0, "the watch ended");
	w.minutes(5);
	w.tick().await;
	assert_eq!((w.typed().len(), w.journal().len(), w.asked()), (1, 1, 1), "nothing twice, nothing asked again");
}

#[tokio::test]
async fn a_passing_run_is_one_short_line_and_a_run_still_going_is_asked_again_each_minute() {
	let w = World::new().await;
	w.run(SHA, "in_progress", "");
	w.watch();
	for _ in 0..3 {
		w.minutes(1);
		w.tick().await;
	}
	assert_eq!((w.asked(), w.typed().len(), w.t.ctx.ci_watch.open()), (3, 0, 1));
	w.run(SHA, "completed", "success");
	w.minutes(1);
	w.tick().await;
	assert_eq!(w.typed(), ["CI for feature/fix: success."]);
	assert_eq!(w.journal()[0]["conclusion"], "success");
}

#[tokio::test]
async fn a_run_of_another_commit_or_no_run_at_all_is_not_the_answer() {
	let w = World::new().await;
	w.run("ffffffffffffffffffffffffffffffffffffffff", "completed", "failure");
	w.watch();
	w.minutes(1);
	w.tick().await;
	assert!(w.typed().is_empty() && w.journal().is_empty(), "an older commit's run isn't this push's");
	std::fs::remove_file(w.dir.path().join("ctl").join("list.json")).unwrap();
	w.minutes(1);
	w.tick().await;
	assert!(w.typed().is_empty(), "gh failing is no answer");
	assert_eq!((w.asked(), w.t.ctx.ci_watch.open()), (2, 1), "and the watch goes on");
}

#[tokio::test]
async fn a_watch_ends_after_an_hour_and_when_its_thread_is_gone() {
	let w = World::new().await;
	w.run(SHA, "in_progress", "");
	w.watch();
	w.minutes(61);
	w.tick().await;
	assert_eq!((w.t.ctx.ci_watch.open(), w.asked()), (0, 0), "past its hour it is dropped unasked");
	w.watch();
	w.t.ctx.threads.drop_pane("t-1");
	w.minutes(1);
	w.tick().await;
	assert_eq!((w.t.ctx.ci_watch.open(), w.asked()), (0, 0), "a closed thread ends its watch");
}

#[tokio::test]
async fn a_push_of_the_same_branch_starts_its_watch_again() {
	let w = World::new().await;
	w.run(SHA, "completed", "success");
	w.watch();
	w.watch();
	assert_eq!(w.t.ctx.ci_watch.open(), 1);
}
