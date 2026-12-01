//! Tests of `reading.rs` (0735): `opened.json`, the counts of what he opened, and the `finished` fields.

use std::collections::BTreeSet;
use std::fs;

use super::*;
use crate::frontier::server::turns::tests::world;

fn set(files: &[&str]) -> BTreeSet<String> {
	files.iter().map(|file| (*file).to_owned()).collect()
}

#[test]
fn the_reading_counts_the_opened_files_and_their_lines_of_the_changed_ones() {
	let numstat = vec![("a.rs".to_owned(), 10, 5), ("b.rs".to_owned(), 3, 0), ("c.rs".to_owned(), 0, 0)];
	// A file he opened that the change doesn't hold counts for nothing.
	let reading = Reading::of(&numstat, &set(&["a.rs", "c.rs", "gone.rs"]));
	assert_eq!(reading, Reading { opened_files: 2, changed_files: 3, opened_lines: 15, changed_lines: 18 });
	assert_eq!(reading.line(), "You opened 2 of 3 changed files.");
	let one = Reading::of(&numstat[..1], &set(&[]));
	assert_eq!(one.line(), "You opened 0 of 1 changed file.");
	let fields = reading.fields();
	assert_eq!(
		(fields["opened_files"].clone(), fields["changed_files"].clone(), fields["opened_lines"].clone()),
		(2.into(), 3.into(), 15.into())
	);
	assert_eq!(fields["changed_lines"], 18);
}

#[tokio::test]
async fn opened_files_are_kept_once_each_in_the_threads_folder_and_a_bad_path_is_refused() {
	let w = world(true);
	let t = w.thread.get();
	assert!(opened_of(&t).is_empty());
	note_opened(&t, "src/a.rs").unwrap();
	note_opened(&t, "src/a.rs").unwrap();
	note_opened(&t, "README.md").unwrap();
	assert_eq!(opened_of(&t), set(&["README.md", "src/a.rs"]));
	let path = task_dir(&t.project.id, &t.task.as_ref().unwrap().id).join(OPENED_FILE);
	let stored: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
	assert_eq!(stored, json!({ "version": 1, "files": ["README.md", "src/a.rs"] }));
	for bad in ["", "  ", "a\nb"] {
		assert!(note_opened(&t, bad).is_err(), "{bad:?}");
	}
	assert!(note_opened(&t, &"x".repeat(501)).is_err());
}

#[tokio::test]
async fn the_reading_of_a_branch_is_over_its_change_against_trunk() {
	let w = world(true);
	assert!(reading(&w.t.ctx, &w.thread.get()).await.is_none(), "no change, no reading");
	for (name, text) in [("a.txt", "1\n2\n"), ("b.txt", "x\n")] {
		fs::write(w.path.join(name), text).unwrap();
	}
	let sh = |args: &[&str]| crate::shared::git::git(&w.path, args).unwrap();
	sh(&["add", "."]);
	sh(&["-c", "user.name=T", "-c", "user.email=t@e.c", "commit", "-q", "-m", "two files"]);
	note_opened(&w.thread.get(), "a.txt").unwrap();
	let found = reading(&w.t.ctx, &w.thread.get()).await.unwrap();
	assert_eq!(found, Reading { opened_files: 1, changed_files: 2, opened_lines: 2, changed_lines: 3 });
}
