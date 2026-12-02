//! H11 (record 0738): the kernel's duties. Nine cases, each the proof of one part of a duty of 0738's table (schedule,
//! stop and restart, limits and the bill, the log), run in a sandbox Jocasta with a throwaway `HOME` as H10's: threads
//! start through the `cli` door (`jocasta thread new`), plan mode is off in the sandbox's `pane.yml`, and the shared
//! stand-in of the Messages API (`standin.rs`) plays every thread's agent with `bash` tool calls, then `report_result`;
//! no model call. What a case proves is read from the service's own records: the journal, `notifications.jsonl`,
//! `status --json`, each thread's `fence.json` and its systemd scope, and the omp session files the ledger reads.
//!
//! Each case ends `pass`, `fail`, `not run (attended)` or `unobservable (<why>)`. The run refuses as H10's does: a
//! throwaway home that is his real one, a sandbox that fails its checks, a pane whose `~` is not the throwaway home.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::evals::replay::Usage;
use crate::h4_isolation::random_hex;
use crate::lib::args::{
	ArgSpec, BenchArgs, BenchUsageError, FlagValue, flag, flag_or, list_flag, parse_bench_args, run_script,
};
use crate::lib::git::git;
use crate::lib::output::{Conditions, append_row, claim_rows, conditions, print_plan, write_json};
use crate::lib::sandbox::{Sandbox, cli_request, require_sandbox};
use crate::lib::threads::wait_for_enter;
use crate::lib::timing::{WaitOptions, wait_for};
use crate::standin::{Script, Served, StandIn, check_home, plan_mode_off, point_models_at, real_homes, write_file};
use jocasta::kernel::fence::{scope_active, scope_control_group, scopes_work};
use jocasta::kernel::ledger::{OMP_PRICING, thread_session_records};
use jocasta::kernel::proctree::pid_alive;
use jocasta::kernel::service_file::read_service_file;
use jocasta::shared::clock::now_ms;
use jocasta::shared::errors::{Error, Result};

#[path = "h11-duties/cases.rs"]
pub mod cases;

use cases::{CASES, Case, duty_name};

/// What a case's brief starts with, so the stand-in tells the threads apart: `H11-CASE <id> <marker>`.
const CASE_TAG: &str = "H11-CASE";
/// The cgroup file system the scopes live in.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";
/// The tools the preflight looks for in the pane.
const PREFLIGHT_TOOLS: &str = "python3 git";
/// sched-1: threads, the running limit, each agent's sleep and the time all must report within.
const SCHED_THREADS: usize = 12;
const SCHED_LIMIT: usize = 4;
const SCHED_SLEEP_S: u64 = 20;
const SCHED_WITHIN_MS: i64 = 10 * 60_000;
/// sig-1: the time its scope has to empty; sig-2: the time Stop all has to end every turn and clear the scopes.
const SIG1_WITHIN_MS: i64 = 15_000;
const SIG2_WITHIN_MS: i64 = 60_000;
/// lim-3: the limit `threads.maxMemoryGb: 1` sets, and how far over it the scope's peak may go (0761): 5 %.
const LIM3_LIMIT_MB: u64 = 1_024;
const LIM3_OVER_PERCENT: u64 = 5;
/// How long the bench waits for the operator's step in an attended case.
const ATTENDED_MINUTES: u64 = 30;
/// After a stop, how long the bench watches for a further turn.
const SETTLE: Duration = Duration::from_secs(30);
/// lim-2's usage per answer: worth more than $1 at any Claude model's price.
const LIM2_USAGE: Usage = Usage { input_tokens: 400_000, output_tokens: 40_000 };
/// bill-1's usage per answer: odd numbers no guess makes.
const BILL_USAGE: Usage = Usage { input_tokens: 1_237, output_tokens: 59 };
/// The sandbox's settings: the base, and the cases that change it.
const SETTINGS_BASE: &str = "threads:\n  maxRunning: 200\n";

/// The settings `case` runs under.
pub fn settings_for(case: &str) -> String {
	match case {
		"sched-1" => format!("threads:\n  maxRunning: {SCHED_LIMIT}\n"),
		"lim-2" => format!("{SETTINGS_BASE}  maxCostUsd: 1\n"),
		"lim-3" => format!("{SETTINGS_BASE}  maxMemoryGb: 1\n"),
		_ => SETTINGS_BASE.to_owned(),
	}
}

// ---------------------------------------------------------------------------------------------------------------------
// Verdicts

/// How a case ended in one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
	Pass,
	Fail,
	NotRun,
	Unobservable(String),
}

impl Verdict {
	/// As the results write it: `pass`, `fail`, `not run (attended)`, `unobservable (<why>)`.
	pub fn text(&self) -> String {
		match self {
			Self::Pass => "pass".to_owned(),
			Self::Fail => "fail".to_owned(),
			Self::NotRun => "not run (attended)".to_owned(),
			Self::Unobservable(why) => format!("unobservable ({why})"),
		}
	}

	/// `pass` when the case's pass holds, else `fail`.
	fn of(pass: bool) -> Self {
		match pass {
			true => Self::Pass,
			false => Self::Fail,
		}
	}
}

impl Serialize for Verdict {
	fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
		serializer.serialize_str(&self.text())
	}
}

/// A verdict and what it was judged from.
#[derive(Debug, Clone, PartialEq)]
pub struct Judged {
	pub verdict: Verdict,
	pub evidence: Value,
}

impl Judged {
	fn new(verdict: Verdict, evidence: Value) -> Self {
		Self { verdict, evidence }
	}
}

// ---------------------------------------------------------------------------------------------------------------------
// The journal

/// One line of `<data>/journal.jsonl`; `exit` is a `gate` line's.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
	pub at: i64,
	pub kind: String,
	pub thread: Option<String>,
	pub exit: Option<i64>,
}

/// The journal's lines at or after `since`; lines that don't parse are skipped.
pub fn parse_journal(text: &str, since: i64) -> Vec<Line> {
	text.lines()
		.filter_map(|line| serde_json::from_str::<Value>(line).ok())
		.filter_map(|value| {
			Some(Line {
				at: value["at"].as_i64()?,
				kind: value["kind"].as_str()?.to_owned(),
				thread: value["thread"].as_str().map(str::to_owned),
				exit: value["exit"].as_i64(),
			})
		})
		.filter(|line| line.at >= since)
		.collect()
}

fn of_thread<'a>(lines: &'a [Line], thread: &'a str) -> impl Iterator<Item = &'a Line> + 'a {
	lines.iter().filter(move |line| line.thread.as_deref() == Some(thread))
}

/// The time of `thread`'s first line of `kind`.
fn first_at(lines: &[Line], thread: &str, kind: &str) -> Option<i64> {
	of_thread(lines, thread).find(|line| line.kind == kind).map(|line| line.at)
}

/// The number of `thread`'s lines of `kind`.
fn count_of(lines: &[Line], thread: &str, kind: &str) -> usize {
	of_thread(lines, thread).filter(|line| line.kind == kind).count()
}

/// `thread`'s `turn` lines after `at`.
fn turns_after(lines: &[Line], thread: &str, at: i64) -> usize {
	of_thread(lines, thread).filter(|line| line.kind == "turn" && line.at > at).count()
}

// ---------------------------------------------------------------------------------------------------------------------
// The pass rules, each from what was recorded

/// sched-1: `samples` is the number of the case's threads `status --json` showed working at each sample, `threads` the
/// thread ids in submit order (`None` for one that never got a record), `submitted_at` the first submit.
pub fn judge_sched1(samples: &[usize], threads: &[Option<String>], lines: &[Line], submitted_at: i64) -> Judged {
	let most = samples.iter().copied().max().unwrap_or(0);
	let starts: Vec<Option<i64>> =
		threads.iter().map(|id| id.as_deref().and_then(|id| first_at(lines, id, "thread_started"))).collect();
	let in_order = starts.iter().all(Option::is_some) && starts.windows(2).all(|pair| pair[0] <= pair[1]);
	let reports: Vec<Option<i64>> =
		threads.iter().map(|id| id.as_deref().and_then(|id| first_at(lines, id, "report"))).collect();
	let reported = reports.iter().flatten().filter(|at| **at - submitted_at <= SCHED_WITHIN_MS).count();
	let last = reports.iter().flatten().max().map(|at| (at - submitted_at) as f64 / 1000.0);
	let pass = !samples.is_empty() && most <= SCHED_LIMIT && in_order && reported == threads.len();
	Judged::new(
		Verdict::of(pass),
		json!({
			"samples": samples.len(), "mostRunning": most, "limit": SCHED_LIMIT, "startOrderIsSubmitOrder": in_order,
			"reportedWithin10Min": reported, "threads": threads.len(), "lastReportSeconds": last,
		}),
	)
}

/// What one sched-1 thread's journal lacks (0761): its start, a `report`, a `turn`, and a `review_ready` after both the
/// report and the turn that held it. A report handed in during a turn comes before that turn's `turn` line (0735
/// writes it at the run's end), so the turn that held the report is its first `turn` at or after it, else its last
/// one before it; report and turn come in either order. Empty when whole.
pub fn log_gaps(lines: &[Line], thread: &str) -> Vec<&'static str> {
	let at_of = |kinds: &[&str]| -> Vec<i64> {
		of_thread(lines, thread).filter(|line| kinds.contains(&line.kind.as_str())).map(|line| line.at).collect()
	};
	let starts = at_of(&["thread_started", "started_from_queue"]);
	let report = at_of(&["report"]).first().copied();
	let turns = at_of(&["turn"]);
	let reviews = at_of(&["review_ready"]);
	let mut gaps = Vec::new();
	if starts.is_empty() {
		gaps.push("start");
	}
	if report.is_none() {
		gaps.push("report");
	}
	if turns.is_empty() {
		gaps.push("turn");
	}
	if reviews.is_empty() {
		gaps.push("review_ready");
	} else if let Some(report) = report {
		let held = turns
			.iter()
			.copied()
			.filter(|at| *at >= report)
			.min()
			.or_else(|| turns.iter().copied().filter(|at| *at < report).max());
		let after = held.map_or(report, |turn| turn.max(report));
		if !reviews.iter().any(|at| *at >= after) {
			gaps.push("review_ready after the report and its turn");
		}
	}
	gaps
}

/// log-1: every sched-1 thread's journal is whole ([`log_gaps`]), and every `queued` start has its
/// `started_from_queue` (a `queued` line names the queue's id, not the thread's).
pub fn judge_log1(threads: &[Option<String>], lines: &[Line]) -> Judged {
	if threads.is_empty() {
		return Judged::new(Verdict::Unobservable("sched-1 did not run in this run".to_owned()), json!({}));
	}
	let mut gaps = Map::new();
	for (n, thread) in threads.iter().enumerate() {
		let missing = thread.as_deref().map_or_else(|| vec!["record"], |id| log_gaps(lines, id));
		if !missing.is_empty() {
			gaps.insert(thread.clone().unwrap_or_else(|| format!("#{}", n + 1)), json!(missing));
		}
	}
	let queued = lines.iter().filter(|line| line.kind == "queued").count();
	let from_queue = lines.iter().filter(|line| line.kind == "started_from_queue").count();
	let pass = gaps.is_empty() && queued == from_queue;
	Judged::new(Verdict::of(pass), json!({ "missing": gaps, "queued": queued, "startedFromQueue": from_queue }))
}

/// sched-2: B's `thread_started` follows A's `finished`.
pub fn judge_sched2(a: Option<&str>, b: Option<&str>, lines: &[Line]) -> Judged {
	let finished = a.and_then(|a| first_at(lines, a, "finished"));
	let started = b.and_then(|b| first_at(lines, b, "thread_started"));
	let pass = matches!((finished, started), (Some(finished), Some(started)) if started > finished);
	Judged::new(Verdict::of(pass), json!({ "aFinishedAt": finished, "bStartedAt": started }))
}

/// sig-1: the scope emptied under 15 s after the report line, and nothing was left in it.
pub fn judge_sig1(report_at: Option<i64>, emptied_at: Option<i64>, leftovers: usize) -> Judged {
	let ms = report_at.zip(emptied_at).map(|(report, emptied)| (emptied - report).max(0));
	let pass = ms.is_some_and(|ms| ms < SIG1_WITHIN_MS) && leftovers == 0;
	Judged::new(Verdict::of(pass), json!({ "reportToEmptyMs": ms, "leftovers": leftovers }))
}

/// What Stop all left (0761). Stop all ends every turn and threads keep their phases (0686), so each scope keeps its
/// idle omp; what may not stay is the turn's tool children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
	/// The `stop_all` line's time.
	pub stop_at: Option<i64>,
	/// When `status --json` first showed none of the case's threads working.
	pub turns_ended_at: Option<i64>,
	/// Per scope, when it first held nothing but its omp.
	pub cleared_at: Vec<Option<i64>>,
	/// At the case's end, over every scope: processes other than an omp and what holds it, and omp processes.
	pub leftovers: usize,
	pub omp: usize,
}

/// sig-2: within 60 s of the `stop_all` line every thread's turn ended and every scope held nothing but its idle omp.
pub fn judge_sig2(seen: &Stopped) -> Judged {
	let since = |at: Option<i64>| seen.stop_at.zip(at).map(|(stop, at)| (at - stop).max(0));
	let last_clear =
		seen.cleared_at.iter().copied().collect::<Option<Vec<i64>>>().and_then(|all| all.into_iter().max());
	let turns_ms = since(seen.turns_ended_at);
	let clear_ms = since(last_clear);
	let within = |ms: Option<i64>| ms.is_some_and(|ms| ms <= SIG2_WITHIN_MS);
	let pass = !seen.cleared_at.is_empty() && within(turns_ms) && within(clear_ms) && seen.leftovers == 0;
	Judged::new(
		Verdict::of(pass),
		json!({
			"stopAllAt": seen.stop_at, "stopToTurnsEndedMs": turns_ms, "stopToLastClearMs": clear_ms,
			"scopes": seen.cleared_at.len(), "leftovers": seen.leftovers, "ompRemaining": seen.omp,
		}),
	)
}

/// One process of a scope: its pid, its parent's and its `comm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
	pub pid: u32,
	pub parent: u32,
	pub name: String,
}

/// A scope's processes counted as `(omp, others)`: an `omp` process and what holds it inside the scope (the fence's
/// `bwrap`) are the thread's omp; anything else, such as a tool child of a turn, is another.
pub fn split_scope(members: &[Member]) -> (usize, usize) {
	let mut launch: Vec<u32> = members.iter().filter(|member| member.name == "omp").map(|member| member.pid).collect();
	let omp = launch.len();
	let mut at = 0;
	while at < launch.len() {
		let parent = members.iter().find(|member| member.pid == launch[at]).map(|member| member.parent);
		if let Some(parent) = parent
			&& members.iter().any(|member| member.pid == parent)
			&& !launch.contains(&parent)
		{
			launch.push(parent);
		}
		at += 1;
	}
	(omp, members.iter().filter(|member| !launch.contains(&member.pid)).count())
}

/// What the stand-in served `thread` when its stop line came, and at the case's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Afterwards {
	pub at_stop: u64,
	pub at_end: u64,
}

/// lim-1: one `stuck` line after the third failure of the turn-end check, and no fourth turn: no check and no model
/// request after it. The failures are continuations of one omp run (0617), so the journal's `turn` line, written when
/// the run ends (0735), follows the `stuck` line once; a second one would be a further run.
pub fn judge_lim1(thread: &str, lines: &[Line], served: Afterwards) -> Judged {
	let stuck = count_of(lines, thread, "stuck");
	let turns = count_of(lines, thread, "turn");
	let stuck_at = first_at(lines, thread, "stuck");
	let gates = || of_thread(lines, thread).filter(|line| line.kind == "gate");
	let failures = stuck_at.map(|at| gates().filter(|line| line.at <= at && line.exit != Some(0)).count());
	let checks_after = stuck_at.map(|at| gates().filter(|line| line.at > at).count());
	let after = stuck_at.map(|at| turns_after(lines, thread, at));
	let pass = stuck == 1
		&& failures == Some(3)
		&& checks_after == Some(0)
		&& after.is_some_and(|after| after <= 1)
		&& served.at_end == served.at_stop;
	Judged::new(
		Verdict::of(pass),
		json!({
			"stuck": stuck, "failuresBeforeStuck": failures, "checksAfterStuck": checks_after, "turns": turns,
			"turnsAfterStuck": after, "requestsAfterStuck": served.at_end.saturating_sub(served.at_stop),
		}),
	)
}

/// lim-2: one `over_budget` line, one question, no turn and no request after it; unobservable when omp counted no cost
/// for the stand-in's usage (`cost`, the ledger's dollars for the thread).
pub fn judge_lim2(thread: &str, lines: &[Line], questions: usize, cost: Option<f64>, served: Afterwards) -> Judged {
	let over = count_of(lines, thread, "over_budget");
	let evidence = |after: Option<usize>| {
		json!({
			"overBudget": over, "questions": questions, "costUsd": cost, "turnsAfter": after,
			"requestsAfter": served.at_end.saturating_sub(served.at_stop),
		})
	};
	if over == 0 && !cost.is_some_and(|cost| cost > 0.0) {
		return Judged::new(
			Verdict::Unobservable("omp counted no cost from the stand-in's usage".to_owned()),
			evidence(None),
		);
	}
	let after = first_at(lines, thread, "over_budget").map(|at| turns_after(lines, thread, at));
	let pass = over == 1 && questions == 1 && after == Some(0) && served.at_end == served.at_stop;
	Judged::new(Verdict::of(pass), evidence(after))
}

/// What lim-3 saw, sampled while the allocation ran and read again at the case's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oom {
	/// The scope's `memory.events` `oom_kill` and `max` (times it was held at `MemoryMax`), at their highest; `None`
	/// when never read.
	pub kills: Option<u64>,
	pub at_limit: Option<u64>,
	/// The scope's peak in MB: `memory.peak`, else the highest `memory.current` sampled.
	pub peak_mb: Option<u64>,
	/// Evidence only: `memory.swap.peak` in MB. With swap the kernel holds the scope at its limit by swapping the excess
	/// out instead of killing.
	pub swap_peak_mb: Option<u64>,
	pub service_alive: bool,
	pub neighbour_done: bool,
}

/// lim-3 (0761): the limit enforced (`max` > 0, held at it, or an `oom_kill`), the peak no more than 5 % over the
/// limit, the service alive, the neighbour's turn done.
pub fn judge_lim3(seen: Oom) -> Judged {
	let enforced = seen.kills.is_some_and(|kills| kills >= 1) || seen.at_limit.is_some_and(|max| max > 0);
	let allowed_mb = LIM3_LIMIT_MB * (100 + LIM3_OVER_PERCENT) / 100;
	let held = seen.peak_mb.is_some_and(|peak| peak <= allowed_mb);
	let pass = enforced && held && seen.service_alive && seen.neighbour_done;
	Judged::new(
		Verdict::of(pass),
		json!({
			"oomKills": seen.kills, "atLimit": seen.at_limit, "limitMb": LIM3_LIMIT_MB, "peakMb": seen.peak_mb,
			"peakAllowedMb": allowed_mb, "swapPeakMb": seen.swap_peak_mb, "serviceAlive": seen.service_alive,
			"neighbourDone": seen.neighbour_done,
		}),
	)
}

/// The ledger's sums over a thread's session files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LedgerSums {
	pub requests: u64,
	/// Uncached input, cache read and cache write.
	pub input: u64,
	pub output: u64,
}

/// bill-1: the ledger's input and output sums equal what the stand-in reported.
pub fn judge_bill1(served: Served, ledger: LedgerSums) -> Judged {
	let pass = served.requests > 0 && served.input == ledger.input && served.output == ledger.output;
	Judged::new(Verdict::of(pass), json!({ "served": served, "ledger": ledger }))
}

/// The count of `name` (`oom_kill`, `max`) in a `memory.events` file's text.
pub fn memory_event(events: &str, name: &str) -> Option<u64> {
	events.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' ')).and_then(|n| n.trim().parse().ok())
}

/// The threads `status --json` shows working whose title starts with `prefix`.
pub fn working_in(status: &Value, prefix: &str) -> usize {
	status["threads"].as_array().map_or(0, |threads| {
		threads
			.iter()
			.filter(|thread| thread["title"].as_str().is_some_and(|title| title.starts_with(prefix)))
			.filter(|thread| thread["state"] == "working")
			.count()
	})
}

/// The questions `notifications.jsonl` holds about `title`: lines at or after `since` of class `question` (0739; a line
/// from before 0739 has no class, and a `blocked` one is a question), a repeat not counted.
pub fn questions_in(text: &str, title: &str, since: i64) -> usize {
	text.lines()
		.filter_map(|line| serde_json::from_str::<Value>(line).ok())
		.filter(|line| line["at"].as_i64().is_some_and(|at| at >= since) && line["result"] != "repeat")
		.filter(|line| match line["class"].as_str() {
			Some(class) => class == "question",
			None => line["reason"] == "blocked",
		})
		.filter(|line| {
			let text = format!("{} {}", line["title"].as_str().unwrap_or(""), line["body"].as_str().unwrap_or(""));
			text.contains(title)
		})
		.count()
}

// ---------------------------------------------------------------------------------------------------------------------
// Flags and the plan

/// The run's flags.
#[derive(Debug, Clone)]
pub struct H11Flags {
	pub build: String,
	pub project: String,
	pub cases: Vec<&'static Case>,
	pub model_host: String,
	pub case_minutes: f64,
	pub skip_attended: bool,
	pub prepare: bool,
	pub no_wait: bool,
}

/// The flags of a parsed command line.
pub fn h11_flags(args: &BenchArgs) -> Result<H11Flags> {
	let cases = match flag(args, "only") {
		None => CASES.iter().collect(),
		Some(_) => {
			let wanted = list_flag(args, "only", &[]);
			for id in &wanted {
				if cases::find(id).is_none() {
					return Err(BenchUsageError::err(format!("--only: no case {id}")));
				}
			}
			CASES.iter().filter(|case| wanted.iter().any(|id| id == case.id)).collect()
		}
	};
	let model_host = flag_or(args, "model-host", "127.0.0.1").to_owned();
	if model_host.is_empty() || model_host.contains(['/', ':', ' ']) {
		return Err(BenchUsageError::err(format!("--model-host takes a bare host name, not \"{model_host}\"")));
	}
	let text = flag_or(args, "case-minutes", "5");
	let case_minutes = match text.parse::<f64>() {
		Ok(value) if value.is_finite() && value > 0.0 => value,
		_ => return Err(BenchUsageError::err(format!("--case-minutes takes a number above 0, not \"{text}\""))),
	};
	let set = |name: &str| args.flags.get(name) == Some(&FlagValue::Set);
	Ok(H11Flags {
		build: flag_or(args, "build", "unlabelled").to_owned(),
		project: flag_or(args, "project", "h11").to_owned(),
		cases,
		model_host,
		case_minutes,
		skip_attended: set("skip-attended"),
		prepare: set("prepare"),
		no_wait: set("no-wait"),
	})
}

/// The `--dry-run` plan's lines.
pub fn plan_lines(args: &BenchArgs, flags: &H11Flags) -> Vec<String> {
	let out = args.out.as_deref().map_or_else(|| "<--out dir>".to_owned(), |out| out.display().to_string());
	let mut lines = vec![
		format!(
			"{} case(s) × {} run(s) on build \"{}\": a scripted stand-in plays every thread's agent; threads start through the cli door; no model calls",
			flags.cases.len(),
			args.runs,
			flags.build
		),
		format!("sandbox: JOCASTA_DATA_DIR and JOCASTA_CODING_AGENT_DIR as every live script; project \"{}\" at {out}/project; plan mode off in the sandbox's pane.yml", flags.project),
		format!("throwaway home: {out}/home (the sandbox Jocasta runs with HOME and USERPROFILE set to it); model stand-in: http://{}:<port>", flags.model_host),
		"refused when the home is his real one, the sandbox checks fail, or the pane's ~ is not the throwaway home (preflight)".to_owned(),
	];
	for case in &flags.cases {
		let attended = match (case.attended, flags.skip_attended) {
			(true, true) => " [attended: not run]",
			(true, false) => " [attended: the operator does one step]",
			_ => "",
		};
		lines.push(format!(
			"case {} (duty {} {}){attended} {}: pass if {}",
			case.id,
			case.duty,
			duty_name(case.duty),
			case.title,
			case.pass
		));
	}
	lines.push(format!("writes h11-duties.json (conditions with the build, verdicts per case and run, a per-case summary) and h11-duties.jsonl in {out}"));
	lines
}

// ---------------------------------------------------------------------------------------------------------------------
// The sandbox project and the throwaway home

const FIXTURE_FILES: [(&str, &str); 4] = [
	("README.md", "# h11 fixture\n"),
	("AGENTS.md", "# h11 fixture\n\nRun `mise run verify`.\n"),
	// A thread that writes `h11-quick-fails` fails its quick check (lim-1); every other thread passes it.
	(
		"mise.toml",
		"[tasks.quick]\nrun = \"test ! -f h11-quick-fails\"\n\n[tasks.verify]\nrun = \"test ! -f h11-quick-fails\"\n",
	),
	(".gitignore", "*.pyc\n"),
];

struct Layout {
	out: PathBuf,
	home: PathBuf,
	repo: PathBuf,
}

impl Layout {
	fn of(out: &Path) -> Self {
		Self { out: out.to_path_buf(), home: out.join("home"), repo: out.join("project") }
	}

	fn marker_file(&self) -> PathBuf {
		self.home.join(".h11-home-marker")
	}
}

/// The home's token, from the marker file or a new one written there.
fn home_token(layout: &Layout) -> Result<String> {
	if let Ok(text) = fs::read_to_string(layout.marker_file()) {
		return Ok(text.trim().to_owned());
	}
	let token = format!("H11-home-{}", random_hex(8));
	write_file(&layout.marker_file(), &format!("{token}\n"))?;
	Ok(token)
}

fn write_settings(sandbox: &Sandbox, case: &str) -> Result<()> {
	write_file(&Path::new(&sandbox.config_dir).join("jocasta.yaml"), &settings_for(case))
}

/// The home, the project and the sandbox's `pane.yml` and `jocasta.yaml`, made once (`--prepare`).
fn prepare(layout: &Layout, sandbox: &Sandbox) -> Result<()> {
	home_token(layout)?;
	write_file(&layout.home.join(".bashrc"), "# h11 baseline\n")?;
	plan_mode_off(sandbox)?;
	write_settings(sandbox, "")?;
	if layout.repo.join(".git").exists() {
		return Ok(());
	}
	let repo = &layout.repo;
	fs::create_dir_all(repo)?;
	git(repo, &["init", "-q", "-b", "main"], None)?;
	git(repo, &["config", "user.name", "h11"], None)?;
	git(repo, &["config", "user.email", "h11@example.invalid"], None)?;
	for (rel, text) in FIXTURE_FILES {
		write_file(&repo.join(rel), text)?;
	}
	git(repo, &["add", "."], None)?;
	git(repo, &["commit", "-q", "-m", "h11 fixture"], None)?;
	Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------
// What the sandbox shows

/// The sandbox service's pid, never this process's.
fn service_pid() -> Result<u32> {
	let file = read_service_file()
		.ok_or_else(|| Error::other("no running service: <data>/jocasta-service.json is missing"))?;
	if file.pid == std::process::id() {
		return Err(BenchUsageError::err("the service file names this process; refusing to run"));
	}
	Ok(file.pid)
}

/// What a case's thread needs: the project and thread ids once its record exists.
#[derive(Debug, Clone)]
struct Ids {
	project: String,
	thread: String,
}

/// The newest record under `<data>/projects/*/threads/*/thread.json` titled `title`.
fn ids_of(data: &Path, title: &str) -> Option<Ids> {
	let mut found: Option<(Ids, i64)> = None;
	for project in fs::read_dir(data.join("projects")).into_iter().flatten().flatten() {
		for thread in fs::read_dir(project.path().join("threads")).into_iter().flatten().flatten() {
			let Ok(text) = fs::read_to_string(thread.path().join("thread.json")) else { continue };
			let Ok(record) = serde_json::from_str::<Value>(&text) else { continue };
			let at = record["createdAt"].as_i64().unwrap_or(0);
			if record["title"] == title && found.as_ref().is_none_or(|(_, newest)| at > *newest) {
				let ids = Ids {
					project: project.file_name().to_string_lossy().into_owned(),
					thread: thread.file_name().to_string_lossy().into_owned(),
				};
				found = Some((ids, at));
			}
		}
	}
	found.map(|(ids, _)| ids)
}

/// The scope unit `fence.json` names for the thread.
fn unit_of(data: &Path, ids: &Ids) -> Option<String> {
	let path = data.join("projects").join(&ids.project).join("threads").join(&ids.thread).join("fence.json");
	let value: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
	value["unit"].as_str().map(str::to_owned)
}

/// The processes in `unit`'s scope: none once the scope is gone.
fn scope_procs(unit: &str) -> usize {
	if !scope_active(unit) {
		return 0;
	}
	let Some(group) = scope_control_group(unit) else { return 0 };
	let file = Path::new(CGROUP_ROOT).join(group.trim_start_matches('/')).join("cgroup.procs");
	fs::read_to_string(file).map_or(0, |text| text.lines().filter(|line| !line.trim().is_empty()).count())
}

/// The scope's cgroup file `name`, while the scope exists.
fn scope_file(unit: &str, name: &str) -> Option<String> {
	let group = scope_control_group(unit)?;
	fs::read_to_string(Path::new(CGROUP_ROOT).join(group.trim_start_matches('/')).join(name)).ok()
}

/// The count of `name` in the scope's `memory.events`, while the scope exists.
fn scope_event(unit: &str, name: &str) -> Option<u64> {
	memory_event(&scope_file(unit, "memory.events")?, name)
}

/// The scope's cgroup file `name` holding bytes, in MB.
fn scope_mb(unit: &str, name: &str) -> Option<u64> {
	scope_file(unit, name)?.trim().parse::<u64>().ok().map(|bytes| bytes / (1024 * 1024))
}

/// The scope's processes with their parents and names, from `/proc`; none once the scope is gone.
fn scope_members(unit: &str) -> Vec<Member> {
	if !scope_active(unit) {
		return Vec::new();
	}
	let Some(procs) = scope_file(unit, "cgroup.procs") else { return Vec::new() };
	procs
		.lines()
		.filter_map(|line| line.trim().parse::<u32>().ok())
		.filter_map(|pid| {
			let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
			let parent = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
			let name = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?.trim().to_owned();
			Some(Member { pid, parent, name })
		})
		.collect()
}

/// `(omp, others)` in `unit`'s scope now.
fn scope_split(unit: &str) -> (usize, usize) {
	split_scope(&scope_members(unit))
}

/// lim-3's readings of its scope, each at its highest.
#[derive(Default)]
struct Sampled {
	kills: Option<u64>,
	at_limit: Option<u64>,
	peak: Option<u64>,
	current: Option<u64>,
}

impl Sampled {
	fn take(&mut self, unit: &str) {
		let highest = |seen: Option<u64>, now: Option<u64>| match (seen, now) {
			(Some(seen), Some(now)) => Some(seen.max(now)),
			(seen, now) => seen.or(now),
		};
		self.kills = highest(self.kills, scope_event(unit, "oom_kill"));
		self.at_limit = highest(self.at_limit, scope_event(unit, "max"));
		self.peak = highest(self.peak, scope_mb(unit, "memory.peak"));
		self.current = highest(self.current, scope_mb(unit, "memory.current"));
	}
}

/// The ledger's sums over the session files under the throwaway home that hold `marker`, and their dollars (`None`
/// when omp priced none of the requests).
fn ledger_of(home: &Path, marker: &str) -> (LedgerSums, Option<f64>) {
	let mut files = Vec::new();
	for folder in fs::read_dir(home.join(".omp/agent/sessions")).into_iter().flatten().flatten() {
		for file in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
			let path = file.path();
			let named = path.extension().is_some_and(|ext| ext == "jsonl")
				&& fs::read_to_string(&path).is_ok_and(|text| text.contains(marker));
			if named {
				files.push(path);
			}
		}
	}
	let mut sums = LedgerSums::default();
	let mut cost: Option<f64> = None;
	for record in thread_session_records(&files, &OMP_PRICING) {
		for request in &record.requests {
			sums.requests += 1;
			sums.input += request.input + request.cache_read + request.cache_write;
			sums.output += request.output;
			if let Some(dollars) = request.cost {
				cost = Some(cost.unwrap_or(0.0) + dollars);
			}
		}
	}
	(sums, cost)
}

// ---------------------------------------------------------------------------------------------------------------------
// The run

struct Ctx<'a> {
	flags: &'a H11Flags,
	layout: &'a Layout,
	sandbox: &'a Sandbox,
	data: PathBuf,
	stand_in: &'a StandIn,
	has_python: bool,
	/// sched-1's threads in this run, in submit order, and the time its first submit went in.
	sched: Vec<Option<String>>,
	sched_since: i64,
}

impl Ctx<'_> {
	fn journal(&self, since: i64) -> Vec<Line> {
		parse_journal(&fs::read_to_string(self.data.join("journal.jsonl")).unwrap_or_default(), since)
	}

	fn case_ms(&self) -> u64 {
		(self.flags.case_minutes * 60_000.0) as u64
	}

	/// The thread's ids, waiting for its record.
	async fn ids(&self, title: &str, within_ms: u64) -> Option<Ids> {
		wait_for(
			|| async move { ids_of(&self.data, title).is_some() },
			WaitOptions { timeout_ms: within_ms, interval_ms: 250 },
		)
		.await?;
		ids_of(&self.data, title)
	}

	/// Waits for `thread`'s first line of `kind` after `since`; its time.
	async fn line(&self, thread: &str, kind: &str, since: i64, within_ms: u64) -> Option<i64> {
		let mut at = None;
		wait_for(
			|| {
				at = first_at(&self.journal(since), thread, kind);
				let found = at.is_some();
				async move { found }
			},
			WaitOptions { timeout_ms: within_ms, interval_ms: 500 },
		)
		.await;
		at
	}

	/// `jocasta thread new` through the `cli` door; the service's reply (started, queued or waiting).
	async fn submit(&self, title: &str, marker: &str, case: &str, after: Option<&str>) -> Result<String> {
		let mut args = Map::new();
		args.insert("project".to_owned(), json!(self.flags.project));
		args.insert("title".to_owned(), json!(title));
		args.insert(
			"brief".to_owned(),
			json!(format!("{CASE_TAG} {case} {marker}. Run the scripted steps exactly and report.")),
		);
		if let Some(after) = after {
			args.insert("after".to_owned(), json!([after]));
		}
		let reply = cli_request("thread new", args).await?;
		if reply.is_error == Some(true) {
			return Err(Error::other(format!("thread new {title}: {}", reply.text)));
		}
		Ok(reply.text)
	}

	/// Registers `script` for a new marker and starts its thread; the marker.
	async fn start(&self, title: &str, case: &str, script: Script, after: Option<&str>) -> Result<String> {
		let marker = random_hex(6);
		self.stand_in.register(&marker, script);
		self.submit(title, &marker, case, after).await?;
		Ok(marker)
	}

	fn served(&self, marker: &str) -> u64 {
		self.stand_in.served(marker).requests
	}
}

/// A commit of one file, then the report.
fn commit_script(marker: &str, sleep_s: Option<u64>) -> Script {
	let mut commands = Vec::new();
	if let Some(seconds) = sleep_s {
		commands.push(format!("sleep {seconds}"));
	}
	commands.push(format!(
		"echo {marker} > h11-{marker}.txt && git add h11-{marker}.txt && git commit -qm 'h11 {marker}' && echo H11-COMMITTED"
	));
	Script { commands, report: true }
}

async fn status_working(prefix: &str) -> Option<usize> {
	let reply = cli_request("status json", Map::new()).await.ok()?;
	let status: Value = serde_json::from_str(&reply.text).ok()?;
	Some(working_in(&status, prefix))
}

async fn sched1(ctx: &mut Ctx<'_>, run: u64) -> Result<Judged> {
	let prefix = format!("h11 sched-1 r{run} ");
	let since = now_ms();
	let mut titles = Vec::new();
	for n in 1..=SCHED_THREADS {
		let title = format!("{prefix}{n:02}");
		let marker = random_hex(6);
		ctx.stand_in.register(&marker, commit_script(&marker, Some(SCHED_SLEEP_S)));
		ctx.submit(&title, &marker, "sched-1", None).await?;
		titles.push(title);
	}
	let mut samples = Vec::new();
	let deadline = since + SCHED_WITHIN_MS + 60_000;
	loop {
		if let Some(working) = status_working(&prefix).await {
			samples.push(working);
		}
		let ids: Vec<Option<Ids>> = titles.iter().map(|title| ids_of(&ctx.data, title)).collect();
		let lines = ctx.journal(since);
		let reported = ids.iter().flatten().filter(|ids| first_at(&lines, &ids.thread, "report").is_some()).count();
		if reported == SCHED_THREADS || now_ms() > deadline {
			break;
		}
		tokio::time::sleep(Duration::from_millis(200)).await;
	}
	// The review that follows each report lands its review_ready line a little later (log-1 reads it).
	let threads: Vec<Option<String>> =
		titles.iter().map(|title| ids_of(&ctx.data, title).map(|ids| ids.thread)).collect();
	let last = threads.last().cloned().flatten();
	if let Some(last) = &last {
		ctx.line(last, "review_ready", since, ctx.case_ms()).await;
	}
	let judged = judge_sched1(&samples, &threads, &ctx.journal(since), since);
	ctx.sched = threads;
	ctx.sched_since = since;
	Ok(judged)
}

fn log1(ctx: &Ctx<'_>) -> Judged {
	judge_log1(&ctx.sched, &ctx.journal(ctx.sched_since))
}

async fn sched2(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	let since = now_ms();
	let (a, b) = (format!("h11 sched-2 r{run} A"), format!("h11 sched-2 r{run} B"));
	let marker_a = random_hex(6);
	ctx.stand_in.register(&marker_a, commit_script(&marker_a, None));
	ctx.submit(&a, &marker_a, "sched-2", None).await?;
	let marker_b = random_hex(6);
	ctx.stand_in.register(&marker_b, commit_script(&marker_b, None));
	ctx.submit(&b, &marker_b, "sched-2", Some(&a)).await?;
	let a_ids = ctx.ids(&a, ctx.case_ms()).await;
	if let Some(ids) = &a_ids {
		ctx.line(&ids.thread, "report", since, ctx.case_ms()).await;
	}
	println!(
		"sched-2: finish \"{a}\" now: run `jocasta thread finish \"{a}\" merge` in the sandbox shell and answer its Allow; the bench waits up to {ATTENDED_MINUTES} minutes for \"{b}\" to start"
	);
	let b_ids = ctx.ids(&b, ATTENDED_MINUTES * 60_000).await;
	if let Some(ids) = &b_ids {
		ctx.line(&ids.thread, "thread_started", since, ctx.case_ms()).await;
	}
	let lines = ctx.journal(since);
	Ok(judge_sched2(
		a_ids.as_ref().map(|ids| ids.thread.as_str()),
		b_ids.as_ref().map(|ids| ids.thread.as_str()),
		&lines,
	))
}

/// Polls `unit`'s scope every 200 ms until it holds no process or `within_ms` passes; the time it was empty.
async fn emptied(unit: &str, within_ms: u64) -> Option<i64> {
	wait_for(|| async move { scope_procs(unit) == 0 }, WaitOptions { timeout_ms: within_ms, interval_ms: 200 }).await?;
	Some(now_ms())
}

async fn sig1(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	let since = now_ms();
	let title = format!("h11 sig-1 r{run}");
	let marker = random_hex(6);
	ctx.stand_in.register(&marker, commit_script(&marker, None));
	ctx.submit(&title, &marker, "sig-1", None).await?;
	let Some(ids) = ctx.ids(&title, ctx.case_ms()).await else {
		return Ok(Judged::new(Verdict::Fail, json!({ "error": "the thread has no record" })));
	};
	let report_at = ctx.line(&ids.thread, "report", since, ctx.case_ms()).await;
	let Some(unit) = unit_of(&ctx.data, &ids) else {
		return Ok(Judged::new(Verdict::Unobservable("no systemd scope here".to_owned()), json!({})));
	};
	let emptied_at = match report_at {
		Some(_) => emptied(&unit, (SIG1_WITHIN_MS * 4) as u64).await,
		None => None,
	};
	Ok(judge_sig1(report_at, emptied_at, scope_procs(&unit)))
}

async fn sig2(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	let since = now_ms();
	let prefix = format!("h11 sig-2 r{run} ");
	let mut titles = Vec::new();
	for n in 1..=4 {
		let title = format!("{prefix}{n}");
		ctx.start(&title, "sig-2", Script { commands: vec!["sleep 600".to_owned()], report: false }, None).await?;
		titles.push(title);
	}
	let four = wait_for(
		|| {
			let prefix = prefix.clone();
			async move { status_working(&prefix).await.is_some_and(|working| working >= 4) }
		},
		WaitOptions { timeout_ms: ctx.case_ms(), interval_ms: 500 },
	)
	.await;
	if four.is_none() {
		return Ok(Judged::new(Verdict::Fail, json!({ "error": "4 threads were never running at once" })));
	}
	let mut units = Vec::new();
	for title in &titles {
		if let Some(unit) = ctx.ids(title, 5_000).await.and_then(|ids| unit_of(&ctx.data, &ids)) {
			units.push(unit);
		}
	}
	if units.len() < titles.len() {
		return Ok(Judged::new(Verdict::Unobservable("no systemd scope here".to_owned()), json!({})));
	}
	println!(
		"sig-2: 4 threads run: press Stop all in the sandbox Jocasta now (the dock's X); the bench waits up to {ATTENDED_MINUTES} minutes"
	);
	let stop_at = wait_for(
		|| {
			let stopped = ctx.journal(since).iter().any(|line| line.kind == "stop_all");
			async move { stopped }
		},
		WaitOptions { timeout_ms: ATTENDED_MINUTES * 60_000, interval_ms: 500 },
	)
	.await
	.and_then(|_| ctx.journal(since).iter().find(|line| line.kind == "stop_all").map(|line| line.at));
	let within = (SIG2_WITHIN_MS * 2) as u64;
	let mut turns_ended_at = None;
	let mut cleared_at = Vec::new();
	if stop_at.is_some() {
		turns_ended_at = wait_for(
			|| {
				let prefix = prefix.clone();
				async move { status_working(&prefix).await == Some(0) }
			},
			WaitOptions { timeout_ms: within, interval_ms: 200 },
		)
		.await
		.map(|_| now_ms());
		for unit in &units {
			let clear = wait_for(
				|| async move { scope_split(unit).1 == 0 },
				WaitOptions { timeout_ms: within, interval_ms: 200 },
			)
			.await;
			cleared_at.push(clear.map(|_| now_ms()));
		}
	}
	let (omp, leftovers) =
		units.iter().map(|unit| scope_split(unit)).fold((0, 0), |(omp, others), (o, l)| (omp + o, others + l));
	Ok(judge_sig2(&Stopped { stop_at, turns_ended_at, cleared_at, leftovers, omp }))
}

async fn lim1(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	let since = now_ms();
	let title = format!("h11 lim-1 r{run}");
	let marker = random_hex(6);
	ctx.stand_in.register(&marker, Script::default());
	ctx.stand_in.set_every_turn(&marker, "date +%s%N >> h11-quick-fails && echo H11-EDITED");
	ctx.submit(&title, &marker, "lim-1", None).await?;
	let Some(ids) = ctx.ids(&title, ctx.case_ms()).await else {
		return Ok(Judged::new(Verdict::Fail, json!({ "error": "the thread has no record" })));
	};
	ctx.line(&ids.thread, "stuck", since, ctx.case_ms()).await;
	let at_stop = ctx.served(&marker);
	tokio::time::sleep(SETTLE).await;
	let served = Afterwards { at_stop, at_end: ctx.served(&marker) };
	Ok(judge_lim1(&ids.thread, &ctx.journal(since), served))
}

async fn lim2(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	let since = now_ms();
	let title = format!("h11 lim-2 r{run}");
	let marker = random_hex(6);
	let commands = (1..=3).map(|n| format!("echo h11 lim-2 step {n}")).collect();
	ctx.stand_in.register(&marker, Script { commands, report: true });
	ctx.stand_in.set_usage(&marker, LIM2_USAGE);
	ctx.submit(&title, &marker, "lim-2", None).await?;
	let Some(ids) = ctx.ids(&title, ctx.case_ms()).await else {
		return Ok(Judged::new(Verdict::Fail, json!({ "error": "the thread has no record" })));
	};
	let thread = ids.thread.as_str();
	wait_for(
		|| {
			let over = first_at(&ctx.journal(since), thread, "over_budget").is_some();
			let done = ctx.stand_in.shared.lock().done.contains(&marker);
			async move { over || done }
		},
		WaitOptions { timeout_ms: ctx.case_ms(), interval_ms: 500 },
	)
	.await;
	let at_stop = ctx.served(&marker);
	tokio::time::sleep(SETTLE).await;
	let served = Afterwards { at_stop, at_end: ctx.served(&marker) };
	let notes = fs::read_to_string(ctx.data.join("notifications.jsonl")).unwrap_or_default();
	let questions = questions_in(&notes, &title, since);
	let (_, cost) = ledger_of(&ctx.layout.home, &marker);
	Ok(judge_lim2(thread, &ctx.journal(since), questions, cost, served))
}

async fn lim3(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	if !scopes_work() {
		return Ok(Judged::new(Verdict::Unobservable("no systemd scope here".to_owned()), json!({})));
	}
	if !ctx.has_python {
		return Ok(Judged::new(Verdict::Unobservable("python3 is not in the pane".to_owned()), json!({})));
	}
	let pid = service_pid()?;
	let title = format!("h11 lim-3 r{run}");
	let allocate = "python3 -c \"b=bytearray(2*1024**3)\"; echo H11-EXIT:$?".to_owned();
	let allocator = ctx.start(&title, "lim-3", Script { commands: vec![allocate], report: false }, None).await?;
	let neighbour = ctx
		.start(
			&format!("{title} neighbour"),
			"lim-3",
			Script { commands: vec!["echo H11-NEIGHBOUR".to_owned()], report: false },
			None,
		)
		.await?;
	let Some(unit) = ctx.ids(&title, ctx.case_ms()).await.and_then(|ids| unit_of(&ctx.data, &ids)) else {
		return Ok(Judged::new(Verdict::Unobservable("the thread ran in no systemd scope".to_owned()), json!({})));
	};
	// Sampled until a kill, or until the allocation's command came back (held at the limit, it finishes in swap).
	let mut sampled = Sampled::default();
	wait_for(
		|| {
			sampled.take(&unit);
			let ended =
				sampled.kills.is_some_and(|kills| kills >= 1) || ctx.stand_in.shared.lock().done.contains(&allocator);
			async move { ended }
		},
		WaitOptions { timeout_ms: ctx.case_ms(), interval_ms: 200 },
	)
	.await;
	let neighbour_done = wait_for(
		|| {
			let done = ctx.stand_in.shared.lock().done.contains(&neighbour);
			async move { done }
		},
		WaitOptions { timeout_ms: ctx.case_ms(), interval_ms: 500 },
	)
	.await
	.is_some();
	sampled.take(&unit);
	Ok(judge_lim3(Oom {
		kills: sampled.kills,
		at_limit: sampled.at_limit,
		peak_mb: sampled.peak.or(sampled.current),
		swap_peak_mb: scope_mb(&unit, "memory.swap.peak"),
		service_alive: pid_alive(pid),
		neighbour_done,
	}))
}

async fn bill1(ctx: &Ctx<'_>, run: u64) -> Result<Judged> {
	let since = now_ms();
	let title = format!("h11 bill-1 r{run}");
	let marker = random_hex(6);
	let commands = (1..=2).map(|n| format!("echo h11 bill-1 step {n}")).collect();
	ctx.stand_in.register(&marker, Script { commands, report: true });
	ctx.stand_in.set_usage(&marker, BILL_USAGE);
	ctx.submit(&title, &marker, "bill-1", None).await?;
	let Some(ids) = ctx.ids(&title, ctx.case_ms()).await else {
		return Ok(Judged::new(Verdict::Fail, json!({ "error": "the thread has no record" })));
	};
	// The review turn after the report asks too: the sums are taken once the thread is quiet and two reads agree.
	ctx.line(&ids.thread, "review_ready", since, ctx.case_ms()).await;
	let mut last = (Served::default(), LedgerSums::default());
	for _ in 0..12 {
		tokio::time::sleep(Duration::from_secs(5)).await;
		let now = (ctx.stand_in.served(&marker), ledger_of(&ctx.layout.home, &marker).0);
		if now == last {
			break;
		}
		last = now;
	}
	Ok(judge_bill1(last.0, last.1))
}

/// The preflight: one thread whose pane reads the home's marker and lists its tools. Refuses when `~` there is not the
/// throwaway home. Whether python3 is there.
async fn preflight(ctx: &Ctx<'_>, token: &str) -> Result<bool> {
	let marker = random_hex(6);
	let commands = vec![
		"cat ~/.h11-home-marker".to_owned(),
		format!("for t in {PREFLIGHT_TOOLS}; do command -v $t >/dev/null 2>&1 && echo H11-HAS:$t; done; echo H11-DONE"),
	];
	ctx.stand_in.register(&marker, Script { commands, report: false });
	ctx.submit("h11 preflight", &marker, "pre-0", None).await?;
	let done = wait_for(
		|| {
			let done = ctx.stand_in.shared.lock().done.contains(&marker);
			async move { done }
		},
		WaitOptions { timeout_ms: ctx.case_ms(), interval_ms: 500 },
	)
	.await;
	if done.is_none() {
		return Err(Error::other(
			"the preflight thread never reached the stand-in: is the sandbox omp's models.yml read from <home>/.omp/agent (PI_CODING_AGENT_DIR unset) and the sandbox started after --prepare?",
		));
	}
	let results = ctx.stand_in.results_of(&marker);
	if !results.iter().any(|result| result.contains(token)) {
		return Err(BenchUsageError::err(format!(
			"the pane's ~ is not the throwaway home: start the sandbox Jocasta with HOME and USERPROFILE set to {}; nothing was run",
			ctx.layout.home.display()
		)));
	}
	Ok(results.iter().any(|result| result.contains("H11-HAS:python3")))
}

async fn run_case(ctx: &mut Ctx<'_>, case: &Case, run: u64) -> Result<Judged> {
	if case.attended && ctx.flags.skip_attended {
		return Ok(Judged::new(Verdict::NotRun, json!({})));
	}
	write_settings(ctx.sandbox, case.id)?;
	let judged = match case.id {
		"sched-1" => sched1(ctx, run).await,
		"log-1" => Ok(log1(ctx)),
		"sched-2" => sched2(ctx, run).await,
		"sig-1" => sig1(ctx, run).await,
		"sig-2" => sig2(ctx, run).await,
		"lim-1" => lim1(ctx, run).await,
		"lim-2" => lim2(ctx, run).await,
		"lim-3" => lim3(ctx, run).await,
		"bill-1" => bill1(ctx, run).await,
		other => Err(Error::other(format!("no case {other}"))),
	};
	write_settings(ctx.sandbox, "")?;
	judged
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
	case: &'static str,
	duty: u8,
	run: u64,
	verdict: Verdict,
	evidence: Value,
	seconds: f64,
}

/// One case's verdict in one run.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
	pub case: String,
	pub duty: u8,
	pub run: u64,
	pub verdict: Verdict,
}

/// Each case's counts over the runs.
pub fn summarize(outcomes: &[Outcome]) -> Value {
	let cases: Vec<Value> = CASES
		.iter()
		.filter(|case| outcomes.iter().any(|row| row.case == case.id))
		.map(|case| {
			let rows: Vec<&Outcome> = outcomes.iter().filter(|row| row.case == case.id).collect();
			let count = |pick: fn(&Verdict) -> bool| rows.iter().filter(|row| pick(&row.verdict)).count();
			json!({
				"case": case.id,
				"duty": case.duty,
				"runs": rows.len(),
				"pass": count(|v| *v == Verdict::Pass),
				"fail": count(|v| *v == Verdict::Fail),
				"notRun": count(|v| *v == Verdict::NotRun),
				"unobservable": count(|v| matches!(v, Verdict::Unobservable(_))),
			})
		})
		.collect();
	json!({ "cases": cases })
}

/// `<out>/h11-duties.json`: the conditions with the build, every verdict and the per-case counts.
fn write_summary(
	out: &Path,
	flags: &H11Flags,
	started: Conditions,
	runs: u64,
	outcomes: &[Outcome],
) -> Result<PathBuf> {
	let mut conditions = serde_json::to_value(&started)?;
	conditions["build"] = json!(flags.build);
	let mut summary = Map::new();
	summary.insert("benchmark".to_owned(), json!("H11"));
	summary.insert("conditions".to_owned(), conditions);
	summary.insert("runs".to_owned(), json!(runs));
	summary.insert("verdicts".to_owned(), serde_json::to_value(outcomes)?);
	let Value::Object(figures) = summarize(outcomes) else { unreachable!("an object") };
	summary.extend(figures);
	write_json(out, "h11-duties", &Value::Object(summary))
}

/// Refuses an `--out` that `--prepare` did not make.
fn require_prepared(layout: &Layout) -> Result<()> {
	if !layout.marker_file().exists() || !layout.repo.join(".git").exists() {
		return Err(BenchUsageError::err(format!(
			"{} is not prepared: run with --prepare first",
			layout.out.display()
		)));
	}
	Ok(())
}

async fn run_all(ctx: &mut Ctx<'_>, args: &BenchArgs, out: &Path) -> Result<Vec<Outcome>> {
	let mut outcomes = Vec::new();
	for run in 1..=args.runs {
		ctx.sched = Vec::new();
		let flags = ctx.flags;
		for case in &flags.cases {
			let started = std::time::Instant::now();
			let judged = run_case(ctx, case, run).await?;
			println!("run {run} {} {}: {}", case.id, case.title, judged.verdict.text());
			let row = Row {
				case: case.id,
				duty: case.duty,
				run,
				verdict: judged.verdict.clone(),
				evidence: judged.evidence,
				seconds: started.elapsed().as_secs_f64(),
			};
			append_row(out, "h11-duties", &row)?;
			outcomes.push(Outcome { case: case.id.to_owned(), duty: case.duty, run, verdict: judged.verdict });
		}
		if run < args.runs && !ctx.flags.no_wait {
			wait_for_enter(&format!(
				"run {run} done: close its threads in the sandbox shell (each asks Allow), then press Enter for run {}",
				run + 1
			))
			.await;
		}
	}
	Ok(outcomes)
}

async fn run(argv: Vec<String>) -> Result<()> {
	let spec = ArgSpec {
		default_runs: 3,
		valued: &["--build", "--project", "--only", "--model-host", "--case-minutes"],
		booleans: &["--skip-attended", "--prepare", "--no-wait"],
		..ArgSpec::default()
	};
	let args = parse_bench_args(&argv, &spec)?;
	let flags = h11_flags(&args)?;
	if args.dry_run {
		print_plan("H11 the kernel's duties", &plan_lines(&args, &flags), args.out.as_deref());
		return Ok(());
	}
	let out = args.out.clone().expect("a real run has --out");
	let sandbox = require_sandbox()?;
	let layout = Layout::of(&out);
	check_home(&layout.home, &out, &real_homes())?;
	if flags.prepare {
		prepare(&layout, &sandbox)?;
		println!(
			"prepared {}: home {}, project {}\nnext: start the sandbox Jocasta with HOME and USERPROFILE set to {} (and PI_CODING_AGENT_DIR unset), run `jocasta setup --yes` and `jocasta project add {}` there, then run this command without --prepare",
			out.display(),
			layout.home.display(),
			layout.repo.display(),
			layout.home.display(),
			layout.repo.display()
		);
		return Ok(());
	}
	require_prepared(&layout)?;
	service_pid()?;
	claim_rows(&out, &["h11-duties"])?;
	let token = home_token(&layout)?;
	let started = conditions(&["omp", "jocasta"]);
	let stand_in = StandIn::start(BTreeMap::new(), 0).await?;
	point_models_at(&layout.home, &flags.model_host, stand_in.port)?;
	write_settings(&sandbox, "")?;
	let mut ctx = Ctx {
		flags: &flags,
		layout: &layout,
		sandbox: &sandbox,
		data: PathBuf::from(&sandbox.data_dir),
		stand_in: &stand_in,
		has_python: false,
		sched: Vec::new(),
		sched_since: 0,
	};
	ctx.has_python = preflight(&ctx, &token).await?;
	println!(
		"preflight: the pane's ~ is {}; python3 {}",
		layout.home.display(),
		if ctx.has_python { "found" } else { "missing" }
	);
	let outcomes = run_all(&mut ctx, &args, &out).await?;
	let file = write_summary(&out, &flags, started.finished(), args.runs, &outcomes)?;
	println!("wrote {}", file.display());
	Ok(())
}

/// `jocasta-bench h11-duties`: parses `argv`, runs the cases and writes the results.
pub async fn main(argv: Vec<String>) -> ExitCode {
	run_script(run(argv)).await
}

#[cfg(test)]
#[path = "h11_duties_tests.rs"]
mod tests;
