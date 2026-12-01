//! `h6-memory --asleep` (0743): which threads rest, by the journal, and the word their row gets.

use super::*;

const JOURNAL: &str = r#"{"at":5,"kind":"slept","project":"p","thread":"t-old","pane":"w-0"}
{"at":10,"kind":"thread_started","project":"p","thread":"t-1"}
{"at":20,"kind":"report","project":"p","thread":"t-1"}
{"at":21,"kind":"frozen","project":"p","thread":"t-1","before_mb":310,"after_mb":40,"pane":"w-1"}
{"at":22,"kind":"slept","project":"p","thread":"t-2","pane":"w-9"}
{"at":23,"kind":"frozen","project":"p","thread":"t-3","before_mb":300,"after_mb":35,"pane":"w-3"}
{"at":24,"kind":"woke","project":"p","thread":"t-3","from":"frozen","ms":2}
not json
{"at":25,"kind":"slept","project":"p"}
"#;

fn rest(thread: &str, kind: &str, pane: &str) -> Rested {
	Rested { thread: thread.to_owned(), kind: kind.to_owned(), pane: pane.to_owned() }
}

#[test]
fn a_thread_rests_when_its_last_line_since_the_run_began_is_a_sleep_or_a_freeze_naming_its_pane() {
	assert_eq!(rested(JOURNAL, 10), [rest("t-1", "frozen", "w-1"), rest("t-2", "slept", "w-9")]);
	assert_eq!(rested(JOURNAL, 0).len(), 3, "a line before the run began counts only when asked from 0");
	assert!(rested("", 0).is_empty());
}

#[test]
fn the_row_says_how_its_threads_rest() {
	assert_eq!(rest_word(&[rest("t-1", "frozen", "w-1")]), "frozen");
	assert_eq!(rest_word(&[rest("t-2", "slept", "w-9")]), "asleep");
	assert_eq!(rest_word(&rested(JOURNAL, 10)), "asleep and frozen");
}
