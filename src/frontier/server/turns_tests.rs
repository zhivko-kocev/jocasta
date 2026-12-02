//! Tests of `turns.rs` (0735): a turn is kept only when the tree changed, the newest `KEPT` stay, all go with the
//! worktree, and a rewind refuses a busy thread, keeps the present first, restores the files and tells the pane.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::*;
use crate::frontier::server::allow::{Answer, Confirm, Confirmation};
use crate::frontier::server::context::{Shared, TestContext, test_context};
use crate::frontier::server::popups::PopupEnd;
use crate::frontier::server::pr_review::PrTarget;
use crate::frontier::server::service::ServiceOptions;
use crate::frontier::server::surface::AgentState;
use crate::frontier::server::task_file::{NewTask, new_task, save_task};
use crate::frontier::server::thread::Thread;
use crate::shared::git::git;
use crate::shared::paths::data_dir;
use crate::shared::projects::Project;
use crate::shared::testing::{TempDir, temp_dir};

fn sh(dir: &Path, args: &[&str]) -> String {
	let mut full = vec!["-c", "user.name=Test", "-c", "user.email=test@example.com"];
	full.extend_from_slice(args);
	git(dir, &full).unwrap().unwrap_or_else(|| panic!("git {args:?} failed in {}", dir.display()))
}

/// His Allow, answered at once; every question it was asked is kept.
fn allowing(allow: bool, asked: &Arc<Mutex<Vec<Confirmation>>>) -> Confirm {
	let asked = Arc::clone(asked);
	Arc::new(move |ask: Confirmation, _signal| -> BoxFuture<'static, crate::shared::errors::Result<Answer>> {
		asked.lock().unwrap().push(ask);
		Box::pin(async move { Ok(Answer { allow, how: PopupEnd::Answered }) })
	})
}

/// A repo with a worktree and a thread with a task on it, registered in a test context.
pub(crate) struct World {
	pub t: TestContext,
	_root: TempDir,
	pub main: PathBuf,
	pub path: PathBuf,
	pub thread: ThreadRef,
	pub asked: Arc<Mutex<Vec<Confirmation>>>,
}

/// A [`World`] whose Allow box is answered at once with `allow`.
pub(crate) fn world(allow: bool) -> World {
	let asked = Arc::new(Mutex::new(Vec::new()));
	let answer = allowing(allow, &asked);
	let t = test_context(move |options: &mut ServiceOptions| options.confirm = Some(answer));
	let root = temp_dir("turns");
	let main = root.path().join("demo");
	fs::create_dir_all(&main).unwrap();
	sh(&main, &["init", "-q", "-b", "main"]);
	fs::write(main.join("README.md"), "demo\n").unwrap();
	sh(&main, &["add", "."]);
	sh(&main, &["commit", "-q", "-m", "init"]);
	let path = root.path().join("demo.wt").join("work");
	sh(&main, &["worktree", "add", "-q", "-b", "feature/work", &path.display().to_string()]);
	let project = Project {
		id: "p-demo".to_owned(),
		identity: String::new(),
		name: "demo".to_owned(),
		main_path: main.clone(),
		git: true,
		paths: Vec::new(),
	};
	let mut thread = Thread::new("p_1", "w_1", project, "Work", "feature/work");
	thread.path.clone_from(&path);
	thread.state = AgentState::Idle;
	let task = new_task(
		NewTask {
			project_id: "p-demo".to_owned(),
			project: "demo".to_owned(),
			title: "Work".to_owned(),
			path: Some(path.display().to_string()),
			branch: Some("feature/work".to_owned()),
			..NewTask::default()
		},
		None,
	);
	save_task(&task).unwrap();
	thread.task = Some(task);
	let thread = Shared::new(thread);
	t.ctx.threads.add(thread.clone());
	World { t, _root: root, main, path, thread, asked }
}

impl World {
	pub fn id(&self) -> String {
		self.thread.with(|t| t.task.as_ref().unwrap().id.clone())
	}

	/// The worktree gets `text` as `name`, and the turn ends.
	pub async fn turn(&self, name: &str, text: &str) {
		fs::write(self.path.join(name), text).unwrap();
		turn_ended(&self.t.ctx, &self.thread).await;
	}

	async fn kept(&self) -> Vec<usize> {
		kept(&self.path, &self.id()).await
	}

	/// The journal lines of `kind`.
	pub fn journal(&self, kind: &str) -> Vec<Value> {
		fs::read_to_string(data_dir().join("journal.jsonl"))
			.unwrap_or_default()
			.lines()
			.filter_map(|line| serde_json::from_str::<Value>(line).ok())
			.filter(|line| line["kind"] == kind)
			.collect()
	}

	/// What the thread's pane was typed.
	pub fn typed(&self) -> Vec<String> {
		let prompts = self.t.herdr.of("prompt");
		prompts.iter().filter(|args| args[0] == "p_1").map(|args| args[1].as_str().unwrap().to_owned()).collect()
	}

	fn read(&self, name: &str) -> Option<String> {
		fs::read_to_string(self.path.join(name)).ok().map(|text| text.replace("\r\n", "\n"))
	}
}

#[tokio::test]
async fn a_turn_is_kept_only_when_the_tree_changed_and_its_line_counts_the_change() {
	let w = world(true);
	// Nothing changed since the thread started: no turn.
	turn_ended(&w.t.ctx, &w.thread).await;
	assert_eq!(w.kept().await, Vec::<usize>::new());
	w.turn("a.txt", "one\ntwo\n").await;
	assert_eq!(w.kept().await, [1]);
	// The same tree again: still one.
	turn_ended(&w.t.ctx, &w.thread).await;
	assert_eq!(w.kept().await, [1]);
	fs::write(w.path.join("README.md"), "demo\nmore\n").unwrap();
	w.turn("a.txt", "one\n").await;
	assert_eq!(w.kept().await, [1, 2]);
	let lines = w.journal("turn");
	assert_eq!(lines.len(), 2);
	assert_eq!(
		(lines[0]["n"].clone(), lines[0]["files"].clone(), lines[0]["added"].clone()),
		(1.into(), 1.into(), 2.into())
	);
	assert_eq!(lines[0]["deleted"], 0);
	assert_eq!(lines[0]["thread"], json!(w.id()));
	// The second turn's base is the first's tree.
	assert_eq!(lines[1]["base"], lines[0]["tree"]);
	assert_eq!(
		(lines[1]["files"].clone(), lines[1]["added"].clone(), lines[1]["deleted"].clone()),
		(2.into(), 1.into(), 1.into())
	);
	// The ref's commit holds the journal's tree, and the branch has none of it.
	let tree = tree_of(&w.path, &w.id(), 2).await.unwrap();
	assert_eq!(json!(tree), lines[1]["tree"]);
	assert_eq!(sh(&w.main, &["rev-list", "--count", "feature/work"]), "1");
}

#[tokio::test]
async fn a_thread_that_is_a_pull_request_review_keeps_no_turns() {
	let w = world(true);
	w.thread.with(|t| {
		let task = t.task.as_mut().unwrap();
		task.pr = Some(PrTarget {
			platform: crate::frontier::server::pr_review::Platform::Github,
			url: "https://github.com/acme/app/pull/7".to_owned(),
			number: 7,
			repo: "acme/app".to_owned(),
			org_url: None,
			project: None,
			title: "Add a thing".to_owned(),
			author: "client-a".to_owned(),
			base_branch: "main".to_owned(),
			head_sha: "1".repeat(40),
			base_sha: "2".repeat(40),
			ci: "passing".to_owned(),
			threads: 0,
		});
	});
	w.turn("a.txt", "x\n").await;
	assert_eq!(w.kept().await, Vec::<usize>::new());
}

#[tokio::test]
async fn only_the_newest_hundred_turns_stay() {
	let w = world(true);
	w.turn("a.txt", "first\n").await;
	let commit = sh(&w.path, &["rev-parse", "HEAD"]);
	// Turns 2 to 100 made at once: refs to a commit, the way `keep` makes them.
	let id = w.id();
	let batch: String = (2..=KEPT).map(|n| format!("create {} {commit}\n", turn_ref(&id, n))).collect();
	git_async(&w.path, &["update-ref", "--stdin"], 30_000, GitOptions { env: None, stdin: Some(batch.into_bytes()) })
		.await
		.unwrap();
	assert_eq!(w.kept().await.len(), KEPT);
	// Turn 100 holds `HEAD`'s tree, which differs from the worktree: the next turn is 101 and the first goes.
	w.turn("b.txt", "second\n").await;
	let numbers = w.kept().await;
	assert_eq!((numbers.len(), numbers[0], *numbers.last().unwrap()), (KEPT, 2, KEPT + 1));
	assert!(tree_of(&w.path, &id, 1).await.is_none());
}

#[tokio::test]
async fn forgetting_removes_every_turn_of_the_thread_and_no_other() {
	let w = world(true);
	w.turn("a.txt", "one\n").await;
	w.turn("a.txt", "two\n").await;
	let id = w.id();
	let other = "refs/jocasta/t-other/turn/1".to_owned();
	let commit = sh(&w.path, &["rev-parse", "HEAD"]);
	sh(&w.path, &["update-ref", &other, &commit]);
	forget(&w.main, &id).await;
	assert_eq!(w.kept().await, Vec::<usize>::new());
	assert_eq!(sh(&w.main, &["for-each-ref", "--format=%(refname)", "refs/jocasta/"]), other);
}

#[tokio::test]
async fn a_rewind_refuses_a_thread_that_is_not_idle_and_asks_nothing() {
	let w = world(true);
	w.turn("a.txt", "one\n").await;
	w.thread.with(|t| t.state = AgentState::Working);
	let said = rewind(&w.t.ctx, &w.thread, 1).await.unwrap_err().to_string();
	assert_eq!(said, "Rewind: demo/Work can't be rewound, it is working; rewind it when it is idle.");
	assert!(w.asked.lock().unwrap().is_empty());
	w.thread.with(|t| {
		t.state = AgentState::Idle;
		t.phase = Phase::Review;
	});
	let said = rewind(&w.t.ctx, &w.thread, 1).await.unwrap_err().to_string();
	assert!(said.contains("it is in its review or handoff"), "{said}");
	assert_eq!(w.read("a.txt").as_deref(), Some("one\n"));
}

#[tokio::test]
async fn a_rewind_asks_keeps_the_present_first_restores_the_files_and_tells_the_pane() {
	let w = world(true);
	w.turn("a.txt", "one\n").await;
	w.turn("a.txt", "two\n").await;
	// Edits after the last turn's end, and a file only this state has.
	fs::write(w.path.join("a.txt"), "three\n").unwrap();
	fs::write(w.path.join("late.txt"), "late\n").unwrap();
	let reply = rewind(&w.t.ctx, &w.thread, 1).await.unwrap();
	assert_eq!(reply, "Rewound demo/Work to turn 1.");
	let asked = w.asked.lock().unwrap().clone();
	assert_eq!(asked.len(), 1);
	assert_eq!(asked[0].message, "Rewind demo/Work to turn 1?");
	assert_eq!(asked[0].detail, "Later turns' changes leave the worktree; commits stay.");
	// Turn 1's files are back and what only the present had is gone; nothing is staged and no commit was made.
	assert_eq!(w.read("a.txt").as_deref(), Some("one\n"));
	assert_eq!(w.read("late.txt"), None);
	assert_eq!(sh(&w.path, &["diff", "--cached", "--name-only"]), "");
	assert_eq!(sh(&w.path, &["rev-list", "--count", "HEAD"]), "1");
	// The present was kept as turn 3 first, with its own `turn` line, and a `rewound` line followed.
	assert_eq!(w.kept().await, [1, 2, 3]);
	let turns = w.journal("turn");
	assert_eq!(turns[2]["before_rewind"], true);
	assert_eq!(turns[2]["n"], 3);
	assert_eq!(sh(&w.main, &["show", &format!("{}:late.txt", turn_ref(&w.id(), 3))]), "late");
	assert_eq!(w.journal("rewound")[0]["to"], 1);
	assert_eq!(w.typed(), ["He rewound the worktree to turn 1. Files on disk changed; re-read before editing."]);
	// The rewind is itself undone by rewinding to the turn it kept.
	rewind(&w.t.ctx, &w.thread, 3).await.unwrap();
	assert_eq!(w.read("a.txt").as_deref(), Some("three\n"));
	assert_eq!(w.read("late.txt").as_deref(), Some("late\n"));
}

#[tokio::test]
async fn a_rewind_he_denies_or_to_a_turn_that_is_gone_changes_nothing() {
	let w = world(false);
	w.turn("a.txt", "one\n").await;
	fs::write(w.path.join("a.txt"), "two\n").unwrap();
	let said = rewind(&w.t.ctx, &w.thread, 1).await.unwrap_err().to_string();
	assert!(said.contains("nothing was rewound"), "{said}");
	assert_eq!(w.read("a.txt").as_deref(), Some("two\n"));
	assert_eq!(w.kept().await, [1]);
	assert!(w.typed().is_empty());
	let said = rewind(&w.t.ctx, &w.thread, 9).await.unwrap_err().to_string();
	assert_eq!(said, "Rewind: demo/Work doesn't keep turn 9 (the newest 100 are kept).");
	assert_eq!(w.asked.lock().unwrap().len(), 1, "the missing turn is refused before asking");
}
