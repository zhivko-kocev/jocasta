//! The weekly brief (0680): `weekly-<yyyy>-W<ww>`, built by code when the weekly review is due and again as each project's
//! drift review answers. Production numbers (0621) and the ledger's cost per project, the journal's numbers for the week
//! (0688), what each check cost, the week's stuck and over-budget threads, leftover worktrees, and the scorecard and
//! drift review each project kept, and (0735) the hosts the panes reached and the latest friction shares; it ends with
//! the week's three he'd talk about and his craft (0760, `weekly_craft.rs`). Nothing here asks a model.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use crate::frontier::brief::layout::lay_out;
use crate::frontier::brief::model::{Brief, Fact, ListRow, Section};
use crate::frontier::brief::store;
use crate::frontier::server::advice;
use crate::frontier::server::boss::boss_home;
use crate::frontier::server::day_briefs::weekly_id_of;
use crate::frontier::server::production::{WeeklyNumbers, production_lines, weekly_numbers};
use crate::frontier::server::sessions::{Clock, SessionIndex};
use crate::frontier::server::sketches::{sketch_fact, sketch_week};
use crate::frontier::server::spend::{Spender, spender_of};
use crate::frontier::server::task_file::{TaskRecord, project_tasks, task_dir};
use crate::frontier::server::weekly_craft::{Craft, Picks, THREE, candidates, craft, three_rows};
use crate::kernel::check_costs::{CheckCost, CheckCosts};
use crate::kernel::checks::checks_dir;
use crate::kernel::context::ServiceContext;
use crate::kernel::egress::EGRESS_LOG;
use crate::kernel::egress_list::{Allowlist, EgressLine, host_uses, read_log};
use crate::kernel::journal::JOURNAL_FILE;
use crate::shared::day::{DayRef, day_label, day_start, hhmm, local_day, weekday};
use crate::shared::errors::{Error, Result};
use crate::shared::paths::{data_dir, project_dir};
use crate::shared::projects::Project;

pub(crate) const WEEK_MS: i64 = 7 * 24 * 3_600_000;

/// What one project adds: its production lines and its spend over the week.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectWeek {
	pub name: String,
	/// 0621's lines, joined with ` · `.
	pub production: String,
	/// The ledger's cost of the threads open at any time in the week; none when none had one read.
	pub cost: Option<f64>,
	/// The kept scorecard's first line and file, when this week's was kept.
	pub scorecard: Option<(String, String)>,
	/// The drift review's one line, when this week's came.
	pub drift: Option<String>,
}

/// The hosts the panes reached over the week and how many of them were off the allowlist (0729, 0735).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HostsWeek {
	pub contacted: usize,
	pub new: usize,
}

/// The shares of the latest `friction.json` (0736), in percent.
#[derive(Debug, Clone, PartialEq)]
pub struct Friction {
	/// Shell calls that only search or read, over all shell calls, and how many shell calls there were.
	pub search_or_read: (f64, u64),
	/// Shell calls that begin by setting the environment up.
	pub env_setup: (f64, u64),
	/// Tool calls that failed, over all tool calls, and how many there were.
	pub failed: (f64, u64),
}

/// The week's spend by who spent it (0750), in dollars: the boss, the threads (in worktrees), the project panes (in
/// main checkouts) and the rest. Reported, never capped.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RoleSpend {
	pub boss: f64,
	pub threads: f64,
	pub projects: f64,
	pub other: f64,
}

impl RoleSpend {
	/// Adds `usd` to whoever `spender` is.
	pub fn add(&mut self, spender: &Spender, usd: f64) {
		match spender {
			Spender::Boss => self.boss += usd,
			Spender::Thread(_) => self.threads += usd,
			Spender::Project(_) => self.projects += usd,
			Spender::Other => self.other += usd,
		}
	}

	/// `boss $1.20 · threads $30.00 · project panes $2.00 · other $0.50`.
	pub fn line(&self) -> String {
		format!(
			"boss ${:.2} · threads ${:.2} · project panes ${:.2} · other ${:.2}",
			self.boss, self.threads, self.projects, self.other
		)
	}
}

/// The spend of the 7 local days up to `now`'s in every omp session under `sessions_dir`, by who ran it (0750): read
/// through a throwaway index, as the 7-day average's backfill reads (0668). `projects` are `(name, main checkout)`.
pub async fn spend_by_role(sessions_dir: &Path, now: i64, boss: &Path, projects: &[(String, PathBuf)]) -> RoleSpend {
	let today = local_day(now);
	let days: Vec<String> = (0..7).map(|back| local_day(day_start(&today, -back))).collect();
	let clock: Clock = Arc::new(move || now);
	let mut index = SessionIndex::with_horizon(sessions_dir.to_path_buf(), 7, clock);
	let files: Vec<PathBuf> = index.list(day_start(&today, -6)).into_iter().map(|session| session.file).collect();
	index.warm(&files, || false).await;
	let mut spend = RoleSpend::default();
	for file in &files {
		let Some(cwd) = index.cwd_of(file) else { continue };
		let by_day = &index.read(file, true).cost_by_day;
		let usd: f64 = days.iter().filter_map(|day| by_day.get(day)).sum();
		spend.add(&spender_of(&cwd, boss, projects), usd);
	}
	spend
}

/// What the weekly brief is built from.
pub struct WeeklyInput {
	pub id: String,
	pub monday: String,
	pub now: i64,
	pub projects: Vec<ProjectWeek>,
	pub numbers: WeeklyNumbers,
	pub check_costs: Vec<Fact>,
	pub trouble: Vec<ListRow>,
	pub leftovers: Vec<ListRow>,
	pub hosts: HostsWeek,
	/// The latest friction run's shares; none when the weekly review has written none.
	pub friction: Option<Friction>,
	/// The week's spend by role (0750).
	pub spend_by_role: RoleSpend,
	/// Where the week's spend went (0770): a row per part at 10% or more.
	pub advice: Vec<ListRow>,
	/// The week's landed and removed threads, the picked ones first (0760).
	pub three: Vec<ListRow>,
	/// His part of the week (0760).
	pub craft: Craft,
	/// The week's sketches (0756): made, graduated, their cost.
	pub sketches: (usize, usize, f64),
}

/// The brief, its flows laid out (it has none).
pub fn build(input: &WeeklyInput) -> Brief {
	let none = |rows: Vec<ListRow>, said: &str| {
		if rows.is_empty() { vec![ListRow { text: said.to_owned(), url: None, note: None }] } else { rows }
	};
	let mut production: Vec<Fact> = Vec::new();
	for project in &input.projects {
		production.push(Fact { label: project.name.clone(), value: project.production.clone(), url: None });
		let cost = project.cost.map_or_else(|| "not known".to_owned(), |cost| format!("${cost:.2}"));
		production.push(Fact { label: format!("{} cost", project.name), value: cost, url: None });
	}
	if production.is_empty() {
		production.push(Fact { label: "Projects".to_owned(), value: "no thread records yet".to_owned(), url: None });
	}
	production.push(Fact { label: "Spend by role".to_owned(), value: input.spend_by_role.line(), url: None });
	let mut journal: Vec<Fact> =
		input.numbers.rows().into_iter().map(|(label, value)| Fact { label, value, url: None }).collect();
	let hosts = format!("{} ({} new)", input.hosts.contacted, input.hosts.new);
	journal.push(Fact { label: "Sketches".to_owned(), value: sketch_fact(input.sketches), url: None });
	journal.push(Fact { label: "Hosts contacted".to_owned(), value: hosts, url: None });
	if let Some(friction) = &input.friction {
		let share = |label: &str, (percent, of): (f64, u64), what: &str| Fact {
			label: label.to_owned(),
			value: format!("{percent}% of {of} {what}"),
			url: None,
		};
		journal.push(share("Shell calls that only search or read", friction.search_or_read, "shell calls"));
		journal.push(share("Shell calls that begin by setting the environment up", friction.env_setup, "shell calls"));
		journal.push(share("Tool calls that failed", friction.failed, "tool calls"));
	}
	let costs = if input.check_costs.is_empty() {
		vec![Fact { label: "Checks".to_owned(), value: "no cost recorded yet".to_owned(), url: None }]
	} else {
		input.check_costs.clone()
	};
	let mut kept: Vec<ListRow> = Vec::new();
	for project in &input.projects {
		if let Some((first, file)) = &project.scorecard {
			kept.push(ListRow {
				text: format!("Scorecard, {}: {first}", project.name),
				url: None,
				note: Some(file.clone()),
			});
		}
		if let Some(drift) = &project.drift {
			kept.push(ListRow { text: format!("Drift review, {}: {drift}", project.name), url: None, note: None });
		}
	}
	let sections = vec![
		Section::Facts { heading: Some("Production and cost".to_owned()), rows: production },
		Section::List {
			heading: Some("Where the spend went".to_owned()),
			rows: none(input.advice.clone(), "Nothing took 10% of the week's spend or more."),
		},
		Section::Facts { heading: Some("The week in the journal".to_owned()), rows: journal },
		Section::Facts { heading: Some("What each check cost".to_owned()), rows: costs },
		Section::List {
			heading: Some("Stuck and over budget".to_owned()),
			rows: none(input.trouble.clone(), "No thread was stuck or over budget."),
		},
		Section::List {
			heading: Some("Leftover worktrees".to_owned()),
			rows: none(input.leftovers.clone(), "No worktree is left on disk."),
		},
		Section::List {
			heading: Some("Scorecard and drift review".to_owned()),
			rows: none(kept, "No scorecard or drift review is kept for this week yet."),
		},
		Section::List {
			heading: Some(THREE.to_owned()),
			rows: none(input.three.clone(), "No thread landed or went this week."),
		},
		Section::Facts { heading: Some("Craft".to_owned()), rows: input.craft.rows() },
	];
	Brief {
		id: input.id.clone(),
		kind: "weekly".to_owned(),
		title: "Weekly brief".to_owned(),
		subtitle: format!("Week of {}", day_label(DayRef::Day(&input.monday), true)),
		generated_at_ms: input.now,
		sections,
	}
}

/// The journal's `stuck`, `over_budget` and `over_time` lines of the window as rows, oldest first: `acme-api/Retry:
/// stuck: quick failed 3×` and when it happened; a day's or a project's budget (0750) is `today: over budget: …` or
/// `acme-api: over budget: …`. `names` maps `<project id>/<task id>` to the project's and the thread's names.
pub fn trouble_rows<S: AsRef<str>>(
	lines: impl IntoIterator<Item = S>,
	from_ms: i64,
	to_ms: i64,
	names: &HashMap<String, (String, String)>,
) -> Vec<ListRow> {
	let mut rows = Vec::new();
	for line in lines {
		let Ok(value) = serde_json::from_str::<Value>(line.as_ref()) else { continue };
		let Some(at) = value.get("at").and_then(Value::as_i64).filter(|at| (from_ms..to_ms).contains(at)) else {
			continue;
		};
		let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
		let what = match text("kind") {
			"stuck" if value.get("limit").is_some() => "stuck: the provider's rate limit ended its turn 3×".to_owned(),
			"stuck" => format!("stuck: {} failed 3×", text("gate")),
			"over_budget" => {
				let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or_default();
				format!("over budget: ${:.2} of ${}", number("spent"), number("budget"))
			}
			"over_time" => {
				let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or_default();
				format!("over time: {} min of {} min", number("spent_min"), number("cap_min"))
			}
			_ => continue,
		};
		let key = format!("{}/{}", text("project"), text("thread"));
		let who = match text("scope") {
			"day" => "today".to_owned(),
			"project" => names
				.iter()
				.find(|(known, _)| known.split_once('/').is_some_and(|(project, _)| project == text("project")))
				.map_or_else(|| text("project").to_owned(), |(_, (project, _))| project.clone()),
			_ => names.get(&key).map_or_else(|| key.clone(), |(project, title)| format!("{project}/{title}")),
		};
		rows.push(ListRow {
			text: format!("{who}: {what}"),
			url: None,
			note: Some(format!("{} {}", weekday(at), hhmm(at))),
		});
	}
	rows
}

/// The hosts of the connections in `lines` that ended in `from_ms..to_ms`, and how many of them `list` doesn't allow.
pub fn hosts_week(lines: &[EgressLine], from_ms: i64, to_ms: i64, list: &Allowlist) -> HostsWeek {
	let week: Vec<EgressLine> = lines.iter().filter(|line| (from_ms..to_ms).contains(&line.at)).cloned().collect();
	let uses = host_uses(&week, list);
	HostsWeek { contacted: uses.len(), new: uses.iter().filter(|host| host.new).count() }
}

/// The shares of a `friction.json` (0736): none when it isn't one.
pub fn friction_of(value: &Value) -> Option<Friction> {
	let share = |percent: &str, of: &str| Some((value.get(percent)?.as_f64()?, value.get(of)?.as_u64()?));
	Some(Friction {
		search_or_read: share("shellOnlySearchOrReadPct", "shellCalls")?,
		env_setup: share("shellStartingWithEnvSetupPct", "shellCalls")?,
		failed: share("failedPct", "toolCalls")?,
	})
}

/// The newest `friction.json` under `dir`'s dated folders (`<date>/friction.json`, as `jocasta-bench friction --out`
/// writes it), read; none when there is none.
fn latest_friction(dir: &Path) -> Option<Friction> {
	let mut dated: Vec<std::path::PathBuf> =
		std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
	dated.sort();
	dated.iter().rev().find_map(|folder| {
		let text = std::fs::read_to_string(folder.join("friction.json")).ok()?;
		friction_of(&serde_json::from_str(&text).ok()?)
	})
}

/// Every connection the week's panes logged: each thread's `egress.jsonl` and the boss's and project panes' in
/// `<data>/egress/`.
fn egress_lines(records: &[(String, String, Vec<TaskRecord>)]) -> Vec<EgressLine> {
	let mut lines = Vec::new();
	for (project, _, tasks) in records {
		for record in tasks {
			lines.extend(read_log(&task_dir(project, &record.id).join(EGRESS_LOG)));
		}
	}
	for entry in std::fs::read_dir(data_dir().join("egress")).into_iter().flatten().flatten() {
		lines.extend(read_log(&entry.path()));
	}
	lines
}

/// A project's week: 0621's production lines, the cost of the threads open in the window, what the project kept.
fn project_week(project: &Project, records: &[TaskRecord], iso_week: &str, now: i64) -> ProjectWeek {
	let open_in_week = |record: &&TaskRecord| {
		record.created_at < now && record.close.as_ref().is_none_or(|close| close.at >= now - WEEK_MS)
	};
	let spends: Vec<f64> = records.iter().filter(open_in_week).filter_map(|record| record.spend).collect();
	let kept =
		|dir: &str| std::fs::read_to_string(project_dir(&project.id).join(dir).join(format!("{iso_week}.txt"))).ok();
	let scorecard = kept("scorecard").map(|text| {
		let first = text.lines().next().unwrap_or_default().to_owned();
		let file = project_dir(&project.id).join("scorecard").join(format!("{iso_week}.txt"));
		(first, file.display().to_string())
	});
	ProjectWeek {
		name: project.name.clone(),
		production: production_lines(records, now).lines().collect::<Vec<_>>().join(" · "),
		cost: (!spends.is_empty()).then(|| spends.iter().sum()),
		scorecard,
		drift: kept("drift").map(|text| text.trim().to_owned()).filter(|text| !text.is_empty()),
	}
}

/// `<project folder name> · <command>` for a check-cost key (`<project folder> :: <command>`).
fn check_label(key: &str) -> String {
	let (dir, command) = key.split_once(" :: ").unwrap_or(("", key));
	let folder = Path::new(dir).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
	if folder.is_empty() { command.to_owned() } else { format!("{folder} · {command}") }
}

/// The most check-cost rows the brief carries.
const CHECK_ROWS: usize = 30;

/// What each check cost as rows, the biggest peak first: its peak memory, the cores it used and how often it ran.
pub fn check_rows(all: Vec<(String, CheckCost)>) -> Vec<Fact> {
	all.into_iter()
		.take(CHECK_ROWS)
		.map(|(key, cost)| Fact {
			label: check_label(&key),
			value: format!(
				"peak {} MB · {:.1} cores · {} run{}",
				cost.peak_rss_bytes / 1_048_576,
				cost.avg_cores,
				cost.runs,
				if cost.runs == 1 { "" } else { "s" }
			),
			url: None,
		})
		.collect()
}

/// Builds the weekly brief of the week that began on `monday`; a failure is said in the log and nowhere else, since a
/// brief is never a reason to fail the review.
pub async fn build_weekly(c: &Arc<ServiceContext>, monday: &str) {
	if !c.options.auto_briefs_on() {
		return;
	}
	if let Err(error) = refresh(c, monday).await {
		c.warn(format!("the weekly brief wasn't built: {error}"));
	}
}

/// Builds and stores the weekly brief of the week that began on `monday`, its window the 7 days before now.
pub(crate) async fn refresh(c: &Arc<ServiceContext>, monday: &str) -> Result<()> {
	let id = weekly_id_of(monday).ok_or_else(|| Error::other(format!("`{monday}` isn't a date")))?;
	let iso_week = id.trim_start_matches("weekly-").to_owned();
	let now = c.day.now_ms();
	let (from, to) = (now - WEEK_MS, now + 1);
	let journal = std::fs::read_to_string(data_dir().join(JOURNAL_FILE)).unwrap_or_default();
	let sessions_dir = c.sessions.lock().await.dir.clone();
	let mains: Vec<(String, PathBuf)> = c.places.listed().into_iter().map(|p| (p.name, p.main_path)).collect();
	let spend_by_role = spend_by_role(&sessions_dir, now, &boss_home(), &mains).await;
	let (week_spend, context) = advice::window_spend(c, 7, now).await;
	let advice: Vec<ListRow> = advice::advice(&week_spend, &context)
		.into_iter()
		.map(|row| ListRow { text: row.text, url: None, note: None })
		.collect();
	let mut projects = Vec::new();
	let mut all_records: Vec<(String, String, Vec<TaskRecord>)> = Vec::new();
	let mut names: HashMap<String, (String, String)> = HashMap::new();
	for project in c.places.listed() {
		let records = project_tasks(&project.id);
		for record in &records {
			names.insert(format!("{}/{}", project.id, record.id), (project.name.clone(), record.title.clone()));
		}
		if !records.is_empty() {
			projects.push(project_week(&project, &records, &iso_week, now));
			all_records.push((project.id.clone(), project.name.clone(), records));
		}
	}
	let leftovers = c
		.status
		.leftovers()
		.await?
		.into_iter()
		.map(|leftover| {
			let folder =
				leftover.folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
			let branch = leftover.branch.map(|branch| format!("{branch} · ")).unwrap_or_default();
			ListRow {
				text: format!("{}/{folder}", leftover.project),
				url: None,
				note: Some(format!("{branch}{} ahead · {} changed", leftover.ahead, leftover.dirty)),
			}
		})
		.collect();
	let input = WeeklyInput {
		id,
		monday: monday.to_owned(),
		now,
		projects,
		numbers: weekly_numbers(journal.lines(), from, to),
		check_costs: check_rows(CheckCosts::load(checks_dir(&data_dir()).join("costs.json")).all()),
		trouble: trouble_rows(journal.lines(), from, to, &names),
		leftovers,
		hosts: hosts_week(&egress_lines(&all_records), from, to, &Allowlist::load()),
		friction: latest_friction(&data_dir().join("friction")),
		spend_by_role,
		advice,
		three: three_rows(&candidates(&all_records, from, to), &Picks::load(&iso_week)),
		craft: craft(journal.lines(), from, to),
		sketches: sketch_week(all_records.iter().flat_map(|(_, _, records)| records), from, to),
	};
	let mut brief = build(&input);
	lay_out(&mut brief).map_err(Error::other)?;
	store::save(&brief)?;
	// The dock's row appears with it.
	c.day.push_today()
}

#[cfg(test)]
#[path = "weekly_brief_tests.rs"]
mod tests;
