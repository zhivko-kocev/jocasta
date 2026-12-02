//! Threads that wait (0687): a `thread_start` with `after`, or one made while `threads.maxRunning` threads already run,
//! creates nothing. Its checked arguments are stored as a [`Pending`] in `<data>/projects/<pid>/pending.json`, and
//! [`PendingQueue::tick`] starts it through the normal start once every `after` is in trunk and there is room: no turn
//! of the boss, and its branch is cut from trunk as it is then. A [`Hold`] keeps a start waiting beyond that (0744: a
//! heavy start while every account's 5h window is at `threads.quotaHoldAt`; 0750: any start while today's or its
//! project's budget is spent; 0757: anything from `day.closingTime` to midnight, and a night-shift start until the
//! platform says he is away), and `now` starts go before `whenever` ones.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{Local, TimeZone, Timelike};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex as AsyncMutex;

use crate::frontier::protocol::{PrCi, QuotaAccount, ToastPriority, js_number_text};
use crate::frontier::server::context::{Link, ServiceContext};
use crate::frontier::server::cost_cap::ask_budget_raise;
use crate::frontier::server::journal::About;
use crate::frontier::server::pr_review::PrTarget;
use crate::frontier::server::thread_start::StartOptions;
use crate::frontier::server::wording::{Door, money};
use crate::shared::clock::now_ms;
use crate::shared::day::local_day;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::{data_dir, project_dir};
use crate::shared::platform::{Presence, current, presence};
use crate::shared::settings::{
	read_closing_time, read_day_budget_usd, read_max_running, read_project_budgets_usd, read_quota_hold_at,
};

/// The file in a project's folder.
const PENDING_FILE: &str = "pending.json";

/// When a start is wanted (0744): every waiting `now` start goes before a `whenever` one, each in the order queued, and
/// under memory pressure a `whenever` thread is put to sleep first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
	#[default]
	Now,
	Whenever,
}

impl Priority {
	/// Whether it is the default, `now` (a stored start leaves it out).
	pub fn is_now(&self) -> bool {
		*self == Self::Now
	}
}

/// When a start may begin (0757): `away` waits for the night shift, while the platform says he is away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
	Away,
}

/// What kind of thread a start makes, when it isn't an ordinary one: a `sketch` (0756), on branch `sketch/<slug>`,
/// with no plan mode and no review, on his `smol` role, never merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadKind {
	Sketch,
}

/// Why a start with room, whose `after` are all met, still waits (0744, 0750, 0757). Each reason has its one line.
#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
	/// Every account's 5h window is at `threads.quotaHoldAt` (as a whole percent) or more: a heavy start, or a
	/// night-shift one, waits.
	Quota { percent: u32 },
	/// Today's spend is at `budget.dayUsd`, with today's raise, or more: every start waits (0750).
	DayBudget { spent: f64, budget: f64 },
	/// Today's spend of `project`'s sessions is at its `budget.projectUsd`, with today's raise, or more (0750).
	ProjectBudget { project: String, spent: f64, budget: f64 },
	/// From `day.closingTime` to midnight nothing starts (0757).
	Closing,
	/// A night-shift start (`when: away`) while he isn't away; `presence` false when no platform reports where he is.
	NightShift { presence: bool },
}

impl Hold {
	/// What it waits for, as `jocasta why` says it: `waits for quota: every account's 5h window is at 85% or more`,
	/// `waits: today's budget is spent ($41.20 of $40)`.
	pub fn why(&self) -> String {
		match self {
			Self::Quota { percent } => format!("waits for quota: every account's 5h window is at {percent}% or more"),
			Self::DayBudget { spent, budget } => {
				format!("waits: today's budget is spent ({} of ${})", money(*spent), js_number_text(*budget))
			}
			Self::ProjectBudget { project, spent, budget } => format!(
				"waits: {project}'s budget for today is spent ({} of ${})",
				money(*spent),
				js_number_text(*budget)
			),
			Self::Closing => "waits: closing time".to_owned(),
			Self::NightShift { presence: false } => {
				"waits: night shift needs a platform that reports presence".to_owned()
			}
			Self::NightShift { presence: true } => "waits: night shift, until you're away".to_owned(),
		}
	}

	/// The line `today` and the board list: `<title> waits for quota: …`, `<title> waits: today's budget is spent …`.
	pub fn line(&self, title: &str) -> String {
		format!("{title} {}", self.why())
	}

	/// When it lets go, as a queued start is told: `it starts when one falls under it`; none where its line says it.
	pub fn until(&self) -> Option<&'static str> {
		match self {
			Self::Quota { .. } => Some("it starts when one falls under it"),
			Self::DayBudget { .. } | Self::ProjectBudget { .. } => {
				Some("it starts tomorrow, or once you raise the budget")
			}
			Self::Closing | Self::NightShift { .. } => None,
		}
	}

	/// The `reason` of its `queued` journal line.
	pub fn reason(&self) -> &'static str {
		match self {
			Self::Quota { .. } => "quota",
			Self::DayBudget { .. } => "day_budget",
			Self::ProjectBudget { .. } => "project_budget",
			Self::Closing => "closing",
			Self::NightShift { .. } => "night",
		}
	}

	/// The budget question's words and its raise in dollars, for a budget hold (0750): `Today's budget is spent. Raise
	/// it by $10?`, the raise a quarter of the budget, to the cent, $1 at least.
	pub fn raise_question(&self) -> Option<(String, f64)> {
		let by = |budget: f64| ((budget * 25.0).round() / 100.0).max(1.0);
		match self {
			Self::Quota { .. } | Self::Closing | Self::NightShift { .. } => None,
			Self::DayBudget { budget, .. } => {
				let n = by(*budget);
				Some((format!("Today's budget is spent. Raise it by ${}?", js_number_text(n)), n))
			}
			Self::ProjectBudget { project, budget, .. } => {
				let n = by(*budget);
				Some((format!("{project}'s budget for today is spent. Raise it by ${}?", js_number_text(n)), n))
			}
		}
	}

	/// The `scope` of its `over_budget` journal line: `day` or `project`; none for the quota.
	fn scope(&self) -> Option<&'static str> {
		match self {
			Self::Quota { .. } | Self::Closing | Self::NightShift { .. } => None,
			Self::DayBudget { .. } => Some("day"),
			Self::ProjectBudget { .. } => Some("project"),
		}
	}
}

/// The quota hold (0744): every account's 5h window at `hold_at` or more; none at 0, with no account read, or when an
/// account's 5h window is unknown or under it.
pub fn quota_hold(accounts: &[QuotaAccount], hold_at: f64) -> Option<Hold> {
	let held = hold_at > 0.0
		&& !accounts.is_empty()
		&& accounts.iter().all(|account| account.five_h.as_ref().is_some_and(|window| window.used >= hold_at));
	// `hold_at` is a fraction from 0 to 1 (the setting's rule), so the percent fits.
	#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
	held.then(|| Hold::Quota { percent: (hold_at * 100.0).round() as u32 })
}

/// The budget hold (0750): today's spend `spent` at the day's budget `day` or more holds every start; else `project`'s
/// spend today at its budget or more. A budget of none is off.
pub fn budget_hold(
	spent: f64,
	day: Option<f64>,
	project: &str,
	project_spent: f64,
	budget: Option<f64>,
) -> Option<Hold> {
	if let Some(day) = day.filter(|day| spent >= *day) {
		return Some(Hold::DayBudget { spent, budget: day });
	}
	let budget = budget.filter(|budget| project_spent >= *budget)?;
	Some(Hold::ProjectBudget { project: project.to_owned(), spent: project_spent, budget })
}

/// What holds a heavy start now: the quota, as the HUD's last `omp usage` read has the accounts (0669).
pub fn heavy_hold(c: &ServiceContext) -> Option<Hold> {
	quota_hold(&c.day.quota_accounts().0, read_quota_hold_at())
}

/// What holds this start now (0744, 0750, 0757): closing time, then a spent budget, then the night shift or, for a
/// heavy one, the quota.
pub fn start_hold(c: &ServiceContext, args: &PendingArgs) -> Option<Hold> {
	let moment = c.pending.moment();
	if moment.closing {
		return Some(Hold::Closing);
	}
	c.pending.budget_hold(c, &args.project).or_else(|| moment.hold(args.heavy, args.when))
}

/// Whether `at` (epoch ms) is past `closing` (`HH:MM`, local) on its own day: from closing time to midnight (0757).
pub fn after_closing(at: i64, closing: Option<(u32, u32)>) -> bool {
	let Some((hour, minute)) = closing else { return false };
	let Some(local) = Local.timestamp_millis_opt(at).single() else { return false };
	(local.hour(), local.minute()) >= (hour, minute)
}

/// What the platform says of where he is (0757): `None` when it reports no presence (no device file, or none in it),
/// else its last answer (`None` inside: unknown).
pub type Seen = Option<Option<Presence>>;

/// Whether the platform has a presence device (0748).
fn presence_device() -> bool {
	current().is_some_and(|platform| platform.devices.presence.is_some())
}

/// The holds of one moment (0744, 0757): the quota hold now, whether it is closing time, and the platform's presence.
#[derive(Debug, Clone)]
pub struct Moment {
	pub quota: Option<Hold>,
	pub closing: bool,
	pub seen: Seen,
}

impl Moment {
	/// What holds a start that is `heavy` and wants `when`: a night-shift start waits until he is away, then for quota
	/// as a heavy one does, closing time or not (his answer of 2026-12-02); closing time holds every other start; a heavy
	/// start waits for quota.
	pub fn hold(&self, heavy: bool, when: Option<When>) -> Option<Hold> {
		if self.closing && when.is_none() {
			return Some(Hold::Closing);
		}
		match (when, self.seen) {
			(Some(When::Away), None) => Some(Hold::NightShift { presence: false }),
			(Some(When::Away), Some(Some(Presence::Away))) => self.quota.clone(),
			(Some(When::Away), Some(_)) => Some(Hold::NightShift { presence: true }),
			(None, _) if heavy => self.quota.clone(),
			(None, _) => None,
		}
	}
}

/// One thing a pending start waits for: a thread (its task id) or another pending start (its id, until it starts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct After {
	pub thread: String,
	/// What it was called when this start was queued, for the lines that name it once it is gone.
	pub name: String,
	/// Its work is in trunk.
	pub met: bool,
	/// The PR it was finished as: it is met when that PR is read as merged.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub pr: Option<String>,
}

/// The arguments of a start, as `thread_start` vetted them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingArgs {
	/// The project's name.
	pub project: String,
	pub title: String,
	pub brief: String,
	#[serde(default)]
	pub done_when: Vec<String>,
	#[serde(default)]
	pub heavy: bool,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub budget: Option<f64>,
	/// `boss`, `cli` or `key`: the door it came through.
	pub door: String,
	/// The commit the worktree starts at (0680), when it isn't trunk's tip.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub start_at: Option<String>,
	/// The pull request of a review thread that waits (0680).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub pr: Option<PrTarget>,
	/// `now` or `whenever` (0744); absent is `now`.
	#[serde(default, skip_serializing_if = "Priority::is_now")]
	pub priority: Priority,
	/// The globs its changes stay inside (0746).
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub paths: Vec<String>,
	/// The parts that are his (0746).
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub mine: Vec<String>,
	/// `away` for a night-shift start (0757); absent starts when admitted.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub when: Option<When>,
	/// `sketch` for a sketch (0756); absent for an ordinary thread.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub kind: Option<ThreadKind>,
}

/// A thread start that waits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
	pub id: String,
	pub project_id: String,
	pub title: String,
	pub args: PendingArgs,
	pub after: Vec<After>,
	pub queued_at_ms: i64,
	pub blocked: bool,
}

impl Pending {
	/// The names of what it still waits for.
	pub fn unmet(&self) -> Vec<&str> {
		self.after.iter().filter(|a| !a.met).map(|a| a.name.as_str()).collect()
	}

	/// `waiting: <title> · after <names>`, `queued: <title>` (waits for room only) or `blocked: <title>`.
	pub fn line(&self) -> String {
		if self.blocked {
			return format!("blocked: {}", self.title);
		}
		let unmet = self.unmet();
		if unmet.is_empty() {
			format!("queued: {}", self.title)
		} else {
			format!("waiting: {} · after {}", self.title, unmet.join(", "))
		}
	}
}

/// The door as it is stored.
pub fn door_name(door: Door) -> &'static str {
	match door {
		Door::Boss => "boss",
		Door::Cli => "cli",
		Door::Key => "key",
	}
}

/// The door a stored name says; an unknown name is the boss's.
pub fn door_of(name: &str) -> Door {
	match name {
		"cli" => Door::Cli,
		"key" => Door::Key,
		_ => Door::Boss,
	}
}

#[derive(Default)]
struct State {
	/// Every project's pending starts, oldest first.
	items: Vec<Pending>,
	loaded: bool,
	/// The presence device's last answer, read by the tick while a night-shift start waits (0757).
	presence: Option<Presence>,
}

/// Today's raises of the day's and the projects' budgets, and the budget questions already asked today (0750): a new
/// local day starts with none.
#[derive(Default)]
struct Raises {
	day: String,
	day_usd: f64,
	projects: HashMap<String, f64>,
	/// `day`, or `project <name>`.
	asked: HashSet<String>,
}

impl Raises {
	/// Today's, the ones of another day dropped.
	fn today(&mut self) -> &mut Self {
		let today = local_day(now_ms());
		if self.day != today {
			*self = Self { day: today, ..Self::default() };
		}
		self
	}
}

/// The pending starts of every project, and the rule that starts them.
pub struct PendingQueue {
	link: Link,
	st: Mutex<State>,
	raises: Mutex<Raises>,
	/// One tick at a time: a start takes seconds and a second tick must not start the same item.
	ticking: AsyncMutex<()>,
}

/// How many threads run: open, and neither asleep (0687) nor frozen (0743).
pub fn running_threads(c: &ServiceContext) -> usize {
	c.threads.entries().iter().filter(|(pane_id, _)| !c.launched.asleep(pane_id) && !c.sleep.frozen(pane_id)).count()
}

fn read_project(project_id: &str) -> Vec<Pending> {
	let file = project_dir(project_id).join(PENDING_FILE);
	let Ok(text) = std::fs::read_to_string(&file) else { return Vec::new() };
	serde_json::from_str(&text).unwrap_or_else(|error| {
		log(LogLevel::Warn, "pending", &format!("{} isn't read: {error}", file.display()), None);
		Vec::new()
	})
}

impl PendingQueue {
	/// An empty queue; the stored starts of every project are read on first use.
	pub fn new(link: Link) -> Self {
		Self {
			link,
			st: Mutex::new(State::default()),
			raises: Mutex::new(Raises::default()),
			ticking: AsyncMutex::new(()),
		}
	}

	/// The state, read from every project's file on first use.
	fn st(&self) -> MutexGuard<'_, State> {
		let mut st = self.st.lock().unwrap_or_else(PoisonError::into_inner);
		if !st.loaded {
			st.loaded = true;
			for entry in std::fs::read_dir(data_dir().join("projects")).into_iter().flatten().flatten() {
				st.items.extend(read_project(&entry.file_name().to_string_lossy()));
			}
			st.items.sort_by_key(|item| item.queued_at_ms);
		}
		st
	}

	/// Writes `project_id`'s items; its file goes when none are left.
	fn save(&self, st: &State, project_id: &str) -> Result<()> {
		let mine: Vec<&Pending> = st.items.iter().filter(|item| item.project_id == project_id).collect();
		let file = project_dir(project_id).join(PENDING_FILE);
		if mine.is_empty() {
			return match std::fs::remove_file(&file) {
				Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
				_ => Ok(()),
			};
		}
		let text = serde_json::to_string_pretty(&mine).map_err(|error| Error::other(error.to_string()))?;
		write_atomically(&file, text, None)
	}

	/// A save that can't fail the caller: logged.
	fn saved(&self, st: &State, project_id: &str) {
		if let Err(error) = self.save(st, project_id) {
			self.link.ctx().warn(format!("pending starts of {project_id} weren't saved: {error}"));
		}
	}

	/// The pending starts, oldest first; one project's when given.
	pub fn list(&self, project_id: Option<&str>) -> Vec<Pending> {
		self.st().items.iter().filter(|item| project_id.is_none_or(|id| item.project_id == id)).cloned().collect()
	}

	/// What `today` and the board list: `tonight: <n>` while night-shift starts wait (0757), then each pending start's
	/// line, or its hold's when only a hold keeps it (0744, 0750, 0757).
	pub fn rows(&self) -> Vec<String> {
		let c = self.link.ctx();
		let items = self.list(None);
		let tonight = items.iter().filter(|item| item.args.when.is_some() && !item.blocked).count();
		let mut rows: Vec<String> = Vec::with_capacity(items.len() + 1);
		if tonight > 0 {
			rows.push(format!("tonight: {tonight}"));
		}
		rows.extend(items.iter().map(|item| {
			match Some(item)
				.filter(|item| !item.blocked && item.unmet().is_empty())
				.and_then(|item| start_hold(&c, &item.args))
			{
				Some(hold) => hold.line(&item.title),
				None => item.line(),
			}
		}));
		rows
	}

	/// The holds of the moment: the quota, closing time and the platform's presence as the tick last read it (0757).
	pub fn moment(&self) -> Moment {
		let c = self.link.ctx();
		Moment {
			quota: heavy_hold(&c),
			closing: after_closing(c.day.now_ms(), read_closing_time()),
			seen: presence_device().then(|| self.st().presence),
		}
	}

	/// The budget that holds a start in `project` now (0750): today's spend at `budget.dayUsd` or more, else the
	/// project's at its `budget.projectUsd`, each with today's raise; none while neither is set or spent.
	pub fn budget_hold(&self, c: &ServiceContext, project: &str) -> Option<Hold> {
		let day = read_day_budget_usd();
		let mine = read_project_budgets_usd().into_iter().find(|(name, _)| name == project).map(|(_, usd)| usd);
		if day.is_none() && mine.is_none() {
			return None;
		}
		let (day_raise, project_raise) = {
			let mut raises = self.raises.lock().unwrap_or_else(PoisonError::into_inner);
			let raises = raises.today();
			(raises.day_usd, raises.projects.get(project).copied().unwrap_or(0.0))
		};
		let spent = c.status.spend_last().unwrap_or(0.0);
		budget_hold(
			spent,
			day.map(|usd| usd + day_raise),
			project,
			c.status.project_spend_last(project),
			mine.map(|usd| usd + project_raise),
		)
	}

	/// A budget hold of a start in `project_id` is told once a day (0750): `over_budget {scope, spent, budget}` is
	/// journalled and he is asked whether to raise it, off this call.
	fn ask_once(&self, c: &Arc<ServiceContext>, hold: &Hold, project_id: &str) {
		let Some(scope) = hold.scope() else { return };
		let key = match hold {
			Hold::ProjectBudget { project, .. } => format!("project {project}"),
			_ => scope.to_owned(),
		};
		if !self.raises.lock().unwrap_or_else(PoisonError::into_inner).today().asked.insert(key) {
			return;
		}
		let (Hold::DayBudget { spent, budget } | Hold::ProjectBudget { spent, budget, .. }) = hold else { return };
		let about = if scope == "day" { About::project("") } else { About::project(project_id) };
		c.journal.append("over_budget", about, json!({ "scope": scope, "spent": spent, "budget": budget }));
		let (ctx, hold) = (Arc::clone(c), hold.clone());
		c.calls.spawn(async move { ask_budget_raise(&ctx, hold).await });
	}

	/// His raise of the budget behind `hold` by `usd`, for the rest of today (0750); what it held goes on the next tick.
	pub fn raise(&self, hold: &Hold, usd: f64) {
		{
			let mut raises = self.raises.lock().unwrap_or_else(PoisonError::into_inner);
			let raises = raises.today();
			match hold {
				Hold::DayBudget { .. } => raises.day_usd += usd,
				Hold::ProjectBudget { project, .. } => *raises.projects.entry(project.clone()).or_insert(0.0) += usd,
				Hold::Quota { .. } | Hold::Closing | Hold::NightShift { .. } => return,
			}
		}
		self.tick_soon();
	}

	/// A pending start by its id or title.
	pub fn find(&self, wanted: &str) -> Option<Pending> {
		let key = wanted.trim().to_lowercase();
		let st = self.st();
		st.items
			.iter()
			.find(|item| item.id == wanted)
			.or_else(|| st.items.iter().find(|item| item.title.to_lowercase() == key))
			.cloned()
	}

	/// Whether `project_id` has a pending start of this title.
	pub fn has_title(&self, project_id: &str, title: &str) -> bool {
		self.st().items.iter().any(|item| item.project_id == project_id && item.title == title)
	}

	/// The `after` references as stored entries: an open thread (as `thread_send` finds it) or a pending start. One
	/// that is neither is the start's error; a reference must already exist, so no cycle can be written.
	pub fn resolve_after(&self, refs: &[String], prefix: &str) -> Result<Vec<After>> {
		let c = self.link.ctx();
		let mut found: Vec<After> = Vec::new();
		for wanted in refs {
			let entry = match c.threads.find(wanted) {
				Ok(thread) => {
					let (id, name) = thread.with(|t| (t.task.as_ref().map(|task| task.id.clone()), t.title.clone()));
					let Some(id) = id else {
						return Err(Error::user(format!("{prefix}: after: {wanted} has no task file to wait on.")));
					};
					After { thread: id, name, met: false, pr: None }
				}
				Err(error) => match self.find(wanted) {
					Some(pending) => After { thread: pending.id, name: pending.title, met: false, pr: None },
					None => return Err(Error::user(format!("{prefix}: after: {error}"))),
				},
			};
			if !found.iter().any(|have| have.thread == entry.thread) {
				found.push(entry);
			}
		}
		Ok(found)
	}

	/// Stores a start that waits, and answers its words: `Waiting: …` for one with `after`, else `Queued: …` with the
	/// hold that keeps it (0744, 0757) or the running count. Its `queued` journal line names the hold as its `reason`.
	pub fn enqueue(&self, project_id: &str, args: PendingArgs, after: Vec<After>, running: usize) -> Result<String> {
		let c = self.link.ctx();
		let hold = if after.is_empty() { start_hold(&c, &args) } else { None };
		let mut st = self.st();
		let id = loop {
			let mut bytes = [0_u8; 2];
			getrandom::fill(&mut bytes).expect("the OS has random bytes");
			let id = format!("q-{:02x}{:02x}", bytes[0], bytes[1]);
			if !st.items.iter().any(|item| item.id == id) {
				break id;
			}
		};
		let said = if !after.is_empty() {
			let names: Vec<&str> = after.iter().map(|a| a.name.as_str()).collect();
			format!("Waiting: {} starts after {}.", args.title, names.join(", "))
		} else if let Some(hold) = &hold {
			match hold.until() {
				Some(until) => format!("Queued: {}; {until}.", hold.line(&args.title)),
				None => format!("Queued: {}.", hold.line(&args.title)),
			}
		} else {
			format!("Queued: {} ({running} running); it starts when one finishes or sleeps.", args.title)
		};
		let ids: Vec<&str> = after.iter().map(|a| a.thread.as_str()).collect();
		let mut fields = json!({ "after": ids });
		if let Some(hold) = &hold {
			fields["reason"] = json!(hold.reason());
			self.ask_once(&c, hold, project_id);
		}
		c.journal.append("queued", About { project: project_id, thread: Some(&id) }, fields);
		st.items.push(Pending {
			id,
			project_id: project_id.to_owned(),
			title: args.title.clone(),
			args,
			after,
			queued_at_ms: now_ms(),
			blocked: false,
		});
		self.save(&st, project_id).inspect_err(|_| {
			st.items.pop();
		})?;
		Ok(said)
	}

	/// `thread_stop` on a pending start: it is removed, and what waited for it is blocked. `None` when there is none.
	pub async fn remove(&self, wanted: &str) -> Result<Option<Pending>> {
		let Some(found) = self.find(wanted) else { return Ok(None) };
		{
			let mut st = self.st();
			st.items.retain(|item| item.id != found.id);
			self.save(&st, &found.project_id)?;
		}
		self.block_waiting_on(&found.id, "stopped").await;
		self.tick_soon();
		Ok(Some(found))
	}

	/// The thread with task `task_id` is in trunk (a merge finished): what waited for it no longer does.
	pub fn thread_merged(&self, task_id: &str) {
		self.mark(task_id, |after| after.met = true);
	}

	/// The thread with task `task_id` was finished as a PR: what waited for it waits for the PR to merge. A PR with no
	/// address can't be watched, so what waits for it is blocked by the next tick.
	pub fn thread_pr_open(&self, task_id: &str, url: Option<&str>) {
		if let Some(url) = url.filter(|url| !url.is_empty()) {
			self.mark(task_id, |after| after.pr = Some(url.to_owned()));
		}
	}

	fn mark(&self, task_id: &str, change: impl Fn(&mut After)) {
		let mut st = self.st();
		let mut projects: Vec<String> = Vec::new();
		for item in &mut st.items {
			for after in item.after.iter_mut().filter(|after| after.thread == task_id) {
				change(after);
				if !projects.contains(&item.project_id) {
					projects.push(item.project_id.clone());
				}
			}
		}
		for project in projects {
			self.saved(&st, &project);
		}
	}

	/// What waits for `thread` (a task id, or a pending id) and isn't in trunk is blocked, and he hears it (once per
	/// start): `<title> waits on <parent>, which was <why>`. What waits for those is blocked in turn.
	pub async fn block_waiting_on(&self, thread: &str, why: &str) {
		let told = {
			let mut st = self.st();
			let mut told: Vec<(String, String)> = Vec::new();
			let mut parents = vec![(thread.to_owned(), None::<String>)];
			let mut projects: Vec<String> = Vec::new();
			while let Some((parent, name)) = parents.pop() {
				for item in &mut st.items {
					let Some(after) = item.after.iter().find(|a| a.thread == parent && !a.met && a.pr.is_none()) else {
						continue;
					};
					if item.blocked {
						continue;
					}
					let parent_name = name.clone().unwrap_or_else(|| after.name.clone());
					item.blocked = true;
					told.push((item.title.clone(), parent_name));
					parents.push((item.id.clone(), Some(item.title.clone())));
					if !projects.contains(&item.project_id) {
						projects.push(item.project_id.clone());
					}
				}
			}
			for project in projects {
				self.saved(&st, &project);
			}
			told
		};
		let c = self.link.ctx();
		for (title, parent) in told {
			let line = format!("[event] {title} waits on {parent}, which was {why}");
			c.events.tell(&line, ToastPriority::Urgent, None).await;
		}
	}

	/// A thread's PRs that merged meet what waits for them; one closed unmerged blocks it.
	async fn settle_prs(&self, c: &ServiceContext) {
		let urls: Vec<(String, String)> = self
			.st()
			.items
			.iter()
			.flat_map(|item| {
				item.after.iter().filter(|a| !a.met).filter_map(|a| a.pr.clone().map(|url| (a.thread.clone(), url)))
			})
			.collect();
		for (thread, url) in urls {
			match c.thread_facts.pr_facts(&url).map(|facts| facts.ci) {
				Some(PrCi::Merged) => self.thread_merged(&thread),
				Some(PrCi::Closed) => {
					self.mark(&thread, |after| after.pr = None);
					self.block_waiting_on(&thread, "closed unmerged").await;
				}
				_ => {}
			}
		}
	}

	/// Starts what may start (0687): while fewer than `threads.maxRunning` threads run, the oldest `now` start, else the
	/// oldest `whenever` one (0744), that isn't blocked, isn't held and whose `after` are all met goes through the
	/// normal start. A start that fails stays, blocked, and he hears why.
	pub async fn tick(&self) {
		let c = self.link.ctx();
		if c.stopping() {
			return;
		}
		let Ok(_turn) = self.ticking.try_lock() else { return };
		self.settle_prs(&c).await;
		self.read_presence().await;
		while !c.stopping() {
			let Some(next) = self.next(&c) else { return };
			let options = StartOptions {
				door: door_of(&next.args.door),
				done_when: next.args.done_when.clone(),
				heavy: next.args.heavy,
				budget: next.args.budget,
				after: Vec::new(),
				from_queue: true,
				start_at: next.args.start_at.clone(),
				pr: next.args.pr.clone(),
				priority: next.args.priority,
				paths: next.args.paths.clone(),
				mine: next.args.mine.clone(),
				when: next.args.when,
				kind: next.args.kind,
			};
			let args = &next.args;
			match c.starts.start_with(&args.project, &args.title, &args.brief, options).await {
				Ok(started) => {
					self.started(&next, started.task_id.as_deref());
					let mut fields = json!({ "waited_ms": now_ms() - next.queued_at_ms });
					if next.args.when == Some(When::Away) {
						fields["when"] = json!("away");
					}
					c.journal.append(
						"started_from_queue",
						About { project: &next.project_id, thread: started.task_id.as_deref() },
						fields,
					);
				}
				Err(error) => {
					self.failed(&next);
					let line = format!("[event] {} didn't start: {error}", next.title);
					c.events.tell(&line, ToastPriority::Urgent, None).await;
					self.block_waiting_on(&next.id, "blocked").await;
				}
			}
		}
	}

	/// The platform's presence, read off the runtime's threads while a night-shift start waits (0748, 0757).
	async fn read_presence(&self) {
		if !self.st().items.iter().any(|item| item.args.when.is_some()) || !presence_device() {
			return;
		}
		let answer = tokio::task::spawn_blocking(presence).await.ok().flatten();
		self.st().presence = answer;
	}

	/// The start that may go now, when there is room for it: the oldest `now` one, else the oldest `whenever` one, that
	/// isn't blocked, has its `after` met and isn't held (a spent budget holds any, 0750; the quota a heavy one, 0744;
	/// closing time any and the night shift its own, 0757). A budget that holds one is told once a day.
	fn next(&self, c: &Arc<ServiceContext>) -> Option<Pending> {
		let limit = read_max_running();
		if limit > 0 && (running_threads(c) + c.starts.starting()) as u64 >= limit {
			return None;
		}
		self.list(None)
			.into_iter()
			.filter(|item| !item.blocked && item.after.iter().all(|a| a.met))
			.filter(|item| {
				let hold = start_hold(c, &item.args);
				if let Some(hold) = &hold {
					self.ask_once(c, hold, &item.project_id);
				}
				hold.is_none()
			})
			.min_by_key(|item| !item.args.priority.is_now())
	}

	/// `item` started as the thread with task `task_id`: it leaves the queue, and what waited for it waits for the
	/// thread.
	fn started(&self, item: &Pending, task_id: Option<&str>) {
		let mut st = self.st();
		st.items.retain(|have| have.id != item.id);
		let mut projects = vec![item.project_id.clone()];
		for have in &mut st.items {
			for after in have.after.iter_mut().filter(|after| after.thread == item.id) {
				if let Some(task_id) = task_id {
					after.thread = task_id.to_owned();
				}
				if !projects.contains(&have.project_id) {
					projects.push(have.project_id.clone());
				}
			}
		}
		for project in projects {
			self.saved(&st, &project);
		}
	}

	fn failed(&self, item: &Pending) {
		let mut st = self.st();
		if let Some(have) = st.items.iter_mut().find(|have| have.id == item.id) {
			have.blocked = true;
		}
		self.saved(&st, &item.project_id);
	}

	/// A tick on its own task, when anything waits: called where room may have appeared (the refresh tick, a finish, a
	/// sleep, a stop).
	pub fn tick_soon(&self) {
		if self.st().items.is_empty() {
			return;
		}
		let c = self.link.ctx();
		let ctx: Arc<ServiceContext> = Arc::clone(&c);
		c.calls.spawn(async move { ctx.pending.tick().await });
	}
}

#[cfg(test)]
#[path = "pending_tests.rs"]
mod tests;
