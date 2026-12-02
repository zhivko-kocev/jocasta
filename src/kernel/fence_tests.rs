use std::fs;

use super::*;
use crate::shared::testing::temp_dir;

fn argv_of(inside: &[&str]) -> (crate::shared::testing::TempDir, Places, Vec<String>) {
	let root = temp_dir("fence");
	let home = root.path().join("home");
	for dir in [".cache", ".cargo", ".ssh", ".config/gh", ".local/share/mise", "bridge"] {
		fs::create_dir_all(home.join(dir)).unwrap();
	}
	fs::write(home.join(".netrc"), "machine x").unwrap();
	let places = Places {
		home: home.clone(),
		worktree: root.path().join("wt"),
		git_dir: root.path().join("main/.git"),
		thread_dir: root.path().join("thread"),
		agent_dir: home.join(".omp/agent"),
		agent_run: home.join(".omp/run"),
		served: None,
		bridge_dir: Some(home.join("bridge")),
		runtime_dir: Some(root.path().join("run")),
	};
	let inside: Vec<String> = inside.iter().map(|word| (*word).to_owned()).collect();
	let argv = bwrap_argv(&places, &inside);
	(root, places, argv)
}

/// The words of `argv` that follow each occurrence of `flag`, `n` at a time.
fn after<'a>(argv: &'a [String], flag: &str, n: usize) -> Vec<&'a [String]> {
	argv.iter().enumerate().filter(|(_, word)| *word == flag).map(|(at, _)| &argv[at + 1..at + 1 + n]).collect()
}

#[test]
fn the_sandbox_has_a_private_network_and_process_space_and_a_read_only_root_with_a_fresh_tmp() {
	let (_root, _places, argv) = argv_of(&["jocasta", "fence-bridge"]);
	assert_eq!(
		argv[..13],
		[
			"bwrap",
			"--unshare-net",
			"--unshare-pid",
			"--die-with-parent",
			"--ro-bind",
			"/",
			"/",
			"--dev",
			"/dev",
			"--proc",
			"/proc",
			"--tmpfs",
			"/tmp"
		]
	);
	let dash = argv.iter().position(|word| word == "--").unwrap();
	assert_eq!(argv[dash + 1..], ["jocasta", "fence-bridge"]);
}

#[test]
fn only_the_threads_own_folders_and_the_caches_that_exist_are_bound_for_writing() {
	let (_root, places, argv) = argv_of(&[]);
	let bound: Vec<String> = after(&argv, "--bind", 2).iter().map(|pair| pair[0].clone()).collect();
	let home = &places.home;
	let expect: Vec<String> = [
		places.worktree.clone(),
		places.git_dir.clone(),
		places.agent_dir.clone(),
		home.join("bridge"),
		home.join(".cache"),
		home.join(".cargo"),
		home.join(".local/share/mise"),
	]
	.iter()
	.map(|path| path.display().to_string())
	.collect();
	assert_eq!(bound, expect, "no .rustup, .bun, .npm or state folder: they don't exist");
	for pair in after(&argv, "--bind", 2) {
		assert_eq!(pair[0], pair[1], "bound at the same path");
	}
	let thread = places.thread_dir.display().to_string();
	assert!(after(&argv, "--ro-bind", 2).contains(&[thread.clone(), thread].as_slice()), "its own folder is read-only");
}

#[test]
fn each_secret_folder_that_exists_is_blanked_and_an_existing_credential_file_is_replaced_by_an_empty_one() {
	let (_root, places, argv) = argv_of(&[]);
	let tmpfs: Vec<&str> = after(&argv, "--tmpfs", 1).iter().map(|one| one[0].as_str()).collect();
	let under = |name: &str| places.home.join(name).display().to_string();
	assert!(tmpfs.contains(&under(".ssh").as_str()));
	assert!(tmpfs.contains(&under(".config/gh").as_str()));
	assert!(!tmpfs.iter().any(|path| path.ends_with(".gnupg") || path.ends_with(".aws")), "absent folders are skipped");
	assert!(tmpfs.contains(&"/tmp"));
	let runtime = places.runtime_dir.as_ref().unwrap().display().to_string();
	assert!(!tmpfs.contains(&runtime.as_str()), "a runtime folder that isn't there is left out");
	let netrc = under(".netrc");
	let blanked = after(&argv, "--ro-bind", 2);
	assert!(blanked.contains(&["/dev/null".to_owned(), netrc].as_slice()));
	assert!(!blanked.iter().any(|pair| pair[1].ends_with(".git-credentials")));
}

#[test]
fn the_runtime_folder_is_blanked_when_it_exists_and_the_session_variables_that_reach_out_are_removed() {
	let (_root, places, argv) = argv_of(&[]);
	let runtime = places.runtime_dir.clone().unwrap();
	assert!(!argv.contains(&runtime.display().to_string()), "a runtime folder that isn't there is left out");
	fs::create_dir_all(&runtime).unwrap();
	let argv = bwrap_argv(&places, &[]);
	assert!(after(&argv, "--tmpfs", 1).contains(&[runtime.display().to_string()].as_slice()));
	assert_eq!(
		after(&argv, "--unsetenv", 1),
		[["SSH_AUTH_SOCK".to_owned()].as_slice(), ["DBUS_SESSION_BUS_ADDRESS".to_owned()].as_slice()]
	);
}

#[test]
fn the_runtime_folder_is_blanked_before_the_bridge_folder_inside_it_is_bound() {
	let root = temp_dir("fence-runtime");
	let runtime = root.path().join("run");
	let bridge = runtime.join("jocasta");
	fs::create_dir_all(&bridge).unwrap();
	let places = Places {
		home: root.path().join("home"),
		worktree: root.path().join("wt"),
		git_dir: root.path().join(".git"),
		thread_dir: root.path().join("thread"),
		agent_dir: root.path().join("agent"),
		agent_run: root.path().join("agent-run"),
		served: None,
		bridge_dir: Some(bridge.clone()),
		runtime_dir: Some(runtime.clone()),
	};
	let argv = bwrap_argv(&places, &[]);
	let at = |flag: &str, path: &Path| {
		argv.windows(2).position(|pair| pair[0] == flag && pair[1] == path.display().to_string()).unwrap()
	};
	assert!(at("--tmpfs", &runtime) < at("--bind", &bridge));
}

#[test]
fn a_pane_with_his_logins_gets_a_fresh_writable_run_folder_for_its_session_lock_and_never_his_daemons_socket() {
	let (_root, places, argv) = argv_of(&[]);
	let run = places.agent_run.display().to_string();
	assert!(after(&argv, "--tmpfs", 1).contains(&[run.clone()].as_slice()), "omp locks its session there: {argv:?}");
	assert!(!after(&argv, "--bind", 2).iter().any(|pair| pair[0] == run), "his own run folder (his daemon) stays out");
	let at = |flag: &str, path: &str| argv.windows(2).position(|pair| pair[0] == flag && pair[1] == path).unwrap();
	assert!(at("--ro-bind", "/") < at("--tmpfs", &run), "mounted over the read-only root");
	let agent = places.agent_dir.display().to_string();
	assert!(
		after(&argv, "--bind", 2).contains(&[agent.clone(), agent].as_slice()),
		"his agent folder as before (0730)"
	);
}

#[test]
fn what_runs_inside_is_the_bridge_in_front_of_the_command() {
	let inside = inside_argv(
		&["/opt/jocasta/jocasta".to_owned()],
		Path::new("/data/t/egress.sock"),
		&["omp".to_owned(), "--continue".to_owned()],
	);
	assert_eq!(
		inside,
		[
			"/opt/jocasta/jocasta",
			"fence-bridge",
			"--socket",
			"/data/t/egress.sock",
			"--port",
			"3128",
			"--",
			"omp",
			"--continue"
		]
	);
}

#[test]
fn the_socket_is_in_the_threads_folder_unless_that_path_is_too_long_for_a_unix_socket() {
	let short = Path::new("/data/projects/p/threads/t1");
	assert_eq!(socket_path(short, Some(Path::new("/run/user/1/jocasta"))), short.join("egress.sock"));
	let long = PathBuf::from(format!("/data/{}/t1", "x".repeat(120)));
	assert_eq!(
		socket_path(&long, Some(Path::new("/run/user/1/jocasta"))),
		Path::new("/run/user/1/jocasta/egress-t1.sock")
	);
	assert_eq!(socket_path(&long, None), long.join("egress.sock"));
}

#[test]
fn the_probe_names_why_a_system_cant_fence() {
	let ok = |argv: &[&str]| {
		Some((0, if argv.contains(&"--version") { "bubblewrap 0.9.0\n".to_owned() } else { String::new() }))
	};
	assert_eq!(probe_with(None, ok), Fence::Bubblewrap { version: "0.9.0".to_owned() });
	assert_eq!(probe_with(None, ok).line(), "fence: bubblewrap 0.9.0");
	assert_eq!(probe_with(Some("the fence is Linux only"), ok).line(), "fence: not possible (the fence is Linux only)");
	assert_eq!(
		probe_with(Some("bwrap is not installed; install bubblewrap"), ok).line(),
		"fence: not possible (bwrap is not installed; install bubblewrap)"
	);
	let denied = |argv: &[&str]| {
		if argv.contains(&"--version") {
			Some((0, "bubblewrap 0.9.0".to_owned()))
		} else {
			Some((1, "bwrap: No permissions to create new namespace\n".to_owned()))
		}
	};
	assert_eq!(
		probe_with(None, denied).line(),
		"fence: not possible (bwrap can't create its namespaces: bwrap: No permissions to create new namespace)"
	);
	assert!(matches!(probe_with(None, |_| None), Fence::Unavailable(_)));
}

#[test]
fn a_unit_name_keeps_letters_digits_and_the_few_marks_systemd_takes() {
	assert_eq!(sanitize_unit("a1b2-c_3.4:5"), "jocasta-a1b2-c_3.4:5");
	assert_eq!(sanitize_unit("my thread/é"), "jocasta-my_thread__");
}

#[test]
fn a_scope_wraps_the_command_and_carries_a_memory_limit_only_when_one_is_set() {
	let command = vec!["bwrap".to_owned(), "--".to_owned(), "omp".to_owned()];
	assert_eq!(
		scope_argv("jocasta-t1", None, command.clone()),
		["systemd-run", "--user", "--scope", "--quiet", "--unit", "jocasta-t1", "--", "bwrap", "--", "omp"]
	);
	assert_eq!(
		scope_argv("jocasta-t1", Some(6.0), command.clone())[..9],
		["systemd-run", "--user", "--scope", "--quiet", "--unit", "jocasta-t1", "-p", "MemoryMax=6G", "--"]
	);
	assert_eq!(scope_argv("jocasta-t1", Some(1.5), command)[7], "MemoryMax=1.5G");
}

#[test]
fn a_scopes_memory_is_read_from_its_cgroup_in_gigabytes() {
	let root = temp_dir("cgroup");
	let group = root.path().join("user.slice/jocasta-t1.scope");
	fs::create_dir_all(&group).unwrap();
	fs::write(group.join("memory.current"), "1610612736\n").unwrap();
	assert_eq!(cgroup_memory_gb(root.path(), "/user.slice/jocasta-t1.scope"), Some(1.5));
	assert_eq!(cgroup_memory_gb(root.path(), "/user.slice/gone.scope"), None);
}

#[test]
fn freeze_thaw_and_reclaim_write_the_scopes_cgroup_files_0743() {
	let root = temp_dir("cgroup");
	let group = root.path().join("user.slice/jocasta-t1.scope");
	fs::create_dir_all(&group).unwrap();
	fs::write(group.join("cgroup.freeze"), "0\n").unwrap();
	fs::write(group.join("memory.current"), "314572800\n").unwrap();
	let named = "/user.slice/jocasta-t1.scope";
	assert!(freezable(root.path(), named));
	assert!(!freezable(root.path(), "/user.slice/gone.scope"));
	freeze(root.path(), named).unwrap();
	assert_eq!(fs::read_to_string(group.join("cgroup.freeze")).unwrap(), "1");
	assert_eq!(reclaim(root.path(), named), Some((314_572_800, 314_572_800)));
	assert_eq!(fs::read_to_string(group.join("memory.reclaim")).unwrap(), "314572800", "all it uses is asked back");
	thaw(root.path(), named).unwrap();
	assert_eq!(fs::read_to_string(group.join("cgroup.freeze")).unwrap(), "0");
	assert_eq!(reclaim(root.path(), "/user.slice/gone.scope"), None);
	assert!(thaw(root.path(), "/user.slice/gone.scope").is_err(), "a scope that is gone can't be written");
}

#[test]
fn swap_is_present_when_proc_swaps_lists_a_device_under_its_header_0743() {
	let proc = temp_dir("proc");
	assert!(!swap_present(proc.path()), "no file");
	fs::write(proc.path().join("swaps"), "Filename\tType\tSize\tUsed\tPriority\n").unwrap();
	assert!(!swap_present(proc.path()), "the header alone");
	fs::write(proc.path().join("swaps"), "Filename\tType\tSize\tUsed\tPriority\n/dev/zram0 partition 8388604 0 100\n")
		.unwrap();
	assert!(swap_present(proc.path()));
}

#[test]
fn the_diagnose_line_says_whether_a_thread_can_be_frozen_and_why_not_0743() {
	let root = temp_dir("cgroup");
	let proc = temp_dir("proc");
	let possible = |missing| freeze_possible(missing, root.path(), proc.path());
	let why = "freezing is Linux only";
	assert_eq!(freeze_line(&possible(Some(why)), "sleep"), "freeze: not possible (freezing is Linux only)");
	assert!(freeze_line(&possible(None), "sleep").starts_with("freeze: not possible (no cgroup v2 at "));
	fs::write(root.path().join("cgroup.controllers"), "cpu memory\n").unwrap();
	let no_swap = freeze_line(&possible(None), "sleep");
	assert!(
		no_swap.starts_with("freeze: not possible (")
			&& no_swap.ends_with("lists no swap device; add zram or a swap file)")
	);
	fs::write(proc.path().join("swaps"), "Filename\n/swap/swapfile file 1024 0 -2\n").unwrap();
	assert_eq!(freeze_line(&possible(None), "freeze"), "freeze: possible (threads.idle: freeze)");
}

#[cfg(unix)]
#[test]
fn a_secret_folder_that_is_a_symlink_is_blanked_at_its_target_since_bubblewrap_cant_mount_over_a_link() {
	let (_root, places, _argv) = argv_of(&[]);
	let target = places.home.join("elsewhere-aws");
	fs::create_dir_all(&target).unwrap();
	std::os::unix::fs::symlink(&target, places.home.join(".aws")).unwrap();
	let argv = bwrap_argv(&places, &[]);
	let tmpfs: Vec<&str> = after(&argv, "--tmpfs", 1).iter().map(|one| one[0].as_str()).collect();
	let real = fs::canonicalize(&target).unwrap().display().to_string();
	assert!(tmpfs.contains(&real.as_str()), "{tmpfs:?}");
	assert!(!tmpfs.iter().any(|path| path.ends_with("/.aws")), "{tmpfs:?}");
}

#[test]
fn a_served_pane_gets_its_own_agent_folder_and_none_of_his_logins_or_provider_keys() {
	let root = temp_dir("fence-served");
	let home = root.path().join("home");
	let agent = home.join(".omp/agent");
	let sessions = "-wt-readme";
	for dir in ["skills", "sessions/-wt-readme", "sessions/-other-project"] {
		fs::create_dir_all(agent.join(dir)).unwrap();
	}
	fs::write(agent.join("config.yml"), "theme: dark\n").unwrap();
	fs::write(agent.join("agent.db"), "logins").unwrap();
	let own = root.path().join("thread/agent");
	let places = Places {
		home: home.clone(),
		worktree: home.join("wt/readme"),
		git_dir: root.path().join("main/.git"),
		thread_dir: root.path().join("thread"),
		agent_dir: agent.clone(),
		agent_run: home.join(".omp/run"),
		served: Some(Served {
			dir: own.clone(),
			settings: ["config.yml", "skills", "lsp.json"].map(str::to_owned).to_vec(),
			sessions: sessions.to_owned(),
			config_root: home.join(".omp"),
			unset: ["ANTHROPIC_API_KEY", "OPENAI_API_KEY"].map(str::to_owned).to_vec(),
		}),
		bridge_dir: None,
		runtime_dir: None,
	};
	let argv = bwrap_argv(&places, &["omp".to_owned()]);
	let word = |path: &Path| path.display().to_string();
	let binds = after(&argv, "--bind", 2);
	assert!(!binds.iter().any(|pair| pair[0] == word(&agent)), "his agent folder is not bound: {argv:?}");
	assert!(binds.contains(&[word(&own), word(&own)].as_slice()), "its own agent folder is writable");
	let his_session = agent.join("sessions").join(sessions);
	assert!(binds.contains(&[word(&his_session), word(&his_session)].as_slice()), "the session keeps its own path");
	assert!(binds.contains(&[word(&his_session), word(&own.join("sessions").join(sessions))].as_slice()));
	assert!(!argv.iter().any(|w| w.contains("-other-project")), "no other project's sessions");
	let tmpfs: Vec<&str> = after(&argv, "--tmpfs", 1).iter().map(|one| one[0].as_str()).collect();
	assert!(tmpfs.contains(&word(&home.join(".omp")).as_str()), "omp's config root is blanked");
	assert!(
		!tmpfs.contains(&word(&home.join(".omp/run")).as_str()),
		"the blanked root already holds a fresh run folder"
	);
	let ro = after(&argv, "--ro-bind", 2);
	assert!(ro.contains(&[word(&agent.join("config.yml")), word(&own.join("config.yml"))].as_slice()));
	assert!(ro.contains(&[word(&agent.join("skills")), word(&own.join("skills"))].as_slice()));
	assert!(!ro.iter().any(|pair| pair[0].ends_with("lsp.json") || pair[0].ends_with("agent.db")), "absent or logins");
	assert_eq!(after(&argv, "--setenv", 2), [[AGENT_DIR_ENV.to_owned(), word(&own)].as_slice()]);
	let unset: Vec<&str> = after(&argv, "--unsetenv", 1).iter().map(|one| one[0].as_str()).collect();
	assert!(unset.contains(&"ANTHROPIC_API_KEY") && unset.contains(&"OPENAI_API_KEY"), "{unset:?}");
	let at = |flag: &str, path: &str| argv.windows(2).position(|pair| pair[0] == flag && pair[1] == path).unwrap();
	let thread = word(&places.thread_dir);
	assert!(at("--ro-bind", &thread) < at("--bind", &word(&own)), "its agent folder is bound after the thread's");
	assert!(at("--tmpfs", &word(&home.join(".omp"))) < at("--bind", &word(&his_session)), "blanked, then the session");
}
