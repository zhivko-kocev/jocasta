//! `h6-memory --asleep` (0743): which threads sleep, by the journal.

use super::*;

const JOURNAL: &str = r#"{"at":5,"kind":"slept","project":"p","thread":"t-old","pane":"w-0"}
{"at":10,"kind":"thread_started","project":"p","thread":"t-1"}
{"at":20,"kind":"report","project":"p","thread":"t-1"}
{"at":21,"kind":"slept","project":"p","thread":"t-1","pane":"w-1"}
{"at":22,"kind":"slept","project":"p","thread":"t-2","pane":"w-9"}
{"at":23,"kind":"slept","project":"p","thread":"t-3","pane":"w-3"}
{"at":24,"kind":"woke","project":"p","thread":"t-3"}
not json
{"at":25,"kind":"slept","project":"p"}
"#;

fn rest(thread: &str, pane: &str) -> Rested {
	Rested { thread: thread.to_owned(), pane: pane.to_owned() }
}

#[test]
fn a_thread_sleeps_when_its_last_line_since_the_run_began_is_a_sleep_naming_its_pane() {
	assert_eq!(rested(JOURNAL, 10), [rest("t-1", "w-1"), rest("t-2", "w-9")]);
	assert_eq!(rested(JOURNAL, 0).len(), 3, "a line before the run began counts only when asked from 0");
	assert!(rested("", 0).is_empty());
}
