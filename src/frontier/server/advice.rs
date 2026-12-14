//! Where the spend went (0770): the parts of a window's spend that Claude Code's cost guide names, each at 10% of the
//! total or more with what to change, for `jocasta usage` and the weekly brief.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::DateTime;
use serde_json::Value;

use crate::frontier::server::boss::boss_home;
use crate::frontier::server::context_weight::{ContextWeight, context_weight, own_prompt_tokens, thousands};
use crate::frontier::server::sessions::{Clock, SessionIndex};
use crate::frontier::server::spend::spender_of;
use crate::kernel::context::ServiceContext;
use crate::kernel::ledger::{
	OMP_PRICING, RequestRow, SessionRecord, cache_misses, omp_model_cost, thread_session_records,
};
use crate::kernel::limit_wait::is_limit_stop;
use crate::shared::install::shipped_config_dir;
use crate::shared::omp_session::transcripts_of;

/// A part is advised on at this share of the total or more.
pub const ADVICE_SHARE: f64 = 0.10;
/// A request above this many tokens of context counts as large.
pub const LARGE_CONTEXT_TOKENS: u64 = 200_000;
const DAY_MS: i64 = 86_400_000;

/// A window's spend and its parts, in dollars; the parts overlap.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spend {
	pub total: f64,
	pub requests: u64,
	/// Cache read over all input tokens, 0..1.
	pub cache_read_share: f64,
	/// The tokens the share is of: cache read, and input, cache read and cache write together.
	pub cache_read_tokens: u64,
	pub context_tokens: u64,
	pub subagents: f64,
	pub advisor: f64,
	pub large_context: f64,
	/// What the cold-cache wakes cost above a warm read.
	pub cold_cache: f64,
	pub cold_wakes: u64,
	pub limit_stops: u64,
	/// Each project's dollars per token of cached context over its requests in the window: what one more token of its
	/// context files cost.
	pub read_per_token: BTreeMap<String, f64>,
}

impl Spend {
	/// Adds `part`'s spend to this one's.
	pub fn absorb(&mut self, part: Spend) {
		self.total += part.total;
		self.requests += part.requests;
		self.cache_read_tokens += part.cache_read_tokens;
		self.context_tokens += part.context_tokens;
		if self.context_tokens > 0 {
			self.cache_read_share = self.cache_read_tokens as f64 / self.context_tokens as f64;
		}
		self.subagents += part.subagents;
		self.advisor += part.advisor;
		self.large_context += part.large_context;
		self.cold_cache += part.cold_cache;
		self.cold_wakes += part.cold_wakes;
		self.limit_stops += part.limit_stops;
		for (project, per_token) in part.read_per_token {
			*self.read_per_token.entry(project).or_default() += per_token;
		}
	}
}

/// One row of advice: its share of the total, its dollars, and the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Advice {
	pub share: f64,
	pub usd: f64,
	pub text: String,
}

fn is_advisor(agent: &str) -> bool {
	agent == "__advisor" || agent.ends_with("/__advisor")
}

fn in_window(row: &RequestRow, from_ms: i64, to_ms: i64) -> bool {
	row.at.is_some_and(|at| (from_ms..to_ms).contains(&at))
}

/// The spend of `records`' request rows from `from_ms` to before `to_ms`.
pub fn spend_of(records: &[SessionRecord], from_ms: i64, to_ms: i64) -> Spend {
	let mut spend = Spend::default();
	let (mut read, mut all) = (0_u64, 0_u64);
	for record in records {
		for row in record.requests.iter().filter(|row| in_window(row, from_ms, to_ms)) {
			let cost = row.cost.unwrap_or(0.0);
			spend.total += cost;
			spend.requests += 1;
			read += row.cache_read;
			let context = row.input + row.cache_read + row.cache_write;
			all += context;
			if is_advisor(&row.agent) {
				spend.advisor += cost;
			} else if row.agent != "main" {
				spend.subagents += cost;
			}
			if context > LARGE_CONTEXT_TOKENS {
				spend.large_context += cost;
			}
		}
		for row in cache_misses(record).into_iter().filter(|row| in_window(row, from_ms, to_ms)) {
			let Some(rate) = omp_model_cost(row.provider.as_deref(), &row.model) else { continue };
			spend.cold_cache += row.cache_write as f64 * (rate.cache_write - rate.cache_read) / 1_000_000.0;
			spend.cold_wakes += 1;
		}
	}
	if all > 0 {
		spend.cache_read_share = read as f64 / all as f64;
	}
	(spend.cache_read_tokens, spend.context_tokens) = (read, all);
	spend
}

/// Dollars per token of cached context over `records`' requests in the window: the cache-read price of each.
pub fn read_per_token(records: &[SessionRecord], from_ms: i64, to_ms: i64) -> f64 {
	records
		.iter()
		.flat_map(|record| record.requests.iter())
		.filter(|row| in_window(row, from_ms, to_ms))
		.filter_map(|row| omp_model_cost(row.provider.as_deref(), &row.model))
		.map(|rate| rate.cache_read / 1_000_000.0)
		.sum()
}

fn percent(share: f64) -> String {
	format!("{:.0}%", share * 100.0)
}

/// One row per part at [`ADVICE_SHARE`] of the total or more, and per project whose context files cost that much,
/// largest first.
pub fn advice(spend: &Spend, context: &[ContextWeight]) -> Vec<Advice> {
	if spend.total <= 0.0 {
		return Vec::new();
	}
	let head = |usd: f64| format!("{} (${usd:.2})", percent(usd / spend.total));
	let wakes = spend.cold_wakes;
	let mut rows: Vec<(f64, String)> = vec![
		(
			spend.subagents,
			format!(
				"Subagents: {}. Brief fewer of them, or give the task role a smaller model (modelRoles.task).",
				head(spend.subagents)
			),
		),
		(
			spend.advisor,
			format!(
				"The advisor: {}. A lighter modelRoles.advisor or advisor.enabled: false cuts it.",
				head(spend.advisor)
			),
		),
		(
			spend.large_context,
			format!(
				"Requests above {}k tokens: {}. Hand off earlier: compaction.thresholdTokens (now 200000).",
				LARGE_CONTEXT_TOKENS / 1000,
				head(spend.large_context)
			),
		),
		(
			spend.cold_cache,
			format!(
				"Cold-cache wakes: {} above a warm read, {wakes} wakes after more than 5 minutes. Send the next step sooner, or let the thread hand off and sleep.",
				head(spend.cold_cache)
			),
		),
	];
	for weight in context.iter().filter(|weight| weight.tokens > 0) {
		let usd = weight.tokens as f64 * spend.read_per_token.get(&weight.project).copied().unwrap_or(0.0);
		let files: Vec<&str> = weight.files.iter().map(|(name, _)| name.as_str()).collect();
		rows.push((
			usd,
			format!(
				"{}/{}: about {} tokens in every request, {}. Move what only some tasks need into a skill.",
				weight.project,
				files.join(", "),
				thousands(weight.tokens),
				head(usd)
			),
		));
	}
	let mut advice: Vec<Advice> = rows
		.into_iter()
		.filter(|(usd, _)| *usd / spend.total >= ADVICE_SHARE - 1e-9)
		.map(|(usd, text)| Advice { share: usd / spend.total, usd, text })
		.collect();
	advice.sort_by(|a, b| b.usd.total_cmp(&a.usd));
	advice
}

/// `jocasta usage`'s text; `own` is Jocasta's own prompt parts in tokens (threads, the boss).
pub fn usage_text(days: u32, spend: &Spend, advice: &[Advice], context: &[ContextWeight], own: (u64, u64)) -> String {
	let mut lines = vec![format!(
		"Spend, last {days} day{}: ${:.2} in {} requests · cache read {}",
		if days == 1 { "" } else { "s" },
		spend.total,
		thousands(spend.requests),
		percent(spend.cache_read_share)
	)];
	if advice.is_empty() {
		lines.push("Nothing took 10% of the spend or more.".to_owned());
	} else {
		lines.push("Where it went (10% or more; the rows overlap):".to_owned());
		lines.extend(advice.iter().map(|row| format!("  {:>3}  ${:.2}  {}", percent(row.share), row.usd, row.text)));
	}
	lines.push("Context files:".to_owned());
	lines.extend(context.iter().filter(|weight| !weight.files.is_empty()).map(|w| format!("  {}", w.usage_line())));
	lines.push(format!(
		"  Jocasta's own: threads about {} (ponytail.md), the boss about {} (boss-manual.md)",
		thousands(own.0),
		thousands(own.1)
	));
	lines.push(format!("Limit stops: {}", spend.limit_stops));
	lines.join("\n")
}

/// The provider's rate-limit stops (0769) among the assistant entries of `session_file` and its transcripts (subagents,
/// the advisor, forks: the files the spend is read from) timed from `from_ms` to before `to_ms`. A fork carries its
/// parent's entries, so a stop counts once by its time.
pub fn limit_stops_in(session_file: &Path, from_ms: i64, to_ms: i64) -> u64 {
	let mut stops = HashSet::new();
	for path in std::iter::once(session_file.to_path_buf()).chain(transcripts_of(session_file)) {
		let Ok(file) = File::open(&path) else { continue };
		for line in BufReader::new(file).lines().map_while(std::result::Result::ok) {
			if !line.contains("rate_limit_error") && !line.contains("\"errorMessage\":\"429 ") {
				continue;
			}
			let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
			let at = entry
				.get("timestamp")
				.and_then(Value::as_str)
				.and_then(|text| DateTime::parse_from_rfc3339(text).ok())
				.map(|at| at.timestamp_millis());
			let Some(message) =
				entry.get("message").filter(|m| m.get("role").and_then(Value::as_str) == Some("assistant"))
			else {
				continue;
			};
			let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default();
			if let Some(at) = at.filter(|at| (from_ms..to_ms).contains(at))
				&& is_limit_stop(text("stopReason"), text("errorMessage"))
			{
				stops.insert(at);
			}
		}
	}
	stops.len() as u64
}

/// The last `days` days to `now`: the spend of every omp session under the service's sessions folder, by project for
/// the context files' share, and the context files of his projects.
pub async fn window_spend(c: &Arc<ServiceContext>, days: u32, now: i64) -> (Spend, Vec<ContextWeight>) {
	let from = now - i64::from(days) * DAY_MS;
	let sessions_dir = c.sessions.lock().await.dir.clone();
	let projects = c.places.listed();
	let mains: Vec<(String, PathBuf)> = projects.iter().map(|p| (p.name.clone(), p.main_path.clone())).collect();
	let clock: Clock = Arc::new(move || now);
	let mut index = SessionIndex::with_horizon(sessions_dir, i64::from(days), clock);
	let files: Vec<(PathBuf, Option<String>)> = index
		.list(from)
		.into_iter()
		.map(|session| {
			let project = spender_of(&session.cwd, &boss_home(), &mains).project().map(str::to_owned);
			(session.file, project)
		})
		.collect();
	let mut spend = tokio::task::spawn_blocking(move || {
		let mut spend = Spend::default();
		for (file, project) in files {
			let records = thread_session_records(std::slice::from_ref(&file), &OMP_PRICING);
			let mut part = spend_of(&records, from, now + 1);
			part.limit_stops = limit_stops_in(&file, from, now + 1);
			if let Some(project) = project {
				part.read_per_token.insert(project, read_per_token(&records, from, now + 1));
			}
			spend.absorb(part);
		}
		spend
	})
	.await
	.unwrap_or_default();
	let context: Vec<ContextWeight> = projects.iter().map(context_weight).collect();
	spend.read_per_token.retain(|_, per_token| *per_token > 0.0);
	(spend, context)
}

/// `jocasta usage --days <days>` (0770).
pub async fn usage_report(c: &Arc<ServiceContext>, days: u32) -> String {
	let (spend, context) = window_spend(c, days, c.day.now_ms()).await;
	let rows = advice(&spend, &context);
	usage_text(days, &spend, &rows, &context, own_prompt_tokens(&shipped_config_dir(None)))
}

#[cfg(test)]
#[path = "advice_tests.rs"]
mod tests;
