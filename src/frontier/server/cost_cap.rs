//! A thread's cost cap (0686): omp stops the thread's session tree at `--max-cost`, and this is the second check, from
//! the ledger, after every turn's end. A thread at or over its budget is stuck (`over budget: $5.10 of $5`), a NEEDS YOU
//! event says so once, and he is asked: raise the budget and carry on, or stop the thread. The boss and the project
//! panes have no cap.
//!
//! Budgets in a tree (0750): a thread at `threads.maxWallMinutes` from its start stops the same way (`over time: 125 min
//! of 120 min`), checked at its turn's end and on the refresh tick while it works; a spent day's or project's budget
//! holds new starts in the queue (`pending::Hold`), which asks here once a day whether to raise it.

use std::sync::Arc;

use serde_json::json;

use crate::frontier::protocol::{ToastPriority, js_number_text};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::pane_launch::thread_budget;
use crate::frontier::server::pending::Hold;
use crate::frontier::server::popups::{
	budget_question, more_time_label, over_budget_question, over_time_question, raise_label,
};
use crate::frontier::server::surface::AgentState;
use crate::frontier::server::thread::{ThreadRef, subject};
use crate::frontier::server::wording::money;
use crate::shared::clock::now_ms;
use crate::shared::errors::Result;
use crate::shared::settings::{read_max_cost_usd, read_max_wall_minutes};

/// A turn of `pane_id` ended: when it is a thread at or over its budget, the cap trips (once) and he is asked; else
/// when it is at its wall time (0750), the same.
pub async fn after_turn(c: &Arc<ServiceContext>, pane_id: &str) -> Result<()> {
	let Some(thread) = c.threads.get(pane_id) else { return Ok(()) };
	if let Some(budget) = thread.with(|t| t.task.as_ref().and_then(thread_budget))
		&& let Some(spent) = c.status.spend_of(&thread).await
		&& spent >= budget
		&& !thread.with(|t| std::mem::replace(&mut t.budget_asked, true))
	{
		return over_budget(c, &thread, pane_id, spent, budget).await;
	}
	match trip_wall(c, &thread, now_ms()) {
		Some((said, more)) => ask_more_time(c, &thread, pane_id, &said, more).await,
		None => Ok(()),
	}
}

async fn over_budget(
	c: &Arc<ServiceContext>,
	thread: &ThreadRef,
	pane_id: &str,
	spent: f64,
	budget: f64,
) -> Result<()> {
	let said = format!("over budget: {} of ${}", money(spent), js_number_text(budget));
	thread.with(|t| {
		t.stuck = Some(said.clone());
		c.journal.thread("over_budget", t, json!({ "scope": "thread", "spent": spent, "budget": budget }));
	});
	c.events.thread(thread, &said, ToastPriority::Urgent, None).await;
	let Some(ask) = c.options.ask.clone() else { return Ok(()) };
	let setting = read_max_cost_usd();
	let raise = if setting > 0.0 { setting } else { budget };
	let popup = ask(&over_budget_question(&thread.with(|t| subject(t)), &said, raise), None, false);
	let choice = popup.answer().await;
	if choice == raise_label(raise) {
		thread.with(|t| {
			t.stuck = None;
			t.budget_asked = false;
			if let Some(task) = t.task.as_mut() {
				task.budget = Some(budget + raise);
			}
		});
		c.status.write_task(thread);
		return c.lifecycle.restart(thread).await;
	}
	c.lifecycle.abort_turn(pane_id).await
}

/// `over time: <spent> min of <cap> min` when a thread started at `started_ms` has run `cap_minutes` or more by
/// `now_ms` (0750), with the whole minutes it ran; none before.
pub fn over_time(started_ms: i64, now_ms: i64, cap_minutes: f64) -> Option<(String, f64)> {
	let spent = ((now_ms - started_ms) as f64 / 60_000.0).floor();
	(spent >= cap_minutes).then(|| (format!("over time: {spent} min of {} min", js_number_text(cap_minutes)), spent))
}

/// The wall-time check of `thread` at `now` (0750): at `threads.maxWallMinutes` and what he gave it since, and not
/// asked yet, it is stuck with `over time: …` and `over_time {spent_min, cap_min}` is journalled; the line and the
/// minutes a raise gives are returned.
fn trip_wall(c: &ServiceContext, thread: &ThreadRef, now: i64) -> Option<(String, f64)> {
	let setting = read_max_wall_minutes()?;
	thread.with(|t| {
		let started = t.task.as_ref()?.created_at;
		let cap = setting + t.wall_more_minutes;
		let (said, spent) = over_time(started, now, cap)?;
		if t.wall_asked {
			return None;
		}
		t.wall_asked = true;
		t.stuck = Some(said.clone());
		c.journal.thread("over_time", t, json!({ "spent_min": spent, "cap_min": cap }));
		Some((said, setting))
	})
}

/// He hears that `thread` is over time and is asked once: `more` minutes more, or stop its turn.
async fn ask_more_time(
	c: &Arc<ServiceContext>,
	thread: &ThreadRef,
	pane_id: &str,
	said: &str,
	more: f64,
) -> Result<()> {
	c.events.thread(thread, said, ToastPriority::Urgent, None).await;
	let Some(ask) = c.options.ask.clone() else { return Ok(()) };
	let popup = ask(&over_time_question(&thread.with(|t| subject(t)), said, more), None, false);
	if popup.answer().await == more_time_label(more) {
		thread.with(|t| {
			t.stuck = None;
			t.wall_asked = false;
			t.wall_more_minutes += more;
		});
		return Ok(());
	}
	c.lifecycle.abort_turn(pane_id).await
}

/// The refresh tick's wall-time check (0750): a working thread at its wall time is stopped as at a turn's end, its
/// question asked off the tick.
pub fn wall_tick(c: &Arc<ServiceContext>) {
	let now = now_ms();
	for thread in c.threads.all() {
		if thread.with(|t| t.state != AgentState::Working) {
			continue;
		}
		let Some((said, more)) = trip_wall(c, &thread, now) else { continue };
		let (ctx, pane_id) = (Arc::clone(c), thread.with(|t| t.pane_id.clone()));
		c.calls.spawn(async move {
			if let Err(error) = ask_more_time(&ctx, &thread, &pane_id, &said, more).await {
				ctx.warn(error);
			}
		});
	}
}

/// A budget held a start (0750), asked once a day by the queue: he hears it, and `Raise by $<n>` raises it for the
/// rest of today; `Keep it` leaves nothing new starting until tomorrow.
pub async fn ask_budget_raise(c: &Arc<ServiceContext>, hold: Hold) {
	let Some((question, raise)) = hold.raise_question() else { return };
	let (Hold::DayBudget { spent, budget } | Hold::ProjectBudget { spent, budget, .. }) = &hold else { return };
	let said = format!("Spent {} of ${} today", money(*spent), js_number_text(*budget));
	c.events.tell(&format!("[event] {question} ({said})"), ToastPriority::Urgent, None).await;
	let Some(ask) = c.options.ask.clone() else { return };
	let popup = ask(&budget_question(&question, &said, raise), None, false);
	if popup.answer().await == raise_label(raise) {
		c.pending.raise(&hold, raise);
	}
}

#[cfg(test)]
#[path = "cost_cap_tests.rs"]
mod tests;
