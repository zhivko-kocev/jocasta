//! A thread whose turn the provider's rate limit ended waits for quota and goes on (0769). omp's own handling (0768)
//! moves to another account, a fallback model or Anthropic's slow lane first; when all of them are spent the turn ends
//! with `stopReason: "error"` and a `429 … rate_limit_error` message in the session. The thread then waits, is told
//! once, and is prompted to go on when the 5h window has reset (and five minutes have passed), up to three times; a
//! fourth stop leaves it stuck for his word. The boss's and the project panes are his conversations and are not resumed.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::DateTime;
use serde_json::{Value, json};

use crate::frontier::protocol::{QuotaAccount, ToastPriority};
use crate::kernel::bridge::Deliver;
use crate::kernel::context::ServiceContext;
use crate::kernel::pending::quota_hold;
use crate::kernel::surface::AgentState;
use crate::kernel::thread::{ThreadRef, is_paused};
use crate::shared::errors::Result;
use crate::shared::settings::read_resume_after_limit;

/// Limit stops in a row before the thread is stuck instead of tried again.
pub const LIMIT_TRIES: u32 = 3;
/// The least wait before a try, and the wait when no reset time is known.
pub const LIMIT_RETRY_MS: i64 = 5 * 60_000;
/// How much of a session file's end is read for its last assistant entry.
const TAIL_BYTES: u64 = 256 * 1024;

/// The prompt that sends a waiting thread on.
pub const RESUME_TEXT: &str =
	"The provider's rate limit ended your last turn and has reset. Go on from where you stopped.";
/// What a waiting thread's row and the event say.
pub const WAITS_TEXT: &str = "waits for quota: the provider's rate limit ended its turn";

/// A thread waiting for quota: since when, the 5h window's reset when known, the limit stops in a row and when it is
/// next tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limited {
	pub since: i64,
	pub resets_at: Option<i64>,
	pub tries: u32,
	pub next_try: i64,
}

/// Whether an assistant entry's stop is the provider's rate limit: an error whose message is a 429 or names
/// `rate_limit_error`. An overload or a lost connection is not.
pub fn is_limit_stop(stop_reason: &str, error_message: &str) -> bool {
	stop_reason == "error" && (error_message.starts_with("429 ") || error_message.contains("rate_limit_error"))
}

/// The `stopReason` and `errorMessage` (empty when absent) of the last assistant message in an omp session file,
/// read from its last [`TAIL_BYTES`]; none when there is none there or the file can't be read.
pub fn last_assistant_stop(session_file: &Path) -> Option<(String, String)> {
	let mut file = File::open(session_file).ok()?;
	let size = file.metadata().ok()?.len();
	file.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES))).ok()?;
	let mut tail = Vec::new();
	file.read_to_end(&mut tail).ok()?;
	let tail = String::from_utf8_lossy(&tail);
	tail.lines().rev().find_map(|line| {
		let entry: Value = serde_json::from_str(line).ok()?;
		let message = entry.get("message").filter(|_| entry.get("type").is_some_and(|kind| kind == "message"))?;
		(message.get("role")? == "assistant").then(|| {
			let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
			(text("stopReason"), text("errorMessage"))
		})
	})
}

/// Whether the last turn in `session_file` ended on the provider's rate limit.
pub fn ended_on_limit(session_file: &Path) -> bool {
	last_assistant_stop(session_file).is_some_and(|(stop, message)| is_limit_stop(&stop, &message))
}

/// The earliest reset of a 5h window at 100% or more across `accounts`; none when no such window says when.
pub fn spent_window_reset(accounts: &[QuotaAccount]) -> Option<i64> {
	accounts
		.iter()
		.filter_map(|account| account.five_h.as_ref())
		.filter(|window| window.used >= 1.0)
		.filter_map(|window| DateTime::parse_from_rfc3339(window.resets_at.as_deref()?).ok())
		.map(|at| at.timestamp_millis())
		.min()
}

/// When a thread stopped by the limit at `now` is next tried: a minute after the window's reset, and never sooner than
/// [`LIMIT_RETRY_MS`] from now.
pub fn next_try(resets_at: Option<i64>, now: i64) -> i64 {
	let least = now + LIMIT_RETRY_MS;
	resets_at.map_or(least, |reset| (reset + 60_000).max(least))
}

/// A turn of `pane_id` ended: a thread whose turn the limit ended waits (or, past [`LIMIT_TRIES`], is stuck); any other
/// end clears the wait.
pub async fn after_turn(c: &Arc<ServiceContext>, pane_id: &str) -> Result<()> {
	let Some(thread) = c.threads.get(pane_id) else { return Ok(()) };
	if !read_resume_after_limit() {
		return Ok(());
	}
	let Some(session) = session_of(c, &thread, pane_id) else { return Ok(()) };
	if !tokio::task::spawn_blocking(move || ended_on_limit(&session)).await.unwrap_or(false) {
		thread.with(|t| t.limited = None);
		return Ok(());
	}
	let now = c.day.now_ms();
	let tries = thread.with(|t| t.limited.map_or(0, |limited| limited.tries)) + 1;
	if tries > LIMIT_TRIES {
		let said = format!("stuck: the provider's rate limit ended its turn {LIMIT_TRIES}×");
		thread.with(|t| {
			t.stuck = Some(said.clone());
			t.limited = None;
			c.journal.thread("stuck", t, json!({ "limit": true, "tries": LIMIT_TRIES }));
		});
		c.events.thread(&thread, &said, ToastPriority::Urgent, None).await;
		return Ok(());
	}
	let resets_at = spent_window_reset(&c.day.quota_accounts().0);
	thread.with(|t| {
		let since = t.limited.map_or(now, |limited| limited.since);
		t.limited = Some(Limited { since, resets_at, tries, next_try: next_try(resets_at, now) });
		let mut fields = json!({ "tries": tries });
		if let Some(reset) = resets_at {
			fields["resets_at"] = json!(reset);
		}
		c.journal.thread("limited", t, fields);
	});
	if tries == 1 {
		c.events.thread(&thread, WAITS_TEXT, ToastPriority::Normal, None).await;
	}
	Ok(())
}

/// The refresh tick: each waiting thread due at `now`, idle, not paused, and with an account whose 5h window has room
/// is prompted to go on, and waits [`LIMIT_RETRY_MS`] before it may be tried again.
pub fn tick(c: &Arc<ServiceContext>, now: i64) {
	if quota_hold(&c.day.quota_accounts().0, 1.0).is_some() {
		return;
	}
	for thread in c.threads.all() {
		let due = thread.with(|t| {
			let waiting = t.limited.is_some_and(|limited| now >= limited.next_try);
			if !waiting || is_paused(t) || matches!(t.state, AgentState::Working | AgentState::Blocked) {
				return None;
			}
			let limited = t.limited.as_mut()?;
			limited.next_try = now + LIMIT_RETRY_MS;
			let (waited, tries) = (now - limited.since, limited.tries);
			c.journal.thread("resumed", t, json!({ "waited_ms": waited, "tries": tries }));
			Some(t.pane_id.clone())
		});
		let Some(pane_id) = due else { continue };
		let ctx = Arc::clone(c);
		c.calls.spawn(async move {
			if let Err(error) = resume(&ctx, &thread, &pane_id).await {
				ctx.warn(error);
			}
		});
	}
}

async fn resume(c: &Arc<ServiceContext>, thread: &ThreadRef, pane_id: &str) -> Result<()> {
	c.sleep.wake_thread(thread).await?;
	c.bridge.prompt(pane_id, c.bridge.seal(RESUME_TEXT), Deliver::Steer).await
}

/// The session file `pane_id`'s omp runs, as the bridge last heard it, else as the thread holds it.
fn session_of(c: &ServiceContext, thread: &ThreadRef, pane_id: &str) -> Option<PathBuf> {
	c.bridge.session(pane_id).map(PathBuf::from).or_else(|| thread.with(|t| t.session_path.clone()))
}

#[cfg(test)]
#[path = "limit_wait_tests.rs"]
mod tests;
