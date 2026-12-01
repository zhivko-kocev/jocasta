use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::frontier::server::mise::Mise;
use crate::frontier::server::mise::tests::{captured_shim, stand_in};
use crate::shared::env;
use crate::shared::testing::{TempJocasta, temp_jocasta};

/// A stand-in for mise holding a trusted folder whose tasks are `FAKE_MUTANTS_TASKS` (JSON; `mutants` by default):
/// `run mutants` logs the `JOCASTA_DIFF` path and the file's text to `FAKE_MUTANTS_LOG`, sleeps
/// `FAKE_MUTANTS_SLEEP_MS`, then prints `FAKE_MUTANTS_OUT` and exits `FAKE_MUTANTS_EXIT` (0).
#[test]
fn fake_mise_mutants() {
	stand_in(|args| {
		let ok = |out: &str| (out.to_owned(), String::new(), 0);
		match args.as_str() {
			"settings get paranoid" => ok("[\"config\"]\n"),
			"trust --show" => ok(""),
			"env --json" => ok("{}"),
			"tasks ls --json" => {
				ok(&env::var("FAKE_MUTANTS_TASKS").unwrap_or_else(|| "[{\"name\": \"mutants\"}]".into()))
			}
			"run mutants" => {
				let file = env::var(DIFF_VAR).unwrap_or_default();
				if let Some(log) = env::var("FAKE_MUTANTS_LOG") {
					let text = std::fs::read_to_string(&file).unwrap_or_default();
					std::fs::write(log, format!("{file}\n{text}")).expect("the fake's log");
				}
				let sleep: u64 = env::var("FAKE_MUTANTS_SLEEP_MS").and_then(|ms| ms.parse().ok()).unwrap_or(0);
				std::thread::sleep(Duration::from_millis(sleep));
				let code = env::var("FAKE_MUTANTS_EXIT").and_then(|code| code.parse().ok()).unwrap_or(0);
				(env::var("FAKE_MUTANTS_OUT").unwrap_or_default(), "cargo mutants: boom\n".to_owned(), code)
			}
			_ => (String::new(), format!("fake mise: no answer for {args}\n"), 1),
		}
	});
}

/// The test's folder (the worktree the task runs in) and the shim standing for mise.
struct Fixture {
	temp: TempJocasta,
	mise: Vec<String>,
}

impl Fixture {
	fn new() -> Self {
		let temp = temp_jocasta();
		let shim = captured_shim(temp.root(), "mise", "frontier::server::mutants::tests::fake_mise_mutants");
		Self { temp, mise: vec![shim.to_string_lossy().into_owned()] }
	}

	fn log(&self) -> PathBuf {
		self.temp.root().join("mutants.log")
	}

	async fn run(&self, answers: &[(&str, &str)], timeout_ms: i64) -> Option<Mutants> {
		let mut base: Env = env::vars()
			.into_iter()
			.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
			.collect();
		base.remove("MISE_ENV");
		base.insert("FAKE_MUTANTS_LOG".to_owned(), self.log().display().to_string());
		base.extend(answers.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
		let diff = "diff --git a/src/a.rs b/src/a.rs\n+fn a() {}\n";
		let options = MiseRunOptions { timeout_ms, env: Some(&base), mise: Mise::Argv(&self.mise), signal: None };
		run("demo-1", self.temp.root(), diff, options).await
	}
}

#[test]
fn the_last_line_gives_the_counts() {
	assert_eq!(parse_line("Found 12 mutants\nmutants: 9 of 12 killed\n"), Some((9, 12)));
	assert_eq!(parse_line("mutants: 0 of 0 killed\n\n  \n"), Some((0, 0)));
	assert_eq!(parse_line("mutants: 9 of 12 killed\nsomething after\n"), None);
	assert_eq!(parse_line("mutants: 13 of 12 killed"), None);
	assert_eq!(parse_line("mutants: nine of 12 killed"), None);
	assert_eq!(parse_line(""), None);
}

#[test]
fn the_works_row_says_the_count_and_never_fails() {
	let killed = row(&Mutants::Killed { killed: 9, total: 12, ms: 4_000 });
	assert_eq!(killed.label, "Tests kill 9 of 12 mutants on the changed lines");
	assert_eq!((killed.state, killed.ms), (WorksState::Passed, Some(4_000)));
	let not_run = row(&Mutants::NotRun("the task ran past its 900 s limit".to_owned()));
	assert_eq!(not_run.label, "mutants not run: the task ran past its 900 s limit");
	assert_eq!(not_run.state, WorksState::NotRun);
	assert!(is_row(&killed) && is_row(&not_run));
	let clean_room = WorksRow { label: "`mise run verify` in the clean room".to_owned(), ..killed };
	assert!(!is_row(&clean_room));
	// A not-run or passed row never ends a review (0706's `ended` reads failed rows only).
	let notes = ReviewNotes { works: vec![not_run], ..ReviewNotes::default() };
	assert_eq!(notes.ended(), None);
}

#[tokio::test]
async fn the_task_gets_the_diff_and_its_line_is_the_count() {
	let f = Fixture::new();
	let outcome = f.run(&[("FAKE_MUTANTS_OUT", "Found 3 mutants\nmutants: 2 of 3 killed\n")], 60_000).await;
	assert!(matches!(outcome, Some(Mutants::Killed { killed: 2, total: 3, .. })), "{outcome:?}");
	let log = std::fs::read_to_string(f.log()).expect("the task ran");
	let (file, text) = log.split_once('\n').expect("the path, then the diff");
	assert_eq!(text, "diff --git a/src/a.rs b/src/a.rs\n+fn a() {}\n");
	assert!(!std::path::Path::new(file).exists(), "the diff file is removed after the run");
}

#[tokio::test]
async fn no_task_is_no_run_and_a_bad_end_is_a_not_run_row() {
	let f = Fixture::new();
	assert_eq!(f.run(&[("FAKE_MUTANTS_TASKS", "[{\"name\": \"verify\"}]")], 60_000).await, None);
	let failed = f.run(&[("FAKE_MUTANTS_OUT", "mutants: 1 of 2 killed\n"), ("FAKE_MUTANTS_EXIT", "4")], 60_000).await;
	assert_eq!(failed, Some(Mutants::NotRun("the task exited 4: cargo mutants: boom".to_owned())));
	let no_line = f.run(&[("FAKE_MUTANTS_OUT", "all done\n")], 60_000).await;
	assert!(matches!(no_line, Some(Mutants::NotRun(why)) if why.contains("last line")));
}

#[tokio::test]
async fn a_task_past_its_limit_is_ended_and_never_blocks() {
	let f = Fixture::new();
	let started = Instant::now();
	let outcome =
		f.run(&[("FAKE_MUTANTS_OUT", "mutants: 1 of 1 killed\n"), ("FAKE_MUTANTS_SLEEP_MS", "60000")], 1_500).await;
	assert_eq!(outcome, Some(Mutants::NotRun("the task ran past its 1.5 s limit".to_owned())));
	assert!(started.elapsed() < Duration::from_secs(40), "ended at its limit, not at the task's end");
}
