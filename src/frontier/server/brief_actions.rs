//! What a brief's buttons do (0678, 0721): the thread brief's `finish` and `send` run through the same code paths, and
//! the same Allow gate, as the boss's `thread_finish` and `thread_send`; the answer is the whole updated brief. The brief
//! windows reach them over the bridge pipe (`brief act`, `brief live`).

use std::sync::Arc;

use serde_json::Value;

use crate::frontier::brief::store;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::reading;
use crate::frontier::server::thread::ThreadRef;
use crate::frontier::server::thread_brief::{BriefExtras, refresh};
use crate::frontier::server::tools::Tools;
use crate::frontier::server::turns;
use crate::frontier::server::wording::Door;
use crate::frontier::server::{pr_actions, pr_review, weekly_craft};
use crate::shared::errors::{Error, Result};

/// The open thread whose brief is `thread-<task id>`.
fn thread_of(c: &Arc<ServiceContext>, id: &str) -> Result<ThreadRef> {
	let task = id.strip_prefix("thread-").ok_or_else(|| Error::user("That brief has no actions."))?;
	c.threads
		.all()
		.into_iter()
		.find(|thread| thread.with(|t| t.task.as_ref().is_some_and(|record| record.id == task)))
		.ok_or_else(|| Error::user("That thread isn't open any more; its brief is a record, not a control."))
}

/// Runs `action` on the brief `id`: a thread brief's `{"op":"finish","mode":"merge"|"pr"}`, `{"op":"send","text":…}`,
/// `{"op":"rewind","turn":<n>}` (0735, the worktree back to a kept turn) or `{"op":"opened","file":…}` (0735, he opened a
/// file's code) on its thread, a pull request brief's `edit`, `polish`, `english`, `verdict`, `add`, `summary`, `publish` or `submit`
/// (`pr_actions.rs`), the weekly brief's `{"op":"pick","thread":"<project id>/<task id>"}` (0760, `weekly_craft.rs`); the
/// brief as it is after, whole (a `polish` or `english` adds its suggestion).
pub async fn act(c: &Arc<ServiceContext>, tools: &Tools, id: &str, action: &Value) -> Result<Value> {
	if id.starts_with("pr-") {
		return pr_actions::act(c, id, action).await;
	}
	if id.starts_with("weekly-") {
		return weekly_craft::pick(c, id, action).await;
	}
	let thread = thread_of(c, id)?;
	let op = action.get("op").and_then(Value::as_str).unwrap_or("");
	match op {
		"finish" => {
			let mode = action.get("mode").and_then(Value::as_str).unwrap_or("");
			if !matches!(mode, "merge" | "pr") {
				return Err(Error::user("finish: the mode is merge or pr."));
			}
			c.finisher.finish(&thread, mode, Door::Key).await?;
		}
		"send" => {
			let text = action.get("text").and_then(Value::as_str).unwrap_or("").trim().to_owned();
			if text.is_empty() {
				return Err(Error::user("send: there is nothing to send."));
			}
			tools.send(&thread, &text, Door::Key).await?;
		}
		"rewind" => {
			let turn = action.get("turn").and_then(Value::as_u64).and_then(|turn| usize::try_from(turn).ok());
			let turn = turn.ok_or_else(|| Error::user("rewind: the turn is a number."))?;
			turns::rewind(c, &thread, turn).await?;
		}
		// He opened a file's code on the page (0735): noted, and the page stays as it is.
		"opened" => {
			let file = action.get("file").and_then(Value::as_str).unwrap_or("");
			thread.with(|t| reading::note_opened(t, file))?;
			let brief = store::load(id).ok_or_else(|| Error::user("That brief is gone."))?;
			return serde_json::to_value(brief).map_err(|error| Error::other(error.to_string()));
		}
		other => return Err(Error::user(format!("The brief has no action `{other}`."))),
	}
	// The thread may be gone after a finish: its brief stays as it was then.
	if c.threads.includes(&thread) {
		refresh(c, &thread, &BriefExtras::default()).await;
	}
	let brief = store::load(id).ok_or_else(|| Error::user("That brief is gone."))?;
	serde_json::to_value(brief).map_err(|error| Error::other(error.to_string()))
}

/// Whether the brief `id`'s buttons act on something (0721): a thread's while it is open, a pull request's while its
/// review thread is open; otherwise the page is its record.
pub fn live(c: &Arc<ServiceContext>, id: &str) -> bool {
	if id.starts_with("pr-") {
		let wanted = Some(id);
		return c
			.threads
			.all()
			.into_iter()
			.any(|thread| thread.with(|t| t.task.as_ref().and_then(pr_review::brief_id).as_deref() == wanted));
	}
	// The weekly brief's picks are open while its week is the current one (0760).
	if id.starts_with("weekly-") {
		return weekly_craft::current_week(c, id);
	}
	thread_of(c, id).is_ok()
}

/// The id of the stored brief a link is (`jocasta:brief/<id>`, as the Done toast and `today`'s BRIEFS rows carry), when
/// it is one: opening it starts its window.
pub fn brief_of_link(c: &Arc<ServiceContext>, url: &str) -> Option<String> {
	let briefs = c.options.briefs.as_ref()?;
	let id = url.rsplit_once("brief/")?.1;
	(briefs.url(id) == url && store::exists(id)).then(|| id.to_owned())
}
