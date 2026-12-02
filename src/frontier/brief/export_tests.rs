//! Tests of `export.rs` (0737).

use serde_json::json;

use super::*;
use crate::shared::testing::temp_jocasta;

const STORED: &str = "stored-token-0123456789";

/// A GitHub token's shape, built here so no literal key sits in the file.
fn key() -> String {
	format!("ghp_{}", "a1B2".repeat(9))
}

/// A brief with every kind of section, a secret in several of them and markup in the text.
fn everything() -> Brief {
	let key = key();
	let anchor = json!({"file": "src/a.rs", "line": 3, "quote": "let a = 1;"});
	serde_json::from_value(json!({
		"id": "thread-ab12", "kind": "thread", "title": "Add <export>", "subtitle": "acme-api", "generated_at_ms": 1_700_000_000_000_i64,
		"sections": [
			{"type": "text", "heading": "Why", "body": format!("Because <b>it</b> & more. key {key}")},
			{"type": "facts", "rows": [{"label": "Branch", "value": "jocasta/ab12", "url": "https://example.org/pr/1"}, {"label": "Link", "value": "x", "url": "javascript:alert(1)"}]},
			{"type": "checks", "rows": [{"command": "mise run quick", "exit": 0, "ms": 1400}, {"command": "mise run verify", "exit": 1, "ms": 90}, {"command": "mise run test", "exit": null, "ms": 0}]},
			{"type": "flow", "nodes": [
				{"id": "a", "label": "Start", "state": "done", "layer": 0, "order": 0},
				{"id": "b", "label": "Review", "state": "active", "layer": 1, "order": 0, "detail": "round 1"}],
			 "edges": [{"from": "a", "to": "b", "label": "then"}]},
			{"type": "map", "groups": [{"label": "src", "items": [{"id": "m1", "label": "a.rs", "added": 3, "removed": 1}, {"id": "m2", "label": "b.rs", "added": 0, "removed": 2}]}], "links": [{"a": "m1", "b": "m2"}]},
			{"type": "diff", "files": [{"path": "src/a.rs", "hunks": [{"header": "@@ -1 +1 @@", "lines": [
				{"kind": "-", "old": 1, "text": "let a = 1;"},
				{"kind": "+", "new": 1, "text": format!("let key = \"{key}\"; // <script>")},
				{"kind": " ", "old": 2, "new": 2, "text": format!("token {STORED}")}]}]}]},
			{"type": "cards", "cards": [{"id": "c1", "severity": "P1", "file": "src/a.rs", "line": 3, "quote": "let a = 1;", "text": "Looks wrong", "verdict": "post", "proof": {"sha": "abc", "ok": true},
				"ran": {"run": "cargo test", "expect": "fails", "exit": 101, "tail": "boom"}}]},
			{"type": "works", "rows": [{"label": "Does it start", "state": "passed", "ms": 200, "tail": "ok", "screenshots": ["one.png", "two.png"]}, {"label": "Does it stop", "state": "failed"}, {"label": "Third", "state": "not_run"}]},
			{"type": "system", "nodes": [{"id": "s1", "label": "Service", "mark": "added", "anchor": anchor, "layer": 0, "order": 0}, {"id": "s2", "label": "Shell", "mark": "kept", "anchor": anchor, "layer": 1, "order": 0}],
			 "edges": [{"from": "s1", "to": "s2", "mark": "added"}], "brings": [{"text": "A page", "anchor": anchor}], "takes": [{"text": "A flag"}]},
			{"type": "verdict", "summary": "Fine", "submitted": {"verdict": "approve", "url": "https://example.org/r/1", "at_ms": 1_700_000_000_000_i64}},
			{"type": "list", "heading": "Next", "rows": [{"text": "One", "url": "https://example.org"}, {"text": "Two", "note": "later"}]},
			{"type": "timeline", "rows": [{"at_ms": 1_700_000_000_000_i64, "text": "turn 1 · 2 files", "turn": {"n": 1, "files": ["a.rs +1 −0"]}}]}
		]
	}))
	.expect("a brief with every section")
}

fn secrets() -> Vec<String> {
	vec![STORED.to_owned()]
}

#[test]
fn every_kind_of_section_is_drawn_and_markup_is_escaped_0737() {
	let page = html(&everything(), &secrets());
	for wanted in [
		"<title>Add &lt;export&gt;</title>",
		"<h2>Why</h2>",
		"Because &lt;b&gt;it&lt;/b&gt; &amp; more.",
		"<th>Branch</th>",
		"<a href=\"https://example.org/pr/1\">jocasta/ab12</a>",
		"failed (exit 1)",
		"didn't run",
		"<b>Start</b>",
		"round 1",
		"Start → Review",
		"+3",
		"a.rs ↔ b.rs",
		"@@ -1 +1 @@",
		"class=\"add\"",
		"class=\"del\"",
		"Looks wrong",
		"cargo test",
		"2 screenshots not included",
		"Does it stop",
		"<h3>Brings</h3>",
		"<h3>Takes away</h3>",
		"src/a.rs:3",
		"<span class=\"badge\">approve</span>",
		"<h2>Next</h2>",
		"turn 1 · 2 files",
		"a.rs +1 −0",
		"Exported from Jocasta · thread-ab12",
	] {
		assert!(page.contains(wanted), "{wanted} is missing:\n{page}");
	}
	assert!(!page.contains("<b>it</b>"));
	assert!(!page.contains("href=\"javascript"), "only http and https are links");
}

#[test]
fn a_secret_in_a_text_or_a_diff_comes_out_as_secret_and_the_page_has_no_script_0737() {
	let page = html(&everything(), &secrets());
	assert!(!page.contains(&key()), "{page}");
	assert!(!page.contains(STORED), "{page}");
	assert!(page.matches("[secret]").count() >= 3, "{page}");
	assert!(!page.to_lowercase().contains("<script"), "{page}");
	assert!(page.contains("&lt;script&gt;"));
	assert!(page.contains("default-src 'none'"));
}

#[test]
fn the_page_uses_the_palettes_colours_0737() {
	let page = html(&everything(), &[]);
	assert!(page.contains("background:#1a1b26"), "Tokyo Night's bg-0");
	assert!(page.contains("#7aa2f7"));
}

#[test]
fn a_brief_is_written_to_the_exports_folder_by_default_and_to_out_when_given_0737() {
	let j = temp_jocasta();
	store::save(&everything()).unwrap();
	let path = export("thread-ab12", None, &secrets(), Format::Html).unwrap();
	assert_eq!(path, std::path::absolute(export_dir().join("thread-ab12.html")).unwrap());
	let text = std::fs::read_to_string(&path).unwrap();
	assert!(text.starts_with("<!doctype html>") && !text.contains(&key()));
	let elsewhere = j.root().join("mine").join("page.html");
	let path = export("thread-ab12", Some(&elsewhere.to_string_lossy()), &secrets(), Format::Html).unwrap();
	assert_eq!(path, elsewhere);
	assert!(elsewhere.is_file());
}

#[test]
fn an_unknown_or_malformed_id_is_an_error_with_exit_1_and_writes_nothing_0737() {
	let _j = temp_jocasta();
	for id in ["thread-nope", "../x", ""] {
		let Err(Error::User { message, exit_code }) = export(id, None, &[], Format::Html) else {
			panic!("{id}: no refusal")
		};
		assert_eq!((exit_code, message.as_str()), (1, format!("no brief {id} is stored.").as_str()));
	}
	assert!(!export_dir().exists());
}
