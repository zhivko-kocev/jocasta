//! Tests of `new_to_codebase.rs` (0760).

use std::process::Command;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::frontier::server::thread_brief::parse_diff;
use crate::shared::testing::temp_dir;

#[test]
fn imports_are_read_by_language_and_local_ones_are_not_imports_0760() {
	let cases: [(Lang, &str, &[&str]); 22] = [
		(Lang::Rust, "use serde_json::{Value, json};", &["serde_json"]),
		(Lang::Rust, "    pub use ::tokio::sync;", &["tokio"]),
		(Lang::Rust, "extern crate libc;", &["libc"]),
		(Lang::Rust, "use crate::kernel::git;", &[]),
		(Lang::Rust, "use super::*;", &[]),
		(Lang::Rust, "let used = 1;", &[]),
		(Lang::Script, "import { z } from \"zod\";", &["zod"]),
		(Lang::Script, "import type { A } from '@acme/types/deep';", &["@acme/types"]),
		(Lang::Script, "import 'lodash/fp';", &["lodash"]),
		(Lang::Script, "export * from \"node:fs\";", &["node:fs"]),
		(Lang::Script, "const x = require(\"left-pad\");", &["left-pad"]),
		(Lang::Script, "const y = await import(\"chalk\");", &["chalk"]),
		(Lang::Script, "import { a } from \"./local\";", &[]),
		(Lang::Script, "export const from = 1;", &[]),
		(Lang::Python, "import numpy as np, os.path", &["numpy", "os"]),
		(Lang::Python, "from requests.adapters import HTTPAdapter", &["requests"]),
		(Lang::Python, "from . import sibling", &[]),
		(Lang::Python, "from .pkg import thing", &[]),
		(Lang::Go, "import \"net/http\"", &["net/http"]),
		(Lang::Go, "import yaml \"gopkg.in/yaml.v3\"", &["gopkg.in/yaml.v3"]),
		(Lang::Go, "\t_ \"github.com/acme/driver\" // side effects", &["github.com/acme/driver"]),
		(Lang::Go, "fmt.Println(\"hello\", x)", &[]),
	];
	for (lang, line, wanted) in cases {
		assert_eq!(imports_of(lang, line), wanted, "{lang:?}: {line}");
	}
	assert_eq!(Lang::of("src/a.tsx"), Some(Lang::Script));
	assert_eq!(Lang::of("README.md"), None);
}

const DIFF: &str = "\
diff --git a/src/main.go b/src/main.go
--- a/src/main.go
+++ b/src/main.go
@@ -1,3 +1,6 @@
 import (
 \t\"fmt\"
+\t\"github.com/acme/retry\"
 )
+
+var greeting = []string{
+\t\"hello\",
diff --git a/app.py b/app.py
--- a/app.py
+++ b/app.py
@@ -1 +1,3 @@
 import os
+import requests
+import os
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -10,2 +10,4 @@
 use std::io;
-use old_crate::x;
+use serde_json::Value;
+use std::fs;
";

#[test]
fn the_added_lines_imports_are_found_once_where_they_first_appear_0760() {
	let files = parse_diff(DIFF, 2_000);
	let found: Vec<(Lang, String, String, usize)> =
		added_imports(&files).into_iter().map(|import| (import.lang, import.name, import.file, import.line)).collect();
	assert_eq!(
		found,
		[
			(Lang::Go, "github.com/acme/retry".to_owned(), "src/main.go".to_owned(), 3),
			(Lang::Python, "requests".to_owned(), "app.py".to_owned(), 2),
			(Lang::Python, "os".to_owned(), "app.py".to_owned(), 3),
			(Lang::Rust, "serde_json".to_owned(), "src/lib.rs".to_owned(), 11),
			(Lang::Rust, "std".to_owned(), "src/lib.rs".to_owned(), 12),
		],
		"a Go string outside the import block and the removed line are not imports"
	);
}

#[test]
fn what_the_base_imports_is_read_from_git_grep_and_only_new_ones_are_listed_0760() {
	let grep = "abc123:src/main.go\0\t\"fmt\"\nabc123:app.py\0import os\nabc123:src/a.rs\0use std::io;\nabc123:docs/x.md\0import y\n";
	let base = base_imports(grep);
	assert!(base.contains(&(Lang::Go, "fmt".to_owned())));
	assert!(base.contains(&(Lang::Python, "os".to_owned())));
	assert!(base.contains(&(Lang::Rust, "std".to_owned())));
	assert_eq!(base.len(), 3, "a file of no read language adds nothing");
	let files = parse_diff(DIFF, 2_000);
	let explained =
		HashMap::from([("requests".to_owned(), ["HTTP for humans.".to_owned(), "Used to call APIs.".to_owned()])]);
	let deps = ["left-pad".to_owned(), "serde_json".to_owned()];
	let sections = sections(&deps, &files, &base, &explained);
	let Section::List { heading, rows } = &sections[0] else { panic!("{sections:?}") };
	assert_eq!(heading.as_deref(), Some(NEW));
	let shown: Vec<(&str, &str)> = rows.iter().map(|row| (row.text.as_str(), row.note.as_deref().unwrap())).collect();
	assert_eq!(
		shown,
		[
			("left-pad", "new dependency"),
			("serde_json", "new dependency"),
			("github.com/acme/retry", "new import · src/main.go:3"),
			("requests\nHTTP for humans.\nUsed to call APIs.", "new import · app.py:2"),
		]
	);
	let nothing = super::sections(
		&[],
		&parse_diff(DIFF, 2_000),
		&added_imports(&files).into_iter().map(|i| (i.lang, i.name)).collect(),
		&HashMap::new(),
	);
	let Section::List { rows, .. } = &nothing[0] else { panic!() };
	assert_eq!(rows[0].text, NOTHING_NEW);
}

#[test]
fn ten_lines_are_the_first_added_line_of_each_of_the_largest_hunks_0760() {
	let mut diff = String::from("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n");
	for hunk in 0..12_usize {
		let start = hunk * 100 + 1;
		let added = hunk + 1;
		diff.push_str(&format!("@@ -{start},0 +{start},{added} @@\n+\n"));
		for line in 1..added {
			diff.push_str(&format!("+let h{hunk}_{line} = {line};\n"));
		}
	}
	let rows = ten_lines(&parse_diff(&diff, 2_000));
	assert_eq!(rows.len(), 10);
	assert_eq!((rows[0].text.as_str(), rows[0].note.as_deref()), ("let h11_1 = 1;", Some("a.rs:1102")));
	assert_eq!(rows[9].text, "let h2_1 = 1;", "the two smallest are left out");
	assert!(rows.iter().all(|row| !row.text.is_empty()), "a blank added line is skipped");
}

#[test]
fn two_lines_take_the_first_two_lines_with_words_0760() {
	assert_eq!(
		two_lines("\n- A crate for JSON.\n\n* Used to read and write it.\nmore"),
		Some(["A crate for JSON.".to_owned(), "Used to read and write it.".to_owned()])
	);
	assert_eq!(two_lines("Only one line."), None);
	assert_eq!(api_base("http://127.0.0.1:11434/"), "http://127.0.0.1:11434/v1");
	assert_eq!(api_base("http://127.0.0.1:8080/v1"), "http://127.0.0.1:8080/v1");
}

/// A stand-in of an OpenAI-compatible local model: lists one model and answers every chat with `answer`; the request
/// bodies it got.
async fn stand_in(answer: &'static str) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
	let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
	let address = format!("http://{}", listener.local_addr().unwrap());
	let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
	let kept = seen.clone();
	tokio::spawn(async move {
		while let Ok((mut socket, _)) = listener.accept().await {
			let kept = kept.clone();
			tokio::spawn(async move {
				let mut request = Vec::new();
				let mut chunk = [0_u8; 4096];
				loop {
					let n = socket.read(&mut chunk).await.unwrap_or(0);
					request.extend_from_slice(&chunk[..n]);
					let text = String::from_utf8_lossy(&request).into_owned();
					let Some((head, body)) = text.split_once("\r\n\r\n") else {
						if n == 0 { return } else { continue }
					};
					let length = head
						.lines()
						.find_map(|line| {
							line.to_ascii_lowercase()
								.strip_prefix("content-length:")
								.map(|v| v.trim().parse::<usize>().unwrap_or(0))
						})
						.unwrap_or(0);
					if body.len() < length && n > 0 {
						continue;
					}
					let reply = if head.starts_with("GET /v1/models") {
						json!({"data": [{"id": "small-local"}]})
					} else {
						kept.lock().unwrap().push(body.to_owned());
						json!({"choices": [{"message": {"content": answer}}]})
					}
					.to_string();
					let response = format!(
						"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
						reply.len()
					);
					let _ = socket.write_all(response.as_bytes()).await;
					return;
				}
			});
		}
	});
	(address, seen)
}

#[tokio::test]
async fn the_local_model_gives_two_lines_per_item_and_is_told_only_the_sealed_name_0760() {
	let (endpoint, seen) = stand_in("A retry helper.\nUsed around flaky calls.").await;
	let secret = "stored-secret-123456".to_owned();
	let items = vec![
		("retry-kit".to_owned(), "package", "new dependency".to_owned()),
		(format!("pkg-{secret}"), "Rust crate", "new import · a.rs:1".to_owned()),
	];
	let lines = explain(&endpoint, &items, std::slice::from_ref(&secret)).await;
	assert_eq!(lines["retry-kit"], ["A retry helper.".to_owned(), "Used around flaky calls.".to_owned()]);
	assert_eq!(lines.len(), 2);
	let bodies = seen.lock().unwrap().clone();
	assert_eq!(bodies.len(), 2);
	assert!(bodies.iter().all(|body| !body.contains(&secret)), "{bodies:?}");
	assert!(bodies.iter().any(|body| body.contains("small-local") && body.contains("`retry-kit`")), "{bodies:?}");
	// Asked again in the service's run, it answers from what it kept.
	let again = explain(&endpoint, &items[..1], &[]).await;
	assert_eq!(again["retry-kit"][0], "A retry helper.");
	assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn no_answer_or_a_one_line_answer_adds_nothing_0760() {
	let (endpoint, _) = stand_in("Just one line.").await;
	let items = vec![("one-liner".to_owned(), "package", "new dependency".to_owned())];
	assert!(explain(&endpoint, &items, &[]).await.is_empty());
	assert!(explain("http://127.0.0.1:9", &items, &[]).await.is_empty(), "nothing listens there");
}

fn git(dir: &Path, args: &[&str]) {
	let mut command = Command::new("git");
	command.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(dir);
	crate::shared::env::apply_to(&mut command);
	let output = command.output().unwrap();
	assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

#[tokio::test]
async fn read_lists_what_no_file_of_the_base_imports_0760() {
	let dir = temp_dir("new-to-codebase");
	let repo = dir.path();
	git(repo, &["init", "-q", "-b", "main"]);
	std::fs::write(repo.join("a.py"), "import os\nimport requests\n").unwrap();
	git(repo, &["add", "."]);
	git(repo, &["commit", "-q", "-m", "base"]);
	git(repo, &["checkout", "-q", "-b", "feature"]);
	std::fs::write(repo.join("b.py"), "import requests\nimport httpx\n").unwrap();
	git(repo, &["add", "."]);
	git(repo, &["commit", "-q", "-m", "change"]);
	let out = Command::new("git").args(["diff", "main...HEAD"]).current_dir(repo).output().unwrap();
	let files = parse_diff(&String::from_utf8_lossy(&out.stdout), 2_000);
	let sections = read(repo, "main", &[], &files, &[]).await;
	let Section::List { rows, .. } = &sections[0] else { panic!("{sections:?}") };
	let names: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
	assert_eq!(names, ["httpx"], "requests is imported at the base already");
	let Section::List { heading, rows } = &sections[1] else { panic!("{sections:?}") };
	assert_eq!((heading.as_deref(), rows[0].text.as_str()), (Some(TEN), "import requests"));
}
