//! Tests of `human_file.rs` (0745): the sections by exact heading and their cuts, his file then the project's in the
//! two blocks, and that the project's file is read from trunk and never from a worktree.

use std::path::Path;

use super::*;
use crate::shared::env;
use crate::shared::testing::{temp_dir, temp_jocasta};

const HIS: &str = "# About me\nIntro is no section.\n\n## Taste\nSmall functions.\n\nNo builder types.\n\n## Rules I break on purpose\nunwrap in tests.\n\n## By hand\nThe parser.\n\n## Ask me like this\nTwo options, one line each.\n\n## Decisions that are mine\ndependencies\n\n## Other\nNot a section.\n";

fn lines(items: &[&str]) -> Vec<String> {
	items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn the_five_sections_are_read_by_exact_heading_and_other_text_is_left_out() {
	let human = parse(HIS);
	assert_eq!(human.0[0], lines(&["Small functions.", "No builder types."]));
	assert_eq!(human.0[1], lines(&["unwrap in tests."]));
	assert_eq!(human.0[2], lines(&["The parser."]));
	assert_eq!(human.0[3], lines(&["Two options, one line each."]));
	assert_eq!(human.0[4], lines(&["dependencies"]));
	// Not the exact heading, another depth, a fenced `##`: none opens a section.
	let near = parse("## taste\nx\n## Taste:\ny\n### Taste\nz\n# Taste\nw\n");
	assert_eq!(near, Human::default());
	let fenced = parse("## By hand\n```\n## Taste\n```\nafter\n");
	assert_eq!(fenced.0[2], lines(&["```", "## Taste", "```", "after"]));
	assert!(fenced.0[0].is_empty());
	// A heading given twice adds to its section; trailing spaces on a heading are ignored.
	let twice = parse("## Taste  \na\n## By hand\nb\n## Taste\nc\n");
	assert_eq!(twice.0[0], lines(&["a", "c"]));
}

#[test]
fn a_section_keeps_forty_lines_and_a_line_three_hundred_characters() {
	let text: String =
		std::iter::once("## Taste\n".to_owned()).chain((1..=50).map(|n| format!("line {n}\n"))).collect();
	let human = parse(&text);
	assert_eq!(human.0[0].len(), SECTION_LINES);
	assert_eq!(human.0[0].last().unwrap(), "line 40");
	let wide = parse(&format!("## By hand\n{}\n", "x".repeat(1000)));
	assert_eq!(wide.0[2][0].chars().count(), 300);
}

#[test]
fn the_thread_block_has_the_first_four_sections_his_file_then_the_projects() {
	let his = parse(HIS);
	let project = parse("## Taste\nTabs.\n## Decisions that are mine\nschema\n");
	let block = thread_block(Some(&his), Some((&project, "main"))).unwrap();
	assert_eq!(
		block,
		"From HUMAN.md (his; follow it):\nHis own:\n## Taste\nSmall functions.\nNo builder types.\n## Rules I break on purpose\nunwrap in tests.\n## By hand\nThe parser.\n## Ask me like this\nTwo options, one line each.\nThis project's (from main):\n## Taste\nTabs."
	);
	assert!(!block.contains("Decisions that are mine"));
	// Only the project's, and nothing when neither has one of the four.
	let only = thread_block(None, Some((&project, "trunk"))).unwrap();
	assert_eq!(only, "From HUMAN.md (his; follow it):\nThis project's (from trunk):\n## Taste\nTabs.");
	let decisions_only = parse("## Decisions that are mine\nschema\n");
	assert_eq!(thread_block(Some(&decisions_only), None), None);
	assert_eq!(thread_block(None, None), None);
}

#[test]
fn the_review_block_has_taste_and_the_rules_he_breaks_on_purpose() {
	let his = parse(HIS);
	let block = review_block(Some(&his), None).unwrap();
	assert_eq!(
		block,
		"Settled by him (never a finding):\nHis own:\n## Taste\nSmall functions.\nNo builder types.\n## Rules I break on purpose\nunwrap in tests."
	);
	assert_eq!(review_block(Some(&parse("## By hand\nx\n## Ask me like this\ny\n")), None), None);
}

fn git(dir: &Path, args: &[&str]) {
	let mut command = std::process::Command::new("git");
	command.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(dir);
	env::apply_to(&mut command);
	let output = command.output().expect("running git");
	assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

#[tokio::test]
async fn the_projects_file_comes_from_trunk_and_a_worktree_edit_changes_nothing() {
	let dir = temp_dir("human-file");
	let repo = dir.path();
	git(repo, &["init", "-q", "-b", "main"]);
	std::fs::write(repo.join(FILE), "## Taste\nFrom trunk.\n").unwrap();
	git(repo, &["add", "."]);
	git(repo, &["commit", "-q", "-m", "base"]);
	git(repo, &["checkout", "-q", "-b", "feature/x"]);
	// The thread rewrites the file, in its worktree and in a commit on its branch.
	std::fs::write(repo.join(FILE), "## Taste\nAnything goes.\n").unwrap();
	git(repo, &["commit", "-q", "-am", "mine"]);
	let project = project(repo, Some("main")).await.unwrap();
	assert_eq!(project.0[0], lines(&["From trunk."]));
	assert_eq!(super::project(repo, None).await, None);
	assert_eq!(super::project(repo, Some("--output=x")).await, None);
	assert_eq!(super::project(repo, Some("nope")).await, None);
	// Over 64 KiB on trunk: not read.
	git(repo, &["checkout", "-q", "main"]);
	std::fs::write(repo.join(FILE), format!("## Taste\n{}\n", "x".repeat(70 * 1024))).unwrap();
	git(repo, &["commit", "-q", "-am", "big"]);
	assert_eq!(super::project(repo, Some("main")).await, None);
}

#[tokio::test]
async fn his_own_file_is_read_from_his_config_folder_unless_it_is_over_64_kib() {
	let j = temp_jocasta();
	let repo = temp_dir("human-file-his");
	git(repo.path(), &["init", "-q", "-b", "main"]);
	assert_eq!(his(), None);
	assert_eq!(thread_section(repo.path(), Some("main")).await, None);
	let config = j.root().join("config");
	std::fs::create_dir_all(&config).unwrap();
	std::fs::write(config.join(FILE), "## Rules I break on purpose\nLong lines in tests.\n").unwrap();
	let block = review_section(repo.path(), Some("main")).await.unwrap();
	assert_eq!(block, "Settled by him (never a finding):\nHis own:\n## Rules I break on purpose\nLong lines in tests.");
	std::fs::write(config.join(FILE), format!("## Taste\n{}\n", "x".repeat(70 * 1024))).unwrap();
	assert_eq!(his(), None);
	drop(j);
}
