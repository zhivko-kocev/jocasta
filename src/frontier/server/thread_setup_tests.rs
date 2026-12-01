//! Tests of `thread_setup.rs` (0734), over a stand-in mise (`stand_in_mise`) whose `install` and `run setup` exits and
//! output are set from the control folder `ctl` beside its shim.

use std::path::Path;

use serde_json::Value;

use super::*;
use crate::frontier::server::context::{Shared, TestContext, test_context};
use crate::frontier::server::helpers::demo_project;
use crate::frontier::server::mise::tests::{captured_shim, stand_in};
use crate::frontier::server::surface::AgentState;
use crate::frontier::server::thread::Thread;
use crate::shared::paths::data_dir;
use crate::shared::testing::{TempDir, temp_dir};

const STAND_IN: &str = "frontier::server::thread_setup::tests::stand_in_mise";

/// A stand-in mise: `install` and `run setup` count themselves in `ctl/install-calls` and `ctl/setup-calls` and exit with
/// `ctl/install-exit` and `ctl/setup-exit` (0 when absent), printing `ctl/setup-lines` lines on stderr; `tasks ls --json`
/// answers `ctl/tasks` (a `setup` and a `verify` task by default), `current` two tools. Does nothing in a normal run.
#[test]
fn stand_in_mise() {
	stand_in(|args| {
		let ctl = crate::shared::env::var("FAKE_OUT")
			.and_then(|prefix| Path::new(&prefix).parent().map(|dir| dir.join("ctl")))
			.unwrap_or_default();
		let read = |name: &str| std::fs::read_to_string(ctl.join(name)).ok();
		let number = |name: &str| read(name).and_then(|text| text.trim().parse::<i32>().ok()).unwrap_or(0);
		let count = |name: &str| {
			use std::io::Write;
			let mut file = std::fs::OpenOptions::new().create(true).append(true).open(ctl.join(name)).unwrap();
			file.write_all(b"run\n").unwrap();
		};
		match args.as_str() {
			"install" => {
				count("install-calls");
				(String::new(), "install: boom\n".to_owned(), number("install-exit"))
			}
			"run setup" => {
				count("setup-calls");
				let lines: String = (1..=number("setup-lines")).map(|n| format!("setup line {n}\n")).collect();
				(String::new(), lines, number("setup-exit"))
			}
			"settings get paranoid" => ("true\n".to_owned(), String::new(), 0),
			"tasks ls --json" => (
				read("tasks").unwrap_or_else(|| r#"[{"name":"setup"},{"name":"verify"}]"#.to_owned()),
				String::new(),
				0,
			),
			"current" => ("bun 1.4.3\nrust 1.100.0\n".to_owned(), String::new(), 0),
			"trust --show" | "env --json" => (String::new(), String::new(), 0),
			other if other.starts_with("trust ") => (String::new(), String::new(), 0),
			other => (String::new(), format!("stand-in mise: no answer for {other}\n"), 1),
		}
	});
}

struct World {
	t: TestContext,
	dir: TempDir,
	thread: ThreadRef,
}

impl World {
	/// A thread in the demo project; `mise` false has the service run no mise at all.
	async fn new(mise: bool) -> Self {
		let dir = temp_dir("thread-setup");
		std::fs::create_dir_all(dir.path().join("ctl")).unwrap();
		let shim = vec![captured_shim(dir.path(), "mise", STAND_IN).to_string_lossy().into_owned()];
		let t = test_context(move |options| options.mise = Some(mise.then_some(shim)));
		let project = demo_project(&dir.path().join("code"), "demo").await;
		let path = project.main_path.clone();
		let mut thread = Thread::new("t-1", "w-1", project, "Fix it", "feature/fix");
		thread.path = path;
		thread.state = AgentState::Idle;
		let thread = Shared::new(thread);
		t.ctx.threads.add(thread.clone());
		Self { t, dir, thread }
	}

	fn control(&self, name: &str, text: &str) {
		std::fs::write(self.dir.path().join("ctl").join(name), text).unwrap();
	}

	fn calls(&self, name: &str) -> usize {
		std::fs::read_to_string(self.dir.path().join("ctl").join(name)).map_or(0, |text| text.lines().count())
	}

	async fn facts(&self) -> String {
		ready_facts(&self.t.ctx, &self.thread, "Fix the thing.").await
	}

	/// The `setup` lines of the journal as `(step, exit)`.
	fn journal(&self) -> Vec<(String, Value)> {
		std::fs::read_to_string(data_dir().join("journal.jsonl"))
			.unwrap_or_default()
			.lines()
			.filter_map(|line| serde_json::from_str::<Value>(line).ok())
			.filter(|line| line["kind"] == "setup")
			.map(|line| (line["step"].as_str().unwrap_or_default().to_owned(), line["exit"].clone()))
			.collect()
	}
}

#[test]
fn a_failed_step_is_one_heading_line_and_the_end_of_its_output() {
	let run = StepRun { exit: Some(3), ms: 10, tail: "a\nb".to_owned() };
	assert_eq!(failure_block(SetupStep::Setup, &run), "Setup: `mise run setup` failed (exit 3):\na\nb");
	let none = StepRun { exit: None, ms: 10, tail: String::new() };
	assert_eq!(
		failure_block(SetupStep::Install, &none),
		"Setup: `mise install` failed (it ran past its limit or did not start):"
	);
}

#[tokio::test]
async fn install_then_the_setup_task_run_before_the_facts_and_both_are_journaled() {
	let w = World::new(true).await;
	let facts = w.facts().await;
	assert_eq!((w.calls("install-calls"), w.calls("setup-calls")), (1, 1));
	assert_eq!(w.journal(), [("install".to_owned(), 0.into()), ("setup".to_owned(), 0.into())]);
	assert!(!facts.contains("Setup:"), "a pass says nothing: {facts}");
	assert!(facts.contains("Tools: bun 1.4.3, rust 1.100.0"), "{facts}");
	assert!(facts.contains("- mise tasks: verify"), "{facts}");
}

#[tokio::test]
async fn a_failing_setup_adds_its_last_20_lines_to_the_facts_and_the_thread_starts_anyway() {
	let w = World::new(true).await;
	w.control("setup-exit", "3");
	w.control("setup-lines", "30");
	let facts = w.facts().await;
	let lines: Vec<&str> = facts.lines().collect();
	let at = lines.iter().position(|line| *line == "Setup: `mise run setup` failed (exit 3):").expect(&facts);
	assert_eq!(lines[at + 1], "setup line 11", "the last 20 of 30: {facts}");
	assert_eq!(lines[at + 20], "setup line 30", "{facts}");
	assert!(facts.contains("Tools:"), "the rest of the card follows: {facts}");
	assert_eq!(w.journal().last(), Some(&("setup".to_owned(), 3.into())));
}

#[tokio::test]
async fn a_failing_install_ends_the_setup_before_the_task_runs() {
	let w = World::new(true).await;
	w.control("install-exit", "1");
	let facts = w.facts().await;
	assert!(facts.contains("Setup: `mise install` failed (exit 1):\ninstall: boom"), "{facts}");
	assert_eq!((w.calls("install-calls"), w.calls("setup-calls")), (1, 0));
	assert_eq!(w.journal(), [("install".to_owned(), 1.into())]);
}

#[tokio::test]
async fn a_project_without_a_setup_task_gets_only_the_install() {
	let w = World::new(true).await;
	w.control("tasks", r#"[{"name":"verify"}]"#);
	let facts = w.facts().await;
	assert_eq!((w.calls("install-calls"), w.calls("setup-calls")), (1, 0));
	assert!(!facts.contains("Setup:"), "{facts}");
}

#[tokio::test]
async fn without_mise_nothing_runs_and_the_card_has_no_tools() {
	let w = World::new(false).await;
	let facts = w.facts().await;
	assert_eq!((w.calls("install-calls"), w.calls("setup-calls")), (0, 0));
	assert!(!facts.contains("Setup:") && !facts.contains("Tools:") && w.journal().is_empty(), "{facts}");
	assert!(facts.contains("- mise tasks: none of quick, verify, test"), "{facts}");
}
