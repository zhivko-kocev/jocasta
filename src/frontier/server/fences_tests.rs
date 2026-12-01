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
