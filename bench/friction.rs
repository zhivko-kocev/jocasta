//! Friction (0736): what the agents repeat in a project, counted from its omp session files.
//!
//!   jocasta-bench friction --project <dir> --since <days> --out <dir> [--sessions <dir>] [--dry-run]
//!
//! Reads every session of the project (its header's cwd is the project or inside it) through
//! `shared::omp_session`, keeps the entries of the last `--since` days and writes `friction.json`: calls and failures by
//! tool; the share of `bash` calls that only search or read; the share that begin by setting the environment up;
//! `wait` calls; CI polls; the twenty most-read files. Counts only: no command, no prompt and no file content is kept
//! except the project-relative paths of the files read. The classification rules are pure functions ([`shell_class`],
//! [`read_target`]) and are the ones that produced the thesis' baseline of 2026-12-01.
//! `--sessions` defaults to `<omp agent dir>/sessions`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::lib::args::{ArgSpec, BenchArgs, BenchUsageError, flag, parse_bench_args, run_script};
use crate::lib::output::{conditions, print_plan, write_json};
use jocasta::shared::clock::now_ms;
use jocasta::shared::errors::Result;
use jocasta::shared::jsonl::parse_line;
use jocasta::shared::omp_session::{SessionWalker, date_parse, read_header};
use jocasta::shared::pathkey::resolve;
use jocasta::shared::paths::omp_agent_dir;

const DAY_MS: i64 = 86_400_000;
const MOST_READ: usize = 20;

/// Commands whose first word only looks at things.
const READ_ONLY: [&str; 19] = [
	"awk", "cat", "diff", "echo", "fd", "find", "grep", "head", "jq", "ls", "nl", "rg", "sed", "sort", "stat", "tail",
	"tree", "wc", "which",
];
const READ_ONLY_GIT: [&str; 9] = ["blame", "branch", "diff", "grep", "log", "ls-files", "rev-parse", "show", "status"];

static CI_POLL: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"gh\s+(run\s+(view|watch|list)|pr\s+checks)").expect("a valid pattern"));
static SED_IN_PLACE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"\bsed\s+(?:-\S+\s+)*-i").expect("a valid pattern"));
static MUTATOR: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?:^|[\s;&|(])(?:rm|mv|cp)\s").expect("a valid pattern"));
static REDIRECT: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r#"(?:^|[^-=>|<])\d*>>?\s*([^\s|;&>]+)"#).expect("a valid pattern"));
static SELECTOR: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r":(?:raw|[-+,\d]+)(?::raw)?$").expect("a valid pattern"));

/// How one `bash` command counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShellClass {
	pub search_or_read: bool,
	pub env_setup: bool,
	pub ci_poll: bool,
}

/// The command's segments split at `&&`, `;` and line ends, with the leading `cd …` segments dropped.
fn after_cd(command: &str) -> Vec<&str> {
	let mut segments = command.split(['\n', ';']).flat_map(|part| part.split("&&")).map(str::trim);
	let mut rest: Vec<&str> = Vec::new();
	for segment in segments.by_ref() {
		if rest.is_empty() && (segment.is_empty() || segment == "cd" || segment.starts_with("cd ")) {
			continue;
		}
		rest.push(segment);
	}
	rest
}

/// A word without its quotes, folder and `.exe`: `"C:/x/rg.exe"` is `rg`.
fn program_name(word: &str) -> String {
	let bare = word.trim_matches(['"', '\'']);
	let name = bare.rsplit(['/', '\\']).next().unwrap_or(bare);
	name.strip_suffix(".exe").unwrap_or(name).to_owned()
}

/// `git`'s sub-command: the first word that is no option, skipping the value of `-C` and `-c`.
fn git_subcommand<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<&'a str> {
	while let Some(word) = words.next() {
		match word {
			"-C" | "-c" | "--git-dir" | "--work-tree" => {
				words.next();
			}
			_ if word.starts_with('-') => {}
			_ => return Some(word),
		}
	}
	None
}

/// Whether the command writes to a file: a redirect to anything but the null device, `sed -i`, `rm`, `mv` or `cp`.
fn writes_files(command: &str) -> bool {
	if SED_IN_PLACE.is_match(command) || MUTATOR.is_match(command) {
		return true;
	}
	REDIRECT.captures_iter(command).any(|found| {
		!matches!(found[1].to_ascii_lowercase().as_str(), "/dev/null" | "nul" | "$null") && !found[1].starts_with('&')
	})
}

/// Classifies one shell command: whether it only searches or reads, begins by setting the environment up, or polls CI.
pub fn shell_class(command: &str) -> ShellClass {
	let mut class = ShellClass { ci_poll: CI_POLL.is_match(command), ..ShellClass::default() };
	let segments = after_cd(command);
	let Some(first) = segments.first() else { return class };
	let mut words = first.split_whitespace();
	let Some(head) = words.next().map(program_name) else { return class };
	class.env_setup = matches!(head.as_str(), "export" | "." | "source");
	let reads = if head == "git" {
		git_subcommand(words).is_some_and(|sub| READ_ONLY_GIT.contains(&sub))
	} else {
		READ_ONLY.contains(&head.as_str())
	};
	class.search_or_read = reads && !writes_files(command);
	class
}

/// A `read` tool path as the baseline counts it: the `:<selector>` taken off, the project's folder taken off, `/`
/// throughout. A path outside the project stays as it is.
pub fn read_target(path: &str, project: &str) -> String {
	let without = SELECTOR.replace(path, "");
	let slashed = without.replace('\\', "/");
	let slashed = slashed.strip_prefix("./").unwrap_or(&slashed);
	let root = project.trim_end_matches('/');
	if slashed.len() > root.len() + 1
		&& slashed.is_char_boundary(root.len())
		&& slashed[..root.len()].eq_ignore_ascii_case(root)
		&& slashed.as_bytes()[root.len()] == b'/'
	{
		return slashed[root.len() + 1..].to_owned();
	}
	slashed.to_owned()
}

/// A project's folder as sessions' cwds are compared: `/` throughout, no trailing `/`, lower case.
fn project_key(path: &str) -> String {
	path.replace('\\', "/").trim_end_matches('/').to_ascii_lowercase()
}

/// Whether a session's cwd is the project or inside it.
pub fn in_project(cwd: &str, project: &str) -> bool {
	let cwd = project_key(cwd);
	cwd == project || cwd.strip_prefix(project).is_some_and(|rest| rest.starts_with('/'))
}

/// What the sessions held.
#[derive(Debug, Default, PartialEq)]
pub struct Tally {
	pub sessions: usize,
	/// Calls and failed results by tool name.
	pub calls: HashMap<String, u64>,
	pub failures: HashMap<String, u64>,
	pub shell: u64,
	pub search_or_read: u64,
	pub env_setup: u64,
	pub ci_polls: u64,
	pub reads: HashMap<String, u64>,
}

impl Tally {
	/// Adds one session file's text: the entries stamped at or after `since_ms`.
	pub fn add_session(&mut self, text: &str, project: &str, since_ms: i64) {
		for line in text.split('\n') {
			let Some(entry) = parse_line(line) else { continue };
			if entry.get("type").and_then(Value::as_str) != Some("message") {
				continue;
			}
			let at = entry.get("timestamp").and_then(Value::as_str).and_then(date_parse);
			if at.is_none_or(|at| at < since_ms) {
				continue;
			}
			let Some(message) = entry.get("message") else { continue };
			match message.get("role").and_then(Value::as_str) {
				Some("assistant") => {
					for part in message.get("content").and_then(Value::as_array).into_iter().flatten() {
						if part.get("type").and_then(Value::as_str) == Some("toolCall") {
							self.add_call(part, project);
						}
					}
				}
				Some("toolResult") if message.get("isError").and_then(Value::as_bool) == Some(true) => {
					let tool = message.get("toolName").and_then(Value::as_str).unwrap_or("?");
					*self.failures.entry(tool.to_owned()).or_default() += 1;
				}
				_ => {}
			}
		}
	}

	fn add_call(&mut self, call: &Value, project: &str) {
		let name = call.get("name").and_then(Value::as_str).unwrap_or("?");
		*self.calls.entry(name.to_owned()).or_default() += 1;
		let argument = |key: &str| call.get("arguments").and_then(|a| a.get(key)).and_then(Value::as_str);
		match name {
			"bash" => {
				self.shell += 1;
				let class = shell_class(argument("command").unwrap_or(""));
				self.search_or_read += u64::from(class.search_or_read);
				self.env_setup += u64::from(class.env_setup);
				self.ci_polls += u64::from(class.ci_poll);
			}
			"read" => {
				if let Some(path) = argument("path") {
					*self.reads.entry(read_target(path, project)).or_default() += 1;
				}
			}
			_ => {}
		}
	}

	/// The most-read files, most first, ties by name.
	pub fn most_read(&self, count: usize) -> Vec<(String, u64)> {
		let mut files: Vec<(String, u64)> = self.reads.iter().map(|(path, n)| (path.clone(), *n)).collect();
		files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
		files.truncate(count);
		files
	}

	/// By tool, most calls first, ties by name.
	pub fn by_tool(&self) -> Vec<(String, u64, u64)> {
		let mut tools: Vec<(String, u64, u64)> = self
			.calls
			.iter()
			.map(|(tool, calls)| (tool.clone(), *calls, self.failures.get(tool).copied().unwrap_or(0)))
			.collect();
		tools.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
		tools
	}
}

/// `part` as a percentage of `whole` with one decimal; 0 when `whole` is 0.
pub fn percent(part: u64, whole: u64) -> f64 {
	if whole == 0 {
		return 0.0;
	}
	(part as f64 * 1000.0 / whole as f64).round() / 10.0
}

/// The `friction.json` summary of a tally (without the run's conditions).
pub fn summary(tally: &Tally, project: &str, since_days: u64, now: i64) -> Value {
	let calls: u64 = tally.calls.values().sum();
	let failed: u64 = tally.failures.values().sum();
	json!({
		"benchmark": "friction",
		"project": project,
		"sinceDays": since_days,
		"window": {
			"from": chrono::DateTime::from_timestamp_millis(now - since_days as i64 * DAY_MS).map(|d| d.to_rfc3339()),
			"to": chrono::DateTime::from_timestamp_millis(now).map(|d| d.to_rfc3339()),
		},
		"sessionsRead": tally.sessions,
		"toolCalls": calls,
		"failed": failed,
		"failedPct": percent(failed, calls),
		"byTool": tally.by_tool().iter()
			.map(|(tool, calls, errors)| json!({"key": tool, "calls": calls, "errors": errors}))
			.collect::<Vec<_>>(),
		"shellCalls": tally.shell,
		"shellOnlySearchOrRead": tally.search_or_read,
		"shellOnlySearchOrReadPct": percent(tally.search_or_read, tally.shell),
		"shellStartingWithEnvSetup": tally.env_setup,
		"shellStartingWithEnvSetupPct": percent(tally.env_setup, tally.shell),
		"waitCalls": tally.calls.get("wait").copied().unwrap_or(0),
		"ciPollCommands": tally.ci_polls,
		"mostReadFiles": tally.most_read(MOST_READ).iter()
			.map(|(path, reads)| json!({"path": path, "reads": reads}))
			.collect::<Vec<_>>(),
		"rules": {
			"searchOrRead": "first command after any leading cd is one of awk,cat,diff,echo,fd,find,grep,head,jq,ls,nl,rg,sed,sort,stat,tail,tree,wc,which or git blame/branch/diff/grep/log/ls-files/rev-parse/show, and the command has no file redirect, sed -i, rm, mv or cp",
			"envSetup": "first command after any leading cd is export, . or source",
			"ciPoll": CI_POLL.as_str(),
			"mostRead": "read tool paths with the selector removed, relative to the project",
		},
	})
}

/// `jocasta-bench friction`: parses `argv`, reads the sessions and writes `friction.json`.
pub async fn main(argv: Vec<String>) -> ExitCode {
	run_script(async { run(argv) }).await
}

/// Every session of the project in `sessions_dir`, read into one tally.
fn read_project(sessions_dir: &Path, project: &str, since_ms: i64) -> Result<Tally> {
	let mut tally = Tally::default();
	for file in SessionWalker::new(sessions_dir.to_path_buf()).files() {
		let Some(header) = read_header(&file)? else { continue };
		if !in_project(&header.cwd, project) {
			continue;
		}
		tally.sessions += 1;
		tally.add_session(&fs::read_to_string(&file)?, project, since_ms);
	}
	Ok(tally)
}

fn run(argv: Vec<String>) -> Result<()> {
	let spec = ArgSpec { default_runs: 1, valued: &["--project", "--since", "--sessions"], ..ArgSpec::default() };
	let args = parse_bench_args(&argv, &spec)?;
	let project_path: PathBuf =
		resolve(Path::new(flag(&args, "project").ok_or_else(|| BenchUsageError::err("--project <dir> is required"))?));
	let since_days = since(&args)?;
	let sessions_dir =
		flag(&args, "sessions").map_or_else(|| omp_agent_dir(None).join("sessions"), |d| resolve(Path::new(d)));
	if args.dry_run {
		print_plan(
			"friction",
			&[format!(
				"counts the sessions of {} from the last {since_days} days in {}",
				project_path.display(),
				sessions_dir.display()
			)],
			args.out.as_deref(),
		);
		return Ok(());
	}
	let out = args.out.clone().expect("a real run has --out");
	let started = conditions(&[] as &[&str]);
	let project = project_key(&project_path.to_string_lossy());
	let now = now_ms();
	let tally = read_project(&sessions_dir, &project, now - since_days as i64 * DAY_MS)?;
	let mut value = summary(&tally, &project_path.to_string_lossy().replace('\\', "/"), since_days, now);
	value["conditions"] = serde_json::to_value(started.finished())?;
	let file = write_json(&out, "friction", &value)?;
	println!("wrote {}", file.display());
	Ok(())
}

/// `--since <days>`: a whole number of 1 or more.
fn since(args: &BenchArgs) -> Result<u64> {
	let text = flag(args, "since").ok_or_else(|| BenchUsageError::err("--since <days> is required"))?;
	match text.parse::<u64>() {
		Ok(days) if days >= 1 => Ok(days),
		_ => Err(BenchUsageError::err(format!("--since needs a whole number of days, 1 or more, not \"{text}\""))),
	}
}

#[cfg(test)]
#[path = "friction_tests.rs"]
mod tests;
