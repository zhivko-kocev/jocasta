//! Review by risk (0752): a reviewed change's tier, `high`, `normal` or `low`, worked out by code from the review's
//! proof (0610, 0727) and its checks, and shown on the thread's page as the fact `Risk: <tier> (<why>)`. Nothing here
//! skips a reviewer turn: `review.skipLowRisk` is read and said, and skipping waits for the M2 measurement (0752).

use crate::frontier::server::review_proof::ReviewProof;
use crate::frontier::server::sessions::TestsResult;
use crate::frontier::server::task_file::CheckExit;

#[cfg(test)]
#[path = "review_risk_tests.rs"]
mod tests;

/// Over this many changed lines (added and removed) a change is `high`.
const HIGH_LINES: usize = 400;
/// Over this many changed files a change is `high`.
const HIGH_FILES: usize = 15;
/// At most this many changed lines for `low`.
const LOW_LINES: usize = 60;
/// At most this many changed files for `low`.
const LOW_FILES: usize = 5;

/// What the page says beside a low tier while `review.skipLowRisk` is on: nothing is skipped before M2 (0752).
pub const SKIP_WAITS: &str = "review.skipLowRisk waits for the M2 measurement; the reviewer still runs";

/// A change's tier: how closely its review must be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
	Low,
	Normal,
	High,
}

impl Tier {
	/// The tier as the page says it.
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Low => "low",
			Self::Normal => "normal",
			Self::High => "high",
		}
	}
}

/// A change's tier and why, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Risk {
	pub tier: Tier,
	pub why: String,
}

impl Risk {
	/// The page fact's value: `<tier> (<why>)`.
	pub fn said(&self) -> String {
		format!("{} ({})", self.tier.as_str(), self.why)
	}

	/// The page fact's value while `review.skipLowRisk` is on: a low tier adds [`SKIP_WAITS`], since nothing is skipped
	/// before M2.
	pub fn said_with_skip(&self) -> String {
		match self.tier {
			Tier::Low => format!("{} · {SKIP_WAITS}", self.said()),
			Tier::Normal | Tier::High => self.said(),
		}
	}
}

fn lines_said(count: usize) -> String {
	if count == 1 { "1 changed line".to_owned() } else { format!("{count} changed lines") }
}

fn files_said(count: usize) -> String {
	if count == 1 { "1 file".to_owned() } else { format!("{count} files") }
}

/// The test files whose tests the change weakens (0610): removed tests, fewer assertions, an added skip/only.
fn weakened(proof: &ReviewProof) -> Vec<&str> {
	let mut files: Vec<&str> = proof
		.removed_tests
		.iter()
		.flatten()
		.chain(proof.fewer_assertions.iter().flatten())
		.chain(&proof.skipped)
		.map(String::as_str)
		.collect();
	files.sort_unstable();
	files.dedup();
	files
}

/// The tier of a reviewed change (0752) from its proof, its test result and its checks' exits. `high`: the proof card
/// (0727) has any row, a test file was weakened, over 400 changed lines or over 15 files. `low`: at most 60 changed
/// lines in at most 5 files, nothing on the proof card, tests added or untouched (none weakened) and the checks pass
/// (the tests pass and every check exited 0). Anything else, and a proof whose card wasn't read, `normal`.
pub fn risk(proof: &ReviewProof, tests: TestsResult, checks: &[CheckExit]) -> Risk {
	let lines = proof.added + proof.deleted;
	let card: Vec<&str> = proof
		.surface
		.as_ref()
		.map(|surface| surface.rows().into_iter().map(|(label, _)| label).collect())
		.unwrap_or_default();
	let weak = weakened(proof);
	let mut high = Vec::new();
	if !card.is_empty() {
		high.push(format!("proof card: {}", card.join(", ")));
	}
	if !weak.is_empty() {
		high.push(format!("tests weakened in {}", weak.join(", ")));
	}
	if lines > HIGH_LINES {
		high.push(lines_said(lines));
	}
	if proof.files > HIGH_FILES {
		high.push(files_said(proof.files));
	}
	if !high.is_empty() {
		return Risk { tier: Tier::High, why: high.join(", ") };
	}
	let mut not_low = Vec::new();
	if lines > LOW_LINES {
		not_low.push(lines_said(lines));
	}
	if proof.files > LOW_FILES {
		not_low.push(files_said(proof.files));
	}
	if proof.surface.is_none() {
		not_low.push("the proof card wasn't read".to_owned());
	}
	if tests != TestsResult::Pass || checks.iter().any(|check| check.exit != Some(0)) {
		not_low.push("the checks didn't pass".to_owned());
	}
	if !not_low.is_empty() {
		return Risk { tier: Tier::Normal, why: not_low.join(", ") };
	}
	let tests = if proof.test_files.is_empty() { "tests untouched" } else { "tests added, none weakened" };
	let why = format!(
		"{} in {}, nothing on the proof card, {tests}, the checks pass",
		lines_said(lines),
		files_said(proof.files)
	);
	Risk { tier: Tier::Low, why }
}
