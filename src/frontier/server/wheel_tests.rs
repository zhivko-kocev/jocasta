//! Tests of `wheel.rs` (0759): a pause asked while the thread works takes effect at its turn end and holds every prompt;
//! the CLI words ask first; the bench device gets the worktree and the brief; the resume journals his edits and tells
//! the agent which files are his.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::*;
use crate::frontier::server::surface::AgentState;
use crate::frontier::server::thread::{is_paused, phase};
use crate::frontier::server::thread_lifecycle::StateSource;
use crate::frontier::server::tools::Tools;
use crate::frontier::server::turns::tests::world;
use crate::frontier::server::turns::{kept, tree_of};
use crate::frontier::server::why::thread_why;
use crate::shared::platform::platform_file;

fn args(value: Value) -> Map<String, Value> {
	let Value::Object(map) = value else { unreachable!("an object") };
	map
}

#[test]
fn the_bench_device_gets_the_worktree_and_the_threads_brief() {
	let command = ["acme".to_owned(), "bench".to_owned()];
	assert_eq!(
		bench_argv(&command, Path::new("/w/demo.wt/work"), Some("t-1")),
		["acme", "bench", "/w/demo.wt/work", "--brief", "thread-t-1"]
	);
	// A thread with no task record has no brief.
	assert_eq!(bench_argv(&command, Path::new("/w/x"), None), ["acme", "bench", "/w/x"]);
}

#[tokio::test]
async fn a_pause_asked_while_it_works_takes_effect_at_its_turn_end_and_holds_every_prompt() {
	let w = world(true);
	let c = &w.t.ctx;
	w.thread.with(|t| t.state = AgentState::Working);
	assert_eq!(pause(c, &w.thread).await.unwrap(), "demo/Work is paused at its turn end; its worktree is yours then.");
	assert!(!w.thread.with(|t| is_paused(t)));
	assert!(!c.bridge.holds().contains("p_1"));
	// The turn ends with a change and a commit: its tree is kept, and the end's own work (the report steer, the
	// review) waits.
	fs::write(w.path.join("a.txt"), "one\n").unwrap();
	c.lifecycle.state_changed("p_1", AgentState::Idle, StateSource::Surface);
	c.lifecycle.settled().await;
	assert!(w.thread.with(|t| is_paused(t)));
	assert_eq!(w.thread.with(|t| phase(t)), "paused");
	assert!(c.bridge.holds().contains("p_1"));
	assert_eq!(kept(&w.path, &w.id()).await, [1]);
	let paused = w.journal("paused");
	assert_eq!(paused.len(), 1);
	assert_eq!(json!(tree_of(&w.path, &w.id(), 1).await), paused[0]["tree"]);
	assert!(w.typed().is_empty(), "{:?}", w.typed());
	// Nothing is typed into it while paused: the bridge refuses, and `thread send` says how to resume.
	let refused = c.bridge.prompt("p_1", c.bridge.seal("Go on."), Deliver::Steer).await.unwrap_err().to_string();
	assert!(refused.contains("is paused while you edit its worktree"), "{refused}");
	let tools = Tools::new(c.clone());
	let send = tools.cli("thread send", &args(json!({ "thread": "Work", "text": "Go." }))).await.unwrap_err();
	assert_eq!(
		send.to_string(),
		"demo/Work is paused while you edit its worktree; resume it first (Ctrl+B Alt+W on its tab, or jocasta thread resume Work)."
	);
	assert!(w.typed().is_empty());
	assert_eq!(
		thread_why(c, "Work").unwrap(),
		"demo/Work: paused\npaused: you have the wheel\nTo move it: Ctrl+B Alt+W on its tab, or jocasta thread resume Work"
	);
}

#[tokio::test]
async fn a_resume_journals_his_edits_and_tells_the_agent_which_files_are_his() {
	let w = world(true);
	let c = &w.t.ctx;
	// Idle: paused at once.
	assert_eq!(
		pause(c, &w.thread).await.unwrap(),
		"Paused demo/Work: its worktree is yours. When you're done, Ctrl+B Alt+W on its tab, or jocasta thread resume Work."
	);
	assert!(c.bridge.holds().contains("p_1"));
	assert_eq!(
		pause(c, &w.thread).await.unwrap_err().to_string(),
		"Pause: demo/Work is paused already; Ctrl+B Alt+W on its tab, or jocasta thread resume Work."
	);
	// He edits by hand.
	fs::write(w.path.join("README.md"), "demo\nmine\n").unwrap();
	fs::write(w.path.join("b.txt"), "x\ny\n").unwrap();
	assert_eq!(resume(c, &w.thread).await.unwrap(), "Resumed demo/Work; told it the 2 files you edited.");
	assert!(!c.bridge.holds().contains("p_1"));
	assert_eq!(w.thread.with(|t| t.wheel.clone()), None);
	let by_hand = w.journal("by_hand");
	assert_eq!(by_hand.len(), 1);
	assert_eq!((&by_hand[0]["files"], &by_hand[0]["added"], &by_hand[0]["deleted"]), (&json!(2), &json!(3), &json!(0)));
	assert_eq!(
		w.typed(),
		["He edited these files by hand while you were paused: README.md, b.txt. Re-read them; don't undo his lines."]
	);
	assert_eq!(resume(c, &w.thread).await.unwrap_err().to_string(), "Resume: demo/Work isn't paused.");
}

#[tokio::test]
async fn a_resume_with_nothing_changed_tells_nothing_and_one_before_the_turn_end_only_cancels() {
	let w = world(true);
	let c = &w.t.ctx;
	pause(c, &w.thread).await.unwrap();
	assert_eq!(resume(c, &w.thread).await.unwrap(), "Resumed demo/Work; you changed nothing.");
	assert_eq!(w.journal("by_hand")[0]["files"], 0);
	assert!(w.typed().is_empty());
	w.thread.with(|t| t.state = AgentState::Working);
	pause(c, &w.thread).await.unwrap();
	assert_eq!(resume(c, &w.thread).await.unwrap(), "demo/Work wasn't paused yet; its pause is cancelled.");
	assert_eq!(w.thread.with(|t| t.wheel.clone()), None);
	// Outside its task phase it isn't paused.
	w.thread.with(|t| t.phase = Phase::Review);
	assert_eq!(
		pause(c, &w.thread).await.unwrap_err().to_string(),
		"Pause: demo/Work is in its review, handoff or finish; pause it when it is back on its task."
	);
}

#[tokio::test]
async fn the_cli_words_ask_his_allow_first() {
	{
		let denied = world(false);
		let tools = Tools::new(denied.t.ctx.clone());
		let said = tools.cli("thread pause", &args(json!({ "thread": "Work" }))).await.unwrap_err().to_string();
		assert!(said.contains("nothing was paused"), "{said}");
		assert_eq!(denied.thread.with(|t| t.wheel.clone()), None);
	}
	let w = world(true);
	let tools = Tools::new(w.t.ctx.clone());
	tools.cli("thread pause", &args(json!({ "thread": "Work" }))).await.unwrap();
	tools.cli("thread resume", &args(json!({ "thread": "Work" }))).await.unwrap();
	let asked: Vec<String> = w.asked.lock().unwrap().iter().map(|ask| ask.message.clone()).collect();
	assert_eq!(asked, ["Pause demo/Work?", "Resume demo/Work?"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_pause_starts_the_bench_device_on_the_worktree_and_its_brief() {
	let w = world(true);
	let out = w.path.parent().unwrap().join("bench-args");
	let script = w.path.parent().unwrap().join("bench.sh");
	fs::write(&script, format!("printf '%s ' \"$@\" > '{}'\n", out.display())).unwrap();
	let file = json!({
		"version": 1,
		"platform": "acme",
		"devices": { "bench": { "command": ["sh", script.display().to_string()] } }
	});
	fs::write(platform_file(), file.to_string()).unwrap();
	pause(&w.t.ctx, &w.thread).await.unwrap();
	let end = Instant::now() + Duration::from_secs(10);
	let mut said = String::new();
	while said.is_empty() && Instant::now() < end {
		tokio::time::sleep(Duration::from_millis(50)).await;
		said = fs::read_to_string(&out).unwrap_or_default();
	}
	assert_eq!(said.trim_end(), format!("{} --brief thread-{}", w.path.display(), w.id()));
}
