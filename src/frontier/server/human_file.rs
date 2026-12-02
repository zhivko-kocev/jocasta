//! `HUMAN.md` (0745): what he wants agents to know about him. His own file is `~/.jocasta/agent/HUMAN.md`; a project's
//! is `HUMAN.md` at the root of trunk, read with `git show <trunk>:HUMAN.md` and never from a worktree, so a thread
//! can't write what it is told about him (as `review_rules.rs` reads `REVIEW.md`, 0733). Five sections by exact `##`
//! heading, all optional, each cut at [`SECTION_LINES`] lines. A thread's first prompt gets the first four
//! ([`thread_block`]); the review prompt gets `Taste` and `Rules I break on purpose` ([`review_block`]).

use std::path::Path;

use crate::kernel::git::{GitOptions, git_async};
use crate::shared::paths::config_dir;

#[cfg(test)]
#[path = "human_file_tests.rs"]
mod tests;

/// The file's name, in his config folder and at the root of a project's trunk.
pub const FILE: &str = "HUMAN.md";

/// The sections, by their exact `##` heading, in the order the blocks give them.
pub const SECTIONS: [&str; 5] =
	["Taste", "Rules I break on purpose", "By hand", "Ask me like this", "Decisions that are mine"];

/// The lines a section keeps; the rest is cut.
pub const SECTION_LINES: usize = 40;

/// The characters of one kept line.
const LINE_CHARS: usize = 300;

/// A file longer than this is not read.
const MAX_BYTES: u64 = 64 * 1024;

/// One git call (CO-10): 30 s at most, off the event loop.
const GIT_MS: i64 = 30_000;

/// The sections a thread's first prompt carries: all but `Decisions that are mine`.
const THREAD_SECTIONS: [usize; 4] = [0, 1, 2, 3];

/// The sections the review prompt carries: `Taste` and `Rules I break on purpose`.
const REVIEW_SECTIONS: [usize; 2] = [0, 1];

/// One `HUMAN.md`: the lines of each of [`SECTIONS`], in that order; an absent section has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Human(pub [Vec<String>; 5]);

/// The sections of `HUMAN.md`'s text. Text before the first `##` heading or under another `##` heading is no section,
/// and a `##` inside a code fence is text. Blank lines are dropped; a heading given twice adds to its section.
pub fn parse(text: &str) -> Human {
	let mut human = Human::default();
	let mut open: Option<usize> = None;
	let mut in_fence = false;
	for raw in text.lines() {
		let line = raw.trim_end();
		if line.trim_start().starts_with("```") {
			in_fence = !in_fence;
		}
		if !in_fence && let Some(heading) = line.strip_prefix("## ") {
			open = SECTIONS.iter().position(|name| *name == heading.trim());
			continue;
		}
		let Some(index) = open else { continue };
		let lines = &mut human.0[index];
		if !line.trim().is_empty() && lines.len() < SECTION_LINES {
			lines.push(line.chars().take(LINE_CHARS).collect());
		}
	}
	human
}

/// His own `HUMAN.md`; `None` when it is absent, unreadable or over 64 KiB.
pub fn his() -> Option<Human> {
	let file = config_dir().join(FILE);
	if std::fs::metadata(&file).ok()?.len() > MAX_BYTES {
		return None;
	}
	Some(parse(&std::fs::read_to_string(&file).ok()?))
}

/// The project's `HUMAN.md` at `trunk` (`git show`, never a file of a worktree) in the repository at `cwd`; `None`
/// without a trunk or a file, over 64 KiB, or when git can't answer.
pub async fn project(cwd: &Path, trunk: Option<&str>) -> Option<Human> {
	let trunk = trunk.filter(|trunk| !trunk.is_empty() && !trunk.starts_with('-'))?;
	let shown = git_async(cwd, &["show", &format!("{trunk}:{FILE}")], GIT_MS, GitOptions::default()).await.ok()?;
	if shown.code != Some(0) || shown.stdout.len() as u64 > MAX_BYTES {
		return None;
	}
	Some(parse(&shown.stdout))
}

/// `heading` and then, for his file (`His own:`) and the project's (`This project's (from <trunk>):`), each of
/// `sections` it holds as `## <heading>` and its lines; `None` when neither holds any of them.
fn block(heading: &str, his: Option<&Human>, project: Option<(&Human, &str)>, sections: &[usize]) -> Option<String> {
	let mut text = heading.to_owned();
	let mut any = false;
	let files = [
		his.map(|human| (human, "His own:".to_owned())),
		project.map(|(human, trunk)| (human, format!("This project's (from {trunk}):"))),
	];
	for (human, label) in files.into_iter().flatten() {
		let held: Vec<usize> = sections.iter().copied().filter(|index| !human.0[*index].is_empty()).collect();
		if held.is_empty() {
			continue;
		}
		any = true;
		text.push('\n');
		text.push_str(&label);
		for index in held {
			text.push_str(&format!("\n## {}", SECTIONS[index]));
			for line in &human.0[index] {
				text.push('\n');
				text.push_str(line);
			}
		}
	}
	any.then_some(text)
}

/// What a thread's first prompt carries after the start facts: `From HUMAN.md (his; follow it):` with `Taste`,
/// `Rules I break on purpose`, `By hand` and `Ask me like this`, his file then the project's at `trunk`.
pub fn thread_block(his: Option<&Human>, project: Option<(&Human, &str)>) -> Option<String> {
	block("From HUMAN.md (his; follow it):", his, project, &THREAD_SECTIONS)
}

/// What the review prompt carries: `Settled by him (never a finding):` with `Taste` and `Rules I break on purpose`,
/// his file then the project's at `trunk`.
pub fn review_block(his: Option<&Human>, project: Option<(&Human, &str)>) -> Option<String> {
	block("Settled by him (never a finding):", his, project, &REVIEW_SECTIONS)
}

/// [`thread_block`] for his file and the project's at `trunk` in the repository at `cwd`.
pub async fn thread_section(cwd: &Path, trunk: Option<&str>) -> Option<String> {
	let project = project(cwd, trunk).await;
	thread_block(his().as_ref(), project.as_ref().zip(trunk))
}

/// [`review_block`] for his file and the project's at `trunk` in the repository at `cwd`.
pub async fn review_section(cwd: &Path, trunk: Option<&str>) -> Option<String> {
	let project = project(cwd, trunk).await;
	review_block(his().as_ref(), project.as_ref().zip(trunk))
}
