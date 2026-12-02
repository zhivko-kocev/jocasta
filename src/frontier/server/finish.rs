//! `thread_finish` (0426, 0454, 0544): a thread's branch squash-merged into trunk, or pushed and opened as a PR by the
//! thread, then its worktree, workspace and branch removed; every refusal leaves everything in place.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::frontier::protocol::ToastPriority;
use crate::frontier::server::allow::Confirmation;
use crate::frontier::server::bridge::Deliver;
use crate::frontier::server::change_surface::{self, Surface};
use crate::frontier::server::context::{Finishing, Link};
use crate::frontier::server::day::Landing;
use crate::frontier::server::doors::{Cleared, Crossing, Leaving, Refusal, UNTESTED_NOTE, refuse_secret, unattended};
use crate::frontier::server::journal::{About, WaitedFor, about_thread};
use crate::frontier::server::pending::ThreadKind;
use crate::frontier::server::pending::door_name;
use crate::frontier::server::reading::reading;
use crate::frontier::server::review_flow::{TestState, Tested};
use crate::frontier::server::status::FileReads;
use crate::frontier::server::surface::AgentState;
use crate::frontier::server::task_file::{CloseFacts, CloseHow, close_task};
use crate::frontier::server::thread::{Phase, Thread, ThreadRef, set_phase, subject};
use crate::frontier::server::thread_lifecycle::Awaiting;
use crate::frontier::server::train::moved_under;
use crate::frontier::server::turns;
use crate::frontier::server::wording::{Door, Overlap, asker, overlap_said, person, pr_request};
use crate::frontier::server::worktrees::{GIT_MS, force_remove_checkout, git_out, remove_checkout};
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};
use crate::shared::git::{GitOptions, git_async};
use crate::shared::identity::normalize_origin;
use crate::shared::process::{RunOptions, run_program};

/// `thread_finish` waits this long for a `/handoff` that hasn't written its entry yet (CO-2).
const HANDOFF_HOLD_MS: i64 = 5 * 60_000;
/// `git merge --squash` in `thread_finish` (CO-10).
const MERGE_TIMEOUT_MS: i64 = 60_000;
/// The squash commit, with the repo's hooks and signing (CO-10).
const COMMIT_TIMEOUT_MS: i64 = 600_000;
/// How long one gh call may take before it is ended (CO-8).
const GH_TIMEOUT_MS: i64 = 60_000;
/// `git push` of a thread's branch before its PR is opened by code (0677).
const PUSH_TIMEOUT_MS: i64 = 120_000;
/// How many lines of a failing command's stderr the finish error carries (0677).
const FAIL_TAIL_LINES: usize = 20;
/// What removing a thread's worktree does with uncommitted changes in it: refuses (a finish), or removes them (a sketch
/// past its days, 0756).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Changes {
	Refuse,
	Discard,
}

/// Finish's refusal of a sketch (0756), at every door.
pub const SKETCH_FINISH: &str = "Finish: a sketch is never merged; graduate it first.";

/// What Finish says about a thread before it asks (`finishable`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finishable {
	pub name: String,
	pub trunk: String,
	pub ahead: u64,
	pub failed: Option<String>,
	pub overlaps: Vec<Overlap>,
}

/// One way to finish (0426): what must hold first, what his Allow asks, what stays when it doesn't happen, and doing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
	Merge,
	Pr,
}

impl Mode {
	/// What stays when it doesn't happen.
	fn nothing(self) -> &'static str {
		match self {
			Self::Merge => "nothing was merged",
			Self::Pr => "no PR was opened",
		}
	}

	/// How the journal names it.
	fn what(self) -> &'static str {
		match self {
			Self::Merge => "merge",
			Self::Pr => "pr",
		}
	}

	fn question(self, f: &Finishable) -> String {
		match self {
			Self::Merge => format!("Merge {} into {}?", f.name, f.trunk),
			Self::Pr => format!("Open a PR for {}?", f.name),
		}
	}

	/// What the Allow window says it does; `who` asks, `commits` it takes.
	fn detail(self, thread: &Thread, f: &Finishable, who: &str, commits: &str) -> String {
		let (branch, project) = (&thread.branch, &thread.project.name);
		match self {
			Self::Merge => format!(
				"{who} asks to squash-merge branch {branch} ({commits}) into {} in {project}'s main checkout, then remove the thread's worktree and workspace and delete the branch.",
				f.trunk
			),
			Self::Pr => format!(
				"{who} asks to have the thread push branch {branch} ({commits}) and open a pull request against {} with gh; its worktree and workspace go once the PR is open.",
				f.trunk
			),
		}
	}
}

/// What one gh call left: its exit code (`None` when it didn't answer in time) and its output, trimmed.
pub(super) struct GhRun {
	pub(super) code: Option<i32>,
	pub(super) out: String,
}

/// Whether git printed something: the TypeScript's truthiness of `gitOut`'s result.
fn said(out: &Option<String>) -> bool {
	out.as_deref().is_some_and(|text| !text.is_empty())
}

/// The lines of git's output, none empty.
fn lines_of(out: Option<String>) -> Vec<String> {
	out.unwrap_or_default().split('\n').filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

fn commits_said(count: u64) -> String {
	format!("{count} commit{}", if count == 1 { "" } else { "s" })
}

/// The thread a commit's message names in its last `Jocasta-Thread:` trailer, the line a finish's squash writes.
pub fn thread_of(message: &str) -> Option<String> {
	message
		.lines()
		.rev()
		.filter_map(|line| line.trim().strip_prefix("Jocasta-Thread:"))
		.map(str::trim)
		.find(|id| !id.is_empty())
		.map(str::to_owned)
}

/// Where a project's `origin` lives (0677): the hosts whose PR Jocasta opens itself, by `origin`'s address in any of
/// its forms; any other host keeps the agent-made PR.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Remote {
	GitHub,
	Azure { org_url: String, project: String, repo: String },
	Other,
}

/// Whether `origin` is a GitHub address, in any of its forms (0734: the CI watch is for GitHub only).
pub(super) fn is_github(origin: &str) -> bool {
	matches!(remote_of(origin), Remote::GitHub)
}

fn remote_of(origin: &str) -> Remote {
	let Ok(key) = normalize_origin(origin) else { return Remote::Other };
	let mut parts = key.split('/');
	match parts.next() {
		Some("github.com") => Remote::GitHub,
		Some("dev.azure.com") => match (parts.next(), parts.next(), parts.next()) {
			(Some(org), Some(project), Some(repo)) => Remote::Azure {
				org_url: format!("https://dev.azure.com/{org}"),
				project: project.to_owned(),
				repo: repo.to_owned(),
			},
			_ => Remote::Other,
		},
		_ => Remote::Other,
	}
}

/// The last lines of a failing command's output.
fn tail(text: &str) -> String {
	let lines: Vec<&str> = text.trim().lines().collect();
	lines[lines.len().saturating_sub(FAIL_TAIL_LINES)..].join("\n")
}

/// What a failing command says: its name, and the tail of its stderr (or its exit code when it said nothing).
fn failed(command: &str, code: Option<i32>, said: &str) -> String {
	let why = match (tail(said), code) {
		(text, _) if !text.is_empty() => text,
		(_, Some(code)) => format!("exit {code}"),
		(_, None) => "it didn't answer in time".to_owned(),
	};
	format!("{command} failed:\n{why}\nNothing was retried; the thread, its worktree and its branch stay.")
}

/// Finish: `thread_finish` and what follows its PR turn.
pub struct Finisher {
	/// The service's context, reached only through here (SVC-15).
	pub link: Link,
}

impl Finisher {
	pub fn new(link: Link) -> Self {
		Self { link }
	}

	/// `thread_finish(thread, how)`, called only on his word: `merge` joins the project's merge train (0751), which
	/// squash-merges the branch into trunk in the main checkout, then removes the worktree and workspace and deletes the
	/// branch (when trunk moved, it is merged into the branch and the door's checks run on the merged tree first); `pr`
	/// has the thread push its branch and open a PR with gh, and its turn's end removes the worktree (`pr_opened`). The
	/// reply says when the last review wasn't a pass (0453) and names the open threads touching the same files (0456).
	/// Every refusal leaves everything in place. The boss's call and `jocasta thread finish` wait for his Allow (0484,
	/// 0544), then look again, as the rules hold for every door (0544, SVC-5); his Finish key's Merge or PR, typed with
	/// its code, is his confirmation (0544, 0568).
	pub async fn finish(&self, thread: &ThreadRef, how: &str, door: Door) -> Result<String> {
		let mode = match how {
			"merge" => Mode::Merge,
			"pr" => Mode::Pr,
			_ => {
				let command = if door == Door::Cli { "jocasta thread finish" } else { "thread_finish" };
				return Err(Error::user(format!("{command}: how is \"merge\" or \"pr\".")));
			}
		};
		let c = self.link.ctx();
		let mut found = Box::pin(self.finishable(thread, door)).await?;
		self.ready(mode, thread, &found.trunk).await?;
		// A secret in the diff refuses before anything else, with no Allow box (0727).
		let surface = Box::pin(self.surface(thread, &found.trunk)).await;
		self.no_secret(mode, thread, surface.as_ref()).await?;
		let mut notes = surface.as_ref().map(Surface::lines).unwrap_or_default();
		// How much of the change he opened on the page (0735).
		notes.extend(reading(&c, &thread.get()).await.map(|reading| reading.line()));
		// The door (0726): the tree that leaves has a passing check on record, or his Allow says otherwise.
		let more = self.detail((mode, door), thread, &found, &notes);
		let cleared = self.cleared(mode, thread, door, &more).await?;
		// Works first (0706): the clean-room check on the head, before any question; a failure refuses Finish.
		crate::frontier::server::works::finish_check(&c, thread).await?;
		if door != Door::Key {
			// An override at the door was his Allow for this finish already: one box, not two.
			if cleared != Cleared::Overridden {
				if cleared == Cleared::NoChecks {
					notes.insert(0, UNTESTED_NOTE.to_owned());
				}
				self.allowed((mode, door), thread, &found, &notes).await?;
			}
			// His Allow can take minutes: the thread may have closed, started a run or moved meanwhile.
			if !c.threads.current(thread) {
				return Err(Error::user(format!("{} closed meanwhile; {}.", found.name, mode.nothing())));
			}
			found = self.finishable(thread, door).await?;
			self.ready(mode, thread, &found.trunk).await?;
			let surface = Box::pin(self.surface(thread, &found.trunk)).await;
			self.no_secret(mode, thread, surface.as_ref()).await?;
		}
		let reply = match mode {
			Mode::Merge => Box::pin(c.train.join(thread, door_name(door))).await?,
			Mode::Pr => self.open_pr(thread, &found.trunk, door).await?,
		};
		let mut notes = Vec::new();
		if let Some(failed) = &found.failed {
			notes.push(format!("its last review wasn't a pass ({failed})"));
		}
		if !found.overlaps.is_empty() {
			notes.push(format!("open threads touch the same files: {}", overlap_said(&found.overlaps)));
		}
		Ok(if notes.is_empty() { reply } else { format!("{reply} Note: {}.", notes.join("; ")) })
	}

	/// What must hold first besides the thread itself; asked before his Allow and again after it. Only a merge needs
	/// anything: its main checkout, unless the project's merge train is under way, which looks at it as each car lands
	/// (0751).
	async fn ready(&self, mode: Mode, thread: &ThreadRef, trunk: &str) -> Result<()> {
		match mode {
			Mode::Merge if !self.link.ctx().train.busy(&thread.with(|t| t.project.id.clone())) => {
				self.main_ready(thread, trunk).await
			}
			Mode::Merge | Mode::Pr => Ok(()),
		}
	}

	/// What the thread's `HEAD` can do against `trunk` (0727); `None` when git can't tell, said in the log: a page's rows
	/// are never a reason to fail a finish.
	async fn surface(&self, thread: &ThreadRef, trunk: &str) -> Option<Surface> {
		let c = self.link.ctx();
		let path = thread.with(|t| t.path.clone());
		let range = format!("{trunk}...HEAD");
		match change_surface::read(&path, &range, c.bridge.secrets().values()).await {
			Ok(surface) => surface,
			Err(error) => {
				c.warn(format!("the surface of {range} wasn't read: {error}"));
				None
			}
		}
	}

	/// Refuses when the diff holds a secret (0727): `Finish: a secret is in the diff (<path>:<line>). Remove it and commit
	/// again.` No Allow box overrides it; the journal's `door` line says `secret`.
	async fn no_secret(&self, mode: Mode, thread: &ThreadRef, surface: Option<&Surface>) -> Result<()> {
		let Some(said) = surface.and_then(|surface| surface.secret_refusal("Finish")) else { return Ok(()) };
		let c = self.link.ctx();
		let t = thread.get();
		let tree = git_out(&t.path, &["rev-parse", "HEAD^{tree}"]).await?.unwrap_or_default();
		let (project, task) = about_thread(&t);
		let leaving = if mode == Mode::Merge { Leaving::Merge } else { Leaving::Pr };
		Err(refuse_secret(&c, leaving, About { project: &project, thread: task.as_deref() }, &tree, said))
	}

	/// The door of a merge or a PR (0726): `HEAD` of the thread's worktree has a passing check on record, or his Allow,
	/// titled `Merge untested <thread>?` or `Open a PR of untested <thread>?` with the failing lines and what the
	/// finish does (`more`), lets it through.
	async fn cleared(&self, mode: Mode, thread: &ThreadRef, door: Door, more: &str) -> Result<Cleared> {
		let c = self.link.ctx();
		let t = thread.get();
		let tested = c.review.tested(thread, "HEAD").await?;
		let name = subject(&t);
		let (project, task) = about_thread(&t);
		let sha: String = tested.commit.chars().take(7).collect();
		let leaving = if mode == Mode::Merge { Leaving::Merge } else { Leaving::Pr };
		let about = About { project: &project, thread: task.as_deref() };
		let crossing = Crossing { leaving, about, tested: &tested, door };
		let cleared = c
			.doors
			.clear(&c, crossing, || {
				let said = match &tested.state {
					TestState::Failed { reply } => format!("Finish: the checks fail on {sha}:\n{reply}"),
					_ => format!(
						"Finish: no passing check is on record for {sha}, and the checks couldn't run (see Jocasta's log)."
					),
				};
				let message = match mode {
					Mode::Merge => format!("Merge untested {name}?"),
					Mode::Pr => format!("Open a PR of untested {name}?"),
				};
				let detail = format!("{said}\n{more}");
				Refusal { ask: Confirmation { message, detail }, said, nothing: mode.nothing().to_owned() }
			})
			.await?;
		if cleared == Cleared::Overridden {
			c.journal.thread("allow", &t, json!({ "what": mode.what(), "answer": "allow" }));
		}
		Ok(cleared)
	}

	/// What the Allow window says for a finish: what it does, `notes` (that a project with no checks is untested, what the
	/// change can do), the review that wasn't a pass and the threads touching the same files.
	fn detail(&self, (mode, door): (Mode, Door), thread: &ThreadRef, found: &Finishable, notes: &[String]) -> String {
		let t = thread.get();
		let commits = commits_said(found.ahead);
		let mut detail = vec![mode.detail(&t, found, &asker(door, "thread finish"), &commits)];
		detail.extend(notes.iter().cloned());
		if let Some(failed) = &found.failed {
			detail.push(format!("Its last review wasn't a pass ({failed})."));
		}
		if !found.overlaps.is_empty() {
			detail.push(format!("Open threads touch the same files: {}.", overlap_said(&found.overlaps)));
		}
		detail.join("\n")
	}

	/// His Allow before the merge or the PR (0484, 0544): one question naming what it does, the review that wasn't a
	/// pass, the threads touching the same files and, when the project has no checks, that it is untested (0726).
	async fn allowed(
		&self,
		(mode, door): (Mode, Door),
		thread: &ThreadRef,
		found: &Finishable,
		notes: &[String],
	) -> Result<()> {
		let t = thread.get();
		let ask =
			Confirmation { message: mode.question(found), detail: self.detail((mode, door), thread, found, notes) };
		let answer = self.link.ctx().allow.ask(&ask, mode.nothing(), door).await;
		let said = if answer.is_ok() { "allow" } else { "deny" };
		self.link.ctx().journal.thread("allow", &t, json!({ "what": mode.what(), "answer": said }));
		answer?;
		Ok(())
	}

	/// Finish's refusals before any merge or PR (0426, 0544): not while it works or awaits him, mid-review, mid-PR or
	/// mid-handoff, without a trunk or branch, with its worktree on another branch than the thread's (SEC-LOC-7), with
	/// uncommitted changes, or with nothing ahead of trunk. Otherwise what Finish says about it: its trunk, its commits
	/// ahead, a review that wasn't a pass, threads touching the same files. git is asked off the event loop, at once
	/// (PERF-5); the texts are worded for the door (0581).
	pub async fn finishable(&self, thread: &ThreadRef, door: Door) -> Result<Finishable> {
		let c = self.link.ctx();
		if thread.with(|t| t.task.as_ref().is_some_and(|task| task.kind == Some(ThreadKind::Sketch))) {
			return Err(Error::user(SKETCH_FINISH));
		}
		let name = thread.with(|t| subject(t));
		let waits = c.lifecycle.awaiting_him(thread).await?;
		let t = thread.get();
		if t.state == AgentState::Working || waits.is_some() {
			let why = match waits {
				Some(Awaiting::Plan) => format!("its plan waits on {}", person(door).him),
				Some(Awaiting::Question) => "blocked".to_owned(),
				None => t.state.as_str().to_owned(),
			};
			return Err(Error::user(format!("{name} isn't idle ({why}); finish it once it is.")));
		}
		if t.phase == Phase::Review || t.phase == Phase::Finish {
			let turn = if t.phase == Phase::Review { "review" } else { "PR" };
			return Err(Error::user(format!("{name} is still in its {turn} turn; wait for it.")));
		}
		// Closing the workspace mid-`/handoff` would lose the task's summary (CO-2); a handoff that never comes stops
		// holding it after 5 minutes.
		if t.phase == Phase::Handoff
			&& !c.lifecycle.handed_off(thread).await
			&& now_ms() - t.handoff_at.unwrap_or(0) < HANDOFF_HOLD_MS
		{
			return Err(Error::user(format!("{name} is still writing its handoff; try again in a minute.")));
		}
		let trunk = match c.places.trunk(&t.project).await? {
			Some(trunk) if !t.branch.is_empty() => trunk,
			other => {
				let why = if other.is_some() { "the thread has no branch" } else { "the project has no trunk branch" };
				return Err(Error::user(format!("{name}: {why}.")));
			}
		};
		let main = t.project.main_path.as_path();
		let range = format!("{trunk}..{}", t.branch);
		let count_args = ["rev-list", "--count", &range];
		let reads = FileReads::default();
		let (on_branch, status, count, overlaps) = tokio::try_join!(
			git_out(&t.path, &["symbolic-ref", "--short", "-q", "HEAD"]),
			git_out(&t.path, &["status", "--porcelain"]),
			git_out(main, &count_args),
			c.status.overlaps(thread, &reads),
		)?;
		// The review covered the worktree's HEAD: a worktree switched to another branch isn't what Finish would merge.
		if on_branch.as_deref() != Some(t.branch.as_str()) {
			return Err(Error::user(format!(
				"{name}'s worktree is on {}, not {}; finish it on its branch.",
				on_branch.as_deref().unwrap_or("a detached HEAD"),
				t.branch
			)));
		}
		if said(&status) {
			return Err(Error::user(format!(
				"{name} has uncommitted changes in its worktree; have it commit or drop them first."
			)));
		}
		let ahead = count.as_deref().and_then(|count| count.parse::<u64>().ok()).unwrap_or(0);
		if ahead == 0 {
			return Err(Error::user(format!("{name} has no commits ahead of {trunk}; nothing to finish.")));
		}
		let failed = c.review.failed(&t);
		Ok(Finishable { name, trunk, ahead, failed, overlaps })
	}

	/// One car of the merge train lands (0751): the thread is looked at again, and a branch with commits it didn't have
	/// when it joined (`joined`) is refused. When trunk is in the branch it is squash-merged now; otherwise trunk is merged
	/// into the branch in its worktree (a conflict is aborted, 0454). When trunk moved under it in a way its review never
	/// saw (files both changed, or commits no reviewed thread landed, his answer of 2026-12-02), the car leaves and the
	/// thread is reviewed again on the merged tree; he finishes it again once that passes. Otherwise the door's checks run
	/// on the merged tree, and only a pass or a project with no checks lands. Nobody is asked: a failing or missing check
	/// undoes that merge and refuses.
	pub async fn land(&self, thread: &ThreadRef, joined: &str, door: Door) -> Result<String> {
		let c = self.link.ctx();
		let Finishable { name, trunk, .. } = self.finishable(thread, door).await?;
		let t = thread.get();
		if git_out(&t.path, &["rev-parse", "HEAD"]).await?.as_deref() != Some(joined) {
			return Err(Error::user(format!(
				"{name} has new commits since it joined the merge train; nothing was merged (finish it again)."
			)));
		}
		self.main_ready(thread, &trunk).await?;
		if git_out(&t.project.main_path, &["merge-base", "--is-ancestor", &trunk, &t.branch]).await?.is_some() {
			return self.squash(thread, &trunk).await;
		}
		let moved = moved_under(&t.path, &trunk, "HEAD").await?;
		let merged =
			git_async(&t.path, &["merge", "--no-edit", &trunk], MERGE_TIMEOUT_MS, GitOptions::default()).await?;
		if merged.code != Some(0) {
			let conflicts = lines_of(git_out(&t.path, &["diff", "--name-only", "--diff-filter=U"]).await?);
			git_async(&t.path, &["merge", "--abort"], GIT_MS, GitOptions::default()).await?;
			let at = if conflicts.is_empty() { String::new() } else { format!(" in {}", conflicts.join(", ")) };
			return Err(Error::user(format!(
				"{trunk} moved since {name}'s review, and bringing it into {} conflicts{at}; that merge was aborted and everything stays.",
				t.branch
			)));
		}
		if let Some(rereview) = moved.rereview() {
			let head = git_out(&t.path, &["rev-parse", "HEAD"]).await?;
			thread.with(|t| t.head = head);
			c.journal.thread("train", &t, json!({ "pos": 1, "rereview": rereview }));
			c.review.task_ended(thread, &format!("{trunk} merged in"), None).await?;
			return Ok(format!(
				"{name}: trunk moved under it ({}); reviewing it again on the merged tree.",
				moved.why()
			));
		}
		// The door on the merged tree (0726), with nobody to ask: its checks run now.
		let (project, task) = about_thread(&t);
		let about = About { project: &project, thread: task.as_deref() };
		let refused = match c.review.tested(thread, "HEAD").await {
			Ok(tested) => match unattended(&c, Leaving::Merge, about, &tested) {
				Some(_) => None,
				None => Some(match tested.state {
					TestState::Failed { reply } => reply,
					_ => "the checks couldn't run (see Jocasta's log)".to_owned(),
				}),
			},
			Err(error) => Some(error.to_string()),
		};
		let Some(why) = refused else { return self.squash(thread, &trunk).await };
		git_async(&t.path, &["reset", "-q", "--hard", joined], GIT_MS, GitOptions::default()).await?;
		Err(Error::user(format!(
			"{trunk} moved since {name} was checked, and the checks fail on {} with {trunk} merged in:\n{why}\nThat merge was undone; nothing was merged.",
			t.branch
		)))
	}

	/// Refuses when the main checkout has uncommitted changes or isn't on trunk (0426).
	pub async fn main_ready(&self, thread: &ThreadRef, trunk: &str) -> Result<()> {
		let (main, project) = thread.with(|t| (t.project.main_path.clone(), t.project.name.clone()));
		let (status, current) = tokio::try_join!(
			git_out(&main, &["status", "--porcelain", "--untracked-files=no"]),
			git_out(&main, &["symbolic-ref", "--short", "-q", "HEAD"]),
		)?;
		if said(&status) {
			return Err(Error::user(format!(
				"the main checkout of {project} has uncommitted changes; nothing was merged."
			)));
		}
		if current.as_deref() != Some(trunk) {
			return Err(Error::user(format!(
				"the main checkout of {project} is on {}, not {trunk}; nothing was merged.",
				current.as_deref().unwrap_or("a detached HEAD")
			)));
		}
		Ok(())
	}

	/// Squash-merges the branch into trunk in the main checkout, then removes the thread (0426).
	async fn squash(&self, thread: &ThreadRef, trunk: &str) -> Result<String> {
		let c = self.link.ctx();
		let t = thread.get();
		let name = subject(&t);
		let main = t.project.main_path.as_path();
		let range = format!("{trunk}..{}", t.branch);
		let (count_args, log_args) = (["rev-list", "--count", &range], ["log", "--reverse", "--format=- %s", &range]);
		let (count, log) = tokio::try_join!(git_out(main, &count_args), git_out(main, &log_args))?;
		let ahead = count.as_deref().and_then(|count| count.parse::<u64>().ok()).unwrap_or(0);
		let subjects = log.unwrap_or_default();
		let trailers = self.trailers(thread, &t).await;
		let squash =
			git_async(main, &["merge", "--squash", &t.branch], MERGE_TIMEOUT_MS, GitOptions::default()).await?;
		if squash.code != Some(0) {
			let conflicts = lines_of(git_out(main, &["diff", "--name-only", "--diff-filter=U"]).await?);
			git_async(main, &["reset", "--merge"], GIT_MS, GitOptions::default()).await?;
			let at =
				if conflicts.is_empty() { String::new() } else { format!(" (conflicts in {})", conflicts.join(", ")) };
			return Err(Error::user(format!(
				"{name} doesn't merge cleanly into {trunk}{at}; the merge was aborted and everything stays."
			)));
		}
		self.commit_squash(main, &t, (&subjects, &trailers), &name).await?;
		let logged = git_out(main, &["log", "-1", "--format=%H%n%h"]).await?.unwrap_or_default();
		let mut ids = logged.split('\n');
		let (full, commit) = (ids.next().unwrap_or_default(), ids.next().unwrap_or_default());
		let line = format!("merged into {trunk} as {commit}");
		c.day.landed(&Landing {
			pane_id: &t.pane_id,
			title: &t.title,
			project_id: &t.project.id,
			line: &line,
			url: None,
		})?;
		self.journal_finished(thread, &t, "merge").await;
		// What waits for this thread's work in trunk has it now (0687), before the thread leaves the registry.
		if let Some(task) = &t.task {
			c.pending.thread_merged(&task.id);
		}
		let merged = format!("Merged {name} into {trunk} as {commit} ({} squashed)", commits_said(ahead));
		let commit_id = (!full.is_empty()).then(|| full.to_owned());
		let removed = self.remove_thread(thread, CloseHow::Merged, commit_id).await?;
		c.pending.tick_soon();
		if let Some(removed) = removed {
			return Ok(format!("{merged}, but {removed}."));
		}
		if git_async(main, &["branch", "-D", &t.branch], GIT_MS, GitOptions::default()).await?.code != Some(0) {
			return Ok(format!(
				"{merged}; its worktree and workspace are removed, but branch {} couldn't be deleted.",
				t.branch
			));
		}
		Ok(format!("{merged}; its worktree, workspace and branch are removed."))
	}

	/// The squash commit's trailers (0726): the thread's task, the checks on record for its branch's tree (or that he
	/// allowed it untested) and how many reviews it had and whether the last was a pass.
	async fn trailers(&self, thread: &ThreadRef, t: &Thread) -> String {
		let c = self.link.ctx();
		let checks = match c.review.tested(thread, &t.branch).await {
			Ok(Tested { tree, state: TestState::Passed { names }, .. }) => {
				format!("{names} passed (tree {})", tree.chars().take(12).collect::<String>())
			}
			_ => "untested (his Allow)".to_owned(),
		};
		let rounds = t.task.as_ref().map_or(0, |task| task.reviews.len());
		let known = t.review.as_ref().is_some_and(|review| review.result.is_some())
			|| t.task.as_ref().and_then(|task| task.reviews.last()).is_some_and(|review| review.passed);
		let pass = if known && c.review.failed(t).is_none() { "pass" } else { "not a pass" };
		let mut lines = Vec::new();
		if let Some(task) = &t.task {
			lines.push(format!("Jocasta-Thread: {}", task.id));
		}
		lines.push(format!("Jocasta-Checks: {checks}"));
		lines.push(format!("Jocasta-Review: {rounds} rounds, {pass}"));
		lines.join("\n")
	}

	/// The squash commit, with the repo's hooks and signing run off the event loop, bounded (CO-10); a refusal resets
	/// the main checkout to how it was.
	async fn commit_squash(
		&self,
		main: &Path,
		t: &Thread,
		(subjects, trailers): (&str, &str),
		name: &str,
	) -> Result<()> {
		let body = format!("Squash-merged from {}:\n{subjects}", t.branch);
		let committed = git_async(
			main,
			&["commit", "-q", "-m", &t.title, "-m", &body, "-m", trailers],
			COMMIT_TIMEOUT_MS,
			GitOptions::default(),
		)
		.await?;
		if committed.code == Some(0) {
			return Ok(());
		}
		git_async(main, &["reset", "--merge"], GIT_MS, GitOptions::default()).await?;
		let Some(code) = committed.code else {
			return Err(Error::user("the merge commit's hooks didn't finish in 10 minutes; nothing was merged."));
		};
		let stderr = committed.stderr.trim();
		let stdout = committed.stdout.trim();
		let why = if !stderr.is_empty() {
			stderr.to_owned()
		} else if !stdout.is_empty() {
			stdout.to_owned()
		} else {
			format!("exit {code}")
		};
		Err(Error::user(format!("{name}: the squash commit failed ({why}); nothing was merged.")))
	}

	/// Removes a finished thread's workspace and worktree, and records how it closed and its commit (0621) once its
	/// workspace is closed, so a folder that stays locked doesn't keep a merged or PR'd thread open; what stays and why
	/// when it couldn't. herdr's own `worktree.remove` stops the workspace's terminals and on Windows restarts
	/// them as shells in the worktree, which keep the folder locked (F-02). So the workspace is closed first, then git
	/// removes the checkout once the panes' processes are gone, trying again for a while. While it runs, the refresh tick
	/// neither finds the thread again nor reports its workspace closed (CR-11).
	async fn remove_thread(&self, thread: &ThreadRef, how: CloseHow, commit: Option<String>) -> Result<Option<String>> {
		self.remove_with(thread, how, commit, Changes::Refuse).await
	}

	/// A sketch past `sketch.keepDays` (0756): its workspace closed, its worktree removed whatever it holds and its
	/// branch deleted, its record closed as removed; what stays and why when something couldn't go.
	pub async fn remove_sketch(&self, thread: &ThreadRef) -> Result<Option<String>> {
		let (main, branch) = thread.with(|t| (t.project.main_path.clone(), t.branch.clone()));
		if let Some(stays) = self.remove_with(thread, CloseHow::Removed, None, Changes::Discard).await? {
			return Ok(Some(stays));
		}
		let deleted = git_async(&main, &["branch", "-D", &branch], GIT_MS, GitOptions::default()).await?;
		Ok((deleted.code != Some(0))
			.then(|| format!("its branch {branch} couldn't be deleted ({})", deleted.stderr.trim())))
	}

	/// [`Finisher::remove_thread`]; `changes` says what a worktree with changes in it does: refuse, or go (a sketch's, 0756).
	async fn remove_with(
		&self,
		thread: &ThreadRef,
		how: CloseHow,
		commit: Option<String>,
		changes: Changes,
	) -> Result<Option<String>> {
		let c = self.link.ctx();
		let t = thread.get();
		c.threads.drop_pane(&t.pane_id);
		c.set_finishing(&t.workspace_id, Finishing::Removing);
		// Its summaries are read after the folder is gone: they still belong to this project (CO-2).
		c.places.removed(&t.path, &t.project);
		if let Err(error) = c.herdr.close_workspace(&t.workspace_id).await {
			c.clear_finishing(&t.workspace_id);
			c.threads.add(thread.clone());
			return Ok(Some(format!(
				"herdr couldn't close its workspace ({error}); its worktree, workspace and branch stay"
			)));
		}
		// Kept until a refresh no longer sees the workspace: one read during the closing may still list its panes.
		c.set_finishing(&t.workspace_id, Finishing::Removed);
		c.egress.close_thread(&t.path);
		if let Some(task) = &t.task {
			c.broker.forget(&t.project.id, &task.id);
		}
		c.day.thread_unblocked(&t.pane_id)?;
		let failures = {
			// A task file write that began before the close never lands after it.
			let _writing = c.status.task_writing();
			thread.with(|t| {
				let mut failures = Vec::new();
				if let Some(task) = t.task.as_mut() {
					close_task(task, CloseFacts { how, commit }, |error| failures.push(error), None);
				}
				failures
			})
		};
		for failure in failures {
			c.warn(failure);
		}
		let failed = if changes == Changes::Discard {
			force_remove_checkout(&t.project.main_path, &t.path).await
		} else {
			remove_checkout(&t.project.main_path, &t.path, None).await
		};
		if let Some(failed) = failed {
			return Ok(Some(format!(
				"its workspace is closed, but its worktree folder {} couldn't be removed ({failed}); the folder and branch stay",
				t.path.display()
			)));
		}
		if let Some(task) = &t.task {
			turns::forget(&t.project.main_path, &task.id).await;
		}
		c.reviewed.mark(&t.path, None)?;
		c.numbers.forget(&t.path)?;
		c.status.forget(thread);
		Ok(None)
	}

	/// Runs gh in `cwd` (never prompting, at most a minute, CO-8); `None` when gh isn't installed, `code: None` when it
	/// didn't answer in time.
	pub(super) async fn gh(&self, args: &[&str], cwd: &Path) -> Option<GhRun> {
		let c = self.link.ctx();
		let mut env: HashMap<String, String> = crate::shared::env::vars()
			.into_iter()
			.map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned()))
			.collect();
		env.insert("GH_PROMPT_DISABLED".to_owned(), "1".to_owned());
		let mut argv = c.options.gh.clone().unwrap_or_else(|| vec!["gh".to_owned()]);
		argv.extend(args.iter().map(|arg| (*arg).to_owned()));
		let options = RunOptions {
			cwd: Some(cwd.to_path_buf()),
			env: Some(env),
			timeout_ms: Some(c.options.gh_timeout_ms.unwrap_or(GH_TIMEOUT_MS)),
			..RunOptions::default()
		};
		// A program that isn't on PATH fails to start at once.
		let run = run_program(&argv, options).await.ok()?;
		Some(GhRun { code: run.code, out: format!("{}{}", run.stdout, run.stderr).trim().to_owned() })
	}

	/// Runs az in `cwd` (never prompting, at most a minute); `None` when az isn't installed, `code: None` when it
	/// didn't answer in time.
	pub(super) async fn az(&self, args: &[&str], cwd: &Path) -> Option<GhRun> {
		let c = self.link.ctx();
		let mut argv = c.options.az.clone().unwrap_or_else(|| vec!["az".to_owned()]);
		argv.extend(args.iter().map(|arg| (*arg).to_owned()));
		let options = RunOptions {
			cwd: Some(cwd.to_path_buf()),
			timeout_ms: Some(c.options.gh_timeout_ms.unwrap_or(GH_TIMEOUT_MS)),
			..RunOptions::default()
		};
		let run = run_program(&argv, options).await.ok()?;
		Some(GhRun { code: run.code, out: format!("{}{}", run.stdout, run.stderr).trim().to_owned() })
	}

	/// The `finished` journal line (0688): how, what it cost and how long since its task began; a ready review it waited
	/// on him with is answered first (`waited`, 0749).
	async fn journal_finished(&self, thread: &ThreadRef, t: &Thread, mode: &str) {
		let c = self.link.ctx();
		if let Some((what, since)) = thread.with(|open| open.answered(&[WaitedFor::Review])) {
			c.journal.waited(t, what, since);
		}
		let cost = c.status.spend_of(thread).await;
		let wall = t.task.as_ref().map(|task| now_ms() - task.created_at);
		let mut fields = json!({ "mode": mode, "cost_usd": cost, "wall_ms": wall });
		// How much of the change he opened on the page (0735).
		if let Some(reading) = reading(&c, t).await
			&& let Some(fields) = fields.as_object_mut()
		{
			fields.extend(reading.fields());
		}
		c.journal.thread("finished", t, fields);
	}

	/// `gh pr view <url> --json number,state,statusCheckRollup` (0668): its output when gh answered, else why not. A PR's
	/// url needs no repository, so it runs in the data folder.
	pub(super) async fn pr_view(&self, url: &str) -> std::result::Result<String, String> {
		let args = ["pr", "view", url, "--json", "number,state,statusCheckRollup"];
		match self.gh(&args, &crate::shared::paths::data_dir()).await {
			Some(run) if run.code == Some(0) => Ok(run.out),
			Some(run) if run.code.is_none() => Err("gh didn't answer in time".to_owned()),
			Some(run) => Err(run.out.split('\n').next().unwrap_or_default().to_owned()),
			None => Err("gh isn't installed".to_owned()),
		}
	}

	/// `thread_finish` pr (0426, 0677): by code on GitHub and Azure DevOps remotes, after his Allow: the branch is pushed
	/// and the PR opened with `gh` or `az`, and the worktree is removed at once. A failing command's stderr tail is the
	/// error; nothing is retried. Any other host has the thread asked to push and open it (`pr_by_agent`).
	pub async fn open_pr(&self, thread: &ThreadRef, trunk: &str, door: Door) -> Result<String> {
		let t = thread.get();
		let origin = git_out(&t.path, &["remote", "get-url", "origin"]).await?.unwrap_or_default();
		match remote_of(&origin) {
			Remote::GitHub => {
				self.gh_ready(&t, door).await?;
				let url = self.github_pr(&t, trunk).await?;
				self.pr_done(thread, &url, "github").await
			}
			Remote::Azure { org_url, project, repo } => {
				let url = self.azure_pr(&t, trunk, [&org_url, &project, &repo]).await?;
				self.pr_done(thread, &url, "azure").await
			}
			Remote::Other => self.pr_by_agent(thread, trunk, door).await,
		}
	}

	/// The PR's body (0677): the report's summary, `## Checks` (each gate's command and exit as the last review ran
	/// them) and `## Commits` (`git log --format="- %s" <trunk>..HEAD`).
	async fn pr_body(&self, t: &Thread, trunk: &str) -> Result<String> {
		let summary = t.task.as_ref().and_then(|task| task.report.as_ref()).map(|report| report.value.summary.clone());
		let checks = t.review.as_ref().and_then(|review| review.result.as_ref()).map(|result| result.checks.clone());
		let range = format!("{trunk}..HEAD");
		let commits = git_out(&t.path, &["log", "--format=- %s", &range]).await?.unwrap_or_default();
		let mut body = String::new();
		if let Some(summary) = summary.filter(|summary| !summary.trim().is_empty()) {
			body.push_str(&format!("{}\n\n", summary.trim()));
		}
		body.push_str("## Checks\n\n| Command | Exit |\n| --- | --- |\n");
		for check in checks.unwrap_or_default() {
			let exit = check.exit.map_or_else(|| "not run".to_owned(), |exit| exit.to_string());
			body.push_str(&format!("| `{}` | {exit} |\n", check.command.replace('|', "\\|")));
		}
		body.push_str(&format!("\n## Commits\n\n{commits}\n"));
		Ok(body)
	}

	/// `git push -u origin <branch>`: a failure is the finish error.
	async fn push_branch(&self, t: &Thread) -> Result<()> {
		let args = ["push", "-u", "origin", t.branch.as_str()];
		let pushed = git_async(&t.path, &args, PUSH_TIMEOUT_MS, GitOptions::default()).await?;
		if pushed.code == Some(0) {
			return Ok(());
		}
		Err(Error::user(failed(&format!("git push -u origin {}", t.branch), pushed.code, &pushed.stderr)))
	}

	/// The PR on GitHub: push, then `gh pr create --base <trunk> --head <branch> --title <title> --body-file <file>`;
	/// the PR's URL.
	async fn github_pr(&self, t: &Thread, trunk: &str) -> Result<String> {
		self.push_branch(t).await?;
		let title = t.task.as_ref().map_or_else(|| t.title.clone(), |task| task.title.clone());
		let body = self.pr_body(t, trunk).await?;
		let file = std::env::temp_dir().join(format!("jocasta-pr-{}-{}.md", std::process::id(), now_ms()));
		std::fs::write(&file, body)?;
		let file_arg = file.to_string_lossy().into_owned();
		let run = self
			.gh(
				&["pr", "create", "--base", trunk, "--head", &t.branch, "--title", &title, "--body-file", &file_arg],
				&t.path,
			)
			.await;
		let _ = std::fs::remove_file(&file);
		let Some(run) = run else { return Err(Error::user("gh isn't installed; no PR was opened.")) };
		if run.code != Some(0) {
			return Err(Error::user(failed("gh pr create", run.code, &run.out)));
		}
		let url = run.out.lines().rev().find(|line| line.starts_with("http")).or_else(|| run.out.lines().last());
		Ok(url.unwrap_or_default().trim().to_owned())
	}

	/// The PR on Azure DevOps: push, then `az repos pr create …` against the org, project and repository `origin` names;
	/// the PR's URL.
	async fn azure_pr(&self, t: &Thread, trunk: &str, [org_url, project, repo]: [&str; 3]) -> Result<String> {
		self.push_branch(t).await?;
		let title = t.task.as_ref().map_or_else(|| t.title.clone(), |task| task.title.clone());
		let body = self.pr_body(t, trunk).await?;
		// az takes the description as one value per line (and a batch file can't carry a newline in an argument).
		let description: Vec<&str> = body.lines().map(|line| if line.is_empty() { " " } else { line }).collect();
		let mut args = vec![
			"repos",
			"pr",
			"create",
			"--org",
			org_url,
			"--project",
			project,
			"--repository",
			repo,
			"--source-branch",
			t.branch.as_str(),
			"--target-branch",
			trunk,
			"--title",
			title.as_str(),
			"--output",
			"json",
			"--description",
		];
		args.extend(description);
		let Some(run) = self.az(&args, &t.path).await else {
			return Err(Error::user("az isn't installed; no PR was opened."));
		};
		if run.code != Some(0) {
			return Err(Error::user(failed("az repos pr create", run.code, &run.out)));
		}
		let id = serde_json::from_str::<Value>(&run.out)
			.ok()
			.and_then(|pr| pr.get("pullRequestId").and_then(Value::as_u64))
			.ok_or_else(|| {
				Error::user("az repos pr create answered without a pull request id; check the PR in Azure DevOps.")
			})?;
		Ok(format!("{org_url}/{project}/_git/{repo}/pullrequest/{id}"))
	}

	/// A PR Jocasta opened: the worktree and workspace go, it lands in today, and he hears it with its URL.
	async fn pr_done(&self, thread: &ThreadRef, url: &str, platform: &str) -> Result<String> {
		let c = self.link.ctx();
		let t = thread.get();
		let head = git_out(&t.path, &["rev-parse", "HEAD"]).await?;
		c.journal.thread("published", &t, json!({ "platform": platform, "what": "pr" }));
		let removed = self.pr_landed(thread, head, Some(url)).await?;
		let how = match removed {
			Some(removed) => format!(", but {removed}"),
			None => "; its worktree and workspace are removed, the branch stays".to_owned(),
		};
		Ok(format!("Opened a PR for {}: {url}{how}.", subject(&t)))
	}

	/// `thread_finish` pr on a host Jocasta can't open a PR for (0426): the thread is asked to push its branch and open the
	/// PR with gh; its turn's end, then `pr_opened`, removes the worktree. Refuses when gh isn't installed or logged in, or
	/// the project has no remote.
	async fn pr_by_agent(&self, thread: &ThreadRef, trunk: &str, door: Door) -> Result<String> {
		let c = self.link.ctx();
		let t = thread.get();
		let name = subject(&t);
		self.gh_ready(&t, door).await?;
		let remotes = lines_of(git_out(&t.path, &["remote"]).await?);
		let Some(remote) = remotes.iter().find(|remote| *remote == "origin").or_else(|| remotes.first()) else {
			return Err(Error::user(format!("{} has no git remote to push {} to.", t.project.name, t.branch)));
		};
		c.sleep.wake_thread(thread).await?;
		thread.with(|t| set_phase(t, Phase::Finish, "it is asked to open its PR"));
		let pane_id = thread.with(|t| t.pane_id.clone());
		if let Err(error) =
			c.bridge.prompt(&pane_id, c.bridge.seal(&pr_request(remote, &t.branch, trunk)), Deliver::FollowUp).await
		{
			thread.with(|t| set_phase(t, Phase::Task, "it didn't take the PR request"));
			return Err(Error::user(format!("{name} didn't take the request: {error}")));
		}
		Ok(format!(
			"Asked {name} to push {} and open a PR against {trunk}; once it's open, its worktree and workspace are removed and you hear it.",
			t.branch
		))
	}

	/// Refuses unless gh is installed and logged in (0426), worded for the door (0581): the boss tells him; his key and
	/// the CLI tell him what to do.
	async fn gh_ready(&self, t: &Thread, door: Door) -> Result<()> {
		let Some(auth) = self.gh(&["auth", "status"], &t.path).await else {
			return Err(Error::user(
				"gh isn't installed: install GitHub CLI (https://cli.github.com), then gh auth login.",
			));
		};
		let Some(code) = auth.code else {
			return Err(Error::user("gh didn't answer in a minute; nothing was changed."));
		};
		if code != 0 {
			let said =
				format!("gh isn't logged in (gh auth status: {})", auth.out.split('\n').next().unwrap_or_default());
			let then = match door {
				Door::Boss => "; he runs gh auth login.",
				Door::Key => ": run gh auth login, then Finish again.",
				Door::Cli => ": run gh auth login, then jocasta thread finish again.",
			};
			return Err(Error::user(format!("{said}{then}")));
		}
		Ok(())
	}

	/// The PR turn ended (0426): an open PR on the pushed branch removes the worktree and workspace; else all stays.
	pub async fn pr_opened(&self, thread: &ThreadRef) -> Result<()> {
		let c = self.link.ctx();
		thread.with(|t| set_phase(t, Phase::Task, "its PR turn ended"));
		let t = thread.get();
		let view = self.gh(&["pr", "view", &t.branch, "--json", "url,state,headRefOid"], &t.path).await;
		// Not JSON: reported below with gh's own first line.
		let pr = view
			.as_ref()
			.filter(|view| view.code == Some(0))
			.and_then(|view| serde_json::from_str::<Value>(&view.out).ok())
			.filter(|pr| !pr.is_null());
		let field = |name: &str| pr.as_ref().and_then(|pr| pr.get(name)).and_then(Value::as_str).map(str::to_owned);
		let reason = match &pr {
			None if view.as_ref().is_some_and(|view| view.code.is_none()) => {
				Some("gh didn't answer in a minute".to_owned())
			}
			None => {
				let first = view.as_ref().map(|view| format!(": {}", view.out.split('\n').next().unwrap_or_default()));
				Some(format!("gh finds no PR for {}{}", t.branch, first.unwrap_or_default()))
			}
			Some(_) if field("state").as_deref() != Some("OPEN") => Some(format!(
				"its PR is {}",
				field("state").map_or_else(|| "not open".to_owned(), |s| s.to_lowercase())
			)),
			Some(_) => {
				let head = git_out(&t.path, &["rev-parse", "HEAD"]).await?;
				(field("headRefOid") != head)
					.then(|| "its PR doesn't have the branch's last commit (not pushed?)".to_owned())
			}
		};
		if pr.is_none() || reason.is_some() {
			let line = format!("no PR: {}; everything stays", reason.unwrap_or_default());
			c.events.thread(thread, &line, ToastPriority::Normal, None).await;
			return Ok(());
		}
		let url = field("url");
		self.pr_landed(thread, field("headRefOid"), url.as_deref()).await?;
		Ok(())
	}

	/// A PR is open on the thread's branch: its worktree and workspace are removed, the PR lands in today and he hears it.
	/// What the removal said when it couldn't finish is the result.
	async fn pr_landed(&self, thread: &ThreadRef, head: Option<String>, url: Option<&str>) -> Result<Option<String>> {
		let c = self.link.ctx();
		let t = thread.get();
		self.journal_finished(thread, &t, "pr").await;
		// What waits for this thread waits for its PR to merge (0687).
		if let Some(task) = &t.task {
			c.pending.thread_pr_open(&task.id, url);
		}
		let removed = self.remove_thread(thread, CloseHow::Pr, head).await?;
		c.pending.tick_soon();
		let landing = Landing { pane_id: &t.pane_id, title: &t.title, project_id: &t.project.id, line: "PR open", url };
		c.day.landed(&landing)?;
		let how = match &removed {
			Some(removed) => format!(", but {removed}"),
			None => "; its worktree and workspace are removed, the branch stays".to_owned(),
		};
		let shown = url.unwrap_or("undefined");
		c.events.thread(thread, &format!("PR open{how} · {shown}"), ToastPriority::Normal, None).await;
		Ok(removed)
	}
}

#[cfg(test)]
#[path = "finish_tests.rs"]
mod tests;
