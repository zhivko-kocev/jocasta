use super::*;
use crate::frontier::server::context::{Link, test_context};
use crate::shared::paths::data_dir;
use crate::shared::testing::temp_jocasta;

#[test]
fn how_a_thread_was_launched_is_kept_in_its_folder_and_read_back_for_the_board_and_the_page() {
	let _jocasta = temp_jocasta();
	assert_eq!(fence_label("p1", "t1"), None, "nothing is said before a launch");
	let dir = task_dir("p1", "t1");
	write_launched(&dir, &Launched { fence: "fenced".to_owned(), unit: Some("jocasta-t1".to_owned()) }).unwrap();
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("fenced"));
	write_launched(&dir, &Launched { fence: "open".to_owned(), unit: None }).unwrap();
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("open"));
	assert_eq!(std::fs::read_to_string(dir.join(FENCE_FILE)).unwrap(), "{\"fence\":\"open\"}\n");
}

#[test]
fn a_thread_without_a_scope_shows_no_memory() {
	let _jocasta = temp_jocasta();
	let fences = Fences::default();
	assert_eq!(fences.memory_gb("p1", "t1"), None, "no launch yet");
	write_launched(&task_dir("p1", "t1"), &Launched { fence: "open".to_owned(), unit: None }).unwrap();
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
	let spot = Spot { project: &project, worktree: &worktree, task: Some("t1"), title: "Readme line" };
	let command = vec!["omp".to_owned(), "--continue".to_owned()];
	// As in the service, whose bridge listens: a thread folder too deep for a Unix socket puts it beside the bridge.
	#[cfg(unix)]
	t.ctx
		.bridge
		.pretend_address(crate::shared::bridge_wire::bridge_address(1).replace("bridge-1", "bridge-fence-test"));
	let argv = fences.wrap(&Link::to(&t.ctx), &spot, command.clone());
	assert_eq!(argv[..6], ["systemd-run", "--user", "--scope", "--quiet", "--unit", "jocasta-t1"]);
	assert!(argv.ends_with(&command), "the pane's own command runs last: {argv:?}");
	let launched = read_launched(&task_dir("p1", "t1")).expect("fence.json");
	assert_eq!(launched.unit.as_deref(), Some("jocasta-t1"));
	let inner = &argv[argv.iter().position(|word| word == "--").unwrap() + 1..];
	if cfg!(target_os = "linux") {
		assert_eq!(inner[0], "bwrap", "{argv:?}");
		assert!(inner.iter().any(|word| word == "--unshare-net"), "{argv:?}");
		assert!(inner.iter().any(|word| *word == worktree.display().to_string()), "the worktree is bound: {argv:?}");
		assert_eq!(launched.fence, "fenced");
	} else {
		// The fence's proxy is Linux only: elsewhere the pane runs open, in its scope.
		assert_eq!(inner, command);
		assert_eq!(launched.fence, "open");
	}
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
	let spot = Spot { project: &project, worktree: &worktree, task: Some("t1"), title: "Readme line" };
	let command = vec!["omp".to_owned(), "--continue".to_owned()];
	assert_eq!(fences.wrap(&Link::to(&t.ctx), &spot, command.clone()), command);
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
