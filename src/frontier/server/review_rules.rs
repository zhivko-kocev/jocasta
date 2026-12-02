//! A project's review rules (0733): `REVIEW.md` at the root of trunk, read with `git show <trunk>:REVIEW.md` and never
//! from a worktree, so a thread can't write the rules it is reviewed by. A rule is a `##` heading, an optional first
//! line `When: ` followed by glob patterns in backticks, and up to five lines of text (the rest is cut). The rules whose
//! patterns match a change's files, and the rules with no `When:`, go into the reviewer's prompt.
//!
//! The parser and the matcher are pure; [`section_for`] is their one git glue.

use std::path::Path;
use std::sync::LazyLock;

use globset::{Glob, GlobBuilder, GlobMatcher};
use regex::Regex;

use crate::kernel::git::{GitOptions, git_async};

#[cfg(test)]
#[path = "review_rules_tests.rs"]
mod tests;

/// The file's name at the root of trunk.
pub const FILE: &str = "REVIEW.md";

/// The lines of text a rule keeps; the rest of its text is cut.
pub const RULE_LINES: usize = 5;

/// The characters of one kept line.
const LINE_CHARS: usize = 300;

/// A file longer than this is not read: it is not a list of short rules.
const MAX_BYTES: usize = 64 * 1024;

/// One git call (CO-10): 30 s at most, off the event loop.
const GIT_MS: i64 = 30_000;

static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`([^`]+)`").expect("a valid pattern"));

/// One rule of `REVIEW.md`.
#[derive(Debug, Clone)]
pub struct Rule {
	pub heading: String,
	/// The `When:` patterns and their matchers; empty for a rule that applies to every change.
	pub when: Vec<(String, GlobMatcher)>,
	/// The rule's text, at most [`RULE_LINES`] lines.
	pub lines: Vec<String>,
}

impl Rule {
	/// Whether the rule applies to a change that touches `files`: it has no `When:`, or a pattern matches a file.
	pub fn applies(&self, files: &[String]) -> bool {
		self.when.is_empty()
			|| files.iter().any(|file| self.when.iter().any(|(_, matcher)| matcher.is_match(file.as_str())))
	}
}

/// A pattern as a matcher: like the change surface's, a name with no folder matches at any depth and a pattern with a
/// folder is rooted at the repository's top; `*` stays inside a folder, `**` crosses them.
fn matcher(pattern: &str) -> Option<GlobMatcher> {
	let rooted = pattern.strip_prefix('/').unwrap_or(pattern);
	let full = if rooted.contains('/') { rooted.to_owned() } else { format!("**/{rooted}") };
	let glob: Glob = GlobBuilder::new(&full).literal_separator(true).build().ok()?;
	Some(glob.compile_matcher())
}

/// The patterns of a `When:` line, `None` when it names none or one that isn't a glob.
fn patterns(rest: &str) -> Option<Vec<(String, GlobMatcher)>> {
	let found: Vec<&str> = PATTERN.captures_iter(rest).filter_map(|c| c.get(1)).map(|m| m.as_str().trim()).collect();
	if found.is_empty() || found.iter().any(|pattern| pattern.is_empty()) {
		return None;
	}
	found.into_iter().map(|pattern| Some((pattern.to_owned(), matcher(pattern)?))).collect()
}

/// The rules of `REVIEW.md`'s text, in file order. Text before the first `##` heading is not a rule. A rule with no
/// text, a heading with no words, or a `When:` line that holds no valid pattern is left out: a rule that can't say when
/// it applies must not apply to everything.
pub fn parse(text: &str) -> Vec<Rule> {
	struct Open {
		heading: String,
		when: Option<Option<Vec<(String, GlobMatcher)>>>,
		lines: Vec<String>,
	}
	let mut rules = Vec::new();
	let mut open: Option<Open> = None;
	let close = |open: Option<Open>, rules: &mut Vec<Rule>| {
		let Some(Open { heading, when, lines }) = open else { return };
		let when = match when {
			None => Vec::new(),
			Some(Some(patterns)) => patterns,
			Some(None) => return,
		};
		if !heading.is_empty() && !lines.is_empty() {
			rules.push(Rule { heading, when, lines });
		}
	};
	let mut in_fence = false;
	for raw in text.lines() {
		let line = raw.trim();
		if line.starts_with("```") {
			in_fence = !in_fence;
		}
		if !in_fence && let Some(heading) = line.strip_prefix("## ") {
			close(open.take(), &mut rules);
			open = Some(Open { heading: heading.trim().to_owned(), when: None, lines: Vec::new() });
			continue;
		}
		let Some(rule) = open.as_mut() else { continue };
		if line.is_empty() {
			continue;
		}
		if let Some(rest) = line.strip_prefix("When:")
			&& rule.when.is_none()
			&& rule.lines.is_empty()
		{
			rule.when = Some(patterns(rest));
			continue;
		}
		if rule.lines.len() < RULE_LINES {
			rule.lines.push(line.chars().take(LINE_CHARS).collect());
		}
	}
	close(open.take(), &mut rules);
	rules
}

/// What the reviewer's prompt gets: the heading `Rules for the files this change touches (from <label>):` and every
/// rule of `rules` that applies to `files`; `None` when none does.
pub fn section(rules: &[Rule], files: &[String], label: &str) -> Option<String> {
	let applying: Vec<&Rule> = rules.iter().filter(|rule| rule.applies(files)).collect();
	if applying.is_empty() {
		return None;
	}
	let mut text = format!("Rules for the files this change touches (from {label}):");
	for rule in applying {
		text.push_str(&format!("\n## {}", rule.heading));
		for line in &rule.lines {
			text.push_str(&format!("\n{line}"));
		}
	}
	Some(text)
}

/// The section for the change `range` in the repository at `cwd`, with the rules read from `rules_ref`'s `REVIEW.md`
/// (`git show`, never a file of a worktree) and called `label` in the heading. `None` without a file, without a
/// matching rule, or when git can't answer.
pub async fn section_for(cwd: &Path, rules_ref: &str, label: &str, range: &str) -> Option<String> {
	if rules_ref.is_empty() || rules_ref.starts_with('-') || range.starts_with('-') {
		return None;
	}
	let shown = git_async(cwd, &["show", &format!("{rules_ref}:{FILE}")], GIT_MS, GitOptions::default()).await.ok()?;
	if shown.code != Some(0) || shown.stdout.len() > MAX_BYTES {
		return None;
	}
	let rules = parse(&shown.stdout);
	if rules.is_empty() {
		return None;
	}
	let names = git_async(cwd, &["diff", "--name-only", range], GIT_MS, GitOptions::default()).await.ok()?;
	if names.code != Some(0) {
		return None;
	}
	let files: Vec<String> =
		names.stdout.lines().map(|file| file.trim().to_owned()).filter(|f| !f.is_empty()).collect();
	section(&rules, &files, label)
}
