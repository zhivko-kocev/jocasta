//! The project card of a new thread's facts (0734): what git and the file system tell about a project that a thread
//! would otherwise spend its first turns finding out: its layout, where its tests live, the files that change most with
//! their first comment line, the files that change with the ones its brief names, and how long its checks last.
//!
//! The pure parts take lists of paths and commits; the git parts read the tracked files and the last 200 commits.
//! Each part is a block of lines; an empty part is no lines.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use crate::frontier::server::worktrees::git_out;

/// How many commits the history parts look at.
const COMMITS: usize = 200;
/// The most lines of the layout part.
const LAYOUT_LINES: usize = 30;
/// The most subfolders a top-level folder lists beside it.
const SUBFOLDERS: usize = 4;
/// How many folders `Tests live in:` names.
const TEST_FOLDERS: usize = 5;
/// How many files `Changed most` lists.
const CHANGED_MOST: usize = 20;
/// A comment line is cut to this many characters.
const COMMENT_CHARS: usize = 80;
/// How many lines of a file are searched for its first comment.
const COMMENT_SEARCH_LINES: usize = 40;
/// How much of a file is read to find its first comment.
const COMMENT_SEARCH_BYTES: usize = 8 * 1024;
/// A commit that touches more files than this (a mass rename, a vendored drop) says nothing about what changes together.
const COMMIT_FILES_MAX: usize = 100;
/// The most files listed beside one named path, and how often they must have changed with it.
const TOGETHER_MAX: usize = 5;
const TOGETHER_MIN: usize = 3;
/// The most paths of a brief that get a `Often changed together with` line.
const BRIEF_PATHS_MAX: usize = 5;

/// The tracked files of `worktree`, `/`-separated.
pub async fn tracked_files(worktree: &Path) -> Vec<String> {
	let args = ["-c", "core.quotepath=off", "ls-files"];
	let listed = git_out(worktree, &args).await.ok().flatten().unwrap_or_default();
	listed.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

/// `Layout:` the top-level folders with their tracked-file counts and each one's largest subfolders, at most 30 lines.
pub fn layout(files: &[String]) -> Vec<String> {
	let mut tops: BTreeMap<&str, (usize, HashMap<&str, usize>)> = BTreeMap::new();
	let mut root = 0;
	for file in files {
		let mut parts = file.split('/');
		let (Some(top), Some(second)) = (parts.next(), parts.next()) else {
			root += 1;
			continue;
		};
		let entry = tops.entry(top).or_default();
		entry.0 += 1;
		// A file directly in the top folder has no subfolder to count.
		if parts.next().is_some() {
			*entry.1.entry(second).or_default() += 1;
		}
	}
	if tops.is_empty() {
		return Vec::new();
	}
	let mut lines = vec!["Layout:".to_owned()];
	if root > 0 {
		lines.push(format!("  ./ {root} files"));
	}
	for (top, (count, subs)) in tops {
		lines.push(format!("  {top}/ {count}"));
		let mut subs: Vec<(&str, usize)> = subs.into_iter().collect();
		subs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
		lines.extend(subs.into_iter().take(SUBFOLDERS).map(|(name, count)| format!("    {top}/{name}/ {count}")));
	}
	lines.truncate(LAYOUT_LINES);
	lines
}

/// Whether `path` is a test file: by its name (`*_test.*`, `*_tests.rs`, `*.test.*`, `*.spec.*`, `test_*.py`) or by a
/// folder named `tests`, `test` or `__tests__` above it.
fn is_test(path: &str) -> bool {
	let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
	let stem = name.split('.').next().unwrap_or(name);
	let dotted = name.split('.').skip(1).any(|part| part == "test" || part == "spec");
	dotted
		|| stem.ends_with("_test")
		|| stem.ends_with("_tests")
		|| (name.starts_with("test_") && name.ends_with(".py"))
		|| folders.split('/').any(|folder| matches!(folder, "tests" | "test" | "__tests__"))
}

/// `Tests live in:` the five folders with the most test files, each with its count.
pub fn test_folders(files: &[String]) -> Vec<String> {
	let mut counts: HashMap<&str, usize> = HashMap::new();
	for file in files.iter().filter(|file| is_test(file)) {
		let folder = file.rsplit_once('/').map_or(".", |(folder, _)| folder);
		*counts.entry(folder).or_default() += 1;
	}
	let mut counted: Vec<(&str, usize)> = counts.into_iter().collect();
	counted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
	if counted.is_empty() {
		return Vec::new();
	}
	let named: Vec<String> =
		counted.into_iter().take(TEST_FOLDERS).map(|(folder, count)| format!("{folder}/ ({count})")).collect();
	vec![format!("Tests live in: {}", named.join(", "))]
}

/// The files each of the last 200 commits touched, newest first; commits that touched none or too many are left out.
pub async fn recent_commits(worktree: &Path) -> Vec<Vec<String>> {
	let limit = format!("-{COMMITS}");
	let args = ["-c", "core.quotepath=off", "log", &limit, "--name-only", "--no-merges", "--format=%x00"];
	let text = git_out(worktree, &args).await.ok().flatten().unwrap_or_default();
	text.split('\0')
		.map(|chunk| chunk.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect::<Vec<String>>())
		.filter(|files| !files.is_empty() && files.len() <= COMMIT_FILES_MAX)
		.collect()
}

/// A line of a file as a comment's text: its marker and the spaces after it removed; `None` when it isn't a comment.
fn comment_text(line: &str) -> Option<&str> {
	let line = line.trim();
	if line.starts_with("#!") {
		return None;
	}
	for marker in ["//!", "///", "//", "<!--", "/**", "/*", "\"\"\"", "--", "#", ";", "*"] {
		if let Some(rest) = line.strip_prefix(marker) {
			return Some(rest.trim().trim_end_matches("-->").trim_end_matches("*/").trim());
		}
	}
	None
}

/// The first doc or comment line of a file's text, cut to 80 characters; `None` when its first lines hold none.
pub fn first_comment(text: &str) -> Option<String> {
	let line = text.lines().take(COMMENT_SEARCH_LINES).filter_map(comment_text).find(|text| !text.is_empty())?;
	Some(line.chars().take(COMMENT_CHARS).collect())
}

/// What `worktree` holds of `file`, up to the first 8 KB, when it is text.
fn head_of(worktree: &Path, file: &str) -> Option<String> {
	use std::io::Read;
	let mut buffer = vec![0_u8; COMMENT_SEARCH_BYTES];
	let mut open = std::fs::File::open(worktree.join(file)).ok()?;
	let read = open.read(&mut buffer).ok()?;
	buffer.truncate(read);
	// A cut inside a multi-byte character is the end of the text, not a binary file.
	match String::from_utf8(buffer) {
		Ok(text) => Some(text),
		Err(error) => {
			let valid = error.utf8_error().valid_up_to();
			(error.utf8_error().error_len().is_none() && valid > 0)
				.then(|| String::from_utf8_lossy(&error.into_bytes()[..valid]).into_owned())
		}
	}
}

/// `Changed most (last 200 commits):` the twenty tracked files most often in them, each with its first comment line.
pub fn changed_most(worktree: &Path, commits: &[Vec<String>], tracked: &HashSet<&str>) -> Vec<String> {
	let mut counts: HashMap<&str, usize> = HashMap::new();
	for file in commits.iter().flatten().filter(|file| tracked.contains(file.as_str())) {
		*counts.entry(file.as_str()).or_default() += 1;
	}
	let mut counted: Vec<(&str, usize)> = counts.into_iter().collect();
	counted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
	if counted.is_empty() {
		return Vec::new();
	}
	let mut lines = vec![format!("Changed most (last {COMMITS} commits):")];
	for (file, count) in counted.into_iter().take(CHANGED_MOST) {
		match head_of(worktree, file).as_deref().and_then(first_comment) {
			Some(comment) => lines.push(format!("  {file} ({count}): {comment}")),
			None => lines.push(format!("  {file} ({count})")),
		}
	}
	lines
}

/// The tracked files `brief` names: a word (in backticks or not, with a trailing `:line` or punctuation removed) that is
/// one of them, at most five, in the order the brief names them.
pub fn named_paths(brief: &str, tracked: &HashSet<&str>) -> Vec<String> {
	let mut named: Vec<String> = Vec::new();
	for word in brief.split(|c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '(' | ')' | '[' | ']' | ','))
	{
		let word = word.replace('\\', "/");
		let mut word = word.trim_start_matches("./").trim_end_matches(['.', ':', ';']);
		// `src/a.rs:42` and `src/a.rs:42:7`.
		while let Some((head, tail)) = word.rsplit_once(':') {
			if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
				break;
			}
			word = head;
		}
		if tracked.contains(word) && !named.iter().any(|known| known == word) {
			named.push(word.to_owned());
			if named.len() == BRIEF_PATHS_MAX {
				break;
			}
		}
	}
	named
}

/// `Often changed together with <path>:` for each of `paths`, the five files that changed with it in three or more of
/// the commits (most often first, then by name); a path with none has no line.
pub fn together(commits: &[Vec<String>], paths: &[String], tracked: &HashSet<&str>) -> Vec<String> {
	let mut lines = Vec::new();
	for path in paths {
		let mut counts: HashMap<&str, usize> = HashMap::new();
		for commit in commits.iter().filter(|commit| commit.contains(path)) {
			for file in commit.iter().filter(|file| *file != path && tracked.contains(file.as_str())) {
				*counts.entry(file.as_str()).or_default() += 1;
			}
		}
		let mut counted: Vec<(&str, usize)> = counts.into_iter().filter(|(_, count)| *count >= TOGETHER_MIN).collect();
		counted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
		if counted.is_empty() {
			continue;
		}
		let named: Vec<String> =
			counted.into_iter().take(TOGETHER_MAX).map(|(file, count)| format!("{file} ({count})")).collect();
		lines.push(format!("Often changed together with {path}: {}", named.join(", ")));
	}
	lines
}

/// How long a check ran, as the card says it: `800 ms`, `12 s`, `3 min 4 s`.
pub fn duration_said(ms: i64) -> String {
	if ms < 1_000 {
		return format!("{ms} ms");
	}
	let seconds = (ms + 500) / 1_000;
	if seconds < 60 { format!("{seconds} s") } else { format!("{} min {} s", seconds / 60, seconds % 60) }
}

/// `Checks:` each of `tasks` with the duration of its last run on record, or `no run on record`. A run is on record
/// under `<checks>/<tree 12>/<task>.json` (0542); the project's own trees are those of its last 30 commits, so a run of
/// another project's task of the same name never shows here.
pub async fn checks_line(worktree: &Path, checks: &Path, tasks: &[String]) -> Vec<String> {
	if tasks.is_empty() {
		return Vec::new();
	}
	let args = ["log", "-30", "--format=%T"];
	let trees = git_out(worktree, &args).await.ok().flatten().unwrap_or_default();
	let trees: Vec<&str> = trees.lines().filter(|tree| tree.len() >= 12).collect();
	let said: Vec<String> = tasks
		.iter()
		.map(|task| {
			let ms = trees.iter().find_map(|tree| {
				let file = checks.join(&tree[..12]).join(format!("{task}.json"));
				let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
				value.get("ms")?.as_f64().map(|ms| ms as i64)
			});
			match ms {
				Some(ms) => format!("{task} {}", duration_said(ms)),
				None => format!("{task} (no run on record)"),
			}
		})
		.collect();
	vec![format!("Checks: {}", said.join(", "))]
}

/// `Tools:` the lines of `mise current` as one list; empty when mise said nothing.
pub fn tools_line(current: &str) -> Vec<String> {
	let tools: Vec<String> = current
		.lines()
		.map(|line| line.split_whitespace().collect::<Vec<&str>>().join(" "))
		.filter(|line| !line.is_empty())
		.collect();
	if tools.is_empty() { Vec::new() } else { vec![format!("Tools: {}", tools.join(", "))] }
}

#[cfg(test)]
#[path = "project_card_tests.rs"]
mod tests;
