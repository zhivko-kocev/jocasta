//! His calls (0760): for two minutes after a thread's plan is approved its dock row asks `call it: 1 small · 2 medium ·
//! 3 large`, then `y / n passes review first time`; each answer is a `call` line of the journal, and the weekly brief
//! counts how many came true (`weekly_craft.rs`). Nothing is scored.

use std::sync::Arc;

use serde_json::json;

use crate::frontier::protocol::{CallAnswer, CallAsk, CallOffer};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::thread::{Thread, ThreadCall};
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;

/// How long after the plan's approval the row asks.
pub const CALL_MS: i64 = 120_000;

/// What the row asks at `now` of a thread whose plan was approved at `approved_at` and whose calls so far are `call`:
/// the size first, then the first review; nothing after two minutes or once both are answered.
pub fn offer(approved_at: Option<i64>, call: ThreadCall, now: i64) -> Option<CallOffer> {
	let until = approved_at? + CALL_MS;
	if now >= until {
		return None;
	}
	let ask = match (call.size, call.first_pass) {
		(None, _) => CallAsk::Size,
		(Some(_), None) => CallAsk::FirstPass,
		(Some(_), Some(_)) => return None,
	};
	Some(CallOffer { ask, until })
}

/// The thread's offer now.
pub fn offer_of(t: &Thread) -> Option<CallOffer> {
	let approved_at = t.task.as_ref().and_then(|task| task.plan.as_ref()).map(|plan| plan.approved_at);
	offer(approved_at, t.call, now_ms())
}

/// His answer on the row of pane `pane_id`: kept on the thread, journaled `call` with `size` or `first_pass`, and said
/// back; refused when the row asks nothing, or asks the other question.
pub fn answer(c: &Arc<ServiceContext>, pane_id: &str, answer: CallAnswer) -> Result<String> {
	let thread = c.threads.get(pane_id).ok_or_else(|| Error::user("call: that thread isn't open any more."))?;
	let said = thread.with(|t| {
		let Some(offer) = offer_of(t) else {
			return Err(Error::user("call: its two minutes are over."));
		};
		if offer.ask != answer.ask() {
			let wanted = if offer.ask == CallAsk::Size { "1, 2 or 3" } else { "y or n" };
			return Err(Error::user(format!("call: it asks for {wanted} now.")));
		}
		let (fields, said) = match answer {
			CallAnswer::Small => (json!({ "size": "small" }), "Your call: small."),
			CallAnswer::Medium => (json!({ "size": "medium" }), "Your call: medium."),
			CallAnswer::Large => (json!({ "size": "large" }), "Your call: large."),
			CallAnswer::Yes => (json!({ "first_pass": true }), "Your call: it passes review the first time."),
			CallAnswer::No => (json!({ "first_pass": false }), "Your call: it needs another round."),
		};
		match answer.ask() {
			CallAsk::Size => t.call.size = Some(answer),
			CallAsk::FirstPass => t.call.first_pass = Some(answer == CallAnswer::Yes),
		}
		c.journal.thread("call", t, fields);
		Ok(said.to_owned())
	})?;
	// The row shows the next question, or none.
	c.day.push_today()?;
	Ok(said)
}
