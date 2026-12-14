//! The weight of context files (0771): what omp sends with every request of a project's panes, from the files its
//! context-files page names, estimated at 4 bytes a token; and Jocasta's own prompt parts.

use std::fs;
use std::path::Path;

use crate::shared::projects::Project;
use crate::shared::prompt::without_leading_comment;

/// The project files omp loads from a folder (https://omp.sh/docs/context-files): of the first group, the first one
/// present; `.omp/RULES.md` beside it; `AGENTS.local.md` as the overlay's `contextFiles.extra` (0449).
pub const CONTEXT_FILES: [&str; 6] =
	[".omp/AGENTS.md", ".claude/CLAUDE.md", ".agents/AGENTS.md", ".agent/AGENTS.md", "AGENTS.md", "CLAUDE.md"];
/// Loaded beside the one of [`CONTEXT_FILES`].
pub const CONTEXT_EXTRAS: [&str; 2] = [".omp/RULES.md", "AGENTS.local.md"];
/// The estimate of a context file's tokens (0771): about four bytes of English text to a token.
pub const BYTES_PER_TOKEN: u64 = 4;
/// Above this a project's context files are flagged.
pub const CONTEXT_WARN_TOKENS: u64 = 2_500;

/// A project's context files as omp would load them from its main checkout: each file and its tokens, and the sum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextWeight {
	pub project: String,
	pub files: Vec<(String, u64)>,
	pub tokens: u64,
}

impl ContextWeight {
	/// `acme-api  AGENTS.md, .omp/RULES.md  about 1,800 tokens a request`, and ` · above 2,500: …` past the line.
	pub fn usage_line(&self) -> String {
		let names: Vec<&str> = self.files.iter().map(|(name, _)| name.as_str()).collect();
		let mut line =
			format!("{}  {}  about {} tokens a request", self.project, names.join(", "), thousands(self.tokens));
		if self.tokens > CONTEXT_WARN_TOKENS {
			line.push_str(&format!(
				" · above {}: move what only some tasks need into a skill",
				thousands(CONTEXT_WARN_TOKENS)
			));
		}
		line
	}
}

fn tokens_of(bytes: u64) -> u64 {
	bytes.div_ceil(BYTES_PER_TOKEN)
}

/// The context files of `project`'s main checkout; none present is an empty list and 0 tokens.
pub fn context_weight(project: &Project) -> ContextWeight {
	let size = |name: &str| fs::metadata(project.main_path.join(name)).ok().filter(|m| m.is_file()).map(|m| m.len());
	let first = CONTEXT_FILES.iter().find_map(|name| size(name).map(|bytes| (*name, bytes)));
	let extras = CONTEXT_EXTRAS.iter().filter_map(|name| size(name).map(|bytes| (*name, bytes)));
	let files: Vec<(String, u64)> =
		first.into_iter().chain(extras).map(|(name, bytes)| (name.to_owned(), tokens_of(bytes))).collect();
	let tokens = files.iter().map(|(_, tokens)| tokens).sum();
	ContextWeight { project: project.name.clone(), files, tokens }
}

/// Jocasta's own prompt parts in tokens: a thread's (`ponytail.md` without its leading comment) and the boss's
/// (`boss-manual.md`); 0 for a file that can't be read.
pub fn own_prompt_tokens(config_dir: &Path) -> (u64, u64) {
	let read = |name: &str| fs::read_to_string(config_dir.join(name)).unwrap_or_default();
	let ponytail = without_leading_comment(&read("ponytail.md"));
	(tokens_of(ponytail.len() as u64), tokens_of(read("boss-manual.md").len() as u64))
}

/// `jocasta diagnose`'s line: `context: acme-api about 1,800 tokens a request (AGENTS.md); beta about 4,100
/// (AGENTS.md, .omp/RULES.md), above 2,500`; none without a project that has a context file.
pub fn diagnose_line(weights: &[ContextWeight]) -> Option<String> {
	let parts: Vec<String> = weights
		.iter()
		.filter(|weight| !weight.files.is_empty())
		.enumerate()
		.map(|(i, weight)| {
			let names: Vec<&str> = weight.files.iter().map(|(name, _)| name.as_str()).collect();
			let unit = if i == 0 { " tokens a request" } else { "" };
			let above = if weight.tokens > CONTEXT_WARN_TOKENS {
				format!(", above {}", thousands(CONTEXT_WARN_TOKENS))
			} else {
				String::new()
			};
			format!("{} about {}{unit} ({}){above}", weight.project, thousands(weight.tokens), names.join(", "))
		})
		.collect();
	(!parts.is_empty()).then(|| format!("context: {}", parts.join("; ")))
}

/// `12,340`.
pub fn thousands(n: u64) -> String {
	let digits = n.to_string();
	let mut out = String::new();
	for (i, c) in digits.chars().enumerate() {
		if i > 0 && (digits.len() - i).is_multiple_of(3) {
			out.push(',');
		}
		out.push(c);
	}
	out
}

#[cfg(test)]
#[path = "context_weight_tests.rs"]
mod tests;
