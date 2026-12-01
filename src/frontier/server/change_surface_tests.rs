//! Tests of `change_surface.rs` (0727). The secrets here are built from pieces so that this file is not itself a hit.

use std::path::{Path, PathBuf};

use super::*;
use crate::frontier::server::review_proof::review_proof;
use crate::shared::env;
use crate::shared::testing::temp_jocasta;

fn strings(items: &[&str]) -> Vec<String> {
	items.iter().map(|item| (*item).to_owned()).collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
	items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn paths_are_sorted_into_the_groups_that_instruct_agents_run_on_their_own_and_decide_the_checks() {
	let all = strings(&[
		"AGENTS.md",
		"HUMAN.md",
		"docs/CLAUDE.md",
		".cursor/rules/a.mdc",
		".claude/settings.json",
		".omp/skills/x/SKILL.md",
		"skills/y/SKILL.md",
		".mcp.json",
		".github/copilot-instructions.md",
		".github/workflows/ci.yml",
		"mise.toml",
		"crates/a/build.rs",
		"Dockerfile.dev",
		"docker-compose.override.yml",
		".husky/pre-push",
		"jest.config.ts",
		".config/nextest.toml",
		"deny.toml",
		"src/main.rs",
		"README.md",
		"notes/agents.md.txt",
	]);
	let (instructs, runs, checks) = classify_paths(&all);
	assert_eq!(
		instructs,
		strings(&[
			"AGENTS.md",
			"HUMAN.md",
			"docs/CLAUDE.md",
			".cursor/rules/a.mdc",
			".claude/settings.json",
			".omp/skills/x/SKILL.md",
			"skills/y/SKILL.md",
			".mcp.json",
			".github/copilot-instructions.md",
		])
	);
	assert_eq!(
		runs,
		strings(&[
			".github/workflows/ci.yml",
			"mise.toml",
			"crates/a/build.rs",
			"Dockerfile.dev",
			"docker-compose.override.yml",
			".husky/pre-push",
		])
	);
	assert_eq!(checks, strings(&[".github/workflows/ci.yml", "jest.config.ts", ".config/nextest.toml", "deny.toml"]));
	let (none, ..) = classify_paths(&strings(&["src/lib.rs", "README.md"]));
	assert!(none.is_empty());
}

#[test]
fn a_package_json_runs_on_its_own_only_when_its_scripts_changed() {
	let base = r#"{"name":"a","version":"1.0.0","scripts":{"test":"bun test"}}"#;
	assert!(!scripts_changed(base, r#"{"name":"a","version":"2.0.0","scripts":{"test":"bun test"}}"#));
	assert!(!scripts_changed(base, r#"{"scripts":{"test":"bun test"},"version":"1.0.0","name":"a"}"#), "key order");
	assert!(scripts_changed(base, r#"{"name":"a","scripts":{"test":"bun test","postinstall":"x"}}"#));
	assert!(scripts_changed(base, r#"{"name":"a"}"#), "scripts removed");
	assert!(!scripts_changed("", r#"{"name":"a"}"#), "a new file with no scripts");
	assert!(scripts_changed("", r#"{"scripts":{"a":"b"}}"#));
	assert!(scripts_changed(base, "{ not json"));
}

#[test]
fn a_mise_file_changes_the_checks_when_a_check_task_definition_changed() {
	let base = "[tools]\nbun = \"1\"\n\n[tasks.verify]\nrun = \"cargo test\"\n\n[tasks.build]\nrun = \"cargo build\"\n";
	let other = "[tools]\nbun = \"2\"\n# a note\n\n[tasks.verify]\nrun = \"cargo test\"\n\n[tasks.build]\nrun = \"cargo build --release\"\n";
	assert!(check_tasks_changed(base, other).is_empty(), "tools and other tasks are not checks");
	let weaker = base.replace("cargo test", "true");
	assert_eq!(check_tasks_changed(base, &weaker), ["verify"]);
	let added = format!("{base}\n[tasks.prepush]\nrun = \"true\"\n");
	assert_eq!(check_tasks_changed(base, &added), ["prepush"]);
	let inline = "[tasks]\ntest = \"bun test\"\nlint = \"x\"\n";
	assert_eq!(check_tasks_changed(inline, "[tasks]\ntest = \"true\"\nlint = \"x\"\n"), ["test"]);
	assert_eq!(check_tasks_changed(base, ""), ["verify"], "a deleted file removes its tasks");
}

#[test]
fn lockfiles_give_their_package_names() {
	let cargo = "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+x\"\n\n[[package]]\nname = \"jocasta\"\nversion = \"0.1.0\"\ndependencies = [\n \"serde\",\n]\n";
	assert_eq!(lock_names("Cargo.lock", cargo), set(&["serde", "jocasta"]));
	assert_eq!(lock_names("uv.lock", cargo), set(&["serde", "jocasta"]));
	assert_eq!(lock_names("sub/poetry.lock", cargo), set(&["serde", "jocasta"]));

	let bun = "{\n  \"lockfileVersion\": 1,\n  \"workspaces\": {\n    \"\": { \"name\": \"app\" },\n  },\n  \"packages\": {\n    \"left-pad\": [\"left-pad@1.3.0\", \"\", {}, \"sha512-x\"],\n    \"@types/node\": [\"@types/node@22.0.0\", \"\", { \"dependencies\": { \"undici-types\": \"~6\" } }, \"sha512-y\"],\n    \"a/ms\": [\"ms@2.1.3\", \"\", {}, \"sha512-z\"],\n  }\n}\n";
	assert_eq!(lock_names("bun.lock", bun), set(&["left-pad", "@types/node", "ms"]));

	let npm = r#"{"lockfileVersion":3,"packages":{"":{"name":"app"},"node_modules/a":{"version":"1"},"node_modules/a/node_modules/b":{"version":"2"},"node_modules/@scope/c":{"version":"3"}}}"#;
	assert_eq!(lock_names("package-lock.json", npm), set(&["a", "b", "@scope/c"]));
	let old = r#"{"lockfileVersion":1,"dependencies":{"x":{"version":"1","dependencies":{"y":{"version":"2"}}}}}"#;
	assert_eq!(lock_names("package-lock.json", old), set(&["x", "y"]));

	let pnpm = "lockfileVersion: '9.0'\n\nimporters:\n  .:\n    dependencies:\n      a:\n        version: 1.0.0\n\npackages:\n  a@1.0.0:\n    resolution: {integrity: x}\n  '@scope/b@2.0.0(peer@1.0.0)':\n    resolution: {integrity: y}\n  /old/3.0.0:\n    resolution: {integrity: z}\n";
	assert_eq!(lock_names("pnpm-lock.yaml", pnpm), set(&["a", "@scope/b", "old"]));

	let yarn = "# yarn lockfile v1\n\n\nleft-pad@^1.0.0, left-pad@^1.3.0:\n  version \"1.3.0\"\n\n\"@scope/d@^2\":\n  version \"2.0.0\"\n\n\"e@npm:^3\":\n  version: 3.0.0\n";
	assert_eq!(lock_names("yarn.lock", yarn), set(&["left-pad", "@scope/d", "e"]));

	let sum = "github.com/a/b v1.0.0 h1:xxx=\ngithub.com/a/b v1.0.0/go.mod h1:yyy=\ngolang.org/x/text v0.3.0 h1:zzz=\n";
	assert_eq!(lock_names("go.sum", sum), set(&["github.com/a/b", "golang.org/x/text"]));
	assert!(lock_names("README.md", cargo).is_empty());
}

/// Each secret shape, built from pieces.
fn shapes() -> Vec<String> {
	vec![
		format!("AKI{}", "AIOSFODNN7EXAMPLE"),
		format!("gh{}_{}", "p", "a1B2".repeat(9)),
		format!("github{}pat_{}", "_", "A1b2C3d4E5f6G7h8I9j0K1"),
		format!("sk{}ant-{}", "-", "api03-abcdefghijklmnopqrstuv"),
		format!("sk{}{}", "-", "abcdefghijklmnopqrstuvwxyz0123"),
		format!("xo{}b-{}", "x", "123456789012-abcdef"),
		format!("-----BEGIN {} PRIVATE KEY-----", "RSA"),
	]
}

#[test]
fn every_secret_shape_in_an_added_line_is_found_by_place_and_the_value_is_never_kept() {
	for secret in shapes() {
		let diff = format!(
			"diff --git a/dir/a.txt b/dir/a.txt\n--- a/dir/a.txt\n+++ b/dir/a.txt\n@@ -3,0 +4,2 @@\n+plain\n+token = {secret}\n"
		);
		let hits = find_secrets(&diff, &[]);
		assert_eq!(hits, ["dir/a.txt:5"], "{secret}");
		assert!(!hits.concat().contains(&secret));
	}
}

#[test]
fn a_diff_drawn_on_a_page_carries_no_secret_value_and_keeps_its_other_lines() {
	let configured = strings(&["https://example.org/private-feed-1234"]);
	for secret in shapes().into_iter().chain(configured.clone()) {
		let diff = format!("@@ -1,0 +1,2 @@\n+plain line\n+token = {secret}\n");
		let drawn = redact(&diff, &configured);
		assert!(!drawn.contains(&secret), "{secret}");
		assert!(drawn.contains("+plain line\n+token = [secret]"), "{drawn}");
	}
}

#[test]
fn a_private_key_block_is_blanked_line_by_line_up_to_its_end_marker() {
	let (begin, end) =
		(format!("-----BEGIN RSA {}-----", "PRIVATE KEY"), format!("-----END RSA {}-----", "PRIVATE KEY"));
	let diff = format!("@@ -1,0 +1,5 @@\n+{begin}\n+MIIEpAIBAAKCAQEA\n+qwerty0123456789\n+{end}\n+after = 1\n");
	let drawn = redact(&diff, &[]);
	assert_eq!(drawn, "@@ -1,0 +1,5 @@\n+[secret]\n+[secret]\n+[secret]\n+[secret]\n+after = 1\n");
}

#[test]
fn a_key_block_cut_by_the_next_hunk_or_file_leaves_the_rest_of_the_diff_drawn() {
	let begin = format!("-----BEGIN {}-----", "PRIVATE KEY");
	let diff = format!(
		"@@ -1,0 +1,2 @@\n+{begin}\n+MIIEpAIBAAKCAQEA\n@@ -9,0 +9,1 @@\n+kept = 1\ndiff --git a/b.txt b/b.txt\n+++ b/b.txt\n"
	);
	let drawn = redact(&diff, &[]);
	assert_eq!(
		drawn,
		"@@ -1,0 +1,2 @@\n+[secret]\n+[secret]\n@@ -9,0 +9,1 @@\n+kept = 1\ndiff --git a/b.txt b/b.txt\n+++ b/b.txt\n"
	);
}

#[test]
fn removed_lines_context_and_ordinary_words_are_not_secrets_and_his_configured_strings_are() {
	let key = format!("AKI{}", "AIOSFODNN7EXAMPLE");
	let kebab = "the risk-assessment-and-mitigation-plan and task-runner-configuration-file-name";
	let diff = format!(
		"diff --git a/a.md b/a.md\n--- a/a.md\n+++ b/a.md\n@@ -1,1 +1,3 @@\n-old {key}\n+{kebab}\n+new line\n@@ -9,0 +11,1 @@\n+calendar https://example.org/private-feed-1234\n\
		 diff --git a/b b/b\nnew file mode 100644\n--- /dev/null\n+++ b/b\n@@ -0,0 +1 @@\n+++ b/c is content, not a header\n+text {key}\n"
	);
	let configured = strings(&["https://example.org/private-feed-1234"]);
	let hits = find_secrets(&diff, &configured);
	assert_eq!(hits, ["a.md:11", "b:2"]);
	assert!(find_secrets(&diff, &[]).iter().all(|hit| hit != "a.md:11"));
	// A hit in a context line (not added) stays unreported.
	let context = format!("diff --git a/c b/c\n--- a/c\n+++ b/c\n@@ -1,2 +1,3 @@\n {key}\n+x\n {key}\n");
	assert!(find_secrets(&context, &[]).is_empty());
}

#[test]
fn the_rows_say_each_non_empty_group_and_an_empty_surface_says_it_has_nothing() {
	let empty = Surface::default();
	assert!(empty.is_empty() && empty.rows().is_empty() && empty.lines().is_empty());
	assert_eq!(empty.section(), Section::Text { heading: Some(HEADING.to_owned()), body: NOTHING.to_owned() });
	assert_eq!(NOTHING, "Nothing that instructs agents, runs on its own, adds dependencies or holds a secret.");
	assert!(empty.secret_refusal("Finish").is_none());

	let surface = Surface {
		instructs: strings(&["AGENTS.md"]),
		runs: strings(&[".github/workflows/ci.yml", "mise.toml"]),
		dependencies: Dependencies { count: 12, first: (1..=10).map(|n| format!("dep{n}")).collect() },
		secrets: strings(&["src/a.rs:7"]),
		checks: strings(&["mise.toml (verify)"]),
		removed_tests: 2,
		fewer_assertions: 1,
	};
	assert_eq!(
		surface.rows(),
		[
			("Instructions for agents", "AGENTS.md".to_owned()),
			("Runs on its own", ".github/workflows/ci.yml, mise.toml".to_owned()),
			(
				"New dependencies",
				"12 added: dep1, dep2, dep3, dep4, dep5, dep6, dep7, dep8, dep9, dep10, and 2 more".to_owned()
			),
			("Secrets", "src/a.rs:7".to_owned()),
			("Checks changed", "mise.toml (verify), tests removed in 2 files, fewer assertions in 1 file".to_owned()),
		]
	);
	let Section::Facts { heading, rows } = surface.section() else { panic!("facts") };
	assert_eq!(heading.as_deref(), Some(HEADING));
	assert_eq!(rows.len(), 5);
	assert_eq!(surface.lines()[0], "What this change can do:");
	assert_eq!(surface.lines()[1], "Instructions for agents: AGENTS.md");
	assert!(is_surface(&surface.section()) && is_surface(&empty.section()));
	assert_eq!(
		surface.secret_refusal("Finish").unwrap(),
		"Finish: a secret is in the diff (src/a.rs:7). Remove it and commit again."
	);
	assert_eq!(
		surface.secret_refusal("not pushed").unwrap(),
		"not pushed: a secret is in the diff (src/a.rs:7). Remove it and commit again."
	);
}

fn git(dir: &Path, args: &[&str]) -> String {
	let mut command = std::process::Command::new("git");
	command.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(dir);
	env::apply_to(&mut command);
	let output = command.output().expect("running git");
	assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
	String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn write_file(repo: &Path, file: &str, text: &str) {
	let path = repo.join(file);
	std::fs::create_dir_all(path.parent().unwrap()).unwrap();
	std::fs::write(path, text).unwrap();
}

/// A repo whose `main` holds `base`, then a `feature/x` branch holding `change` over it, committed.
fn repo_with(dir: &Path, base: &[(&str, &str)], change: &[(&str, &str)]) -> PathBuf {
	std::fs::create_dir_all(dir).unwrap();
	git(dir, &["init", "-q", "-b", "main"]);
	write_file(dir, "README.md", "demo\n");
	for (file, text) in base {
		write_file(dir, file, text);
	}
	git(dir, &["add", "."]);
	git(dir, &["commit", "-q", "-m", "base"]);
	git(dir, &["checkout", "-q", "-b", "feature/x"]);
	for (file, text) in change {
		write_file(dir, file, text);
	}
	git(dir, &["add", "."]);
	git(dir, &["commit", "-q", "-m", "work"]);
	dir.to_path_buf()
}

#[tokio::test]
async fn read_finds_every_group_of_a_real_diff_and_keeps_no_secret_value() {
	let j = temp_jocasta();
	let key = format!("AKI{}", "AIOSFODNN7EXAMPLE");
	let base = [
		("package.json", r#"{"name":"a","scripts":{"test":"bun test"}}"#),
		("web/package.json", r#"{"name":"web","version":"1.0.0"}"#),
		("mise.toml", "[tasks.verify]\nrun = \"cargo test\"\n"),
		("Cargo.lock", "[[package]]\nname = \"serde\"\nversion = \"1\"\n"),
		("bun.lock", "{\n  \"packages\": {\n    \"ms\": [\"ms@2.1.3\", \"\", {}, \"sha\"],\n  }\n}\n"),
		("package-lock.json", r#"{"packages":{"":{},"node_modules/ms":{}}}"#),
		("src/app.test.ts", "test(\"a\", () => { expect(1).toBe(1); });\ntest(\"b\", () => { expect(2).toBe(2); });\n"),
	];
	let leak = format!("key = {key}\n");
	let change = [
		("AGENTS.md", "Do things.\n"),
		(".github/workflows/ci.yml", "on: push\n"),
		("package.json", r#"{"name":"a","scripts":{"test":"true","postinstall":"x"}}"#),
		("web/package.json", r#"{"name":"web","version":"2.0.0"}"#),
		("mise.toml", "[tasks.verify]\nrun = \"true\"\n"),
		(
			"Cargo.lock",
			"[[package]]\nname = \"serde\"\nversion = \"1\"\n\n[[package]]\nname = \"tokio\"\nversion = \"1\"\n\n[[package]]\nname = \"axum\"\nversion = \"1\"\n",
		),
		(
			"bun.lock",
			"{\n  \"packages\": {\n    \"ms\": [\"ms@2.1.3\", \"\", {}, \"sha\"],\n    \"left-pad\": [\"left-pad@1.3.0\", \"\", {}, \"sha\"],\n  }\n}\n",
		),
		("package-lock.json", r#"{"packages":{"":{},"node_modules/ms":{},"node_modules/chalk":{}}}"#),
		("src/app.test.ts", "test(\"a\", () => { expect(1).toBe(1); });\n"),
		("notes/leak.txt", leak.as_str()),
		("src/plain.rs", "fn main() {}\n"),
	];
	let repo = repo_with(&j.root().join("surface"), &base, &change);
	let configured = strings(&["plain-secret-value"]);
	let surface = read(&repo, "main...feature/x", &configured).await.unwrap().expect("a surface");
	assert_eq!(surface.instructs, ["AGENTS.md"]);
	assert_eq!(surface.runs, [".github/workflows/ci.yml", "mise.toml", "package.json"]);
	assert_eq!(
		surface.dependencies,
		Dependencies { count: 4, first: strings(&["axum", "chalk", "left-pad", "tokio"]) }
	);
	assert_eq!(surface.secrets, ["notes/leak.txt:1"]);
	assert_eq!(surface.checks, [".github/workflows/ci.yml", "mise.toml (verify)"]);
	assert_eq!((surface.removed_tests, surface.fewer_assertions), (1, 1));
	let said = serde_json::to_string(&surface).unwrap() + &format!("{:?}", surface.rows());
	assert!(!said.contains(&key), "{said}");
	// The proof carries it the same way when the review has set it.
	let mut proof = review_proof(&repo, "main...feature/x").await.unwrap().unwrap();
	assert_eq!(proof.surface, None);
	proof.surface = read_with(&repo, "main...feature/x", &configured, &proof).await.unwrap();
	assert_eq!(proof.surface.as_ref(), Some(&surface));
}

#[tokio::test]
async fn read_of_a_change_with_none_of_it_is_empty_and_a_configured_secret_is_found() {
	let j = temp_jocasta();
	let repo =
		repo_with(&j.root().join("quiet"), &[], &[("src/lib.rs", "pub fn a() {}\n"), ("web/package.json", "{}")]);
	let surface = read(&repo, "main...feature/x", &[]).await.unwrap().unwrap();
	assert!(surface.is_empty(), "{surface:?}");
	assert!(read(&repo, "main..feature/x", &[]).await.unwrap().is_none(), "only a three-dot range");
	assert!(read(&repo, "nope...feature/x", &[]).await.unwrap().is_none());
	write_file(&repo, "config.txt", "feed = https://example.org/private-feed-1234\n");
	git(&repo, &["add", "."]);
	git(&repo, &["commit", "-q", "-m", "more"]);
	let configured = strings(&["https://example.org/private-feed-1234"]);
	let found = read(&repo, "main...feature/x", &configured).await.unwrap().unwrap();
	assert_eq!(found.secrets, ["config.txt:1"]);
}
