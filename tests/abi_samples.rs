//! The written interface (0739): `tests/abi-samples/` holds one sample of each format ultron and other tools read,
//! made here from the product's own serializers (or, for a file Jocasta only reads, checked against its reader). A
//! sample that differs from what the code writes now fails the test with the file's name; `JOCASTA_ABI_ACCEPT=1`
//! rewrites the samples instead. A second test holds `docs/abi.md` section 5's tool table to `tools_for`.

use std::path::{Path, PathBuf};

use jocasta::frontier::brief::spec;
use jocasta::frontier::protocol::{
	Board, BoardRow, ChecksLoad, PrCi, PrFacts, QuotaSpan, QuotaWindow, ThreadState, ToastLevel, ToastReason, Versioned,
};
use jocasta::frontier::server::events::{NotificationLine, Toast};
use jocasta::frontier::server::status::{StatusDocument, StatusFront, StatusThread};
use jocasta::frontier::tui::{TOKYO_NIGHT, font_family, load_palette, palette};
use jocasta::kernel::bridge::Role;
use jocasta::kernel::journal::{About, journal_line};
use jocasta::kernel::tool_specs::tools_for;
use jocasta::shared::platform;
use serde_json::{Value, json};

/// A fixed moment, so the samples don't change from run to run.
const AT: i64 = 1_764_590_400_000;

fn samples() -> PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("abi-samples")
}

fn pretty(value: &impl serde::Serialize) -> String {
	format!("{}\n", serde_json::to_string_pretty(value).unwrap())
}

fn lines(values: &[String]) -> String {
	values.iter().map(|line| format!("{line}\n")).collect()
}

/// `notifications.jsonl`: one line per class, from the toasts the service raises and a board phase line.
fn notifications() -> String {
	let allow = Toast::new(ToastReason::Blocked, ToastLevel::Warning, "Jocasta asks — Push acme/main?").approval();
	let plan = Toast { pane_id: Some("p-2".to_owned()), ..allow.clone() };
	let question = Toast {
		pane_id: Some("p-1".to_owned()),
		..Toast::new(ToastReason::Blocked, ToastLevel::Warning, "acme/Readme line — awaiting you")
	};
	let done = Toast::new(ToastReason::Done, ToastLevel::Info, "acme/Readme line — done");
	let failed = Toast::new(ToastReason::Failed, ToastLevel::Warning, "Stop: acme/Readme line isn't working");
	let event = Toast::new(ToastReason::Event, ToastLevel::Warning, "Pipeline red — web on main");
	let line = |line: NotificationLine<'_>| serde_json::to_string(&line).unwrap();
	lines(&[
		line(NotificationLine::toast(&allow, AT, ("Jocasta asks", "Push acme/main?"), "shown")),
		line(NotificationLine::toast(&plan, AT + 1, ("acme/Readme line", "plan ready, awaiting you"), "shown")),
		line(NotificationLine::toast(&question, AT + 2, ("acme/Readme line", "awaiting you"), "no_foreground_client")),
		line(NotificationLine::toast(&done, AT + 3, ("acme/Readme line", "done"), "shown")),
		line(NotificationLine::toast(&failed, AT + 4, ("Jocasta", "Stop: acme/Readme line isn't working"), "repeat")),
		line(NotificationLine::toast(&event, AT + 5, ("Pipeline red", "web on main"), "error")),
		line(NotificationLine::phase(AT + 6, "p-1", "acme/Readme line: review · $1.20")),
	])
}

/// `status --json`.
fn status() -> String {
	let threads = vec![
		StatusThread {
			project: "acme".to_owned(),
			title: "Readme line".to_owned(),
			state: ThreadState::Blocked,
			needs_you: true,
		},
		StatusThread {
			project: "client-a".to_owned(),
			title: "Retry the upload".to_owned(),
			state: ThreadState::Working,
			needs_you: false,
		},
	];
	let document = StatusDocument {
		running: true,
		version: "0.3.0",
		needs_you: 1,
		blocked: 1,
		underway: 1,
		spend_today: 4.5,
		budget_day: Some(40.0),
		quota: vec![
			QuotaWindow {
				window: QuotaSpan::FiveHours,
				used: 0.42,
				resets_at: Some("2026-12-14T15:00:00Z".to_owned()),
			},
			QuotaWindow { window: QuotaSpan::SevenDays, used: 0.18, resets_at: None },
		],
		threads,
		front: StatusFront { project: Some("acme".to_owned()), thread: Some("Readme line".to_owned()) },
	};
	pretty(&Versioned::new(&document))
}

/// `board json`.
fn board() -> String {
	let row = BoardRow {
		pane_id: "p-1".to_owned(),
		project: "acme".to_owned(),
		title: "Readme line".to_owned(),
		phase: "review".to_owned(),
		line: "done and reviewed: 2 notes".to_owned(),
		since: AT,
		cost: Some(1.2),
		budget: Some(75.0),
		context: Some(48_000),
		check: Some(true),
		pr: Some(PrFacts { number: 12, ci: PrCi::Passing }),
		fence: Some("fenced".to_owned()),
		class: Some("logins · list".to_owned()),
		memory_gb: Some(0.4),
	};
	let board = Board {
		rows: vec![row],
		queued: vec!["client-a/Retry the upload waits for room".to_owned()],
		checks: ChecksLoad { running: 1, waiting: 0 },
		spend_today: Some(4.5),
	};
	pretty(&Versioned::new(&board))
}

/// The palette file ultron writes: every name it may set, and a font.
fn palette_file() -> Value {
	json!({
		"colors": {
			"bg-0": "#2e3440", "bg-1": "#3b4252", "bg-2": "#434c5e", "bg-3": "#4c566a",
			"fg": "#eceff4", "fg-2": "#e5e9f0", "fg-3": "#d8dee9", "comment": "#9aa3b5",
			"blue": "#81a1c1", "cyan": "#88c0d0", "yellow": "#ebcb8b", "red": "#bf616a",
			"green": "#a3be8c", "purple": "#b48ead", "orange": "#d08770"
		},
		"font": "JetBrains Mono"
	})
}

/// The device file (0748): ultron writes it; Jocasta reads it with `platform::parse`, which the sample passes through.
fn platform_file() -> Value {
	json!({
		"version": 1,
		"platform": "ultron",
		"platformVersion": "0.4.0",
		"devices": {
			"presence": { "command": ["ultron", "info", "--json"], "field": "presence" },
			"attention": { "command": ["ultron", "attention", "--raise"], "classes": ["approve", "question", "done", "info"] },
			"secrets": { "command": ["ultron", "secret"] },
			"bench": { "command": ["ultron", "bench"] },
			"cell": { "tool": "bwrap" },
			"scope": { "tool": "systemd-run" },
			"swap": { "compressed": true },
			"localModel": { "endpoint": "http://127.0.0.1:11434" },
			"phone": { "command": ["ultron", "phone"] }
		}
	})
}

/// A `show` spec with each section type a spec may give.
fn brief_spec() -> Value {
	json!({
		"title": "How the upload retries",
		"sections": [
			{ "type": "text", "heading": "Why", "body": "Uploads to example-org fail once a day." },
			{ "type": "facts", "rows": [{ "label": "Retries", "value": "3" }, { "label": "Issue", "value": "#12", "url": "https://example.org/issues/12" }] },
			{
				"type": "flow",
				"nodes": [
					{ "id": "a", "label": "Upload", "state": "done" },
					{ "id": "b", "label": "Retry", "group": "client", "state": "active", "detail": "backs off 2 s" }
				],
				"edges": [{ "from": "a", "to": "b", "label": "fails" }]
			},
			{
				"type": "map",
				"groups": [{ "label": "src", "items": [{ "id": "up", "label": "upload.rs", "added": 12, "removed": 3 }, { "id": "re", "label": "retry.rs", "added": 40, "removed": 0 }] }],
				"links": [{ "a": "up", "b": "re" }]
			},
			{
				"type": "diff",
				"files": [{ "path": "src/retry.rs", "hunks": [{ "header": "@@ -1,2 +1,3 @@", "lines": [
					{ "kind": " ", "old": 1, "new": 1, "text": "fn retry() {" },
					{ "kind": "+", "new": 2, "text": "    sleep(2);" },
					{ "kind": "-", "old": 2, "text": "    // none" }
				] }] }]
			},
			{ "type": "diff", "heading": "The thread's change", "thread": "client-a/Retry the upload" },
			{ "type": "list", "heading": "Read next", "rows": [{ "text": "The retry rule", "url": "https://example.org/retry", "note": "two pages" }] }
		]
	})
}

/// `journal.jsonl` ("journal 1"): a thread's lines from its start to its finish, and a project's. Lines about a thread
/// whose session is known point into it (`session`, `offset`); his answers are `waited` lines (0749).
fn journal() -> String {
	let thread = About { project: "acme", thread: Some("t-7") };
	let project = About::project("acme");
	let line = |at, kind, about, fields| journal_line(at, kind, about, fields).to_string();
	let session = "2026-12-01_0a1b2c3d.jsonl";
	lines(&[
		line(AT, "thread_started", thread, json!({ "heavy": false, "budget": 75 })),
		line(
			AT + 1,
			"gate",
			project,
			json!({ "depth": "quick", "command": "mise run quick", "exit": 0, "ms": 4200, "tree": "4b825dc6" }),
		),
		line(AT + 2, "plan_rejected", thread, json!({ "session": session, "offset": 18_204 })),
		line(AT + 3, "waited", thread, json!({ "ms": 95_000, "for": "plan", "session": session, "offset": 18_204 })),
		line(
			AT + 4,
			"turn",
			thread,
			json!({
				"n": 1, "tree": "4b825dc6", "base": "9fceb02d", "files": 2, "added": 14, "deleted": 3,
				"session": session, "offset": 52_377
			}),
		),
		// The provider's rate limit ended a turn; the thread went on once the 5h window reset (0769).
		line(
			AT + 5,
			"limited",
			thread,
			json!({ "tries": 1, "resets_at": AT + 3_600_000, "session": session, "offset": 52_377 }),
		),
		line(
			AT + 6,
			"resumed",
			thread,
			json!({ "waited_ms": 3_660_000, "tries": 1, "session": session, "offset": 52_377 }),
		),
		line(AT + 7, "report", thread, json!({ "outcome": "done", "session": session, "offset": 53_010 })),
		line(
			AT + 8,
			"review_ready",
			thread,
			json!({ "notes": 2, "blocking": 0, "session": session, "offset": 61_442 }),
		),
		line(
			AT + 9,
			"waited",
			thread,
			json!({ "ms": 1_260_000, "for": "review", "session": session, "offset": 61_442 }),
		),
		line(AT + 10, "finished", thread, json!({ "mode": "merge", "cost_usd": 1.2, "wall_ms": 900_000 })),
	])
}

/// Compares `text` with the sample `name`, or rewrites it under `JOCASTA_ABI_ACCEPT=1`; a difference is one problem.
fn sample(name: &str, text: &str, problems: &mut Vec<String>) {
	let path = samples().join(name);
	if std::env::var("JOCASTA_ABI_ACCEPT").is_ok_and(|value| value == "1") {
		std::fs::create_dir_all(samples()).unwrap();
		std::fs::write(&path, text).unwrap();
		return;
	}
	match std::fs::read_to_string(&path) {
		Ok(held) if held.replace("\r\n", "\n") == text => {}
		Ok(_) => problems.push(format!(
			"tests/abi-samples/{name} differs from what Jocasta writes now; a format only gains keys (docs/abi.md). If the change is meant, run with JOCASTA_ABI_ACCEPT=1 and update docs/abi.md."
		)),
		Err(error) => problems.push(format!("tests/abi-samples/{name}: {error}")),
	}
}

#[test]
fn every_sample_is_what_the_product_writes_and_reads_now() {
	// The input formats first: their readers take every field of the sample.
	let dir = jocasta::shared::testing::temp_dir("abi-palette");
	let palette_path = dir.path().join("palette.json");
	std::fs::write(&palette_path, pretty(&palette_file())).unwrap();
	load_palette(&palette_path);
	let read = *palette();
	let slots = |p: &jocasta::frontier::tui::Palette| {
		[
			p.bg0, p.bg1, p.bg2, p.bg3, p.fg, p.fg2, p.fg3, p.comment, p.blue, p.cyan, p.yellow, p.red, p.green,
			p.purple, p.orange,
		]
	};
	let unread: Vec<usize> = slots(&read)
		.iter()
		.zip(slots(&TOKYO_NIGHT))
		.enumerate()
		.filter(|(_, (a, b))| *a == b)
		.map(|(i, _)| i)
		.collect();
	assert!(unread.is_empty(), "palette.json: colours at {unread:?} weren't taken");
	assert_eq!(font_family(), Some("JetBrains Mono"));
	let Value::Object(given) = brief_spec() else { panic!("a spec is an object") };
	let spec = spec::read(&given).unwrap();
	assert_eq!(spec.sections.len(), 7);
	let read = platform::parse(&pretty(&platform_file())).expect("the sample is a device file Jocasta reads");
	assert_eq!(
		platform::line(Some(&read)),
		"platform: ultron 0.4.0 (presence, attention, secrets, bench, cell, scope, swap, localModel, phone)"
	);

	let mut problems = Vec::new();
	sample("notifications.jsonl", &notifications(), &mut problems);
	sample("status.json", &status(), &mut problems);
	sample("board.json", &board(), &mut problems);
	sample("palette.json", &pretty(&palette_file()), &mut problems);
	sample("platform.json", &pretty(&platform_file()), &mut problems);
	sample("brief-spec.json", &pretty(&brief_spec()), &mut problems);
	sample("journal.jsonl", &journal(), &mut problems);
	assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Section 5 of `docs/abi.md`, from its heading to the next `## ` heading.
fn bridge_section() -> String {
	let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs").join("abi.md")).unwrap();
	let start = text.find("\n## 5.").expect("docs/abi.md has a `## 5.` section");
	let rest = &text[start + 1..];
	rest[..rest[1..].find("\n## ").map_or(rest.len(), |end| end + 1)].to_owned()
}

#[test]
fn section_5_names_the_tools_each_role_gets() {
	let section = bridge_section();
	let mut problems = Vec::new();
	for (role, name) in [(Role::Boss, "boss"), (Role::Thread, "thread"), (Role::Project, "project")] {
		for (layer, word) in [(true, "on"), (false, "off")] {
			let row = section.lines().find(|line| {
				let cells: Vec<&str> = line.split('|').map(str::trim).collect();
				cells.len() > 3 && cells[1] == name && cells[2].split(", ").any(|said| said == word)
			});
			let Some(row) = row else {
				problems.push(format!("docs/abi.md section 5 has no tool row for {name} with the layer {word}"));
				continue;
			};
			let mut written: Vec<&str> = row.split('`').skip(1).step_by(2).collect();
			written.sort_unstable();
			let mut given: Vec<&str> = tools_for(role, layer).iter().map(|tool| tool.name).collect();
			given.sort_unstable();
			if written != given {
				problems.push(format!(
					"docs/abi.md section 5, {name} with the layer {word}: says {written:?}, tools_for gives {given:?}"
				));
			}
		}
	}
	assert!(problems.is_empty(), "{}", problems.join("\n"));
}
