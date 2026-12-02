//! Tests of `markdown.rs` (0760).

use serde_json::json;

use super::*;
use crate::frontier::brief::export::{Format, export, export_dir};
use crate::frontier::brief::store;
use crate::shared::errors::Error;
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
		"id": "thread-ab12", "kind": "thread", "title": "Add <export> *now*", "subtitle": "acme-api", "generated_at_ms": 1_700_000_000_000_i64,
		"sections": [
			{"type": "text", "heading": "Why", "body": format!("Because <b>it</b> & [more](javascript:x). key {key}\n\n# not a heading")},
			{"type": "facts", "rows": [{"label": "Branch", "value": "jocasta/ab12", "url": "https://example.org/pr/1"}, {"label": "Pipe | cell", "value": "x", "url": "javascript:alert(1)"}]},
			{"type": "checks", "rows": [{"command": "mise run quick", "exit": 0, "ms": 1400}, {"command": "mise run verify", "exit": 1, "ms": 90}]},
			{"type": "flow", "nodes": [
				{"id": "a", "label": "Start", "state": "done", "layer": 0, "order": 0},
				{"id": "b", "label": "Review", "state": "active", "layer": 1, "order": 0, "detail": "round 1"}],
			 "edges": [{"from": "a", "to": "b", "label": "then"}]},
			{"type": "map", "groups": [{"label": "src", "items": [{"id": "m1", "label": "a.rs", "added": 3, "removed": 1}, {"id": "m2", "label": "b.rs", "added": 0, "removed": 2}]}], "links": [{"a": "m1", "b": "m2"}]},
			{"type": "diff", "files": [{"path": "src/a.rs", "hunks": [{"header": "@@ -1 +1 @@", "lines": [
				{"kind": "-", "old": 1, "text": "let a = 1;"},
				{"kind": "+", "new": 1, "text": format!("let key = \"{key}\"; // ``` <script>")},
				{"kind": " ", "old": 2, "new": 2, "text": format!("token {STORED}")}]}]}]},
			{"type": "cards", "cards": [{"id": "c1", "severity": "P1", "file": "src/a.rs", "line": 3, "quote": "let a = 1;", "text": "Looks wrong", "verdict": "post", "proof": {"sha": "abc", "ok": true},
				"ran": {"run": "cargo test", "expect": "fails", "exit": 101, "tail": "boom"}}]},
			{"type": "works", "rows": [{"label": "Does it start", "state": "passed", "ms": 200, "tail": "ok", "screenshots": ["one.png", "two.png"]}, {"label": "Does it stop", "state": "failed"}]},
			{"type": "system", "nodes": [{"id": "s1", "label": "Service", "mark": "added", "anchor": anchor, "layer": 0, "order": 0}],
			 "edges": [], "brings": [{"text": "A page", "anchor": anchor}], "takes": [{"text": "A flag"}]},
			{"type": "verdict", "summary": "Fine", "submitted": {"verdict": "approve", "url": "https://example.org/r/1", "at_ms": 1_700_000_000_000_i64}},
			{"type": "list", "heading": "Next", "rows": [{"text": "One", "url": "https://example.org/a b"}, {"text": "- Two", "note": "later"}]},
			{"type": "timeline", "rows": [{"at_ms": 1_700_000_000_000_i64, "text": "turn 1 · 2 files", "turn": {"n": 1, "files": ["a.rs +1 −0"]}}]}
		]
	}))
	.expect("a brief with every section")
}

#[test]
fn every_kind_of_section_is_written_0760() {
	let page = markdown(&everything(), &[STORED.to_owned()]);
	for wanted in [
		"# Add &lt;export&gt; \\*now\\*\n",
		"## Why\n",
		"| Branch | [jocasta/ab12](https://example.org/pr/1) |",
		"| Pipe \\| cell | x |",
		"| mise run verify | failed (exit 1) | 90 ms |",
		"  - **Review** · active · round 1",
		"- Start → Review (then)",
		"  - a.rs +3 −1",
		"- a.rs ↔ b.rs",
		"**src/a.rs**",
		"```diff\n@@ -1 +1 @@\n-let a = 1;\n",
		"### P1 · ",
		"Ran `cargo test`, expected fails: exit 101",
		"- **Does it start** passed · 200 ms",
		"_2 screenshots not included in this file._",
		"### Brings",
		"**approve** · [https://example.org/r/1](https://example.org/r/1)",
		"- [One](https://example.org/a%20b)",
		"- \\- Two · _later_",
		"  - `a.rs +1 −0`",
		"_Exported from Jocasta · thread-ab12_",
	] {
		assert!(page.contains(wanted), "{wanted:?} is missing:\n{page}");
	}
}

#[test]
fn nothing_in_a_string_acts_as_markdown_or_html_0760() {
	let page = markdown(&everything(), &[]);
	assert!(page.contains("Because &lt;b&gt;it&lt;/b&gt; &amp; \\[more\\](javascript:x)."), "{page}");
	assert!(page.contains("\\# not a heading"), "{page}");
	assert!(!page.contains("(javascript:alert"), "only http and https are links: {page}");
	// The diff's line holds three backticks: its fence is longer, so the line can't close it.
	assert!(page.contains("````diff\n"), "{page}");
	// Markup stays as written only inside a fence, where a renderer shows it as text.
	for line in page.lines().filter(|line| line.contains("<script")) {
		assert!(line.starts_with("+let key"), "{line:?} is outside the diff's fence");
	}
}

#[test]
fn a_secret_in_a_text_a_diff_or_a_cell_comes_out_as_secret_0760() {
	let page = markdown(&everything(), &[STORED.to_owned()]);
	assert!(!page.contains(&key()), "{page}");
	assert!(!page.contains(STORED), "{page}");
	// In prose the mark's brackets are escaped (`\[secret\]`); in a fence they stay as they are.
	assert!(page.matches("secret").count() >= 3, "{page}");
}

#[test]
fn md_writes_to_the_exports_folder_as_id_md_and_to_out_when_given_0760() {
	let j = temp_jocasta();
	store::save(&everything()).unwrap();
	let path = export("thread-ab12", None, &[STORED.to_owned()], Format::Markdown).unwrap();
	assert_eq!(path, std::path::absolute(export_dir().join("thread-ab12.md")).unwrap());
	let text = std::fs::read_to_string(&path).unwrap();
	assert!(text.starts_with("# Add") && !text.contains(&key()), "{text}");
	let elsewhere = j.root().join("notes").join("brief.md");
	assert_eq!(export("thread-ab12", Some(&elsewhere.to_string_lossy()), &[], Format::Markdown).unwrap(), elsewhere);
	assert!(std::fs::read_to_string(&elsewhere).unwrap().starts_with("# Add"));
	let Err(Error::User { message, exit_code }) = export("thread-none", None, &[], Format::Markdown) else {
		panic!("no refusal")
	};
	assert_eq!((exit_code, message.as_str()), (1, "no brief thread-none is stored."));
}
