//! `jocasta thread …` and `jocasta worktree …` (0544): doors to the running service's own thread functions (the ones the
//! boss's tools use) that need no model, over its bridge pipe with its token (0675). The changes (`thread
//! send|stop|finish|pause|resume`, `worktree remove`) wait for his Allow, asked in his terminal; the rest run at once.
//! `jocasta status --json` (0700) goes the same way.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::kernel::bridge_wire::{CliPeer, unreachable};
use crate::kernel::service_file::NOT_RUNNING;
use crate::shared::errors::{Error, Result};
use crate::shared::log::{LogLevel, log};

/// Exit codes: done; refused or failed (Deny and no answer included); bad usage (0140); Jocasta isn't running.
pub struct Exit {
	pub done: i32,
	pub refused: i32,
	pub usage: i32,
	pub not_running: i32,
}

/// `EXIT`.
pub const EXIT: Exit = Exit { done: 0, refused: 1, usage: 2, not_running: 3 };

/// How long `jocasta status --json` waits for the service's answer. A status bar asks every few seconds, and a service
/// that doesn't answer (a start that hangs) is down for it.
const STATUS_WAIT: Duration = Duration::from_secs(2);

pub const THREAD_USAGE: &str = concat!(
	"usage: jocasta thread new <project> \"<brief>\" [--title <t>] [--done-when \"<cmd>\"]... [--heavy] [--whenever] [--when away] [--path <glob>]... [--mine <name>]... [--budget <usd>] [--after <thread>]...\n",
	"       jocasta thread new <project> --from <unit> [--set <name>=<value>]... [\"<brief>\"] [the flags above]\n",
	"       jocasta thread units <project>\n",
	"       jocasta thread list [<project>]\n",
	"       jocasta thread status <thread>\n",
	"       jocasta thread send <thread> \"<text>\"\n",
	"       jocasta thread stop <thread>\n",
	"       jocasta thread finish <thread> merge|pr\n",
	"       jocasta thread pause <thread>\n",
	"       jocasta thread resume <thread>",
);

/// `leftover`, not `list`: `jocasta worktree list` is herdr's own (the fork built in).
pub const WORKTREE_USAGE: &str = "usage: jocasta worktree leftover | remove <path>";

/// The word `cli_request` is given: `thread` or `worktree`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliWord {
	Thread,
	Worktree,
}

impl CliWord {
	fn as_str(self) -> &'static str {
		match self {
			Self::Thread => "thread",
			Self::Worktree => "worktree",
		}
	}
}

/// One command for the service: its name (`thread new`) and arguments, as the boss's tools name them.
#[derive(Debug, Clone, PartialEq)]
pub struct CliRequest {
	pub command: String,
	pub args: Map<String, Value>,
	/// It waits for his Allow.
	pub asks: bool,
}

/// JavaScript's `String.prototype.trim` emptiness: only white space and line terminators ECMAScript names.
fn blank(text: &str) -> bool {
	text.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}').is_empty()
}

fn usage_error(word: CliWord) -> Error {
	Error::user_with_code(if word == CliWord::Thread { THREAD_USAGE } else { WORKTREE_USAGE }, EXIT.usage as u8)
}

fn request(command: &str, args: Value, asks: bool) -> CliRequest {
	let Value::Object(args) = args else { unreachable!("a request's arguments are an object") };
	CliRequest { command: command.to_owned(), args, asks }
}

/// `thread new <project> <brief> [--title t] [--done-when c]… [--heavy] [--whenever] [--when away] [--path g]…
/// [--mine n]… [--budget usd] [--after thread]…`, or `thread new <project> --from <unit> [--set name=value]… [<brief>]
/// …` (0755), as a request; bad usage is `usage_error`. `--budget` and `--after` are `thread_start`'s `budget` and
/// `after` (0767); the service refuses a budget under $1 and an `after` it can't find, as it does for the boss.
fn new_thread_request(rest: &[String]) -> Result<CliRequest> {
	let usage = || usage_error(CliWord::Thread);
	let mut positional: Vec<&str> = Vec::new();
	let mut done_when: Vec<&str> = Vec::new();
	let (mut paths, mut mine): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
	let mut title: Option<&str> = None;
	let mut budget: Option<f64> = None;
	let mut after: Vec<&str> = Vec::new();
	let mut from: Option<&str> = None;
	let mut set = Map::new();
	let mut heavy = false;
	let mut whenever = false;
	let mut away = false;
	let mut words = rest.iter().map(String::as_str);
	while let Some(arg) = words.next() {
		// `--heavy` (0590) and `--whenever` (0744) take no value: the thread runs on his slow role, or waits behind
		// every `now` start.
		if arg == "--heavy" || arg == "--whenever" {
			let flag = if arg == "--heavy" { &mut heavy } else { &mut whenever };
			if *flag {
				return Err(usage());
			}
			*flag = true;
		} else if arg == "--from" || arg == "--set" {
			let value = words.next().filter(|value| !blank(value)).ok_or_else(usage)?;
			if arg == "--from" {
				if from.replace(value).is_some() {
					return Err(usage());
				}
			} else {
				let (name, place) = value.split_once('=').filter(|(name, _)| !blank(name)).ok_or_else(usage)?;
				if set.insert(name.to_owned(), json!(place)).is_some() {
					return Err(usage());
				}
			}
		} else if arg == "--when" {
			// `--when away` (0757): the night shift; `away` is its one value.
			if away || words.next() != Some("away") {
				return Err(usage());
			}
			away = true;
		} else if arg == "--budget" {
			let dollars = words
				.next()
				.and_then(|value| value.trim().parse::<f64>().ok())
				.filter(|dollars| dollars.is_finite() && *dollars > 0.0)
				.ok_or_else(usage)?;
			if budget.replace(dollars).is_some() {
				return Err(usage());
			}
		} else if ["--title", "--done-when", "--path", "--mine", "--after"].contains(&arg) {
			let value = words.next().filter(|value| !blank(value)).ok_or_else(usage)?;
			match arg {
				"--title" if title.is_some() => return Err(usage()),
				"--title" => title = Some(value),
				// The contract (0746): globs the changes stay inside, parts that are his.
				"--path" => paths.push(value),
				"--mine" => mine.push(value),
				"--after" => after.push(value),
				_ => done_when.push(value),
			}
		} else if arg.starts_with("--") {
			return Err(usage());
		} else {
			positional.push(arg);
		}
	}
	let (project, brief) = match (positional.as_slice(), from) {
		(&[project, brief], _) => (project, Some(brief)),
		(&[project], Some(_)) => (project, None),
		_ => return Err(usage()),
	};
	if blank(project) || brief.is_some_and(blank) || (from.is_none() && !set.is_empty()) {
		return Err(usage());
	}
	let mut args = Map::new();
	args.insert("project".to_owned(), json!(project));
	if let Some(brief) = brief {
		args.insert("brief".to_owned(), json!(brief));
	}
	if let Some(from) = from {
		args.insert("from".to_owned(), json!(from));
		args.insert("set".to_owned(), Value::Object(set));
	}
	if let Some(title) = title.filter(|title| !title.is_empty()) {
		args.insert("title".to_owned(), json!(title));
	}
	if !done_when.is_empty() {
		args.insert("done_when".to_owned(), json!(done_when));
	}
	if !paths.is_empty() {
		args.insert("paths".to_owned(), json!(paths));
	}
	if !mine.is_empty() {
		args.insert("mine".to_owned(), json!(mine));
	}
	if heavy {
		args.insert("heavy".to_owned(), json!(true));
	}
	if whenever {
		args.insert("priority".to_owned(), json!("whenever"));
	}
	if away {
		args.insert("when".to_owned(), json!("away"));
	}
	if let Some(budget) = budget {
		args.insert("budget".to_owned(), json!(budget));
	}
	if !after.is_empty() {
		args.insert("after".to_owned(), json!(after));
	}
	Ok(CliRequest { command: "thread new".to_owned(), args, asks: false })
}

/// `jocasta thread|worktree <args>` as a request; bad usage is an `Error::User` with exit 2 and the usage.
pub fn cli_request(word: CliWord, args: &[String]) -> Result<CliRequest> {
	let usage = || usage_error(word);
	let verb = args.first().map(String::as_str);
	let rest = args.get(1..).unwrap_or(&[]);
	let one = |key: &str, asks: bool| -> Result<CliRequest> {
		match rest {
			[value] if !blank(value) => {
				Ok(request(&format!("{} {}", word.as_str(), verb.unwrap_or("")), json!({ key: value }), asks))
			}
			_ => Err(usage()),
		}
	};
	if word == CliWord::Worktree {
		return match verb {
			Some("leftover") if rest.is_empty() => Ok(request("worktree list", json!({}), false)),
			Some("remove") => one("path", true),
			_ => Err(usage()),
		};
	}
	match (verb, rest) {
		(Some("new"), _) => new_thread_request(rest),
		(Some("list"), []) => Ok(request("thread list", json!({}), false)),
		(Some("units"), [project]) if !blank(project) => {
			Ok(request("thread units", json!({ "project": project }), false))
		}
		(Some("list"), [project]) => {
			let args = if project.is_empty() { json!({}) } else { json!({ "project": project }) };
			Ok(request("thread list", args, false))
		}
		(Some("status"), _) => one("thread", false),
		(Some("stop"), _) => one("thread", true),
		// Take the wheel (0759).
		(Some("pause" | "resume"), _) => one("thread", true),
		(Some("send"), [thread, text]) if !blank(thread) && !blank(text) => {
			Ok(request("thread send", json!({ "thread": thread, "text": text }), true))
		}
		(Some("finish"), [thread, how]) if !blank(thread) && (how == "merge" || how == "pr") => {
			Ok(request("thread finish", json!({ "thread": thread, "how": how }), true))
		}
		_ => Err(usage()),
	}
}

/// What `run_cli_command` needs from outside.
pub trait CliDeps {
	/// The running service's port and token from `<data>/jocasta-service.json`, or `None` when its process is gone.
	fn service(&self) -> Option<(u16, String)>;
	fn print(&self, line: &str);
	fn print_error(&self, line: &str);
}

/// Runs one command against the service over the bridge pipe (0675) and prints its answer; resolves the exit code
/// (`EXIT`). There is no time limit: his Allow waits 2 minutes and a merge's hooks may take 10; the service bounds every
/// step itself.
pub async fn run_cli_command(request: &CliRequest, deps: &impl CliDeps) -> i32 {
	run_request(request, deps, || deps.print_error(&format!("jocasta: {NOT_RUNNING}"))).await
}

/// `jocasta status --json` (0700): the service's own JSON line as it answered it; `{"running":false}` on stdout and
/// exit 3 when Jocasta isn't running, and `{"running":false,"reason":"no answer"}` with exit 3 when its service doesn't
/// answer within 2 s.
pub async fn run_status_json(deps: &impl CliDeps) -> i32 {
	let status = request("status json", json!({}), false);
	let asked = run_request(&status, deps, || deps.print(r#"{"running":false}"#));
	match tokio::time::timeout(STATUS_WAIT, asked).await {
		Ok(code) => code,
		Err(_) => {
			deps.print(r#"{"running":false,"reason":"no answer"}"#);
			EXIT.not_running
		}
	}
}

/// [`run_cli_command`]'s steps; `not_running` says that Jocasta isn't running.
async fn run_request(request: &CliRequest, deps: &impl CliDeps, not_running: impl Fn()) -> i32 {
	let Some((port, token)) = deps.service() else {
		not_running();
		return EXIT.not_running;
	};
	if request.asks {
		deps.print_error("jocasta: asking you first in your terminal (Allow with its code; 2 minutes)…");
	}
	let message = json!({ "t": "cli", "command": request.command, "args": request.args });
	let answer = match CliPeer::open(port, &token).await {
		Ok(mut peer) => peer.request(message).await,
		Err(error) => Err(error),
	};
	let answer = match answer {
		Ok(answer) => answer,
		Err(error) => {
			if unreachable(&error) {
				not_running();
				return EXIT.not_running;
			}
			// Anything but a missing pipe is unexpected: it goes to the log before the one-line reply (DUP-12).
			log(LogLevel::Error, "cli", &format!("{error:?}"), None);
			deps.print_error(&format!("jocasta: Jocasta's service failed: {error}"));
			return EXIT.refused;
		}
	};
	let text = ["text", "error"].iter().find_map(|key| answer.get(key).and_then(Value::as_str));
	let Some(text) = text else {
		deps.print_error("jocasta: Jocasta's service answered without a result");
		return EXIT.refused;
	};
	if answer.get("ok") != Some(&Value::Bool(true)) {
		deps.print_error(&format!("jocasta: {text}"));
		return EXIT.refused;
	}
	deps.print(text);
	EXIT.done
}

#[cfg(test)]
#[path = "thread_cli_tests.rs"]
mod tests;
