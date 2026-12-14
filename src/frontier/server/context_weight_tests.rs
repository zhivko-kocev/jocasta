use std::path::PathBuf;

use super::*;
use crate::shared::testing::temp_dir;

fn project(main: PathBuf) -> Project {
	Project {
		id: "p-1".to_owned(),
		identity: "acme-api".to_owned(),
		name: "acme-api".to_owned(),
		main_path: main,
		git: true,
		paths: Vec::new(),
	}
}

#[test]
fn a_context_files_tokens_are_its_bytes_over_four_and_past_2500_its_line_says_so() {
	let dir = temp_dir("context-weight");
	fs::write(dir.path().join("AGENTS.md"), "x".repeat(8_000)).unwrap();
	let weight = context_weight(&project(dir.path().to_path_buf()));
	assert_eq!(weight.files, [("AGENTS.md".to_owned(), 2_000)]);
	assert_eq!(weight.usage_line(), "acme-api  AGENTS.md  about 2,000 tokens a request");
	fs::write(dir.path().join("AGENTS.md"), "x".repeat(12_000)).unwrap();
	let line = context_weight(&project(dir.path().to_path_buf())).usage_line();
	assert!(line.ends_with("above 2,500: move what only some tasks need into a skill"), "{line}");
}

#[test]
fn omp_loads_the_first_project_file_of_a_folder_and_the_rules_beside_it() {
	let dir = temp_dir("context-weight");
	fs::create_dir_all(dir.path().join(".omp")).unwrap();
	fs::write(dir.path().join("AGENTS.md"), "x".repeat(400)).unwrap();
	fs::write(dir.path().join("CLAUDE.md"), "x".repeat(400)).unwrap();
	fs::write(dir.path().join(".omp/RULES.md"), "x".repeat(10_400)).unwrap();
	let weight = context_weight(&project(dir.path().to_path_buf()));
	let names: Vec<&str> = weight.files.iter().map(|(name, _)| name.as_str()).collect();
	assert_eq!(names, ["AGENTS.md", ".omp/RULES.md"]);
	assert_eq!(
		diagnose_line(&[weight]).as_deref(),
		Some("context: acme-api about 2,700 tokens a request (AGENTS.md, .omp/RULES.md), above 2,500")
	);
	assert_eq!(diagnose_line(&[context_weight(&project(dir.path().join("none")))]), None);
}
