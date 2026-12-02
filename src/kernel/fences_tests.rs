use super::*;
use crate::kernel::context::{Link, test_context};
use crate::shared::paths::data_dir;
use crate::shared::testing::temp_jocasta;

#[test]
fn how_a_thread_was_launched_is_kept_in_its_folder_and_read_back_for_the_board_and_the_page() {
	let _jocasta = temp_jocasta();
	assert_eq!(fence_label("p1", "t1"), None, "nothing is said before a launch");
	let dir = task_dir("p1", "t1");
	let unit = Some("jocasta-t1".to_owned());
	write_launched(&dir, &Launched { fence: "fenced".to_owned(), unit, class: None }).unwrap();
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("fenced"));
	write_launched(&dir, &Launched { fence: "open".to_owned(), unit: None, class: None }).unwrap();
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("open"));
	assert_eq!(std::fs::read_to_string(dir.join(FENCE_FILE)).unwrap(), "{\"fence\":\"open\"}\n");
}

#[test]
fn a_thread_without_a_scope_shows_no_memory() {
	let _jocasta = temp_jocasta();
	let fences = Fences::default();
	assert_eq!(fences.memory_gb("p1", "t1"), None, "no launch yet");
	write_launched(&task_dir("p1", "t1"), &Launched { fence: "open".to_owned(), unit: None, class: None }).unwrap();
	assert_eq!(fences.memory_gb("p1", "t1"), None, "no scope");
}

#[tokio::test]
async fn a_thread_pane_runs_in_its_scope_fenced_on_linux_and_its_fence_json_says_so() {
	let t = test_context(|_| {});
	let fences = Fences { fixed: Some((true, true)), ..Fences::default() };
	let main_path = data_dir().join("demo");
	let worktree = data_dir().join("demo.wt").join("readme-line");
	std::fs::create_dir_all(&worktree).unwrap();
	let project = Project {
		id: "p1".to_owned(),
		identity: String::new(),
		name: "demo".to_owned(),
		main_path,
		git: true,
		paths: Vec::new(),
	};
	let spot = Spot { project: &project, worktree: &worktree, task: Some("t1"), title: "Readme line", outside: false };
	let command = vec!["omp".to_owned(), "--continue".to_owned()];
	// As in the service, whose bridge listens: a thread folder too deep for a Unix socket puts it beside the bridge.
	#[cfg(unix)]
	t.ctx
		.bridge
		.pretend_address(crate::kernel::bridge_wire::bridge_address(1).replace("bridge-1", "bridge-fence-test"));
	let argv = fences.wrap(&Link::to(&t.ctx), &spot, command.clone()).await;
	assert_eq!(argv[..6], ["systemd-run", "--user", "--scope", "--quiet", "--unit", "jocasta-t1"]);
	assert!(argv.ends_with(&command), "the pane's own command runs last: {argv:?}");
	let launched = read_launched(&task_dir("p1", "t1")).expect("fence.json");
	assert_eq!(launched.unit.as_deref(), Some("jocasta-t1"));
	let inner = &argv[argv.iter().position(|word| word == "--").unwrap() + 1..];
	// The fence's proxy listens on a Unix socket (`Egress::fence`): where the system can fence (fixed here, probed as
	// Linux only in the service) the pane is fenced on any Unix.
	if cfg!(unix) {
		assert_eq!(inner[0], "bwrap", "{argv:?}");
		assert!(inner.iter().any(|word| word == "--unshare-net"), "{argv:?}");
		assert!(inner.iter().any(|word| *word == worktree.display().to_string()), "the worktree is bound: {argv:?}");
		assert_eq!(launched.fence, "fenced");
		assert_eq!(launched.class, Some(ThreadClass::of(false, true)), "a plain fenced thread is `list`");
	} else {
		// Windows has no proxy socket: the pane runs open, in its scope.
		assert_eq!(inner, command);
		assert_eq!(launched.fence, "open");
	}
}

#[test]
fn a_threads_class_follows_its_kind_and_says_its_three_facts() {
	let plain = TaskRecord::default();
	let review = TaskRecord {
		pr: Some(
			serde_json::from_value(serde_json::json!({
				"platform": "github", "url": "https://github.com/acme/app/pull/7", "number": 7, "repo": "acme/app",
				"title": "Add a thing", "author": "client-a", "baseBranch": "main", "headSha": "1111111",
				"baseSha": "2222222", "ci": "passing", "threads": 0
			}))
			.unwrap(),
		),
		..TaskRecord::default()
	};
	assert!(outside_by_kind("Fix CI: verify on main", Some(&plain)), "a Fix CI thread reads a CI log");
	assert!(outside_by_kind("Review PR #7", Some(&review)), "a review thread reads a pull request");
	assert!(!outside_by_kind("Readme line", Some(&plain)) && !outside_by_kind("Readme line", None));
	assert_eq!(ThreadClass::of(false, false).said(), "logins · open");
	assert_eq!(ThreadClass::of(false, true).said(), "logins · list");
	assert_eq!(ThreadClass::of(true, true).said(), "outside · logins · model");
	assert_eq!(ThreadClass::of(true, false).said(), "outside · logins · open");
	assert!(ThreadClass::of(true, false).exposed(), "outside text, his logins and an open network");
	assert!(!ThreadClass::of(true, true).exposed() && !ThreadClass::of(false, false).exposed());
	let json = serde_json::to_string(&ThreadClass::of(true, true)).unwrap();
	assert_eq!(json, r#"{"outside":true,"logins":true,"network":"model"}"#);
	assert_eq!(
		exposed_line("Review PR #7"),
		"Review PR #7 reads outside text with your logins and an open network; the fence can't run here."
	);
}

#[tokio::test]
async fn a_review_thread_that_runs_open_is_exposed_and_stays_outside_across_a_relaunch() {
	let t = test_context(|_| {});
	let worktree = data_dir().join("demo.wt").join("review");
	std::fs::create_dir_all(&worktree).unwrap();
	let project = Project {
		id: "p1".to_owned(),
		identity: String::new(),
		name: "demo".to_owned(),
		main_path: data_dir().join("demo"),
		git: true,
		paths: Vec::new(),
	};
	let link = Link::to(&t.ctx);
	// No fence on this system (the tests' Fences): the launch goes on, open.
	let review =
		Spot { project: &project, worktree: &worktree, task: Some("t1"), title: "Review PR #7", outside: true };
	let argv = t.ctx.fences.wrap(&link, &review, vec!["omp".to_owned()]).await;
	assert_eq!(argv, ["omp"]);
	let class = t.ctx.fences.class("p1", "t1").expect("decided at launch");
	assert_eq!(class, ThreadClass::of(true, false));
	assert!(class.exposed());
	assert_eq!(class_label("p1", "t1").as_deref(), Some("outside · logins · open"));
	// A plain thread handed a CI log is outside from then on; a relaunch keeps it.
	let plain = Spot { task: Some("t2"), title: "Readme line", outside: false, ..review };
	t.ctx.fences.wrap(&link, &plain, vec!["omp".to_owned()]).await;
	assert_eq!(t.ctx.fences.class("p1", "t2"), Some(ThreadClass::of(false, false)));
	assert_eq!(t.ctx.fences.handed_outside("p1", "t2"), ThreadClass::of(true, false));
	t.ctx.fences.wrap(&link, &plain, vec!["omp".to_owned()]).await;
	assert_eq!(read_launched(&task_dir("p1", "t2")).unwrap().class, Some(ThreadClass::of(true, false)));
}

#[tokio::test]
async fn a_fenced_thread_handed_outside_text_reaches_only_the_model_hosts_from_then_on() {
	let t = test_context(|_| {});
	let dir = task_dir("p1", "t1");
	let launched = Launched { fence: "fenced".to_owned(), unit: None, class: Some(ThreadClass::of(false, true)) };
	write_launched(&dir, &launched).unwrap();
	let hooks = Hooks {
		link: Link::to(&t.ctx),
		project: "p1".to_owned(),
		task: "t1".to_owned(),
		title: "Readme line".to_owned(),
	};
	assert!(!hooks.model_only(), "a fenced thread of class `list`");
	assert_eq!(t.ctx.fences.handed_outside("p1", "t1"), ThreadClass::of(true, true));
	assert!(hooks.model_only(), "the proxy reads the class at its next connection");
	let kept = read_launched(&dir).unwrap();
	assert_eq!((kept.fence.as_str(), kept.class), ("fenced", Some(ThreadClass::of(true, true))));
	assert_eq!(class_label("p1", "t1").as_deref(), Some("outside · logins · model"));
}

/// An environment variable set in the test overlay until it drops.
struct Var(&'static str, Option<Option<String>>);

impl Var {
	fn set(name: &'static str, value: Option<&str>) -> Self {
		Self(name, crate::shared::env::overlay::set(name, value.map(str::to_owned)))
	}
}

impl Drop for Var {
	fn drop(&mut self) {
		crate::shared::env::overlay::restore(self.0, self.1.take());
	}
}

/// Today's log, as the service wrote it.
fn logged() -> String {
	std::fs::read_dir(crate::shared::log::logs_dir())
		.map(|entries| entries.filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok()).collect())
		.unwrap_or_default()
}

#[tokio::test]
async fn bench_fence_off_in_a_sandbox_starts_thread_panes_open_where_the_fence_would_run() {
	let t = test_context(|_| {});
	let _off = Var::set(BENCH_FENCE, Some("off"));
	let fences = Fences { fixed: Some((true, false)), ..Fences::default() };
	let worktree = data_dir().join("demo.wt").join("readme-line");
	std::fs::create_dir_all(&worktree).unwrap();
	let project = Project {
		id: "p1".to_owned(),
		identity: String::new(),
		name: "demo".to_owned(),
		main_path: data_dir().join("demo"),
		git: true,
		paths: Vec::new(),
	};
	let spot = Spot { project: &project, worktree: &worktree, task: Some("t1"), title: "Readme line", outside: false };
	let command = vec!["omp".to_owned(), "--continue".to_owned()];
	assert_eq!(fences.wrap(&Link::to(&t.ctx), &spot, command.clone()).await, command);
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("open"));
	let log = logged();
	assert!(
		log.contains("INFO [fence] JOCASTA_BENCH_FENCE=off: thread panes start without the fence in the sandbox"),
		"{log}"
	);
}

// macOS's default data folder hangs off the real home, which a test never writes to.
#[cfg(not(target_os = "macos"))]
#[test]
fn bench_fence_off_with_the_default_data_folder_is_ignored_and_the_log_says_so() {
	let mut jocasta = temp_jocasta();
	let root = jocasta.root().display().to_string();
	jocasta.set_var("XDG_DATA_HOME", Some(&root));
	jocasta.set_var("LOCALAPPDATA", Some(&root));
	jocasta.set_var("JOCASTA_DATA_DIR", Some(&default_data_dir().display().to_string()));
	jocasta.set_var(BENCH_FENCE, Some("off"));
	assert!(!Fences::default().bench_open);
	let log = logged();
	assert!(
		log.contains(
			"WARN [fence] JOCASTA_BENCH_FENCE=off is ignored: it is read only with JOCASTA_DATA_DIR set to a folder other than"
		),
		"{log}"
	);
}

#[test]
fn bench_fence_is_read_only_as_off_and_only_outside_the_default_data_folder() {
	let default = Path::new("/home/acme/.local/share/jocasta/data");
	assert_eq!(bench_fence(None, Some(Path::new("/tmp/bench/data")), default), (false, None));
	assert!(bench_fence(Some("off"), Some(Path::new("/tmp/bench/data")), default).0);
	assert!(!bench_fence(Some("off"), None, default).0, "JOCASTA_DATA_DIR unset is the default folder");
	assert!(!bench_fence(Some("off"), Some(default), default).0);
	let (off, line) = bench_fence(Some("on"), Some(Path::new("/tmp/bench/data")), default);
	assert!(!off);
	assert_eq!(line.unwrap().1, "JOCASTA_BENCH_FENCE=on is ignored: only off is read");
}

#[tokio::test]
async fn a_fenced_thread_the_broker_serves_runs_from_its_own_agent_folder_holds_no_logins_and_reaches_the_gateway() {
	let t = test_context(|_| {});
	let fences = Fences { fixed: Some((true, false)), ..Fences::default() };
	let port = crate::kernel::broker::fake_gateway(std::time::Duration::ZERO).await;
	t.ctx.broker.pretend(port, &["anthropic"]);
	#[cfg(unix)]
	t.ctx
		.bridge
		.pretend_address(crate::kernel::bridge_wire::bridge_address(1).replace("bridge-1", "bridge-broker-test"));
	let worktree = data_dir().join("demo.wt").join("readme-line");
	std::fs::create_dir_all(&worktree).unwrap();
	let project = Project {
		id: "p1".to_owned(),
		identity: String::new(),
		name: "demo".to_owned(),
		main_path: data_dir().join("demo"),
		git: true,
		paths: Vec::new(),
	};
	let spot = Spot { project: &project, worktree: &worktree, task: Some("t1"), title: "Readme line", outside: false };
	let argv = fences.wrap(&Link::to(&t.ctx), &spot, vec!["omp".to_owned()]).await;
	if !cfg!(unix) {
		return;
	}
	let own = task_dir("p1", "t1").join(crate::kernel::broker::AGENT_DIR).display().to_string();
	let at = argv.iter().position(|word| word == "--setenv").expect("the agent folder is named");
	assert_eq!(argv[at + 1..at + 3], [crate::kernel::fence::AGENT_DIR_ENV.to_owned(), own]);
	let his = omp_agent_dir(None).display().to_string();
	assert!(!argv.windows(3).any(|w| w[0] == "--bind" && w[1] == his), "his agent folder isn't bound: {argv:?}");
	let class = read_launched(&task_dir("p1", "t1")).unwrap().class.unwrap();
	assert_eq!(class, ThreadClass { logins: false, ..ThreadClass::of(false, true) });
	assert_eq!(class.said(), "list");
	let hooks = Hooks {
		link: Link::to(&t.ctx),
		project: "p1".to_owned(),
		task: "t1".to_owned(),
		title: "Readme line".to_owned(),
	};
	assert_eq!(hooks.gateway(), Some(port), "a served thread reaches the gateway");
	let other = Hooks { task: "t2".to_owned(), ..hooks };
	assert_eq!(other.gateway(), None, "a thread the broker doesn't serve has no way to it");
}
