//! `jocasta why <thread>` (0741), the `cli` command `thread why`: a thread's or a waiting start's phase, why it waits and
//! what moves it, from what the service already holds. No model and no Allow.

use chrono::{Local, TimeZone};

use crate::kernel::context::ServiceContext;
use crate::kernel::limit_wait::WAITS_TEXT;
use crate::kernel::pending::{Hold, Pending, running_threads, start_hold};
use crate::kernel::thread::{Thread, is_paused, phase, subject};
use crate::shared::errors::Result;
use crate::shared::settings::read_max_running;

#[cfg(test)]
#[path = "why_tests.rs"]
mod tests;

/// What a thread or a waiting start waits for.
#[derive(Debug, Clone, PartialEq)]
pub enum Wait {
	/// He took the wheel (0759): paused while he edits its worktree.
	Paused,
	/// Stopped until he answers, as the thread holds it: `stuck: …` or `over budget: …` (0677, 0686).
	Stopped(String),
	/// Waits for quota (0769): the provider's rate limit ended its turn; the 5h window's reset when known, and when it
	/// is tried again.
	Limited { resets_at: Option<i64>, next_try: i64 },
	/// A waiting start whose `after` threads aren't in trunk yet (0687): their names.
	Parents(Vec<String>),
	/// A waiting start that failed to start, or whose parent was stopped or closed unmerged.
	Blocked,
	/// A waiting start with room and its `after` met that a hold keeps (0744, 0750): `waits for quota: …`, `waits:
	/// today's budget is spent …`.
	Held(Hold),
	/// A waiting start with nothing left to wait on but room under `threads.maxRunning` (0 = no limit).
	Room { running: usize, most: u64 },
	/// Its pane sleeps (0676).
	Asleep,
	/// Its plan waits in omp's Plan Review.
	Plan,
	/// Its question waits.
	Answer,
	/// It reported with these parts of his still holding the TODO marker (0746): it sleeps until he writes them.
	HisPart(Vec<String>),
	/// Its review is ready.
	Review,
	/// Nothing waits on him: it works, or Jocasta runs its review, handoff or finish.
	Nothing,
}

/// Why an open thread waits: his pause first, then a stop, then what waits on him, then its sleep.
pub fn thread_wait(t: &Thread, asleep: bool) -> Wait {
	if is_paused(t) {
		return Wait::Paused;
	}
	if let Some(stopped) = &t.stuck {
		return Wait::Stopped(stopped.clone());
	}
	if let Some(limited) = t.limited {
		return Wait::Limited { resets_at: limited.resets_at, next_try: limited.next_try };
	}
	if !t.contract.his_part.is_empty() {
		return Wait::HisPart(t.contract.his_part.clone());
	}
	match phase(t) {
		"plan ready" => Wait::Plan,
		"awaiting you" => Wait::Answer,
		"done" => Wait::Review,
		_ if asleep => Wait::Asleep,
		_ => Wait::Nothing,
	}
}

/// Why a waiting start waits, with `running` threads, at most `most` (0 = no limit) and the hold on a start of its kind
/// now (0744).
pub fn pending_wait(pending: &Pending, running: usize, most: u64, hold: Option<Hold>) -> Wait {
	if pending.blocked {
		return Wait::Blocked;
	}
	let unmet = pending.unmet();
	if !unmet.is_empty() {
		return Wait::Parents(unmet.into_iter().map(str::to_owned).collect());
	}
	match hold {
		Some(hold) => Wait::Held(hold),
		None => Wait::Room { running, most },
	}
}

/// A waiting start's phase, as `thread list` names its line.
pub fn pending_phase(wait: &Wait) -> &'static str {
	match wait {
		Wait::Blocked => "blocked",
		Wait::Parents(_) => "waiting",
		_ => "queued",
	}
}

/// The reason and the move for `wait`; `thread` is how the commands name it.
fn reason_and_move(wait: &Wait, thread: &str) -> (String, String) {
	let send = format!("jocasta thread send {thread} \"<text>\"");
	match wait {
		Wait::Paused => (
			"paused: you have the wheel".to_owned(),
			format!("Ctrl+B Alt+W on its tab, or jocasta thread resume {thread}"),
		),
		Wait::Stopped(stopped) if stopped.starts_with("over budget") => {
			(stopped.clone(), format!("raise its budget in its over-budget question, or {send} to go on as it is"))
		}
		Wait::Stopped(stopped) if stopped.starts_with("over time") => {
			(stopped.clone(), format!("give it more time in its over-time question, or {send} to go on as it is"))
		}
		Wait::Stopped(stopped) => (stopped.clone(), format!("{send} with what to do next; your word ends the stop")),
		Wait::Limited { resets_at, next_try } => (
			match resets_at {
				Some(reset) => format!("{WAITS_TEXT}; the 5h window resets at {}", hhmm(*reset)),
				None => format!("{WAITS_TEXT}; it is tried again at {}", hhmm(*next_try)),
			},
			format!("it goes on by itself; {send} to go on now"),
		),
		Wait::Parents(names) => (
			format!("waits on {}", names.join(", ")),
			format!(
				"finish {} (jocasta thread finish <thread> merge|pr); jocasta thread stop {thread} drops this start",
				names.join(", ")
			),
		),
		Wait::Blocked => (
			"blocked: its start failed, or what it waited on was stopped or closed unmerged".to_owned(),
			format!("jocasta thread stop {thread} removes it; start it again with jocasta thread new"),
		),
		Wait::Room { running, most } => (
			if *most == 0 {
				"waits for room (it starts on the next tick)".to_owned()
			} else {
				format!("waits for room ({running} running, threads.maxRunning {most})")
			},
			"finish or stop a running thread (jocasta thread finish|stop <thread>), or raise threads.maxRunning"
				.to_owned(),
		),
		Wait::Held(hold @ Hold::Quota { .. }) => (
			hold.why(),
			"wait for an account's 5h window to fall under it, or raise threads.quotaHoldAt (0 turns the hold off)"
				.to_owned(),
		),
		Wait::Held(hold @ Hold::DayBudget { .. }) => (
			hold.why(),
			"answer today's budget question with its raise, raise budget.dayUsd, or wait for tomorrow".to_owned(),
		),
		Wait::Held(hold @ Hold::ProjectBudget { .. }) => (
			hold.why(),
			"answer the project's budget question with its raise, raise budget.projectUsd, or wait for tomorrow"
				.to_owned(),
		),
		Wait::Held(hold @ Hold::Closing) => (
			hold.why(),
			format!(
				"it starts after midnight; change day.closingTime to start it sooner, or jocasta thread stop {thread} drops it"
			),
		),
		Wait::Held(hold @ Hold::NightShift { presence: false }) => (
			hold.why(),
			format!("jocasta thread stop {thread} drops it; start it again without --when away to start it now"),
		),
		Wait::Held(hold @ Hold::NightShift { presence: true }) => (
			hold.why(),
			format!(
				"it starts once your platform says you're away; jocasta thread stop {thread} drops it, and a start without --when away goes now"
			),
		),
		Wait::Asleep => ("asleep".to_owned(), format!("a key in its tab, or {send}")),
		Wait::Plan => ("awaiting your plan approval".to_owned(), "approve or reject the plan in its pane".to_owned()),
		Wait::Answer => ("awaiting your answer".to_owned(), "answer its question in its pane".to_owned()),
		Wait::HisPart(names) => (
			format!("awaiting your part {}", names.join(", ")),
			format!("write it in its worktree where JOCASTA-MINE-TODO stands, then {send} (the checks run first)"),
		),
		Wait::Review => (
			"awaiting your review".to_owned(),
			format!(
				"Ctrl+B Alt+F on its tab, or jocasta thread finish {thread} merge|pr; to send it back, jocasta thread send {thread} \"<what to fix>\""
			),
		),
		Wait::Nothing => ("it waits on nothing of yours".to_owned(), format!("nothing to do; {send} steers it")),
	}
}

/// `ms` as local `HH:MM`.
fn hhmm(ms: i64) -> String {
	Local.timestamp_millis_opt(ms).single().map_or_else(String::new, |at| at.format("%H:%M").to_string())
}

/// `<name>: <phase>`, the reason, then `To move it: <key or command>`.
pub fn why_text(name: &str, phase: &str, wait: &Wait, thread: &str) -> String {
	let (reason, move_it) = reason_and_move(wait, &shell_word(thread));
	format!("{name}: {phase}\n{reason}\nTo move it: {move_it}")
}

/// A title as one word of a command he can paste: quoted when it holds white space.
pub fn shell_word(title: &str) -> String {
	if title.contains(char::is_whitespace) { format!("\"{title}\"") } else { title.to_owned() }
}

/// `thread why`: the open thread `wanted` names, else the waiting start; neither is the thread lookup's error.
pub fn thread_why(c: &ServiceContext, wanted: &str) -> Result<String> {
	match c.threads.find(wanted) {
		Ok(thread) => {
			let asleep = c.launched.asleep(&thread.with(|t| t.pane_id.clone()));
			Ok(thread.with(|t| why_text(&subject(t), phase(t), &thread_wait(t, asleep), &t.title)))
		}
		Err(error) => {
			let pending = c.pending.find(wanted).ok_or(error)?;
			let hold = start_hold(c, &pending.args);
			let wait = pending_wait(&pending, running_threads(c), read_max_running(), hold);
			let name = format!("{}/{}", pending.args.project, pending.title);
			Ok(why_text(&name, pending_phase(&wait), &wait, &pending.title))
		}
	}
}
