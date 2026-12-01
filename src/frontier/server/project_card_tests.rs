//! Tests of `project_card.rs` (0734): each part on lists of paths and on a temp git repo.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use super::*;
use crate::frontier::server::helpers::{copy_repo, sh};
use crate::shared::testing::temp_dir;

fn names(paths: &[&str]) -> Vec<String> {
	paths.iter().map(|path| (*path).to_owned()).collect()
}

/// Writes `files` (relative paths with their text) and commits them as one commit.
fn commit_files(repo: &Path, files: &[(&str, &str)], message: &str) {
	for (path, text) in files {
		let file = repo.join(path);
		fs::create_dir_all(file.parent().unwrap()).unwrap();
		fs::write(file, text).unwrap();
	}
	sh(repo, &["add", "-A"]);
	sh(repo, &["commit", "-q", "-m", message]);
}

#[test]
fn the_layout_counts_top_folders_and_their_largest_subfolders_and_keeps_to_30_lines() {
	let files = names(&["README.md", "src/a/x.rs", "src/a/y.rs", "src/b/z.rs", "src/main.rs", "docs/plan.md"]);
	assert_eq!(
		layout(&files),
		["Layout:", "  ./ 1 files", "  docs/ 1", "  src/ 4", "    src/a/ 2", "    src/b/ 1"],
		"a file directly in a folder is counted in it and names no subfolder"
	);
	assert!(layout(&[]).is_empty());
	assert!(layout(&names(&["README.md"])).is_empty(), "no folders, no layout");
	let many: Vec<String> = (0..40).map(|n| format!("dir{n:02}/f.rs")).collect();
	assert_eq!(layout(&many).len(), 30);
}

#[test]
fn tests_are_found_by_name_and_by_folder_and_the_five_largest_folders_are_named() {
	for test in [
		"src/a_test.go",
		"src/b_tests.rs",
		"web/c.test.ts",
		"web/d.spec.js",
		"py/test_e.py",
		"tests/f.rs",
		"pkg/__tests__/g.js",
		"test/h.ts",
	] {
		assert!(is_test(test), "{test}");
	}
	for other in ["src/main.rs", "src/latest.rs", "src/testing.rs", "docs/test.md", "py/e_test_helper.py"] {
		assert!(!is_test(other), "{other}");
	}
	let files = names(&[
		"src/a_tests.rs",
		"src/b_tests.rs",
		"src/c_tests.rs",
		"tests/x.rs",
		"tests/y.rs",
		"web/a.test.ts",
		"p1/a.test.ts",
		"p2/a.test.ts",
		"p3/a.test.ts",
		"src/main.rs",
	]);
	assert_eq!(
		test_folders(&files),
		["Tests live in: src/ (3), tests/ (2), p1/ (1), p2/ (1), p3/ (1)"],
		"five folders, most first, ties by name"
	);
	assert!(test_folders(&names(&["src/main.rs"])).is_empty());
}

#[test]
fn the_first_comment_of_a_file_is_cut_to_80_characters_and_a_shebang_is_not_one() {
	assert_eq!(first_comment("//! The doors (0726).\n\nuse x;\n").as_deref(), Some("The doors (0726)."));
	assert_eq!(first_comment("#!/bin/sh\n# Builds it.\nmake\n").as_deref(), Some("Builds it."));
	assert_eq!(first_comment("/**\n * Docs here\n */\n").as_deref(), Some("Docs here"));
	assert_eq!(first_comment("<!-- A note -->\n").as_deref(), Some("A note"));
	assert_eq!(first_comment("-- sql comment\nselect 1;\n").as_deref(), Some("sql comment"));
	assert_eq!(first_comment("fn main() {}\n"), None);
	let long = format!("// {}\n", "x".repeat(200));
	assert_eq!(first_comment(&long).map(|line| line.chars().count()), Some(80));
}

#[tokio::test]
async fn the_files_that_change_most_come_with_their_first_comment_and_count() {
	let dir = temp_dir("project-card");
	let repo = copy_repo(&dir.path().join("demo"));
	commit_files(&repo, &[("src/a.rs", "//! Alpha.\n"), ("src/b.rs", "fn b() {}\n")], "one");
	commit_files(&repo, &[("src/a.rs", "//! Alpha.\n// two\n")], "two");
	commit_files(&repo, &[("src/a.rs", "//! Alpha.\n// three\n"), ("src/b.rs", "fn b() { 1 }\n")], "three");
	let files = tracked_files(&repo).await;
	let tracked: HashSet<&str> = files.iter().map(String::as_str).collect();
	let commits = recent_commits(&repo).await;
	assert_eq!(commits.len(), 4, "the demo's first commit counts too");
	let lines = changed_most(&repo, &commits, &tracked);
	assert_eq!(
		lines,
		["Changed most (last 200 commits):", "  src/a.rs (3): Alpha.", "  src/b.rs (2)", "  README.md (1)"]
	);
	assert!(changed_most(&repo, &[], &tracked).is_empty());
}

#[tokio::test]
async fn a_file_removed_from_the_tree_is_not_listed_and_a_huge_commit_says_nothing() {
	let dir = temp_dir("project-card");
	let repo = copy_repo(&dir.path().join("demo"));
	commit_files(&repo, &[("gone.rs", "// Gone.\n")], "adds");
	sh(&repo, &["rm", "-q", "gone.rs"]);
	sh(&repo, &["commit", "-q", "-m", "removes"]);
	let many: Vec<(String, String)> = (0..120).map(|n| (format!("bulk/f{n}.txt"), "x".to_owned())).collect();
	let refs: Vec<(&str, &str)> = many.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
	commit_files(&repo, &refs, "bulk");
	let files = tracked_files(&repo).await;
	let tracked: HashSet<&str> = files.iter().map(String::as_str).collect();
	let commits = recent_commits(&repo).await;
	assert!(commits.iter().all(|commit| commit.len() <= 100), "the 120-file commit is left out");
	let lines = changed_most(&repo, &commits, &tracked);
	assert!(lines.iter().all(|line| !line.contains("gone.rs") && !line.contains("bulk/")), "{lines:?}");
}

#[test]
fn a_brief_names_tracked_paths_with_their_decoration_removed() {
	let tracked: HashSet<&str> = ["src/a.rs", "docs/plan.md", "Cargo.toml", "src/b.rs"].into_iter().collect();
	let brief = "Fix `src/a.rs:42` and (docs/plan.md), see Cargo.toml. Then src/a.rs:7:3 again, not src/missing.rs, \"src\\b.rs\".";
	assert_eq!(named_paths(brief, &tracked), ["src/a.rs", "docs/plan.md", "Cargo.toml", "src/b.rs"]);
	let six: HashSet<&str> = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs", "f.rs"].into_iter().collect();
	assert_eq!(named_paths("a.rs b.rs c.rs d.rs e.rs f.rs", &six).len(), 5, "at most five");
	assert!(named_paths("nothing here", &tracked).is_empty());
}

#[test]
fn files_that_changed_with_a_path_three_times_or_more_come_most_often_first() {
	let commit = |files: &[&str]| names(files);
	let commits = vec![
		commit(&["a.rs", "b.rs", "c.rs"]),
		commit(&["a.rs", "b.rs", "c.rs"]),
		commit(&["a.rs", "b.rs", "d.rs"]),
		commit(&["a.rs", "b.rs"]),
		commit(&["a.rs", "c.rs"]),
		commit(&["a.rs", "d.rs"]),
		commit(&["b.rs", "z.rs"]),
		commit(&["b.rs", "z.rs"]),
		commit(&["b.rs", "z.rs"]),
	];
	let tracked: HashSet<&str> = ["a.rs", "b.rs", "c.rs", "d.rs", "z.rs"].into_iter().collect();
	assert_eq!(
		together(&commits, &names(&["a.rs"]), &tracked),
		["Often changed together with a.rs: b.rs (4), c.rs (3)"],
		"d.rs changed with it twice and isn't named"
	);
	assert_eq!(
		together(&commits, &names(&["z.rs", "d.rs"]), &tracked),
		["Often changed together with z.rs: b.rs (3)"],
		"a path with no such file has no line"
	);
	let gone: HashSet<&str> = ["a.rs", "b.rs"].into_iter().collect();
	assert_eq!(together(&commits, &names(&["a.rs"]), &gone), ["Often changed together with a.rs: b.rs (4)"]);
}

#[test]
fn durations_are_said_in_ms_seconds_and_minutes() {
	assert_eq!(duration_said(800), "800 ms");
	assert_eq!(duration_said(12_400), "12 s");
	assert_eq!(duration_said(59_600), "1 min 0 s");
	assert_eq!(duration_said(184_000), "3 min 4 s");
}

#[test]
fn the_tools_line_joins_the_lines_of_mise_current() {
	assert_eq!(tools_line("bun 1.4.3\nrust   1.100.0\n"), ["Tools: bun 1.4.3, rust 1.100.0"]);
	assert!(tools_line("").is_empty());
}

#[tokio::test]
async fn the_checks_line_reads_each_tasks_last_duration_from_the_trees_of_the_projects_commits() {
	let dir = temp_dir("project-card");
	let repo = copy_repo(&dir.path().join("demo"));
	commit_files(&repo, &[("a.txt", "one\n")], "one");
	let older = sh(&repo, &["rev-parse", "HEAD^{tree}"]);
	commit_files(&repo, &[("a.txt", "two\n")], "two");
	let newer = sh(&repo, &["rev-parse", "HEAD^{tree}"]);
	let checks = dir.path().join("checks");
	for (tree, task, ms) in [(&older, "quick", 5_000), (&newer, "quick", 7_000), (&older, "verify", 125_000)] {
		let folder = checks.join(&tree[..12]);
		fs::create_dir_all(&folder).unwrap();
		fs::write(folder.join(format!("{task}.json")), format!("{{\"command\":\"c\",\"exit\":0,\"ms\":{ms}}}"))
			.unwrap();
	}
	let tasks = names(&["quick", "verify", "test"]);
	assert_eq!(
		checks_line(&repo, &checks, &tasks).await,
		["Checks: quick 7 s, verify 2 min 5 s, test (no run on record)"],
		"the newest commit's record wins, an older one answers for a task the newest lacks"
	);
	assert!(checks_line(&repo, &checks, &[]).await.is_empty());
}
