//! A thread starts ready (0734): before its first prompt the service sets the worktree up, `mise install` and the
//! project's `mise run setup` when it has that task, each under a check's time limit, and gives the thread the project
//! card with its facts (`project_card.rs`). A failing step is said in the facts and the thread starts anyway; each step
//! is one `setup` line of the journal (0688): `{step: install|setup, exit, ms}`. Before the steps the main checkout's
//! build folders are cloned in (`warm.rs`, 0747).

use std::collections::HashMap;

use serde_json::json;

use crate::frontier::server::checks::{CHECK_TIMEOUT_MS, checks_dir};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::decisions;
use crate::frontier::server::human_file;
use crate::frontier::server::mise::{
	Mise, MiseRunOptions, SetupStep, StepRun, mise_setup_step, mise_setup_steps, mise_tasks_among, mise_tools,
	trust_copies,
};
use crate::frontier::server::review_flow::mise_of;
use crate::frontier::server::task_file::task_dir;
use crate::frontier::server::thread::ThreadRef;
use crate::frontier::server::thread_facts::{StartCard, start_facts};
use crate::frontier::server::warm::{WARM, clone_dir};
use crate::shared::paths::data_dir;

/// The tasks the card's `Checks:` line looks for.
const CARD_TASKS: [&str; 4] = ["quick", "verify", "test", "prepush"];

/// The start facts' block for a failed step: `Setup: \`mise run setup\` failed (exit 1):` and the end of its output.
pub fn failure_block(step: SetupStep, run: &StepRun) -> String {
	let how = match run.exit {
		Some(code) => format!("exit {code}"),
		None => "it ran past its limit or did not start".to_owned(),
	};
	let mut block = format!("Setup: `{}` failed ({how}):", step.command());
	if !run.tail.is_empty() {
		block.push('\n');
		block.push_str(&run.tail);
	}
	block
}

/// Runs the worktree's setup steps in order and journals each; the first that fails ends the run and is the answer
/// (the thread starts anyway: the facts say it).
async fn set_up(
	c: &ServiceContext,
	thread: &ThreadRef,
	mise: Mise<'_>,
	env: &HashMap<String, String>,
) -> Option<String> {
	let (project, path) = thread.with(|t| (t.project.id.clone(), t.path.clone()));
	for step in mise_setup_steps(&project, &path, Some(env), mise).await {
		let options = MiseRunOptions { timeout_ms: CHECK_TIMEOUT_MS, env: Some(env), mise, signal: None };
		let run = mise_setup_step(&project, &path, step, options).await?;
		thread.with(|t| c.journal.thread("setup", t, json!({ "step": step.as_str(), "exit": run.exit, "ms": run.ms })));
		if run.exit != Some(0) {
			return Some(failure_block(step, &run));
		}
	}
	None
}

/// The decisions that are his for a new thread (0746): the classes of `Decisions that are mine` in the project's
/// `HUMAN.md` at `trunk` of the repository at `main`; none without the file or the section.
pub async fn decision_classes(main: &std::path::Path, trunk: &str) -> Vec<String> {
	human_file::project(main, Some(trunk)).await.map(|human| decisions::decision_classes(&human)).unwrap_or_default()
}

/// What a new thread's prompt carries after its brief (0685, 0734): the worktree is set up first, then git and the file
/// system say what the thread would otherwise look up. The brief's named paths get their co-change line. After the
/// facts, what his `HUMAN.md` and the project's on trunk say to follow (0745).
pub async fn ready_facts(c: &ServiceContext, thread: &ThreadRef, brief: &str) -> String {
	let t = thread.get();
	let mise = mise_of(c);
	let env = c.panes.check_env();
	// Warm worktrees (0747): the main checkout's build folders cloned in before setup, so setup finds them.
	if cfg!(not(windows))
		&& let Some(warmed) = WARM.warm(&t.project.main_path, &t.path, clone_dir).await
	{
		thread.with(|t| c.journal.thread("warm", t, json!({ "dirs": warmed.dirs, "ms": warmed.ms })));
	}
	let mut setup = None;
	let mut tools = String::new();
	if !matches!(mise, Mise::Absent) {
		trust_copies(&t.project.id, &t.project.main_path, &t.path, Some(&env), mise).await;
		setup = set_up(c, thread, mise, &env).await;
		tools = mise_tools(&t.project.id, &t.path, Some(&env), mise).await;
	}
	let tasks = mise_tasks_among(&t.project.id, &t.path, &CARD_TASKS, Some(&env), mise).await;
	let trunk = c.places.trunk(&t.project).await.ok().flatten();
	let file = t.task.as_ref().map(|task| task_dir(&t.project.id, &task.id).join("facts.md"));
	let checks = checks_dir(&data_dir());
	let card = StartCard {
		trunk: trunk.as_deref(),
		branch: &t.branch,
		tasks: &tasks,
		tools: &tools,
		setup: setup.as_deref(),
		brief,
		checks_dir: &checks,
		file: file.as_deref(),
	};
	let facts = start_facts(&t.path, &card).await;
	match human_file::thread_section(&t.path, trunk.as_deref()).await {
		Some(human) => format!("{facts}\n\n{human}"),
		None => facts,
	}
}

#[cfg(test)]
#[path = "thread_setup_tests.rs"]
mod tests;
