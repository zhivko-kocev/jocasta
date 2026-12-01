//! The service's answer to the pre-push hook of every pane (0613): a push that updates a protected branch is decided per
//! repo by the `push:` map of `projects.yaml` (0109), which his first Allow or Deny on that repo writes. `direct` passes
//! unasked, `pull-requests` refuses unasked, and a repo with no entry asks him through the Allow box (0484, 0558).
//!
//! `PushGate` is built after the context and takes it (`Arc<ServiceContext>`); it isn't a context field. The map of open
//! questions sits behind a std lock that is never held across an `.await`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use regex::Regex;
use serde_json::{Map, Value};
use tokio::sync::watch;

use crate::frontier::server::allow::{AskError, Confirmation};
use crate::frontier::server::change_surface::{self, Surface};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::doors::{Crossing, Leaving, Refusal, refuse_secret};
use crate::frontier::server::finish::is_github;
use crate::frontier::server::journal::About;
use crate::frontier::server::review_flow::TestState;
use crate::frontier::server::thread::{ThreadRef, subject};
use crate::frontier::server::wording::{Door, cut, quoted};
use crate::frontier::server::worktrees::git_out;
use crate::shared::errors::{Error, Result};
use crate::shared::pathkey::{path_key, real_path, same_dir};
use crate::shared::paths::projects_file;
use crate::shared::projects::Project;
use crate::shared::projects_file::{PushWay, read_projects_file, set_push_way};
use crate::shared::push_hook::{
	NO_COMMIT, PRIVATE_REFS, PRIVATE_REFS_SAID, PushAnswer, PushRequest, PushedRef, is_protected,
};

/// How many commit subjects his box names before "and N more".
const SUBJECTS_NAMED: usize = 5;

/// The credentials of an address: `https://user:token@host` as `(scheme://)(user:token@)`.
static CREDENTIALS: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)^([a-z][a-z0-9+.-]*://)[^/@]*@").expect("a fixed pattern"));

/// `request` as the hook sends it (`POST /api/push`), or `None` when the body isn't one.
pub fn parse_push_request(body: &Map<String, Value>) -> Option<PushRequest> {
	let dir = body.get("dir")?.as_str()?;
	let remote = body.get("remote")?.as_str()?;
	let mut refs = Vec::new();
	for r#ref in body.get("refs")?.as_array()? {
		let text = |key: &str| r#ref.get(key).and_then(Value::as_str).map(str::to_owned);
		refs.push(PushedRef { r#ref: text("ref")?, local: text("local")?, remote: text("remote")? });
	}
	let pane_key = body.get("paneKey").and_then(Value::as_str).map(str::to_owned);
	Some(PushRequest { dir: dir.into(), remote: remote.to_owned(), refs, pane_key })
}

fn refuse(reason: impl Into<String>) -> PushAnswer {
	PushAnswer { allow: false, reason: Some(reason.into()) }
}

/// The address as his box shows it: without the user name and password an `https://user:token@host` carries.
fn without_credentials(address: &str) -> String {
	CREDENTIALS.replace(address, "${1}").into_owned()
}

/// The branch a ref names.
fn branch_name(r#ref: &PushedRef) -> String {
	r#ref.r#ref.replacen("refs/heads/", "", 1)
}

/// The updated branches' names, `main` or `main, develop`.
fn branches(updated: &[&PushedRef]) -> String {
	updated.iter().map(|r| branch_name(r)).collect::<Vec<_>>().join(", ")
}

/// A question open for one repo: the end of it is a `true` on the channel, after its entry left the map.
type Asking = HashMap<String, watch::Receiver<bool>>;

/// Holds the open question of one repo; dropping it (answered, failed or cancelled) removes it from the map and wakes
/// whoever waits for it.
struct Open<'a> {
	asking: &'a Mutex<Asking>,
	key: String,
	done: watch::Sender<bool>,
}

impl Drop for Open<'_> {
	fn drop(&mut self) {
		locked(self.asking).remove(&self.key);
		self.done.send_replace(true);
	}
}

fn locked(asking: &Mutex<Asking>) -> MutexGuard<'_, Asking> {
	asking.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct PushGate {
	ctx: Arc<ServiceContext>,
	/// The questions open per repo, so a second push to the same repo waits for the answer instead of asking again.
	asking: Mutex<Asking>,
}

impl PushGate {
	pub fn new(ctx: Arc<ServiceContext>) -> Self {
		Self { ctx, asking: Mutex::new(HashMap::new()) }
	}

	/// Takes the repo's turn to decide, or the channel of the one who has it.
	fn claim(&self, key: &str) -> std::result::Result<Open<'_>, watch::Receiver<bool>> {
		let mut asking = locked(&self.asking);
		if let Some(open) = asking.get(key) {
			return Err(open.clone());
		}
		let (done, receiver) = watch::channel(false);
		asking.insert(key.to_owned(), receiver);
		Ok(Open { asking: &self.asking, key: key.to_owned(), done })
	}

	/// Whether the push `request` describes may go ahead (0613, 0726). First the door: every ref that brings a commit, on
	/// any branch or tag, needs a passing check on record for its tree (a project with no `verify` or `test` task
	/// passes), or his Allow. Then the updates of main, master, develop and the project's own trunk are decided as
	/// before. A refusal's reason is for the agent that pushed.
	pub async fn verdict(&self, request: &PushRequest) -> Result<PushAnswer> {
		let answer = self.decide_push(request).await?;
		if answer.allow {
			self.watch_ci(request);
		}
		Ok(answer)
	}

	/// A push that goes ahead from a thread's pane to a GitHub remote has each branch it brings watched for its CI result
	/// (0734): `CiWatch` tells the thread once the run concludes.
	fn watch_ci(&self, request: &PushRequest) {
		if !is_github(&request.remote) {
			return;
		}
		let Some(thread) = self.thread_of(request) else { return };
		let now = self.ctx.day.now_ms();
		for pushed in
			request.refs.iter().filter(|r| r.r#ref.starts_with("refs/heads/") && !NO_COMMIT.is_match(&r.local))
		{
			self.ctx.ci_watch.watch(&thread, &branch_name(pushed), &pushed.local, now);
		}
	}

	async fn decide_push(&self, request: &PushRequest) -> Result<PushAnswer> {
		let c = &self.ctx;
		if request.refs.iter().any(|pushed| pushed.r#ref.starts_with(PRIVATE_REFS)) {
			return Ok(refuse(PRIVATE_REFS_SAID));
		}
		let Some(checkout) = c.places.checkout(&request.dir)? else {
			return Ok(refuse(format!(
				"Jocasta found no git repository at {}, so this push is refused.",
				request.dir.display()
			)));
		};
		// Also from a worktree: the answer belongs to the repo's main checkout.
		let repo = real_path(&checkout.main);
		let project = c.places.project_at(&repo)?;
		let trunk = match &project {
			Some(project) => c.places.trunk(project).await?,
			None => None,
		};
		let updated: Vec<&PushedRef> =
			request.refs.iter().filter(|r| is_protected(&r.r#ref, trunk.as_deref())).collect();
		let name = project.as_ref().map_or_else(
			|| repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
			|project| project.name.clone(),
		);
		// What the pushed commits can do (0727), for the questions his boxes ask.
		let mut can_do: Vec<String> = Vec::new();
		if let Some(project) = &project {
			for pushed in request.refs.iter().filter(|r| !NO_COMMIT.is_match(&r.local)) {
				match self.door(request, project, pushed, trunk.as_deref()).await {
					Ok(surface) => {
						for line in surface.as_ref().map(Surface::lines).unwrap_or_default() {
							if !can_do.contains(&line) {
								can_do.push(line);
							}
						}
					}
					Err(Error::User { message, .. }) => return Ok(refuse(message)),
					Err(other) => return Err(other),
				}
			}
		}
		if updated.is_empty() {
			return Ok(PushAnswer { allow: true, reason: None });
		}
		let key = path_key(&repo);
		let turn = loop {
			match self.claim(&key) {
				Ok(turn) => break turn,
				Err(mut open) => {
					// Ends when the holder is done, or gone: either way its entry has left the map.
					let _ = open.wait_for(|done| *done).await;
				}
			}
		};
		let decided = self.decide(request, (&repo, &name), &updated, &can_do).await;
		drop(turn);
		match decided {
			Err(Error::User { message, .. }) => Ok(refuse(message)),
			other => other,
		}
	}

	/// The thread whose pane pushed, by the pane's key, else the one whose worktree the push runs in.
	fn thread_of(&self, request: &PushRequest) -> Option<ThreadRef> {
		let c = &self.ctx;
		if let Some(thread) = c.launched.pane_of_key(request.pane_key.as_deref()).and_then(|pane| c.threads.get(&pane))
		{
			return Some(thread);
		}
		c.threads.all().into_iter().find(|thread| same_dir(&thread.with(|t| t.path.clone()), &request.dir))
	}

	/// What the commit of `pushed` can do (0727), over what the remote holds now or, for a new ref, over trunk; `None`
	/// when git can't tell.
	async fn surface(&self, request: &PushRequest, pushed: &PushedRef, trunk: Option<&str>) -> Option<Surface> {
		let secrets = self.ctx.bridge.secrets();
		let mut bases = Vec::new();
		if !NO_COMMIT.is_match(&pushed.remote) {
			bases.push(pushed.remote.as_str());
		}
		bases.extend(trunk);
		for base in bases {
			let range = format!("{base}...{}", pushed.local);
			if let Ok(Some(surface)) = change_surface::read(&request.dir, &range, secrets.values()).await {
				return Some(surface);
			}
		}
		None
	}

	/// The door of one pushed ref (0726): a secret in what it brings refuses at once, with no Allow box (0727); else the
	/// tree of the commit it puts there has a passing check on record, or his Allow, titled `Push untested <branch> in
	/// <name>?`, lets it through. Refusing is an `Error::User` with the reason. The answer is what the push can do.
	async fn door(
		&self,
		request: &PushRequest,
		project: &Project,
		pushed: &PushedRef,
		trunk: Option<&str>,
	) -> Result<Option<Surface>> {
		let c = &self.ctx;
		let thread = self.thread_of(request);
		let surface = Box::pin(self.surface(request, pushed, trunk)).await;
		if let Some(said) = surface.as_ref().and_then(|surface| surface.secret_refusal("not pushed")) {
			let task = thread.as_ref().and_then(|thread| thread.with(|t| t.task.as_ref().map(|task| task.id.clone())));
			let tree = git_out(&request.dir, &["rev-parse", &format!("{}^{{tree}}", pushed.local)]).await?;
			let about = About { project: &project.id, thread: task.as_deref() };
			return Err(refuse_secret(c, Leaving::Push, about, &tree.unwrap_or_default(), said));
		}
		let tested = c.review.tested_at(&request.dir, project, thread.as_ref(), &pushed.local).await?;
		let task = thread.as_ref().and_then(|thread| thread.with(|t| t.task.as_ref().map(|task| task.id.clone())));
		let (branch, sha) = (branch_name(pushed), pushed.local.chars().take(7).collect::<String>());
		let crossing = Crossing {
			leaving: Leaving::Push,
			about: About { project: &project.id, thread: task.as_deref() },
			tested: &tested,
			door: Door::Boss,
		};
		c.doors
			.clear(c, crossing, || {
				let said = match &tested.state {
					TestState::Failed { reply } => format!("not pushed: the checks fail on {branch} at {sha}:\n{reply}"),
					_ => format!(
						"not pushed: {branch} at {sha} has no passing check on record. Check that commit out clean and push again; Jocasta runs the checks at the push."
					),
				};
				let mut detail = format!(
					"{} asks to push {branch} ({sha}) of {} ({}) without a passing check on record.\n{said}",
					self.who(request.pane_key.as_deref()),
					project.name,
					without_credentials(&request.remote)
				);
				for line in surface.as_ref().map(Surface::lines).unwrap_or_default() {
					detail.push('\n');
					detail.push_str(&line);
				}
				Refusal {
					ask: Confirmation { message: format!("Push untested {branch} in {}?", project.name), detail },
					said,
					nothing: "nothing was pushed".to_owned(),
				}
			})
			.await?;
		Ok(surface)
	}

	/// What `projects.yaml` says about the repo, else his answer to the question it asks.
	async fn decide(
		&self,
		request: &PushRequest,
		(repo, name): (&Path, &str),
		updated: &[&PushedRef],
		can_do: &[String],
	) -> Result<PushAnswer> {
		let file = projects_file();
		let wanted = path_key(repo);
		let known = read_projects_file(Some(&file))?
			.push
			.into_iter()
			.find(|(key, _)| path_key(&real_path(Path::new(key))) == wanted)
			.map(|(_, entry)| entry);
		match known {
			Some(entry) if entry.way == PushWay::Direct => Ok(PushAnswer { allow: true, reason: None }),
			Some(entry) => Ok(refuse(takes_pull_requests(name, updated, &file.display().to_string(), entry.line))),
			None => self.ask(request, (repo, name), updated, can_do).await,
		}
	}

	/// Asks him once for `repo` (0613) and keeps his Allow or Deny; no answer, or any end that isn't his Deny, keeps
	/// nothing.
	async fn ask(
		&self,
		request: &PushRequest,
		(repo, name): (&Path, &str),
		updated: &[&PushedRef],
		can_do: &[String],
	) -> Result<PushAnswer> {
		let file = projects_file();
		let shown = file.display();
		let mut lines = vec![format!(
			"{} asks to push to {} of {name} ({}).",
			self.who(request.pane_key.as_deref()),
			branches(updated),
			without_credentials(&request.remote)
		)];
		lines.extend(self.commit_lines(&request.dir, updated).await?);
		lines.extend(can_do.iter().cloned());
		lines.push(format!(
			"Allow: {name} takes pushes straight to its protected branches from now on, unasked. Deny: it takes pull requests instead. Either is kept in {shown}."
		));
		let confirmation =
			Confirmation { message: format!("Push to {} in {name}?", branches(updated)), detail: lines.join("\n") };
		let repo_text = repo.display().to_string();
		match self.ctx.allow.ask(&confirmation, "nothing was pushed", Door::Boss).await {
			Ok(()) => {}
			Err(AskError::Denied(denied)) if denied.chose => {
				set_push_way(&repo_text, PushWay::PullRequests, Some(&file))?;
				return Ok(refuse(format!(
					"{} {name} now takes pull requests, as written in {shown}.",
					denied.message
				)));
			}
			Err(error) => return Err(error.into()),
		}
		set_push_way(&repo_text, PushWay::Direct, Some(&file))?;
		Ok(PushAnswer { allow: true, reason: None })
	}

	/// The pane that pushed, from its key: a thread, the boss, or a project pane.
	fn who(&self, pane_key: Option<&str>) -> String {
		let c = &self.ctx;
		let Some(pane_id) = c.launched.pane_of_key(pane_key) else {
			return "A process without a Jocasta pane key".to_owned();
		};
		if let Some(thread) = c.threads.get(&pane_id) {
			return format!("The thread {}", thread.with(|t| subject(t)));
		}
		let boss = c.boss().map(|boss| boss.with(|boss| boss.pane_id.clone()));
		if boss.as_deref() == Some(pane_id.as_str()) { "The boss" } else { "A project pane" }.to_owned()
	}

	/// The commits the push brings, as lines for his box: their count and the first subjects; deletes say so.
	async fn commit_lines(&self, dir: &Path, updated: &[&PushedRef]) -> Result<Vec<String>> {
		let mut lines = Vec::new();
		for r#ref in updated {
			let branch = branch_name(r#ref);
			if NO_COMMIT.is_match(&r#ref.local) {
				lines.push(format!("It deletes {branch}."));
				continue;
			}
			// A new branch brings what no remote-tracking branch has yet.
			let range = if NO_COMMIT.is_match(&r#ref.remote) {
				vec![r#ref.local.clone(), "--not".to_owned(), "--remotes".to_owned()]
			} else {
				vec![format!("{}..{}", r#ref.remote, r#ref.local)]
			};
			let mut counting = vec!["rev-list".to_owned(), "--count".to_owned()];
			counting.extend(range.clone());
			let count = git_out(dir, &counting).await?.and_then(|out| out.parse::<usize>().ok()).unwrap_or(0);
			let mut logging = vec!["log".to_owned(), format!("-{SUBJECTS_NAMED}"), "--format=%s".to_owned()];
			logging.extend(range);
			let log = git_out(dir, &logging).await?.unwrap_or_default();
			let named: Vec<String> = log.split('\n').filter(|s| !s.is_empty()).map(|s| quoted(&cut(s, 72))).collect();
			let more = if count > named.len() { format!(", and {} more", count - named.len()) } else { String::new() };
			lines.push(if count > 0 {
				format!("{count} commit{} to {branch}: {}{more}.", if count == 1 { "" } else { "s" }, named.join(", "))
			} else {
				format!("Nothing new reaches {branch}.")
			});
		}
		Ok(lines)
	}
}

/// What a repo that takes pull requests tells the agent that pushed to its protected branch.
fn takes_pull_requests(name: &str, updated: &[&PushedRef], file: &str, line: usize) -> String {
	format!(
		"{name} takes pull requests, so a push to {} is refused: push a feature branch and open a pull request instead. The user chose this for the repo in {file}, line {line}, and can change it there.",
		branches(updated)
	)
}

#[cfg(test)]
#[path = "push_gate_tests.rs"]
mod tests;
