//! Tests of `warm.rs` (0747): the folders chosen, a clone through a stand-in copier, the refusal remembered with its
//! leftover removed, and a real `clone_dir` that either shares blocks or leaves nothing.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::*;
use crate::shared::testing::temp_dir;

/// A main checkout and a worktree beside it under `root`; the main one holds `dirs`, each with one file.
fn pair(root: &Path, dirs: &[&str]) -> (PathBuf, PathBuf) {
	let (main, worktree) = (root.join("main"), root.join("worktree"));
	for dir in dirs {
		std::fs::create_dir_all(main.join(dir).join("deep")).unwrap();
		std::fs::write(main.join(dir).join("deep").join("file"), dir).unwrap();
	}
	std::fs::create_dir_all(&worktree).unwrap();
	(main, worktree)
}

#[test]
fn only_folders_the_main_checkout_has_and_the_worktree_lacks_are_chosen() {
	let root = temp_dir("warm-chosen");
	let (main, worktree) = pair(root.path(), &["target", ".venv", "src"]);
	std::fs::write(main.join("node_modules"), "a file, not a folder").unwrap();
	assert_eq!(to_warm(&main, &worktree), ["target", ".venv"]);
	std::fs::write(worktree.join(".venv"), "already there").unwrap();
	assert_eq!(to_warm(&main, &worktree), ["target"]);
}

#[tokio::test]
async fn each_chosen_folder_is_cloned_in_order() {
	let root = temp_dir("warm-cloned");
	let (main, worktree) = pair(root.path(), &[".venv", "target", "node_modules"]);
	let asked = Mutex::new(Vec::new());
	let warm = Warm::new();
	let warmed = warm
		.warm(&main, &worktree, |from, to| {
			asked.lock().unwrap().push((from, to));
			async { Ok(()) }
		})
		.await
		.expect("three folders cloned");
	assert_eq!(warmed.dirs, ["target", "node_modules", ".venv"]);
	let asked = asked.into_inner().unwrap();
	assert_eq!(asked[0], (main.join("target"), worktree.join("target")));
	assert_eq!(asked[2], (main.join(".venv"), worktree.join(".venv")));
	assert!(!warm.refused());
}

#[tokio::test]
async fn nothing_to_clone_is_no_warm_line() {
	let root = temp_dir("warm-none");
	let (main, worktree) = pair(root.path(), &["src"]);
	let warm = Warm::new();
	assert_eq!(warm.warm(&main, &worktree, |_, _| async { Ok(()) }).await, None);
	assert!(!warm.refused());
}

#[tokio::test]
async fn a_refusal_is_remembered_and_leaves_nothing() {
	let root = temp_dir("warm-refused");
	let (main, worktree) = pair(root.path(), &["target", "node_modules"]);
	let calls = Mutex::new(0);
	let warm = Warm::new();
	// A refusing volume: cp made the folder and failed on its first file.
	let refusing = |_: PathBuf, to: PathBuf| {
		*calls.lock().unwrap() += 1;
		std::fs::create_dir_all(to.join("deep")).unwrap();
		async { Err("Operation not supported".to_owned()) }
	};
	assert_eq!(warm.warm(&main, &worktree, refusing).await, None);
	assert!(warm.refused());
	assert!(!worktree.join("target").exists(), "the refused clone's folder is removed");
	assert_eq!(*calls.lock().unwrap(), 1, "the second folder is not tried");
	// The next start tries nothing, not even a clone that would work.
	let other = temp_dir("warm-refused-next");
	let (main, worktree) = pair(other.path(), &["target"]);
	let tried = Mutex::new(false);
	let warmed = warm
		.warm(&main, &worktree, |_, _| {
			*tried.lock().unwrap() = true;
			async { Ok(()) }
		})
		.await;
	assert_eq!(warmed, None);
	assert!(!*tried.lock().unwrap());
	assert_eq!(to_warm(&main, &worktree), ["target"]);
}

/// The real clone on the test folder's volume: block-shared (a Btrfs or XFS home), or refused with nothing left
/// behind (tmpfs, ext4). Either way nothing is copied for real.
#[cfg(not(windows))]
#[tokio::test]
async fn a_real_clone_shares_blocks_or_leaves_nothing() {
	let root = temp_dir("warm-real");
	let (main, worktree) = pair(root.path(), &["target"]);
	let warm = Warm::new();
	match warm.warm(&main, &worktree, clone_dir).await {
		Some(warmed) => {
			assert_eq!(warmed.dirs, ["target"]);
			assert_eq!(std::fs::read_to_string(worktree.join("target/deep/file")).unwrap(), "target");
			assert!(!warm.refused());
		}
		None => {
			assert!(warm.refused());
			assert!(!worktree.join("target").exists());
		}
	}
}
