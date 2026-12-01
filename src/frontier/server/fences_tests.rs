use super::*;
use crate::shared::testing::temp_jocasta;

#[test]
fn how_a_thread_was_launched_is_kept_in_its_folder_and_read_back_for_the_board_and_the_page() {
	let _jocasta = temp_jocasta();
	assert_eq!(fence_label("p1", "t1"), None, "nothing is said before a launch");
	let dir = task_dir("p1", "t1");
	write_launched(&dir, &Launched { fence: "fenced".to_owned(), unit: Some("jocasta-t1".to_owned()) }).unwrap();
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("fenced"));
	write_launched(&dir, &Launched { fence: "open".to_owned(), unit: None }).unwrap();
	assert_eq!(fence_label("p1", "t1").as_deref(), Some("open"));
	assert_eq!(std::fs::read_to_string(dir.join(FENCE_FILE)).unwrap(), "{\"fence\":\"open\"}\n");
}

#[test]
fn a_thread_without_a_scope_shows_no_memory() {
	let _jocasta = temp_jocasta();
	let fences = Fences::default();
	assert_eq!(fences.memory_gb("p1", "t1"), None, "no launch yet");
	write_launched(&task_dir("p1", "t1"), &Launched { fence: "open".to_owned(), unit: None }).unwrap();
	assert_eq!(fences.memory_gb("p1", "t1"), None, "no scope");
}
