//! The attention budget (0757): a pull is a notification that asks something of him (class `approve` or `question`,
//! 0739). While `attention.maxPullsPerHour` pulls were raised in the last hour, the notifications that would follow are
//! held: done and info ones are told later as one line (`3 threads are ready for you`), waiting plan approvals as one
//! visit (`2 plans wait for your approval`), and a question that blocks a thread is never held over 15 minutes. His
//! Allow boxes and the service's own questions (a notification that closes when he answers) are never held: they block
//! a call. Each pull is a `pull {class}` journal line, and his focus on the pane of a pull a `reached {ms, class}` one.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::frontier::protocol::{ToastLevel, ToastReason};
use crate::frontier::server::events::{NoteClass, Toast};

/// The window pulls are counted in.
const HOUR_MS: i64 = 3_600_000;
/// The longest a question that blocks a thread is held.
pub const QUESTION_HOLD_MS: i64 = 15 * 60_000;

/// What the budget does with a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
	Show,
	Hold,
}

/// Whether a notification is shown or held with `pulls` raised in the last hour and a budget of `max` (0 = no budget):
/// under the budget everything shows; at it, it waits. One that closes when he answers (an Allow box, a question of the
/// service's own) never reaches the budget: it blocks a call.
pub fn verdict(pulls: usize, max: u64) -> Verdict {
	if max == 0 || (pulls as u64) < max { Verdict::Show } else { Verdict::Hold }
}

/// Whether a notification of `class` is a pull: it asks something of him.
pub fn is_pull(class: NoteClass) -> bool {
	matches!(class, NoteClass::Approve | NoteClass::Question)
}

/// A notification the budget held, and when.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
	pub at: i64,
	pub toast: Toast,
	pub class: NoteClass,
}

/// What a release lets go: the questions (each its own notification), how many plans wait for his approval (one visit),
/// and the done and info notifications (one line), by the threads they name and the rest.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Released {
	pub questions: Vec<Toast>,
	pub plans: usize,
	pub threads: usize,
	pub others: usize,
}

impl Released {
	/// The one line the done and info notifications are told as, when any were held.
	pub fn ready_line(&self) -> Option<String> {
		let plural = |count: usize, one: &str, many: &str| if count == 1 { one.to_owned() } else { many.to_owned() };
		match (self.threads, self.others) {
			(0, 0) => None,
			(0, others) => Some(format!("{others} {} for you", plural(others, "notice waited", "notices waited"))),
			(threads, others) => {
				let more = if others == 0 {
					String::new()
				} else {
					format!(" (and {others} {})", plural(others, "other notice", "other notices"))
				};
				Some(format!("{threads} {} ready for you{more}", plural(threads, "thread is", "threads are")))
			}
		}
	}

	/// The one visit the held plan approvals are told as.
	pub fn plans_line(&self) -> Option<String> {
		match self.plans {
			0 => None,
			1 => Some("1 plan waits for your approval".to_owned()),
			plans => Some(format!("{plans} plans wait for your approval")),
		}
	}

	/// The notifications to raise: the plans' visit, then the ready line, then each question.
	pub fn toasts(self) -> Vec<Toast> {
		let mut toasts = Vec::new();
		if let Some(line) = self.plans_line() {
			toasts.push(Toast::new(ToastReason::Blocked, ToastLevel::Warning, line).approval());
		}
		if let Some(line) = self.ready_line() {
			toasts.push(Toast::new(ToastReason::Done, ToastLevel::Info, line));
		}
		toasts.extend(self.questions);
		toasts
	}
}

/// What `held` lets go at `now` with `pulls` raised in the last hour and a budget of `max`: with room, everything; else
/// only the questions held 15 minutes. `live` says whether a held notification still stands (its plan or question
/// still waits); one that doesn't is dropped. The rest stay held.
pub fn release(
	held: Vec<Held>,
	now: i64,
	pulls: usize,
	max: u64,
	live: impl Fn(&Held) -> bool,
) -> (Released, Vec<Held>) {
	let room = max == 0 || (pulls as u64) < max;
	let mut released = Released::default();
	let mut kept = Vec::new();
	let mut panes: Vec<String> = Vec::new();
	for item in held {
		if !live(&item) {
			continue;
		}
		match item.class {
			NoteClass::Question if room || now - item.at >= QUESTION_HOLD_MS => released.questions.push(item.toast),
			NoteClass::Approve if room => released.plans += 1,
			NoteClass::Done | NoteClass::Info if room => match &item.toast.pane_id {
				Some(pane) if !panes.contains(pane) => {
					panes.push(pane.clone());
					released.threads += 1;
				}
				Some(_) => {}
				None => released.others += 1,
			},
			_ => kept.push(item),
		}
	}
	(released, kept)
}

#[derive(Default)]
struct State {
	/// When each pull of the last hour was raised.
	pulls: VecDeque<i64>,
	held: Vec<Held>,
	/// The panes of the pulls not reached yet: when, and the class.
	raised: HashMap<String, (i64, NoteClass)>,
	/// The local day closing time was last said on (`closing.rs`).
	closed_on: Option<String>,
}

/// The budget's state, kept by the service's events.
#[derive(Default)]
pub struct Attention {
	st: Mutex<State>,
}

impl Attention {
	fn st(&self) -> MutexGuard<'_, State> {
		self.st.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// The pulls raised in the hour before `now`.
	fn pulls(st: &mut State, now: i64) -> usize {
		while st.pulls.front().is_some_and(|at| now - at >= HOUR_MS) {
			st.pulls.pop_front();
		}
		st.pulls.len()
	}

	/// Holds `toast` when the budget says so, and says whether it did.
	pub fn hold(&self, toast: &Toast, now: i64, max: u64) -> bool {
		let mut st = self.st();
		let pulls = Self::pulls(&mut st, now);
		if verdict(pulls, max) == Verdict::Show {
			return false;
		}
		st.held.push(Held { at: now, toast: toast.clone(), class: NoteClass::of(toast) });
		true
	}

	/// A pull was raised at `now`, about `pane` when it names one.
	pub fn pulled(&self, class: NoteClass, pane: Option<&str>, now: i64) {
		let mut st = self.st();
		st.pulls.push_back(now);
		if let Some(pane) = pane {
			st.raised.insert(pane.to_owned(), (now, class));
		}
	}

	/// What may go at `now` (see [`release`]).
	pub fn release(&self, now: i64, max: u64, live: impl Fn(&Held) -> bool) -> Released {
		let mut st = self.st();
		if st.held.is_empty() {
			return Released::default();
		}
		let pulls = Self::pulls(&mut st, now);
		let held = std::mem::take(&mut st.held);
		let (released, kept) = release(held, now, pulls, max, live);
		st.held = kept;
		released
	}

	/// He reached `pane` at `now`: how long after its pull, and the pull's class; none when no pull waits on it.
	pub fn reached(&self, pane: &str, now: i64) -> Option<(i64, NoteClass)> {
		self.st().raised.remove(pane).map(|(at, class)| ((now - at).max(0), class))
	}

	/// Whether closing time is said on `day` for the first time; it is then marked said.
	pub fn first_closing(&self, day: &str) -> bool {
		let mut st = self.st();
		if st.closed_on.as_deref() == Some(day) {
			return false;
		}
		st.closed_on = Some(day.to_owned());
		true
	}
}

#[cfg(test)]
#[path = "attention_tests.rs"]
mod tests;
