//! Mutants after a report (0753): once a thread's report passed its full checks, a project with a mise task `mutants`
//! has it run in the thread's worktree with `JOCASTA_DIFF` naming a file that holds `git diff <trunk>...HEAD`, for at
//! most 15 minutes, in a task of its own that nothing waits for. Its last line, `mutants: <killed> of <total> killed`,
//! becomes the Works row `Tests kill <killed> of <total> mutants on the changed lines` of the review of that head, and
//! the journal gets `mutants {killed, total, ms}`. A run that fails, says no such line or runs past its time is a
//! not-run row: it never blocks a review, a door or Finish.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use crate::frontier::brief::model::{WorksRow, WorksState};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::mise::{Env, MiseRunOptions, MiseTaskRun, mise_run_task};
use crate::frontier::server::review_flow::mise_of;
use crate::frontier::server::review_notes::{ReviewNotes, head_of, review_file};
use crate::frontier::server::thread::ThreadRef;
use crate::frontier::server::thread_brief::{self, BriefExtras};
use crate::frontier::server::worktrees::git_out;
use crate::shared::env;
use crate::shared::errors::Result;

#[cfg(test)]
#[path = "mutants_tests.rs"]
mod tests;

/// The project's mise task Jocasta looks for.
pub const MUTANTS_TASK: &str = "mutants";

/// The variable naming the diff file the task gets.
pub const DIFF_VAR: &str = "JOCASTA_DIFF";

/// How long the task may run (0753).
pub const MUTANTS_MS: i64 = 15 * 60_000;

/// The row's label after a run that said its line.
const KILLED_ROW: (&str, &str) = ("Tests kill ", " mutants on the changed lines");

/// The row's label before why it has no count.
const NOT_RUN_ROW: &str = "mutants not run: ";

/// What a mutants run came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mutants {
	Killed { killed: u64, total: u64, ms: i64 },
	NotRun(String),
}

/// The counts in the output's last non-empty line, `mutants: <killed> of <total> killed`; `None` when that line is
/// something else or says more killed than there are.
pub fn parse_line(output: &str) -> Option<(u64, u64)> {
	let last = output.lines().map(str::trim).rfind(|line| !line.is_empty())?;
	let (killed, total) = last.strip_prefix("mutants: ")?.strip_suffix(" killed")?.split_once(" of ")?;
	let (killed, total) = (killed.parse().ok()?, total.parse().ok()?);
	(killed <= total).then_some((killed, total))
}

/// The Works row of a run: the count as passed (it never fails a review), or why there is none as not run.
pub fn row(outcome: &Mutants) -> WorksRow {
	let (label, state, ms) = match outcome {
		Mutants::Killed { killed, total, ms } => {
			(format!("{}{killed} of {total}{}", KILLED_ROW.0, KILLED_ROW.1), WorksState::Passed, Some(*ms))
		}
		Mutants::NotRun(why) => (format!("{NOT_RUN_ROW}{why}"), WorksState::NotRun, None),
	};
	WorksRow { label, state, ms, tail: String::new(), screenshots: Vec::new() }
}

/// Whether `row` is a mutants row.
pub fn is_row(row: &WorksRow) -> bool {
	(row.label.starts_with(KILLED_ROW.0) && row.label.ends_with(KILLED_ROW.1)) || row.label.starts_with(NOT_RUN_ROW)
}

/// A diff file of its own in the temporary folder.
fn diff_file() -> PathBuf {
	std::env::temp_dir().join(format!("jocasta-mutants-{}.diff", uuid::Uuid::new_v4().simple()))
}

/// Runs the folder's `mutants` task with `diff` in the file `JOCASTA_DIFF` names, under `options` (the checks' env, the
/// process's when none, its time limit and the signal that ends it); the file is removed after. `None` when mise is
/// absent or the folder has no such task.
pub async fn run(project_id: &str, cwd: &Path, diff: &str, options: MiseRunOptions<'_>) -> Option<Mutants> {
	let file = diff_file();
	if let Err(error) = std::fs::write(&file, diff) {
		return Some(Mutants::NotRun(format!("the diff wasn't written to {}: {error}", file.display())));
	}
	let mut env: Env = options.env.cloned().unwrap_or_else(|| {
		env::vars()
			.into_iter()
			.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
			.collect()
	});
	env.insert(DIFF_VAR.to_owned(), file.to_string_lossy().into_owned());
	let started = Instant::now();
	let options = MiseRunOptions { env: Some(&env), ..options };
	let ran = mise_run_task(project_id, cwd, MUTANTS_TASK, options).await;
	let ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
	let _ = std::fs::remove_file(&file);
	Some(match ran? {
		MiseTaskRun::Output(output) => match parse_line(&output) {
			Some((killed, total)) => Mutants::Killed { killed, total, ms },
			None => Mutants::NotRun("the task's last line isn't `mutants: <killed> of <total> killed`".to_owned()),
		},
		MiseTaskRun::Failed(why) => Mutants::NotRun(format!("the task {why}")),
		MiseTaskRun::Skipped(why) => Mutants::NotRun(why),
	})
}

/// After a report's full checks passed (0753): the project's `mutants` task on the thread's head, in a task of its own
/// that nothing awaits, so the report, the review and the stop never wait for it; it ends with the service.
pub fn after_report(c: &Arc<ServiceContext>, thread: &ThreadRef) {
	if c.stopping() {
		return;
	}
	let (c, thread) = (c.clone(), thread.clone());
	tokio::spawn(async move {
		if let Err(error) = for_thread(&c, &thread).await {
			c.warn(error);
		}
	});
}

/// The run of [`after_report`]: its row goes to the review of the head it ran on, unless the thread moved on meanwhile.
async fn for_thread(c: &Arc<ServiceContext>, thread: &ThreadRef) -> Result<()> {
	let t = thread.get();
	let Some(task_id) = t.task.as_ref().map(|task| task.id.clone()) else { return Ok(()) };
	let trunk = c.places.trunk(&t.project).await?.filter(|trunk| !trunk.is_empty());
	let Some(trunk) = trunk else { return Ok(()) };
	let head = head_of(&t.path).await?;
	let range = format!("{trunk}...HEAD");
	let diff = git_out(&t.path, &["diff", "--no-color", "--no-ext-diff", &range]).await?.unwrap_or_default();
	let env = c.panes.check_env();
	let options = MiseRunOptions {
		timeout_ms: MUTANTS_MS,
		env: Some(&env),
		mise: mise_of(c),
		signal: Some(c.stop_signal.subscribe()),
	};
	let Some(outcome) = run(&t.project.id, &t.path, &diff, options).await else {
		return Ok(());
	};
	if c.stopping() {
		return Ok(());
	}
	if let Mutants::Killed { killed, total, ms } = outcome {
		c.journal.thread("mutants", &t, json!({ "killed": killed, "total": total, "ms": ms }));
	}
	if head_of(&t.path).await.ok().as_deref() != Some(head.as_str()) {
		return Ok(());
	}
	let file = review_file(&t.project.id, &task_id);
	let mut notes = ReviewNotes::of_head(&file, &head);
	notes.works.retain(|old| !is_row(old));
	notes.works.push(row(&outcome));
	notes.write(&file)?;
	// A page already built shows the row now; a review still under way builds its page with it.
	if thread.with(|t| t.review.as_ref().is_some_and(|review| review.result.is_some())) {
		thread_brief::refresh(c, thread, &BriefExtras::default()).await;
	}
	Ok(())
}
