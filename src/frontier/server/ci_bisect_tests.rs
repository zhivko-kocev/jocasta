//! Tests of `ci_bisect.rs` (0722): the search, the trailer, the lines, and a bisect of a real repository whose check
//! fails from one commit on, answered from the check store when it can.

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;

use futures_util::FutureExt;
use serde_json::json;

use super::*;
use crate::frontier::server::checks::CheckRunnerOptions;
use crate::shared::env;
use crate::shared::testing::temp_dir;

fn shas(count: usize) -> Vec<String> {
	(0..count).map(|n| format!("c{n:04}")).collect()
}

/// The search over `count` commits whose check fails from index `from` on; what it found and how often it was asked.
async fn find(count: usize, from: usize) -> (Search, usize) {
	let asked = Cell::new(0);
	let commits = shas(count);
	let found = search(&commits, |sha| {
		asked.set(asked.get() + 1);
		let at: usize = sha[1..].parse().unwrap();
		async move { Ok(at >= from) }
	})
	.await
	.unwrap();
	(found, asked.get())
}

#[tokio::test]
async fn the_search_finds_the_first_bad_commit_wherever_it_is() {
	for from in [0, 1, 5, 8, 9] {
		let (found, _) = find(10, from).await;
		assert_eq!(found, Search::First { sha: format!("c{from:04}"), steps: found_steps(&found) }, "from {from}");
	}
	let (one, asked) = find(1, 0).await;
	assert_eq!(one, Search::First { sha: "c0000".to_owned(), steps: 1 });
	assert_eq!(asked, 1);
}

fn found_steps(found: &Search) -> usize {
	match found {
		Search::First { steps, .. } => *steps,
		Search::Undecided(why) => panic!("undecided: {why}"),
	}
}

#[tokio::test]
async fn the_search_stops_after_twelve_checks_and_says_so() {
	// The head and eleven halvings: 2048 commits are the most that fit.
	let (fits, asked) = find(2048, 1234).await;
	assert_eq!(fits, Search::First { sha: "c1234".to_owned(), steps: 12 });
	assert_eq!(asked, 12);
	let (over, asked) = find(5000, 1234).await;
	assert_eq!(over, Search::Undecided("it needs more than 12 steps (5000 commits)".to_owned()));
	assert_eq!(asked, 12);
}

#[tokio::test]
async fn a_check_that_passes_at_the_head_or_no_commits_are_undecided_with_a_reason() {
	let (passes, asked) = find(6, 99).await;
	assert_eq!(passes, Search::Undecided("the task passes at the head here, so there is nothing to bisect".to_owned()));
	assert_eq!(asked, 1);
	let none = search(&[], |_| async { Ok(true) }).await.unwrap();
	assert!(matches!(none, Search::Undecided(why) if why.contains("no commit lies between")));
}

#[test]
fn the_thread_is_read_from_the_last_trailer_and_unknown_without_one() {
	let message = "Add a thing\n\nBody.\n\nJocasta-Thread: t-1a2b\nJocasta-Checks: verify passed (tree 0123456789ab)\nJocasta-Review: 2 rounds, pass\n";
	assert_eq!(thread_of(message).as_deref(), Some("t-1a2b"));
	assert_eq!(thread_of("Fix\n\nJocasta-Thread: old\nJocasta-Thread:  t-9f9f \n").as_deref(), Some("t-9f9f"));
	assert_eq!(thread_of("Add a thing\n\nMentions Jocasta-Thread in prose.\n"), None);
	assert_eq!(thread_of("Jocasta-Thread:   \n"), None);
	assert_eq!(
		first_bad_line("0123456789abcdef", "Add a thing", Some("t-1a2b")),
		"First bad commit: 0123456 Add a thing (thread t-1a2b)"
	);
	assert_eq!(
		first_bad_line("0123456", "Add\na\tthing", None),
		"First bad commit: 0123456 Add a thing (thread unknown)"
	);
}

#[test]
fn failing_jobs_and_steps_name_the_tasks_to_try_canonical_ones_first() {
	let view = json!({"jobs": [
		{"name": "lint", "conclusion": "success", "steps": [{"name": "fmt", "conclusion": "success"}]},
		{"name": "Build (ubuntu)", "conclusion": "failure", "steps": [
			{"name": "Set up", "conclusion": "success"},
			{"name": "mise run test", "conclusion": "failure"}
		]}
	]});
	let failing = failing_names(&view);
	assert_eq!(failing, ["mise run test", "Build (ubuntu)"]);
	assert_eq!(task_names(&failing), ["test", "mise", "run", "build", "ubuntu"]);
	assert_eq!(task_names(&["Verify".to_owned(), "quick: lint; rm -rf".to_owned()])[..2], ["verify", "quick"]);
	assert!(!task_names(&["a;b $(x)".to_owned()]).iter().any(|word| word.contains([';', '$', '('])));
}

fn git(dir: &Path, args: &[&str]) -> String {
	let mut command = std::process::Command::new("git");
	command.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(dir);
	env::apply_to(&mut command);
	let output = command.output().expect("running git");
	assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
	String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A repository of `count` commits on top of the first, a green one: its `state` file says `ok` until commit `from`
/// and `bad` after; each commit also writes its number, so every tree is its own.
fn history(dir: &Path, count: usize, from: usize) -> Vec<String> {
	git(dir, &["init", "-q", "-b", "main"]);
	let mut shas = Vec::new();
	for n in 0..=count {
		std::fs::write(dir.join("state"), if n >= from { "bad\n" } else { "ok\n" }).unwrap();
		std::fs::write(dir.join("n"), format!("{n}\n")).unwrap();
		git(dir, &["add", "."]);
		git(dir, &["commit", "-q", "-m", &format!("commit {n}\n\nJocasta-Thread: t-{n:04}")]);
		shas.push(git(dir, &["rev-parse", "HEAD"]));
	}
	shas
}

fn runner(dir: &Path) -> CheckRunner {
	CheckRunner::new(CheckRunnerOptions {
		dir: dir.to_path_buf(),
		versions: Some(Arc::new(|_, _| async { String::new() }.boxed())),
		poll_ms: Some(20),
		..CheckRunnerOptions::default()
	})
}

fn process_env() -> HashMap<String, String> {
	env::vars()
		.into_iter()
		.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
		.collect()
}

#[tokio::test]
async fn a_real_history_is_bisected_to_the_commit_that_broke_the_check_and_stored_results_answer_a_second_time() {
	let temp = temp_dir("ci-bisect");
	let main = temp.path().join("main");
	std::fs::create_dir_all(&main).unwrap();
	// Commit 0 is the green one; the check fails from commit 7 of 10.
	let all = history(&main, 10, 7);
	let commits: Vec<String> = all[1..].to_vec();
	let scratch = temp.path().join("scratch");
	add_scratch(&main, &scratch, all.last().unwrap()).await.unwrap();
	let checks = runner(&temp.path().join("checks"));
	let spec = CheckSpec { name: "verify".to_owned(), command: "git grep -q ok -- state".to_owned(), mise: false };
	let env = process_env();

	let found = search(&commits, |sha| {
		let (checks, spec, env, scratch) = (&checks, &spec, &env, &scratch);
		async move { bad_at(checks, scratch, spec, env, &sha).await }
	})
	.await
	.unwrap();
	let Search::First { sha, steps } = &found else { panic!("{found:?}") };
	assert_eq!(sha, &all[7]);
	assert!(*steps <= 5, "{steps}");
	assert_eq!(checks.runs(), *steps, "each step ran the check once");

	// The same bisect again asks the store only.
	let again = search(&commits, |sha| {
		let (checks, spec, env, scratch) = (&checks, &spec, &env, &scratch);
		async move { bad_at(checks, scratch, spec, env, &sha).await }
	})
	.await
	.unwrap();
	assert_eq!(again, found);
	assert_eq!(checks.runs(), *steps, "no check ran again");

	let message = git(&main, &["log", "-1", "--format=%B", sha]);
	assert_eq!(
		first_bad_line(sha, message.lines().next().unwrap(), thread_of(&message).as_deref()),
		format!("First bad commit: {} commit 7 (thread t-0007)", &sha[..7])
	);

	remove_scratch(&main, &scratch).await;
	assert!(!scratch.exists());
	assert!(!git(&main, &["worktree", "list"]).contains("scratch"));
}

#[tokio::test]
async fn a_scratch_worktree_a_crash_left_is_replaced() {
	let temp = temp_dir("ci-bisect-crash");
	let main = temp.path().join("main");
	std::fs::create_dir_all(&main).unwrap();
	let all = history(&main, 2, 1);
	let scratch = temp.path().join("bisect").join("p-acme");
	add_scratch(&main, &scratch, &all[0]).await.unwrap();
	std::fs::write(scratch.join("left-over"), "x").unwrap();
	add_scratch(&main, &scratch, &all[2]).await.unwrap();
	assert!(!scratch.join("left-over").exists());
	assert_eq!(git(&scratch, &["rev-parse", "HEAD"]), all[2]);
	remove_scratch(&main, &scratch).await;
}
