//! What a change can do (0727): the files of a diff that instruct agents, run on their own, add dependencies, hold a
//! secret or change the checks, read from `git diff --name-status <trunk>...<head>` and the diff's added lines. The page
//! of a thread or a pull request shows it as `What this change can do`, his Allow boxes carry its rows, and a secret
//! refuses every door (0726). A secret's value is never kept: only `path:line`.
//!
//! The classifiers are pure (a path list, a diff's text, a lockfile's text); `read` is their one git glue.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use globset::{Glob, GlobSet, GlobSetBuilder};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::frontier::brief::model::{Fact, Section};
use crate::frontier::server::review_proof::{ReviewProof, review_proof};
use crate::shared::errors::Result;
use crate::shared::git::{GitOptions, git_async};

#[cfg(test)]
#[path = "change_surface_tests.rs"]
mod tests;

/// The section's heading on a brief.
pub const HEADING: &str = "What this change can do";

/// What the section says when every group is empty.
pub const NOTHING: &str = "Nothing that instructs agents, runs on its own, adds dependencies or holds a secret.";

/// One git call of the surface (CO-10): 30 s at most, off the event loop.
const SURFACE_GIT_MS: i64 = 30_000;

/// Names a row lists before "and N more".
const NAMED: usize = 10;

/// The most secret hits kept; the rest are not counted.
const MAX_HITS: usize = 50;

/// Files that tell an agent what to do, by glob: a name with no folder matches at any depth.
const INSTRUCTS: [&str; 14] = [
	"**/AGENTS.md",
	"**/CLAUDE.md",
	"**/GEMINI.md",
	"**/REVIEW.md",
	"**/HUMAN.md",
	"**/.cursorrules",
	".cursor/**",
	".claude/**",
	".omp/**",
	".agents/**",
	".github/copilot-instructions.md",
	"**/SKILL.md",
	"**/.mcp.json",
	"**/mcp.json",
];

/// Files something runs from without anyone starting it: CI, task runners, hooks, builds and images.
const RUNS: [&str; 14] = [
	".github/workflows/**",
	".gitlab-ci.yml",
	"azure-pipelines.yml",
	"**/mise.toml",
	"**/.mise.toml",
	".config/mise/**",
	"**/.envrc",
	"**/Makefile",
	"**/justfile",
	"**/build.rs",
	".husky/**",
	".pre-commit-config.yaml",
	"**/Dockerfile*",
	"**/docker-compose*.yml",
];

/// Files that decide whether the checks pass (the mise tasks are read separately).
const CHECKS: [&str; 11] = [
	".github/workflows/**",
	".gitlab-ci.yml",
	"azure-pipelines.yml",
	".config/nextest.toml",
	"**/jest.config.*",
	"**/vitest.config.*",
	"**/pytest.ini",
	"**/clippy.toml",
	"**/biome.json",
	"**/.eslintrc*",
	"**/deny.toml",
];

/// The mise tasks whose definitions are checks.
const CHECK_TASKS: [&str; 4] = ["verify", "test", "quick", "prepush"];

fn globs(patterns: &[&str]) -> GlobSet {
	let mut builder = GlobSetBuilder::new();
	for pattern in patterns {
		builder.add(Glob::new(pattern).expect("a valid glob"));
	}
	builder.build().expect("a valid glob set")
}

static INSTRUCTS_SET: LazyLock<GlobSet> = LazyLock::new(|| globs(&INSTRUCTS));
static RUNS_SET: LazyLock<GlobSet> = LazyLock::new(|| globs(&RUNS));
static CHECKS_SET: LazyLock<GlobSet> = LazyLock::new(|| globs(&CHECKS));

/// The secrets' shapes (0727), after a word boundary so `risk-…` and `task-…` words are not keys; the key shapes
/// are those of AWS, GitHub, Anthropic and OpenAI-style keys, Slack tokens and PEM private keys.
static SECRET_SHAPES: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(
		r"(?-u:\b)(?:AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,}|sk-ant-[A-Za-z0-9_-]{20,}|sk-[A-Za-z0-9_-]{20,}|xox[baprs]-[A-Za-z0-9-]{10,})|-----BEGIN [A-Z ]*PRIVATE KEY-----",
	)
	.expect("a valid pattern")
});

/// A hunk header's first new line: `@@ -12,5 +14,7 @@`.
static HUNK_NEW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@@ -\S+ \+(\d+)").expect("a valid pattern"));

/// A Cargo.lock, uv.lock or poetry.lock package's name.
static TOML_PACKAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^name = "([^"]+)""#).expect("a valid pattern"));

/// A bun.lock package: `"key": ["name@version", …`.
static BUN_PACKAGE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r#":\s*\[\s*"(@?[^"@]+)@[^"]*""#).expect("a valid pattern"));

/// A pnpm-lock.yaml package key: `/name@1.0.0:`, `'@scope/name@1.0.0(peer)':` or the older `/name/1.0.0:`.
static PNPM_PACKAGE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r#"^ {2}'?/?((?:@[^/@'\s]+/)?[^/@'\s:]+)(?:@|/)[0-9]"#).expect("a valid pattern"));

/// A yarn.lock entry's header: `name@^1, name@^2:` or berry's `"name@npm:^1":`.
static YARN_PACKAGE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r#"^"?((?:@[^/@",\s]+/)?[^@",\s/]+)@"#).expect("a valid pattern"));

/// The new dependencies of a change: how many, and the first ten by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependencies {
	pub count: usize,
	pub first: Vec<String>,
}

/// What a diff can do (0727). Paths and names only; a secret is a `path:line`, never its value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Surface {
	/// Changed files that instruct agents.
	pub instructs: Vec<String>,
	/// Changed files that run on their own, and a `package.json` whose scripts changed.
	pub runs: Vec<String>,
	/// Package names the lockfiles hold at the head and not at the base.
	pub dependencies: Dependencies,
	/// `path:line` of each added line that holds one of his secrets or the shape of a key.
	pub secrets: Vec<String>,
	/// Changed files that decide the checks; a mise file names the check tasks it changed.
	pub checks: Vec<String>,
	/// Test files that lost tests (the weakened-tests proof of 0610).
	pub removed_tests: usize,
	/// Test files that lost more assertions than they gained.
	pub fewer_assertions: usize,
}

/// `items` as a row says them: the first ten, then `and N more`.
fn named(items: &[String], total: usize) -> String {
	let shown = items.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
	match total.saturating_sub(items.len().min(NAMED)) {
		0 => shown,
		more => format!("{shown}, and {more} more"),
	}
}

impl Surface {
	/// Whether every group is empty.
	pub fn is_empty(&self) -> bool {
		self.rows().is_empty()
	}

	/// One row per non-empty group: its name and what is in it.
	pub fn rows(&self) -> Vec<(&'static str, String)> {
		let mut rows = Vec::new();
		let mut row = |label: &'static str, text: String| rows.push((label, text));
		if !self.instructs.is_empty() {
			row("Instructions for agents", named(&self.instructs, self.instructs.len()));
		}
		if !self.runs.is_empty() {
			row("Runs on its own", named(&self.runs, self.runs.len()));
		}
		if self.dependencies.count > 0 {
			let all = &self.dependencies;
			row("New dependencies", format!("{} added: {}", all.count, named(&all.first, all.count)));
		}
		if !self.secrets.is_empty() {
			row("Secrets", named(&self.secrets, self.secrets.len()));
		}
		let mut checks = self.checks.clone();
		let files = |count: usize| if count == 1 { "1 file".to_owned() } else { format!("{count} files") };
		if self.removed_tests > 0 {
			checks.push(format!("tests removed in {}", files(self.removed_tests)));
		}
		if self.fewer_assertions > 0 {
			checks.push(format!("fewer assertions in {}", files(self.fewer_assertions)));
		}
		if !checks.is_empty() {
			row("Checks changed", checks.join(", "));
		}
		rows
	}

	/// The rows as the lines an Allow box carries; none when every group is empty.
	pub fn lines(&self) -> Vec<String> {
		let rows = self.rows();
		if rows.is_empty() {
			return Vec::new();
		}
		let mut lines = vec![format!("{HEADING}:")];
		lines.extend(rows.into_iter().map(|(label, text)| format!("{label}: {text}")));
		lines
	}

	/// The page's section: facts, one row per non-empty group, or the one line that says there is none.
	pub fn section(&self) -> Section {
		let rows: Vec<Fact> =
			self.rows().into_iter().map(|(label, value)| Fact { label: label.to_owned(), value, url: None }).collect();
		let heading = Some(HEADING.to_owned());
		if rows.is_empty() {
			Section::Text { heading, body: NOTHING.to_owned() }
		} else {
			Section::Facts { heading, rows }
		}
	}

	/// The reason a door refuses when the diff holds a secret, `<prefix>: a secret is in the diff (<path>:<line>). Remove
	/// it and commit again.`; `None` when it holds none.
	pub fn secret_refusal(&self, prefix: &str) -> Option<String> {
		(!self.secrets.is_empty()).then(|| {
			format!(
				"{prefix}: a secret is in the diff ({}). Remove it and commit again.",
				named(&self.secrets, self.secrets.len())
			)
		})
	}
}

/// Whether `section` is the page's `What this change can do`.
pub fn is_surface(section: &Section) -> bool {
	match section {
		Section::Facts { heading, .. } | Section::Text { heading, .. } => heading.as_deref() == Some(HEADING),
		_ => false,
	}
}

/// A file's name without its folders.
fn base_name(path: &str) -> &str {
	path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The changed paths that instruct agents, that run on their own and that decide the checks, each in the order given.
pub fn classify_paths(paths: &[String]) -> (Vec<String>, Vec<String>, Vec<String>) {
	let pick = |set: &GlobSet| paths.iter().filter(|path| set.is_match(path.as_str())).cloned().collect();
	(pick(&INSTRUCTS_SET), pick(&RUNS_SET), pick(&CHECKS_SET))
}

/// The `path:line` of every added line of a `-U0` diff that holds one of `configured` or has the shape of a key. Only
/// the place is kept.
pub fn find_secrets(diff: &str, configured: &[String]) -> Vec<String> {
	let mut hits: Vec<String> = Vec::new();
	let (mut path, mut line, mut in_hunk) = (String::new(), 0_usize, false);
	for text in diff.lines() {
		if let Some(rest) = text.strip_prefix("diff --git ") {
			in_hunk = false;
			path = rest.rsplit_once(" b/").map_or(rest, |(_, name)| name).to_owned();
		} else if !in_hunk && let Some(name) = text.strip_prefix("+++ b/") {
			path = name.trim_end_matches('\t').to_owned();
		} else if text.starts_with("@@") {
			in_hunk = true;
			line = HUNK_NEW.captures(text).and_then(|caps| caps[1].parse().ok()).unwrap_or(1);
		} else if in_hunk && let Some(added) = text.strip_prefix('+') {
			if SECRET_SHAPES.is_match(added) || configured.iter().any(|secret| added.contains(secret.as_str())) {
				let place = format!("{path}:{line}");
				if hits.len() < MAX_HITS && !hits.contains(&place) {
					hits.push(place);
				}
			}
			line += 1;
		} else if in_hunk && text.starts_with(' ') {
			line += 1;
		}
	}
	hits
}

/// `diff` with every secret `find_secrets` would name blanked to `[secret]`, and every line of a private key block
/// after its marker, so a brief's Diff section never carries the value (0727). Each line keeps its diff prefix.
pub fn redact(diff: &str, configured: &[String]) -> String {
	let mut out = String::with_capacity(diff.len());
	let mut in_key = false;
	for line in diff.split_inclusive('\n') {
		let (body, end) = line.strip_suffix('\n').map_or((line, ""), |body| (body, "\n"));
		// A hunk or file header ends a key block whose end marker the diff doesn't show.
		if in_key && (body.starts_with("@@") || body.starts_with("diff --git ")) {
			in_key = false;
		}
		if in_key {
			in_key = !body.contains("PRIVATE KEY-----");
			let prefix = body.chars().next().filter(|c| matches!(c, '+' | '-' | ' ')).map_or(0, char::len_utf8);
			out.push_str(&body[..prefix]);
			out.push_str("[secret]");
		} else {
			in_key = body.contains("-----BEGIN ") && body.contains("PRIVATE KEY-----") && !body.contains("-----END ");
			let mut text = SECRET_SHAPES.replace_all(body, "[secret]").into_owned();
			for secret in configured.iter().filter(|secret| !secret.is_empty()) {
				text = text.replace(secret.as_str(), "[secret]");
			}
			out.push_str(&text);
		}
		out.push_str(end);
	}
	out
}

/// Whether `path` is a lockfile whose package names `lock_names` reads.
fn is_lockfile(path: &str) -> bool {
	matches!(
		base_name(path),
		"Cargo.lock"
			| "bun.lock"
			| "package-lock.json"
			| "pnpm-lock.yaml"
			| "yarn.lock"
			| "uv.lock"
			| "poetry.lock"
			| "go.sum"
	)
}

/// The package names a lockfile holds, read just far enough to name them: no versions, no sources.
pub fn lock_names(path: &str, text: &str) -> BTreeSet<String> {
	let by_line = |re: &Regex, lines: &mut dyn Iterator<Item = &str>| -> BTreeSet<String> {
		lines.filter_map(|line| re.captures(line).map(|caps| caps[1].to_owned())).collect()
	};
	match base_name(path) {
		"Cargo.lock" | "uv.lock" | "poetry.lock" => {
			// The name that follows a `[[package]]` header.
			let mut names = BTreeSet::new();
			let mut after_header = false;
			for line in text.lines() {
				if line.trim() == "[[package]]" {
					after_header = true;
				} else if after_header && let Some(caps) = TOML_PACKAGE.captures(line) {
					names.insert(caps[1].to_owned());
					after_header = false;
				}
			}
			names
		}
		"bun.lock" => BUN_PACKAGE.captures_iter(text).map(|caps| caps[1].to_owned()).collect(),
		"pnpm-lock.yaml" => by_line(&PNPM_PACKAGE, &mut text.lines()),
		"yarn.lock" => by_line(
			&YARN_PACKAGE,
			&mut text.lines().filter(|line| !line.starts_with([' ', '#']) && line.ends_with(':')),
		),
		"package-lock.json" => npm_names(text),
		"go.sum" => text.lines().filter_map(|line| line.split_whitespace().next().map(str::to_owned)).collect(),
		_ => BTreeSet::new(),
	}
}

/// A `package-lock.json`'s names: the last `node_modules/<name>` of each `packages` key, and every `dependencies` key
/// of the older format, nested ones included.
fn npm_names(text: &str) -> BTreeSet<String> {
	fn nested(value: &Value, names: &mut BTreeSet<String>) {
		if let Some(dependencies) = value.get("dependencies").and_then(Value::as_object) {
			for (name, inner) in dependencies {
				names.insert(name.clone());
				nested(inner, names);
			}
		}
	}
	let mut names = BTreeSet::new();
	let Ok(lock) = serde_json::from_str::<Value>(text) else { return names };
	if let Some(packages) = lock.get("packages").and_then(Value::as_object) {
		for key in packages.keys() {
			if let Some((_, name)) = key.rsplit_once("node_modules/") {
				names.insert(name.to_owned());
			}
		}
	}
	nested(&lock, &mut names);
	names
}

/// Whether the `scripts` of two `package.json` texts differ; a file that doesn't parse counts as changed when its text
/// does.
pub fn scripts_changed(base: &str, head: &str) -> bool {
	let scripts = |text: &str| {
		if text.trim().is_empty() {
			return Ok(None);
		}
		serde_json::from_str::<Value>(text).map(|json| json.get("scripts").cloned())
	};
	match (scripts(base), scripts(head)) {
		(Ok(before), Ok(after)) => before != after,
		_ => base != head,
	}
}

/// One mise task's definition as text: its table's lines, and its line of a `[tasks]` table; blank lines and comments
/// left out.
fn task_definition(toml: &str, name: &str) -> String {
	let (own, inline) = (format!("tasks.{name}"), [format!("{name} "), format!("{name}="), format!("\"{name}\"")]);
	let (mut inside, mut in_tasks) = (false, false);
	let mut text = String::new();
	for raw in toml.lines() {
		let line = raw.trim();
		if line.is_empty() || line.starts_with('#') {
			continue;
		}
		if line.starts_with('[') {
			let header = line.trim_matches(['[', ']']).replace('"', "");
			let header = header.trim();
			in_tasks = header == "tasks";
			inside = header == own || header.starts_with(&format!("{own}."));
			if !inside {
				continue;
			}
		} else if !(inside || in_tasks && inline.iter().any(|start| line.starts_with(start.as_str()))) {
			continue;
		}
		text.push_str(line);
		text.push('\n');
	}
	text
}

/// The check tasks (`verify`, `test`, `quick`, `prepush`) whose definitions differ between two mise files.
pub fn check_tasks_changed(base: &str, head: &str) -> Vec<&'static str> {
	CHECK_TASKS.into_iter().filter(|name| task_definition(base, name) != task_definition(head, name)).collect()
}

/// A file of `rev` as text; `None` when it isn't there.
async fn show(cwd: &Path, rev: &str, path: &str) -> Result<Option<String>> {
	let run = git_async(cwd, &["show", &format!("{rev}:{path}")], SURFACE_GIT_MS, GitOptions::default()).await?;
	Ok((run.code == Some(0)).then_some(run.stdout))
}

/// A git call's stdout; `None` when git exits non-zero.
async fn text_of(cwd: &Path, args: &[&str]) -> Result<Option<String>> {
	let run = git_async(cwd, args, SURFACE_GIT_MS, GitOptions::default()).await?;
	Ok((run.code == Some(0)).then_some(run.stdout))
}

/// The surface of `range` (`<base>...<head>`) in `cwd`, with `secrets` his configured secret strings. `None` when git
/// can't tell.
pub async fn read(cwd: &Path, range: &str, secrets: &[String]) -> Result<Option<Surface>> {
	match review_proof(cwd, range).await? {
		Some(proof) => read_with(cwd, range, secrets, &proof).await,
		None => Ok(None),
	}
}

/// [`read`] for a caller that has the range's proof already: its removed-test and fewer-assertion counts are the surface's.
pub async fn read_with(cwd: &Path, range: &str, secrets: &[String], proof: &ReviewProof) -> Result<Option<Surface>> {
	let Some((left, right)) = range.split_once("...") else { return Ok(None) };
	let unquoted = ["-c", "core.quotePath=false"];
	let diff_of = |flags: &[&'static str]| {
		let mut args: Vec<&str> = unquoted.to_vec();
		args.extend(["diff", "--no-color", "--no-ext-diff", "--no-renames"]);
		args.extend(flags);
		args.push(range);
		args
	};
	let (status_args, diff_args, base_args) =
		(diff_of(&["--name-status"]), diff_of(&["-U0"]), ["merge-base", left, right]);
	let (names, diff, base) =
		tokio::try_join!(text_of(cwd, &status_args), text_of(cwd, &diff_args), text_of(cwd, &base_args))?;
	let (Some(names), Some(diff), Some(base)) = (names, diff, base) else { return Ok(None) };
	let base = base.trim();
	let paths: Vec<String> =
		names.lines().filter_map(|line| line.split_once('\t').map(|(_, path)| path.to_owned())).collect();
	let (instructs, mut runs, mut checks) = classify_paths(&paths);
	let mut added_names = BTreeSet::new();
	for path in &paths {
		let name = base_name(path);
		if name == "package.json" || name == "mise.toml" || name == ".mise.toml" || is_lockfile(path) {
			let (before, after) = tokio::try_join!(show(cwd, base, path), show(cwd, right, path))?;
			let (before, after) = (before.unwrap_or_default(), after.unwrap_or_default());
			if name == "package.json" {
				if scripts_changed(&before, &after) {
					runs.push(path.clone());
				}
			} else if is_lockfile(path) {
				let known = lock_names(path, &before);
				added_names.extend(lock_names(path, &after).into_iter().filter(|name| !known.contains(name)));
			} else if let tasks @ [_, ..] = check_tasks_changed(&before, &after).as_slice() {
				checks.push(format!("{path} ({})", tasks.join(", ")));
			}
		}
	}
	runs.sort();
	runs.dedup();
	let count = |files: &Option<Vec<String>>| files.as_ref().map_or(0, Vec::len);
	Ok(Some(Surface {
		instructs,
		runs,
		dependencies: Dependencies { count: added_names.len(), first: added_names.into_iter().take(NAMED).collect() },
		secrets: find_secrets(&diff, secrets),
		checks,
		removed_tests: count(&proof.removed_tests),
		fewer_assertions: count(&proof.fewer_assertions),
	}))
}
