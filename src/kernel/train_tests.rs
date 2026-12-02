//! The merge train (0751): finishes of one project land one at a time and in order, a car whose merged tree fails the
//! door leaves the train while the next lands, and the line is kept in `train.json` for the next service.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::*;
use crate::frontier::server::board::board_json;
use crate::frontier::server::mise::tests::{captured_shim, stand_in};
use crate::frontier::server::popups::PopupEnd;
use crate::frontier::server::service::ServiceOptions;
use crate::frontier::server::task_file::{NewTask, new_task, save_task};
use crate::frontier::server::wording::Door;
use crate::kernel::allow::{Answer, Confirm, Confirmation};
use crate::kernel::checks::{CheckRunner, CheckRunnerOptions};
use crate::kernel::context::{BossRef, Shared, TestContext, test_context};
use crate::kernel::git::git;
use crate::kernel::surface::AgentState;
use crate::shared::projects::Project;
use crate::shared::testing::{TempDir, temp_dir};

const TRAIN_MISE: &str = "kernel::train::tests::train_mise";

/// A stand-in mise whose project check is a `verify` task that fails only in a folder holding both `a.txt` and
/// `b.txt`: each thread's own work passes, A's and B's together don't. Does nothing in a normal test run.
#[test]
fn train_mise() {
	stand_in(|args| {
		if args == "run -c verify" {
			let here = std::env::current_dir().unwrap_or_default();
			let clash = here.join("a.txt").exists() && here.join("b.txt").exists();
			return (String::new(), "verify: a and b clash\n".to_owned(), i32::from(clash));
		}
		let answer = match args.as_str() {
			"settings get paranoid" => "true\n",
			"trust --show" => "",
			"tasks ls --json" => r#"[{"name":"verify"}]"#,
			"env --json" => "{}",
			other if other.starts_with("trust ") && !other.starts_with("trust --") => "",
			other => return (String::new(), format!("fake mise: no answer for {other}\n"), 1),
		};
		(answer.to_owned(), String::new(), 0)
	});
}

fn sh(dir: &Path, args: &[&str]) -> String {
	let mut full = vec!["-c", "user.name=Test", "-c", "user.email=test@example.com"];
	full.extend_from_slice(args);
	git(dir, &full).unwrap().unwrap_or_else(|| panic!("git {args:?} failed in {}", dir.display()))
}

fn slashed(path: &Path) -> String {
	path.display().to_string().replace('\\', "/")
}

/// His Allow, given at once.
fn allowing() -> Confirm {
	Arc::new(move |_ask: Confirmation, _signal| -> BoxFuture<'static, Result<Answer>> {
		Box::pin(async move { Ok(Answer { allow: true, how: PopupEnd::Answered }) })
	})
}

async fn until(mut done: impl FnMut() -> bool) {
	for _ in 0..3_000 {
		if done() {
			return;
		}
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	panic!("the condition never held");
}

/// A repo `demo` with a README on `main` and one idle thread per name, each on `feature/<name>` in its own worktree
/// with one commit adding `<name>.txt`, registered in the context, with a boss pane.
struct World {
	t: TestContext,
	root: TempDir,
	main: PathBuf,
	threads: Vec<(ThreadRef, PathBuf)>,
	boss: BossRef,
}

fn world(names: &[&str], options: impl FnOnce(&mut ServiceOptions)) -> World {
	let t = test_context(options);
	let root = temp_dir("train");
	let main = root.path().join("demo");
	fs::create_dir_all(&main).unwrap();
	sh(&main, &["init", "-q", "-b", "main"]);
	// The service's merge and squash commits run without `-c`: the repo has its own identity, as a runner has none.
	sh(&main, &["config", "user.name", "Test"]);
	sh(&main, &["config", "user.email", "test@example.com"]);
	fs::write(main.join("README.md"), "demo\n").unwrap();
	sh(&main, &["add", "."]);
	sh(&main, &["commit", "-q", "-m", "init"]);
	let project = Project {
		id: "p-demo".to_owned(),
		identity: String::new(),
		name: "demo".to_owned(),
		main_path: main.clone(),
		git: true,
		paths: Vec::new(),
	};
	let boss = t.with_boss(AgentState::Idle);
	let mut threads = Vec::new();
	for (i, name) in names.iter().enumerate() {
		let branch = format!("feature/{name}");
		let path = root.path().join("demo.wt").join(name);
		sh(&main, &["worktree", "add", "-q", "-b", &branch, &slashed(&path)]);
		fs::write(path.join(format!("{name}.txt")), format!("{name}\n")).unwrap();
		sh(&path, &["add", "."]);
		sh(&path, &["commit", "-q", "-m", name]);
		let mut thread = Thread::new(format!("p_{i}"), format!("w_{i}"), project.clone(), *name, &branch);
		thread.path.clone_from(&path);
		thread.state = AgentState::Idle;
		let task = new_task(
			NewTask {
				project_id: "p-demo".to_owned(),
				project: "demo".to_owned(),
				title: (*name).to_owned(),
				path: Some(path.display().to_string()),
				branch: Some(branch.clone()),
				..NewTask::default()
			},
			None,
		);
		save_task(&task).unwrap();
		thread.task = Some(task);
		let thread = Shared::new(thread);
		t.ctx.threads.add(thread.clone());
		threads.push((thread, path));
	}
	World { t, root, main, threads, boss }
}

/// A world whose project has [`train_mise`]'s `verify` check.
fn checked_world(names: &[&str]) -> (World, TempDir) {
	let dir = temp_dir("train-mise");
	let shim = captured_shim(dir.path(), "mise", TRAIN_MISE).to_string_lossy().into_owned();
	let checks = dir.path().join("checks");
	let w = world(names, move |options| {
		options.confirm = Some(allowing());
		options.mise = Some(Some(vec![shim]));
		options.checks = Some(Arc::new(CheckRunner::new(CheckRunnerOptions {
			dir: checks,
			versions: Some(Arc::new(|_, _| futures_util::FutureExt::boxed(async { String::new() }))),
			..CheckRunnerOptions::default()
		})));
	});
	(w, dir)
}

impl World {
	fn thread(&self, at: usize) -> ThreadRef {
		self.threads[at].0.clone()
	}

	fn path(&self, at: usize) -> &Path {
		&self.threads[at].1
	}

	/// From now on the main checkout's pre-commit hook says it was reached (`held`), then waits for [`World::release`]:
	/// the squash of the first car stays under way.
	fn hold(&self) {
		let hooks = self.root.path().join("hooks");
		fs::create_dir_all(&hooks).unwrap();
		let file = hooks.join("pre-commit");
		let (held, release) = (slashed(&self.root.path().join("held")), slashed(&self.root.path().join("release")));
		fs::write(&file, format!("#!/bin/sh\ntouch \"{held}\"\nwhile [ ! -f \"{release}\" ]; do sleep 0.02; done\n"))
			.unwrap();
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
		}
		sh(&self.main, &["config", "core.hooksPath", &slashed(&hooks)]);
	}

	fn release(&self) {
		fs::write(self.root.path().join("release"), "").unwrap();
	}

	/// The finish of thread `at` on its own task, as a tool call runs, once its squash is held in the hook.
	async fn first_held(&self, at: usize) -> tokio::task::JoinHandle<Result<String>> {
		let (ctx, thread) = (self.t.ctx.clone(), self.thread(at));
		let finishing = tokio::spawn(async move { ctx.finisher.finish(&thread, "merge", Door::Boss).await });
		let held = self.root.path().join("held");
		until(|| held.exists()).await;
		finishing
	}

	async fn finish(&self, at: usize) -> Result<String> {
		self.t.ctx.finisher.finish(&self.thread(at), "merge", Door::Boss).await
	}

	/// Trunk's commit subjects, newest first.
	fn trunk_log(&self) -> Vec<String> {
		sh(&self.main, &["log", "--format=%s", "main"]).lines().map(str::to_owned).collect()
	}

	/// The lines the boss was told, one per line of each prompt; the boss is idle again after each look.
	fn boss_lines(&self) -> Vec<String> {
		self.boss.with(|boss| boss.state = AgentState::Idle);
		self.t
			.herdr
			.of("prompt")
			.into_iter()
			.filter(|call| call[0] == json!("boss-1"))
			.flat_map(|call| call[1].as_str().unwrap().lines().map(str::to_owned).collect::<Vec<_>>())
			.collect()
	}

	fn told(&self, start: &str) -> bool {
		self.boss_lines().iter().any(|line| line.starts_with(start))
	}
}

fn train_file() -> PathBuf {
	crate::shared::paths::project_dir("p-demo").join("train.json")
}

/// The journal's lines of `kind`.
fn journal(kind: &str) -> Vec<Value> {
	let text = fs::read_to_string(crate::shared::paths::data_dir().join("journal.jsonl")).unwrap_or_default();
	text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).filter(|line| line["kind"] == kind).collect()
}

#[tokio::test]
async fn two_finishes_queue_and_land_in_order_the_second_tested_on_trunk_with_the_first_in_it_0751() {
	let w = world(&["a", "b"], |options| options.confirm = Some(allowing()));
	w.hold();
	let first = w.first_held(0).await;
	let reply = w.finish(1).await.unwrap();
	assert_eq!(
		reply,
		"demo/b joined demo's merge train, 2 in line after demo/a; it lands when they have, and you hear either way."
	);
	assert_eq!(w.t.ctx.train.place_of(&w.thread(0)), Some(1));
	assert_eq!(w.t.ctx.train.place_of(&w.thread(1)), Some(2));
	let positions: Vec<Value> = journal("train").iter().map(|line| line["pos"].clone()).collect();
	assert_eq!(positions, [json!(1), json!(2)]);
	let board: Value = serde_json::from_str(&board_json(&w.t.ctx).unwrap()).unwrap();
	let phases: Vec<&str> =
		board["rows"].as_array().unwrap().iter().map(|row| row["phase"].as_str().unwrap()).collect();
	assert_eq!(phases, ["landing (1 in line)", "landing (2 in line)"]);
	// Nothing of b lands while a is landing.
	assert_eq!(w.trunk_log(), ["init"]);

	w.release();
	let landed = first.await.unwrap().unwrap();
	assert!(landed.starts_with("Merged demo/a into main as "), "{landed}");
	until(|| w.told("[event] demo/b — merged demo/b into main as ")).await;
	assert_eq!(w.trunk_log(), ["b", "a", "init"]);
	assert!(w.main.join("a.txt").exists() && w.main.join("b.txt").exists());
	assert!(!w.path(0).exists() && !w.path(1).exists());
	assert!(!train_file().exists(), "an empty train leaves no file");
	assert_eq!(w.t.ctx.train.place_of(&w.thread(1)), None);
}

#[tokio::test]
async fn a_car_whose_merged_tree_fails_the_door_leaves_the_train_with_the_not_merged_line_and_the_next_lands_0751() {
	let (w, _mise) = checked_world(&["a", "b", "c"]);
	let b_head = sh(w.path(1), &["rev-parse", "HEAD"]);
	w.hold();
	let first = w.first_held(0).await;
	// Each tree on its own passes the door as it joins.
	assert!(w.finish(1).await.unwrap().contains("2 in line"));
	assert!(w.finish(2).await.unwrap().contains("3 in line after demo/a, demo/b"));

	w.release();
	assert!(first.await.unwrap().unwrap().starts_with("Merged demo/a into main as "));
	until(|| w.told("[event] demo/c — merged demo/c into main as ")).await;
	assert_eq!(w.trunk_log(), ["c", "a", "init"]);
	let told = w.boss_lines().join("\n");
	let not_merged = "[event] demo/b — not merged: main moved since demo/b was checked, and the checks fail on feature/b with main merged in:";
	let at = told.find(not_merged).unwrap_or_else(|| panic!("{told}"));
	assert!(told[at..].contains("That merge was undone; nothing was merged."), "{told}");
	// b stays as it was, out of the train; the door's line says why.
	assert_eq!(sh(w.path(1), &["rev-parse", "HEAD"]), b_head);
	assert_eq!(sh(w.path(1), &["status", "--porcelain"]), "");
	assert!(w.t.ctx.threads.current(&w.thread(1)));
	assert_eq!(w.t.ctx.train.place_of(&w.thread(1)), None);
	let verdicts: Vec<String> =
		journal("door").iter().map(|line| line["verdict"].as_str().unwrap().to_owned()).collect();
	assert_eq!(verdicts, ["passed", "passed", "passed", "failed", "passed"]);
	assert!(!train_file().exists());
}

#[tokio::test]
async fn the_train_file_keeps_the_line_for_the_next_service_0751() {
	let w = world(&["a", "b"], |options| options.confirm = Some(allowing()));
	let b_head = sh(w.path(1), &["rev-parse", "HEAD"]);
	w.hold();
	let first = w.first_held(0).await;
	w.finish(1).await.unwrap();
	let file: Value = serde_json::from_str(&fs::read_to_string(train_file()).unwrap()).unwrap();
	assert_eq!(file["version"], 1);
	let cars = file["cars"].as_array().unwrap();
	let titles: Vec<&str> = cars.iter().map(|car| car["title"].as_str().unwrap()).collect();
	assert_eq!(titles, ["demo/a", "demo/b"]);
	assert_eq!(cars[1]["thread"], json!(w.thread(1).with(|t| t.task.as_ref().unwrap().id.clone())));
	assert_eq!(cars[1]["branch"], "feature/b");
	assert_eq!(cars[1]["head"], json!(b_head));
	assert_eq!(cars[1]["door"], "boss");
	// A service started now reads the same line from the file.
	let restarted = MergeTrain::new(Link::to(&w.t.ctx));
	assert_eq!(restarted.place_of(&w.thread(0)), Some(1));
	assert_eq!(restarted.place_of(&w.thread(1)), Some(2));

	w.release();
	first.await.unwrap().unwrap();
	until(|| !train_file().exists()).await;
	assert_eq!(w.trunk_log(), ["b", "a", "init"]);
}

#[test]
fn a_merges_words_become_the_threads_line() {
	assert_eq!(lowered("Merged demo/b into main"), "merged demo/b into main");
	assert_eq!(lowered(""), "");
}
