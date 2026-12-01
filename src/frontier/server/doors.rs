//! The doors (0726): one rule where work leaves a thread or a pane, a push, a merge and a pull request. The tree that
//! leaves has a passing check on record (`review_flow.rs`, `ReviewFlow::tested`); a project with neither a `verify` nor a
//! `test` task passes, and only his Allow lets an untested or failing tree through. Every crossing is one `door` line of
//! the journal (0688): `{door: push|merge|pr, tree, verdict: passed|failed|untested|no_checks|overridden|secret}`.
//! A secret in the diff (0727) refuses a crossing before its checks, with no Allow box: verdict `secret`.
//!
//! His Deny is remembered per door and tree, in memory for as long as the service runs: the same tree at the same door
//! is refused without asking again, and a new tree (a new commit) asks again.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::json;

use crate::frontier::server::allow::{AskError, Confirmation, his_answer};
use crate::frontier::server::context::ServiceContext;
use crate::frontier::server::journal::{About, WaitedFor};
use crate::frontier::server::review_flow::{TestState, Tested};
use crate::frontier::server::wording;
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};

/// The three ways work leaves (0726).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Leaving {
	Push,
	Merge,
	Pr,
}

impl Leaving {
	fn as_str(self) -> &'static str {
		match self {
			Self::Push => "push",
			Self::Merge => "merge",
			Self::Pr => "pr",
		}
	}
}

/// How a crossing was cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleared {
	/// The checks pass on the tree.
	Passed,
	/// The project has no check to run.
	NoChecks,
	/// The checks fail or are missing, and he allowed it.
	Overridden,
}

/// One crossing: what leaves, through which door, about whom, and who is asked about it.
pub struct Crossing<'a> {
	pub leaving: Leaving,
	pub about: About<'a>,
	pub tested: &'a Tested,
	pub door: wording::Door,
}

/// What a refused crossing says to the agent and asks of him.
pub struct Refusal {
	/// The reason, as the agent or the finish reply reads it.
	pub said: String,
	/// His Allow box: titled `… untested …?`, the failing lines as its detail.
	pub ask: Confirmation,
	/// What stays as it was when it doesn't happen (`nothing was pushed`).
	pub nothing: String,
}

/// The Allow-box line of a thread finished with no checks (0726).
pub const UNTESTED_NOTE: &str = "Untested: this project has no verify or test task.";

/// A crossing refused because its diff holds a secret (0727): there is no Allow box and no override, and the journal gets
/// a `door` line whose verdict is `secret`. The error is the reason `said`, with the place and never the value.
pub fn refuse_secret(c: &ServiceContext, leaving: Leaving, about: About<'_>, tree: &str, said: String) -> Error {
	journal_door(c, leaving, about, tree, "secret");
	Error::user(said)
}

/// The trees he denied, per door.
#[derive(Default)]
pub struct Doors {
	denied: Mutex<HashSet<(Leaving, String)>>,
}

/// One `door` line of the journal: what crossed or was refused, at which door, with its verdict.
fn journal_door(c: &ServiceContext, leaving: Leaving, about: About<'_>, tree: &str, verdict: &str) {
	c.journal.append("door", about, json!({ "door": leaving.as_str(), "tree": tree, "verdict": verdict }));
}

/// The door with nobody to ask (the merge train, 0751): a pass and a project without checks cross; a failing or missing
/// check is refused with no Allow box (`None`). Each outcome is a `door` line of the journal.
pub fn unattended(c: &ServiceContext, leaving: Leaving, about: About<'_>, tested: &Tested) -> Option<Cleared> {
	let (verdict, cleared) = match &tested.state {
		TestState::Passed { .. } => ("passed", Some(Cleared::Passed)),
		TestState::NoChecks => ("no_checks", Some(Cleared::NoChecks)),
		TestState::Failed { .. } => ("failed", None),
		TestState::Missing => ("untested", None),
	};
	journal_door(c, leaving, about, &tested.tree, verdict);
	cleared
}

impl Doors {
	fn denied(&self) -> MutexGuard<'_, HashSet<(Leaving, String)>> {
		self.denied.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Clears `crossing`, or refuses with `refusal`'s reason: a pass and a project without checks cross; any other tree
	/// asks him once (his Allow crosses it, his Deny is remembered for the tree). `refusal` is only built when needed.
	/// Each outcome is a `door` line of the journal.
	pub async fn clear(
		&self,
		c: &ServiceContext,
		crossing: Crossing<'_>,
		refusal: impl FnOnce() -> Refusal,
	) -> Result<Cleared> {
		let Crossing { leaving, about, tested, door } = crossing;
		let journal = |verdict: &str| journal_door(c, leaving, about, &tested.tree, verdict);
		let refused = match &tested.state {
			TestState::Passed { .. } => {
				journal("passed");
				return Ok(Cleared::Passed);
			}
			TestState::NoChecks => {
				journal("no_checks");
				return Ok(Cleared::NoChecks);
			}
			TestState::Failed { .. } => "failed",
			TestState::Missing => "untested",
		};
		let refusal = refusal();
		let key = (leaving, tested.tree.clone());
		if self.denied().contains(&key) {
			journal(refused);
			return Err(Error::user(refusal.said));
		}
		let since = now_ms();
		let asked = c.allow.ask(&refusal.ask, &refusal.nothing, door).await;
		// His answer about a thread's crossing is a wait it had on him (0749).
		if about.thread.is_some() && his_answer(&asked) {
			c.journal.waited_about(about, WaitedFor::Allow, since);
		}
		match asked {
			Ok(()) => {
				journal("overridden");
				Ok(Cleared::Overridden)
			}
			Err(AskError::Denied(denied)) => {
				if denied.chose {
					self.denied().insert(key);
				}
				journal(refused);
				Err(Error::user(format!("{}\n{}", refusal.said, denied.message)))
			}
			Err(AskError::Refused(error)) => {
				journal(refused);
				Err(error)
			}
		}
	}
}
