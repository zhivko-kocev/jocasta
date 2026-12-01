//! The first bad commit of a red CI run (0722, 0726's trailers): when the failing job or step names one of the
//! project's mise tasks, the service bisects `<last green>..<head>` in a detached scratch worktree under
//! `<data>/bisect/<project id>`, at most [`STEPS`] checks, each answered from the check store when that tree is known
//! and run there otherwise. The answer is one line added to the fix thread's brief, `First bad commit: <sha7> <subject>
//! (thread <id>)`, the thread read from the commit's `Jocasta-Thread` trailer (the squash of a finish writes it); a
//! bisect that can't decide says why in one line instead. It runs in the background and never holds the thread's start.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::frontier::server::bridge::Deliver;
use crate::frontier::server::checks::{CheckRunner, CheckSpec};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::journal::About;
use crate::frontier::server::pr_review::{json_of, one_line, refs};
use crate::frontier::server::wording::cut;
use crate::frontier::server::worktrees::git_out;
use crate::shared::errors::{Error, Result};
use crate::shared::git::{GitOptions, git_async};
use crate::shared::paths::data_dir;
use crate::shared::projects::Project;

#[cfg(test)]
#[path = "ci_bisect_tests.rs"]
mod tests;

/// The checks a bisect runs at most (the head's included).
pub const STEPS: usize = 12;

/// The mise tasks a job or step name is matched against first, in this order.
const CANONICAL: [&str; 3] = ["verify", "test", "quick"];

/// One git call of the bisect: five minutes at most (a checkout of a large tree).
const GIT_MS: i64 = 300_000;

/// What a search answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Search {
	/// The first bad commit and how many checks it took.
	First { sha: String, steps: usize },
	/// Why the search could not decide.
	Undecided(String),
}

/// The first bad commit among `commits`, oldest first and the last one the head, whose parent is known good. `bad`
/// says whether the check fails at a commit. The head is checked first: a check that passes there is not this run's
/// failure. Then a binary search; more than [`STEPS`] checks in all is undecided.
pub async fn search<F, Fut>(commits: &[String], mut bad: F) -> Result<Search>
where
	F: FnMut(String) -> Fut,
	Fut: Future<Output = Result<bool>>,
{
	let Some(head) = commits.last() else {
		return Ok(Search::Undecided("no commit lies between the last green run and the head".to_owned()));
	};
	let mut steps = 1;
	if !bad(head.clone()).await? {
		return Ok(Search::Undecided("the task passes at the head here, so there is nothing to bisect".to_owned()));
	}
	let (mut low, mut high) = (0, commits.len() - 1);
	while low < high {
		if steps == STEPS {
			return Ok(Search::Undecided(format!("it needs more than {STEPS} steps ({} commits)", commits.len())));
		}
		let middle = low + (high - low) / 2;
		steps += 1;
		if bad(commits[middle].clone()).await? {
			high = middle;
		} else {
			low = middle + 1;
		}
	}
	Ok(Search::First { sha: commits[low].clone(), steps })
}

/// The thread a commit's message names in its last `Jocasta-Thread:` trailer.
pub fn thread_of(message: &str) -> Option<String> {
	message
		.lines()
		.rev()
		.filter_map(|line| line.trim().strip_prefix("Jocasta-Thread:"))
		.map(str::trim)
		.find(|id| !id.is_empty())
		.map(str::to_owned)
}

/// The brief's line for the first bad commit.
pub fn first_bad_line(sha: &str, subject: &str, thread: Option<&str>) -> String {
	let who = thread.map_or_else(|| "thread unknown".to_owned(), |id| format!("thread {id}"));
	format!("First bad commit: {} {} ({who})", &sha[..sha.len().min(7)], cut(&one_line(subject), 80))
}

/// The mise task names a failing job's or step's names point at, in the order they are tried: `verify`, `test`,
/// `quick` when a name holds them as a word, then every other word that could be a task name.
pub fn task_names(failing: &[String]) -> Vec<String> {
	let mut words: Vec<String> = Vec::new();
	for name in failing {
		for word in name.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':'))) {
			let word = word.trim_matches(|c| matches!(c, ':' | '-')).to_lowercase();
			if !word.is_empty() && !word.starts_with('-') && !words.contains(&word) {
				words.push(word);
			}
		}
	}
	let mut ordered: Vec<String> =
		CANONICAL.iter().filter(|name| words.iter().any(|w| w == *name)).map(|n| (*n).to_owned()).collect();
	let rest: Vec<String> = words.into_iter().filter(|word| !ordered.contains(word)).collect();
	ordered.extend(rest);
	ordered
}

/// Whether the check of `spec` fails at `sha` in the scratch worktree: answered from the store when the commit's tree
/// has a result for it, otherwise the commit is checked out there and the check runs.
pub async fn bad_at(
	checks: &CheckRunner,
	scratch: &Path,
	spec: &CheckSpec,
	env: &HashMap<String, String>,
	sha: &str,
) -> Result<bool> {
	let tree = git_out(scratch, &["rev-parse", &format!("{sha}^{{tree}}")])
		.await?
		.filter(|tree| !tree.is_empty())
		.ok_or_else(|| Error::other(format!("{sha} has no tree")))?;
	if let Some(run) = checks.recorded(scratch, std::slice::from_ref(spec), env, &tree).await {
		return Ok(!run.passed);
	}
	let out = git_async(scratch, &["checkout", "-q", "--detach", sha], GIT_MS, GitOptions::default()).await?;
	if out.code != Some(0) {
		return Err(Error::other(format!("git checkout {sha} failed: {}", out.stderr.trim())));
	}
	match checks.run(scratch, std::slice::from_ref(spec), env, Some(&tree)).await? {
		Some(run) => Ok(!run.passed),
		None => Err(Error::other("the check didn't run")),
	}
}

/// A detached worktree of `head` at `scratch`, taking away what a crashed bisect left there first.
async fn add_scratch(main: &Path, scratch: &Path, head: &str) -> Result<()> {
	remove_scratch(main, scratch).await;
	if let Some(parent) = scratch.parent() {
		std::fs::create_dir_all(parent).map_err(|error| Error::other(format!("{}: {error}", parent.display())))?;
	}
	let path = scratch.to_string_lossy().into_owned();
	let out =
		git_async(main, &["worktree", "add", "-q", "--detach", &path, head], GIT_MS, GitOptions::default()).await?;
	if out.code != Some(0) {
		return Err(Error::other(format!("git worktree add failed: {}", out.stderr.trim())));
	}
	Ok(())
}

/// Takes the scratch worktree away: git's record of it, then its folder.
async fn remove_scratch(main: &Path, scratch: &Path) {
	let path = scratch.to_string_lossy().into_owned();
	let _ = git_async(main, &["worktree", "remove", "--force", &path], GIT_MS, GitOptions::default()).await;
	let _ = std::fs::remove_dir_all(scratch);
	let _ = git_async(main, &["worktree", "prune"], GIT_MS, GitOptions::default()).await;
}

/// The names of the failed jobs and failed steps of a run, as `gh run view --json jobs` has them.
pub fn failing_names(view: &Value) -> Vec<String> {
	let failed = |item: &Value| item.get("conclusion").and_then(Value::as_str) == Some("failure");
	let name = |item: &Value| item.get("name").and_then(Value::as_str).map(str::to_owned);
	let mut names = Vec::new();
	for job in view.get("jobs").and_then(Value::as_array).into_iter().flatten().filter(|job| failed(job)) {
		for step in job.get("steps").and_then(Value::as_array).into_iter().flatten().filter(|step| failed(step)) {
			names.extend(name(step));
		}
		names.extend(name(job));
	}
	names
}

/// What the bisect of one red run needs.
pub struct Red {
	pub project: Project,
	/// `owner/name` for `gh -R`.
	pub repo: String,
	pub branch: String,
	/// The head commit of the failing run, fetched into the project's main checkout.
	pub head: String,
	pub run_id: String,
	/// The fix thread's task id.
	pub task_id: String,
}

/// Why a bisect didn't decide, or the line for the brief and the commit and steps behind it.
async fn decide(
	c: &Arc<ServiceContext>,
	red: &Red,
	scratch: &Path,
) -> std::result::Result<(String, usize, String), String> {
	let data = data_dir();
	let main = red.project.main_path.as_path();
	let say = |error: Error| error.to_string();
	let view: Vec<String> = ["run", "view", &red.run_id, "-R", &red.repo, "--json", "jobs"].map(str::to_owned).to_vec();
	let view = json_of(c.finisher.gh(&refs(&view), &data).await, "gh run view").map_err(say)?;
	let names = task_names(&failing_names(&view));
	let list: Vec<String> = [
		"run",
		"list",
		"-R",
		&red.repo,
		"--branch",
		&red.branch,
		"--status",
		"success",
		"--limit",
		"1",
		"--json",
		"headSha",
	]
	.map(str::to_owned)
	.to_vec();
	let list = json_of(c.finisher.gh(&refs(&list), &data).await, "gh run list").map_err(say)?;
	let green = list
		.as_array()
		.and_then(|runs| runs.first())
		.and_then(|run| run.get("headSha").and_then(Value::as_str))
		.filter(|sha| sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit()))
		.map(str::to_owned)
		.ok_or_else(|| "no earlier run of this branch was green".to_owned())?;
	let known = git_out(main, &["cat-file", "-e", &format!("{green}^{{commit}}")]).await.map_err(say)?.is_some();
	if !known {
		let _ = git_async(main, &["fetch", "-q", "origin", &green], GIT_MS, GitOptions::default()).await;
	}
	let ancestor = git_async(main, &["merge-base", "--is-ancestor", &green, &red.head], GIT_MS, GitOptions::default())
		.await
		.map_err(say)?;
	if ancestor.code != Some(0) {
		return Err("the last green commit is not an ancestor of the failing head".to_owned());
	}
	let range = format!("{green}..{}", red.head);
	let listed =
		git_out(main, &["rev-list", "--reverse", "--first-parent", &range]).await.map_err(say)?.unwrap_or_default();
	let commits: Vec<String> = listed.lines().map(str::to_owned).collect();
	add_scratch(main, scratch, &red.head).await.map_err(say)?;
	let wanted: Vec<&str> = names.iter().map(String::as_str).collect();
	let spec = c
		.review
		.task_check(&red.project, scratch, &wanted)
		.await
		.ok_or_else(|| "no failing job or step names a task of the project's mise config".to_owned())?;
	let env = c.panes.check_env();
	let found = search(&commits, |sha| {
		let (checks, spec, env) = (c.checks.clone(), spec.clone(), env.clone());
		async move { bad_at(&checks, scratch, &spec, &env, &sha).await }
	})
	.await
	.map_err(say)?;
	match found {
		Search::Undecided(why) => Err(why),
		Search::First { sha, steps } => {
			let message = git_out(main, &["log", "-1", "--format=%B", &sha]).await.map_err(say)?.unwrap_or_default();
			let subject = message.lines().next().unwrap_or_default().to_owned();
			Ok((first_bad_line(&sha, &subject, thread_of(&message).as_deref()), steps, sha))
		}
	}
}

/// Bisects the red run and tells the fix thread: the line goes to its task's brief and, when its pane is up, to the
/// pane as a prompt. Never fails: what went wrong is the line and the log.
pub async fn run(c: Arc<ServiceContext>, red: Red) {
	// `<data>/bisect/<project id>`: the scratch worktree's folder.
	let scratch = data_dir().join("bisect").join(&red.project.id);
	let outcome = decide(&c, &red, &scratch).await;
	remove_scratch(&red.project.main_path, &scratch).await;
	let (line, fields) = match outcome {
		Ok((line, steps, sha)) => (line, json!({ "first_bad": &sha[..sha.len().min(7)], "steps": steps })),
		Err(why) => (format!("No bisect: {why}."), json!({ "first_bad": Value::Null, "why": why })),
	};
	c.journal.append("bisect", About { project: &red.project.id, thread: Some(&red.task_id) }, fields);
	let thread = c
		.threads
		.all()
		.into_iter()
		.find(|thread| thread.with(|t| t.task.as_ref().is_some_and(|task| task.id == red.task_id)));
	let Some(thread) = thread else { return };
	thread.with(|t| {
		if let Some(task) = t.task.as_mut() {
			task.brief.push_str(&format!("\n{line}\n"));
		}
	});
	c.status.write_task(&thread);
	let pane = thread.with(|t| t.pane_id.clone());
	if let Err(error) = c.bridge.prompt(&pane, c.bridge.seal(&line), Deliver::FollowUp).await {
		c.warn(&error);
	}
}
