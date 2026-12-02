//! Closing time (0757): from `day.closingTime` to midnight the queue starts nothing (`pending::Hold::Closing`). On the
//! first refresh tick past it each day the boss hears one `[event] closing time: start nothing new` line, and each open
//! thread's task file gets `## Tomorrow` with the first line of its last answer, which the next morning brief lists
//! under `Where you left off`, beside what the night shift started (`Night shift`).

use std::sync::Arc;

use crate::frontier::protocol::ToastPriority;
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::pending::{When, after_closing};
use crate::frontier::server::task_file::{TaskRecord, Tomorrow};
use crate::shared::day::local_day;
use crate::shared::errors::Result;
use crate::shared::settings::read_closing_time;

/// The boss's one line at closing time.
pub const CLOSING_LINE: &str = "[event] closing time: start nothing new";

/// How long a `## Tomorrow` counts for the morning brief: the night after it was written.
const LEFT_OFF_MS: i64 = 24 * 3_600_000;

/// The refresh tick's step: past closing time, once a day, the boss's line and each open thread's `## Tomorrow`.
pub async fn tick(c: &Arc<ServiceContext>) -> Result<()> {
	let now = c.day.now_ms();
	if !after_closing(now, read_closing_time()) || !c.events.attention.first_closing(&local_day(now)) {
		return Ok(());
	}
	c.events.tell(CLOSING_LINE, ToastPriority::Normal, None).await;
	for (_, thread) in c.threads.entries() {
		let Some(session) = thread.with(|t| t.session_path.clone()) else { continue };
		let line = c.sessions.lock().await.read(&session, false).last_line.clone();
		let Some(line) = line.map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()) else { continue };
		thread.with(|t| {
			if let Some(task) = t.task.as_mut() {
				task.tomorrow = Some(Tomorrow { at: now, line: line.clone() });
			}
		});
		c.status.write_task(&thread);
	}
	Ok(())
}

/// Whether `record`'s `## Tomorrow` belongs to the morning of `now`: an open thread's, written in the day before.
pub fn left_off(record: &TaskRecord, now: i64) -> Option<&str> {
	let tomorrow = record.tomorrow.as_ref().filter(|_| !record.closed)?;
	(now - tomorrow.at < LEFT_OFF_MS && tomorrow.at <= now).then_some(tomorrow.line.as_str())
}

/// Whether `record` is a night-shift thread the morning of `now` lists: started for the night shift in the day before.
pub fn night_shift(record: &TaskRecord, now: i64) -> bool {
	record.when == Some(When::Away) && now - record.created_at < LEFT_OFF_MS && record.created_at <= now
}
#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
