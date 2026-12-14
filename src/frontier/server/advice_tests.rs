use super::*;
use crate::kernel::ledger::LedgerHarness;

fn row(agent: &str, at: i64, cost: f64, tokens: u64) -> RequestRow {
	RequestRow {
		session: "s".to_owned(),
		agent: agent.to_owned(),
		at: Some(at),
		provider: Some("anthropic".to_owned()),
		model: "claude-test".to_owned(),
		input: tokens / 10,
		cache_read: tokens - tokens / 10,
		cache_write: 0,
		cache_write_1h: 0,
		output: 100,
		purpose: None,
		cost: Some(cost),
	}
}

fn record(requests: Vec<RequestRow>) -> SessionRecord {
	SessionRecord {
		harness: LedgerHarness::Omp,
		session: "s".to_owned(),
		agent: "main".to_owned(),
		parent_session: None,
		started_at: None,
		requests,
		tools: Vec::new(),
		touched: Vec::new(),
		compactions: Vec::new(),
	}
}

fn four(advisor: f64) -> Vec<SessionRecord> {
	vec![record(vec![
		row("main", 10, 4.0, 150_000),
		row("main", 20, 6.0, 250_000),
		row("task/a", 30, 8.0, 50_000),
		row("main/__advisor", 40, advisor, 50_000),
	])]
}

#[test]
fn the_spend_splits_into_subagents_the_advisor_and_large_requests_in_the_window() {
	let spend = spend_of(&four(2.0), 0, 100);
	assert_eq!((spend.total, spend.subagents, spend.advisor, spend.large_context), (20.0, 8.0, 2.0, 6.0));
	assert_eq!(spend.requests, 4);
	assert_eq!(spend_of(&four(2.0), 15, 35).total, 14.0);
}

#[test]
fn advice_holds_the_parts_at_ten_percent_or_more_largest_first() {
	let shares: Vec<String> =
		advice(&spend_of(&four(2.0), 0, 100), &[]).iter().map(|row| format!("{:.0}", row.share * 100.0)).collect();
	assert_eq!(shares, ["40", "30", "10"]);
	let rows = advice(&spend_of(&four(1.0), 0, 100), &[]);
	assert_eq!(rows.len(), 2);
	assert!(rows[0].text.starts_with("Subagents: 42% ($8.00). Brief fewer"), "{}", rows[0].text);
}

#[test]
fn a_context_file_is_a_row_when_its_reads_take_ten_percent() {
	let spend = Spend { total: 10.0, read_per_token: [("acme-api".to_owned(), 0.001)].into(), ..Spend::default() };
	let weight =
		ContextWeight { project: "acme-api".to_owned(), files: vec![("AGENTS.md".to_owned(), 1_000)], tokens: 1_000 };
	let rows = advice(&spend, std::slice::from_ref(&weight));
	assert_eq!(rows.len(), 1);
	assert_eq!(
		rows[0].text,
		"acme-api/AGENTS.md: about 1,000 tokens in every request, 10% ($1.00). Move what only some tasks need into a skill."
	);
	let text = usage_text(7, &spend, &[], &[weight], (750, 2_650));
	assert!(text.contains("Nothing took 10% of the spend or more."), "{text}");
	assert!(text.contains("  Jocasta's own: threads about 750 (ponytail.md), the boss about 2,650 (boss-manual.md)"));
	assert!(text.starts_with("Spend, last 7 days: $10.00 in 0 requests"), "{text}");
}

#[test]
fn limit_stops_count_a_subagents_stop_and_a_forks_copy_once() {
	let stop = |at: &str| {
		format!(
			r#"{{"type":"message","timestamp":"{at}","message":{{"role":"assistant","stopReason":"error","errorMessage":"429 {{\"type\":\"error\",\"error\":{{\"type\":\"rate_limit_error\",\"message\":\"This request would exceed your account's rate limit.\"}}}}"}}}}"#
		)
	};
	let other = r#"{"type":"message","timestamp":"2026-12-10T10:30:00.000Z","message":{"role":"assistant","stopReason":"error","errorMessage":"Connection error."}}"#;
	let dir = crate::shared::testing::temp_dir("limit-stops");
	let session = dir.path().join("2026-12-10T10-00-00-000Z_s.jsonl");
	std::fs::write(&session, [stop("2026-12-10T10:10:00.000Z"), other.to_owned()].join("\n")).unwrap();
	let nested = dir.path().join("2026-12-10T10-00-00-000Z_s");
	std::fs::create_dir_all(&nested).unwrap();
	std::fs::write(nested.join("Reviewer.jsonl"), stop("2026-12-10T10:20:00.000Z")).unwrap();
	std::fs::write(
		nested.join("fork.jsonl"),
		[stop("2026-12-10T10:10:00.000Z"), stop("2026-12-01T09:00:00.000Z")].join("\n"),
	)
	.unwrap();
	let ms = |at: &str| DateTime::parse_from_rfc3339(at).unwrap().timestamp_millis();
	assert_eq!(limit_stops_in(&session, ms("2026-12-07T00:00:00Z"), ms("2026-12-14T00:00:00Z")), 2);
}
