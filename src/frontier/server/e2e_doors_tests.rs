//! The door of a push (0726) through the real server: git's pre-push hook asks the service's `push` request (a bridge
//! message, 0675) and the project's `verify` task is a stand-in mise whose result the test sets. The door at finish is
//! in `finish_tests.rs`, `tested` in `review_flow_tests.rs`, the hook's own rules in `push_hook.rs`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

use crate::frontier::server::allow::{Answer, Confirm, Confirmation};
use crate::frontier::server::bridge::BridgeService;
use crate::frontier::server::helpers::{TestServer, commit_in, demo_project, sh, with_server};
use crate::frontier::server::mise::tests::{captured_shim, stand_in};
use crate::frontier::server::popups::PopupEnd;
use crate::frontier::server::server::ServerOptions;
use crate::shared::paths::data_dir;
use crate::shared::push_hook::{PushAnswer, PushRequest, PushedRef};
use crate::shared::testing::temp_jocasta;

const NONE: &str = "0000000000000000000000000000000000000000";
const REMOTE: &str = "https://example.org/acme/demo.git";
const DOORS_MISE: &str = "frontier::server::e2e_doors_tests::doors_mise";

/// A stand-in for mise: `run -c verify` counts itself in `ctl/runs` beside the shim and exits with the number in
/// `ctl/exit` (0 when absent). Does nothing in a normal test run.
#[test]
fn doors_mise() {
	stand_in(|args| {
		let ctl = crate::shared::env::var("FAKE_OUT")
			.and_then(|prefix| Path::new(&prefix).parent().map(|dir| dir.join("ctl")))
			.unwrap_or_default();
		if args == "run -c verify" {
			let exit = fs::read_to_string(ctl.join("exit")).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0);
			let runs = fs::read_to_string(ctl.join("runs")).unwrap_or_default();
			fs::write(ctl.join("runs"), format!("{runs}run\n")).expect("the run count");
			return (String::new(), "verify: boom\n".to_owned(), exit);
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

/// What a test works with: the server, the demo project's main checkout, the questions he was asked and the folder
/// of the stand-in's controls.
struct Fixture {
	server: TestServer,
	main: PathBuf,
	asked: Arc<Mutex<Vec<Confirmation>>>,
	ctl: PathBuf,
}

impl Fixture {
	/// What the stand-in's `verify` exits with from now on.
	fn exits(&self, code: i32) {
		fs::write(self.ctl.join("exit"), code.to_string()).unwrap();
	}

	fn runs(&self) -> usize {
		fs::read_to_string(self.ctl.join("runs")).map_or(0, |text| text.lines().count())
	}

	fn asks(&self) -> Vec<Confirmation> {
		self.asked.lock().unwrap_or_else(PoisonError::into_inner).clone()
	}

	fn head(&self) -> String {
		sh(&self.main, &["rev-parse", "HEAD"])
	}

	/// The push the hook sends for `refs` (`(ref, local commit)`, each a new ref) from the main checkout.
	async fn push(&self, refs: &[(&str, &str)]) -> PushAnswer {
		let refs = refs
			.iter()
			.map(|(r#ref, local)| PushedRef {
				r#ref: (*r#ref).to_owned(),
				local: (*local).to_owned(),
				remote: NONE.to_owned(),
			})
			.collect();
		self.push_refs(refs).await
	}

	/// The push the hook sends for `refs` from the main checkout.
	async fn push_refs(&self, refs: Vec<PushedRef>) -> PushAnswer {
		let request = PushRequest { dir: self.main.clone(), remote: REMOTE.to_owned(), refs, pane_key: None };
		BridgeService::push(&*self.server.service, request).await
	}

	/// A push of the checked-out commit to `branch`.
	async fn push_head(&self, branch: &str) -> PushAnswer {
		let head = self.head();
		self.push(&[(&format!("refs/heads/{branch}"), &head)]).await
	}
}

/// The `door` lines of the journal as `(door, verdict)`.
fn door_lines() -> Vec<(String, String)> {
	let text = fs::read_to_string(data_dir().join("journal.jsonl")).unwrap_or_default();
	text.lines()
		.map(|line| serde_json::from_str::<Value>(line).unwrap())
		.filter(|line| line["kind"] == "door")
		.map(|line| (line["door"].as_str().unwrap().to_owned(), line["verdict"].as_str().unwrap().to_owned()))
		.collect()
}

fn pair(door: &str, verdict: &str) -> (String, String) {
	(door.to_owned(), verdict.to_owned())
}

/// A server over the demo project with the stand-in `verify`, whose Allow box answers `allow` (and keeps its questions).
async fn with_doors<F, Fut>(allow: bool, run: F)
where
	F: FnOnce(Fixture) -> Fut,
	Fut: Future<Output = ()>,
{
	let j = temp_jocasta();
	let project = demo_project(j.root(), "demo").await;
	let shims = j.root().join("fake-mise");
	let ctl = shims.join("ctl");
	fs::create_dir_all(&ctl).unwrap();
	let shim = captured_shim(&shims, "mise", DOORS_MISE);
	let asked = Arc::new(Mutex::new(Vec::new()));
	let record = Arc::clone(&asked);
	let confirm: Confirm = Arc::new(move |ask, _| {
		record.lock().unwrap_or_else(PoisonError::into_inner).push(ask);
		Box::pin(async move { Ok(Answer { allow, how: PopupEnd::Answered }) })
	});
	let options = ServerOptions {
		confirm: Some(confirm),
		mise: Some(Some(vec![shim.display().to_string()])),
		..ServerOptions::default()
	};
	with_server(options, |server| async move {
		run(Fixture { server, main: project.main_path, asked, ctl }).await;
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_of_a_failing_tree_to_any_branch_is_refused_with_the_gate_lines_asks_one_untested_box_and_is_journaled_0726()
 {
	with_doors(false, |f| async move {
		f.exits(1);
		let sha: String = f.head().chars().take(7).collect();
		let refused = f.push_head("feature/x").await;
		assert!(!refused.allow);
		let reason = refused.reason.unwrap();
		assert!(
			reason.starts_with(&format!("not pushed: the checks fail on feature/x at {sha}:\nchecks: FAIL (tree ")),
			"{reason}"
		);
		assert!(reason.contains("FAIL  verify"), "{reason}");
		let asks = f.asks();
		assert_eq!(asks.len(), 1);
		assert_eq!(asks[0].message, "Push untested feature/x in demo?");
		assert!(asks[0].detail.contains("asks to push feature/x"), "{}", asks[0].detail);
		assert!(asks[0].detail.contains("FAIL  verify"), "{}", asks[0].detail);
		assert!(!asks[0].detail.contains("secret"));
		assert_eq!(door_lines(), [pair("push", "failed")]);
		let line: Value = fs::read_to_string(data_dir().join("journal.jsonl"))
			.unwrap()
			.lines()
			.map(|line| serde_json::from_str::<Value>(line).unwrap())
			.find(|line| line["kind"] == "door")
			.unwrap();
		assert_eq!(line["tree"], sh(&f.main, &["rev-parse", "HEAD^{tree}"]));
		assert_eq!(line["verdict"], "failed");
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_of_a_passing_tree_passes_unasked_and_the_check_runs_once_for_the_tree_0726() {
	with_doors(false, |f| async move {
		assert_eq!(f.push_head("feature/x").await, PushAnswer { allow: true, reason: None });
		assert_eq!(f.push_head("feature/y").await, PushAnswer { allow: true, reason: None });
		assert!(f.asks().is_empty());
		assert_eq!(f.runs(), 1, "the second push of the tree answers from the store");
		assert_eq!(door_lines(), [pair("push", "passed"), pair("push", "passed")]);
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn his_allow_at_the_door_lets_the_untested_push_through_and_is_journaled_overridden_0726() {
	with_doors(true, |f| async move {
		f.exits(1);
		assert_eq!(f.push_head("feature/x").await, PushAnswer { allow: true, reason: None });
		assert_eq!(f.asks().len(), 1);
		assert_eq!(f.asks()[0].message, "Push untested feature/x in demo?");
		assert_eq!(door_lines(), [pair("push", "overridden")]);
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deny_is_remembered_for_the_tree_the_same_tree_asks_once_and_a_new_commit_asks_again_0726() {
	with_doors(false, |f| async move {
		f.exits(1);
		let first = f.push_head("feature/x").await.reason.unwrap();
		assert!(first.contains("He chose Deny; nothing was pushed."), "{first}");
		let second = f.push_head("feature/y").await.reason.unwrap();
		assert!(second.starts_with("not pushed: the checks fail on feature/y at "), "{second}");
		assert!(!second.contains("He chose Deny"), "{second}");
		assert_eq!(f.asks().len(), 1);
		commit_in(&f.main, "demo\nA line.\n", "Add a line");
		assert!(!f.push_head("feature/x").await.allow);
		assert_eq!(f.asks().len(), 2);
		assert_eq!(f.runs(), 2, "one run per tree");
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_that_isnt_checked_out_and_has_no_result_is_refused_with_how_to_get_one_0726() {
	with_doors(false, |f| async move {
		let earlier = f.head();
		commit_in(&f.main, "demo\nA line.\n", "Add a line");
		let sha: String = earlier.chars().take(7).collect();
		let refused = f.push(&[("refs/heads/old", &earlier)]).await;
		assert_eq!(
			refused.reason.unwrap(),
			format!(
				"not pushed: old at {sha} has no passing check on record. Check that commit out clean and push again; Jocasta runs the checks at the push.\nHe chose Deny; nothing was pushed."
			)
		);
		assert_eq!(f.runs(), 0);
		assert_eq!(door_lines(), [pair("push", "untested")]);
		// Once it is the tree checked out, the push runs its checks and passes.
		sh(&f.main, &["checkout", "-q", "--detach", &earlier]);
		assert!(f.push(&[("refs/heads/old", &earlier)]).await.allow);
		assert_eq!(f.runs(), 1);
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tag_meets_the_door_a_deletion_does_not_and_the_door_comes_before_the_protected_branch_question_0726() {
	with_doors(true, |f| async move {
		let head = f.head();
		// A deletion has no tree: nothing to check, nothing asked.
		let gone = PushedRef { r#ref: "refs/heads/old".to_owned(), local: NONE.to_owned(), remote: head.clone() };
		let deleted = f.push_refs(vec![gone]).await;
		assert_eq!(deleted, PushAnswer { allow: true, reason: None });
		assert!(f.asks().is_empty());
		assert!(door_lines().is_empty());

		f.exits(1);
		assert!(f.push(&[("refs/tags/v1", &head)]).await.allow, "his Allow at the door lets the tag through");
		assert_eq!(f.asks()[0].message, "Push untested refs/tags/v1 in demo?");

		// A protected branch: the door's box first (failing tree), then the repo's own question.
		assert!(f.push_head("main").await.allow);
		let messages: Vec<String> = f.asks().into_iter().map(|ask| ask.message).collect();
		assert_eq!(messages[1..], ["Push untested main in demo?", "Push to main in demo?"]);
		assert_eq!(door_lines(), [pair("push", "overridden"), pair("push", "overridden")]);
	})
	.await;
}

/// Commits `files` on a new branch of the main checkout, leaving trunk where it was.
fn commit_on_branch(f: &Fixture, branch: &str, files: &[(&str, &str)]) {
	sh(&f.main, &["checkout", "-q", "-b", branch]);
	for (file, text) in files {
		let path = f.main.join(file);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, text).unwrap();
	}
	sh(&f.main, &["add", "."]);
	sh(&f.main, &["commit", "-qm", "Add files"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_in_what_a_push_brings_is_refused_before_the_checks_with_no_box_and_no_override_0727() {
	with_doors(true, |f| async move {
		let key = format!("AKI{}", "AIOSFODNN7EXAMPLE");
		commit_on_branch(&f, "feature/leak", &[("notes.txt", "one\n"), ("leak.txt", &format!("key = {key}\n"))]);
		let refused = f.push_head("feature/leak").await;
		assert!(!refused.allow);
		assert_eq!(
			refused.reason.unwrap(),
			"not pushed: a secret is in the diff (leak.txt:1). Remove it and commit again."
		);
		// A protected branch meets it before its own question, and an Allow that was given changes nothing.
		assert!(!f.push_head("main").await.allow);
		assert!(f.asks().is_empty());
		assert_eq!(f.runs(), 0, "before the checks");
		assert_eq!(door_lines(), [pair("push", "secret"), pair("push", "secret")]);
		let journal = fs::read_to_string(data_dir().join("journal.jsonl")).unwrap();
		assert!(!journal.contains(&key), "the place is journaled, never the value");
		// Removed and committed again, the same branch crosses.
		sh(&f.main, &["rm", "-q", "leak.txt"]);
		sh(&f.main, &["commit", "-qm", "Remove it"]);
		assert!(f.push_head("feature/leak").await.allow);
	})
	.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_push_can_do_joins_the_untested_box_0727() {
	with_doors(false, |f| async move {
		f.exits(1);
		commit_on_branch(&f, "feature/agents", &[("AGENTS.md", "Do things.\n"), (".github/workflows/ci.yml", "on: push\n")]);
		assert!(!f.push_head("feature/agents").await.allow);
		let asks = f.asks();
		assert_eq!(asks.len(), 1);
		assert!(
			asks[0].detail.ends_with(
				"\nWhat this change can do:\nInstructions for agents: AGENTS.md\nRuns on its own: .github/workflows/ci.yml\nChecks changed: .github/workflows/ci.yml"
			),
			"{}",
			asks[0].detail
		);
	})
	.await;
}
