use serde_json::json;

use super::*;
use crate::shared::testing::temp_jocasta;

const BUMP: &str = "title: Bump {{crate}}\nbrief: Bump {{crate}} to {{version}} and fix what breaks.\ndone_when: [\"cargo test -p {{crate}}\"]\nheavy: false\nbudget: \"{{dollars}}\"\npaths: [\"crates/{{crate}}/**\"]\nmine: [retry]\npriority: whenever\n";

fn set(pairs: &[(&str, &str)]) -> Map<String, Value> {
	pairs.iter().map(|(name, value)| ((*name).to_owned(), json!(value))).collect()
}

#[test]
fn a_unit_fills_every_place_in_its_texts_and_lists_and_a_filled_budget_is_a_number() {
	let unit = parse_unit("bump", BUMP).unwrap();
	assert_eq!(places_of(&unit), ["crate", "version", "dollars"]);
	let filled =
		fill_unit("bump", &unit, &set(&[("crate", "serde"), ("version", "1.0.230"), ("dollars", "8")])).unwrap();
	assert_eq!(
		Value::Object(filled),
		json!({
			"title": "Bump serde",
			"brief": "Bump serde to 1.0.230 and fix what breaks.",
			"done_when": ["cargo test -p serde"],
			"heavy": false,
			"budget": 8.0,
			"paths": ["crates/serde/**"],
			"mine": ["retry"],
			"priority": "whenever",
		})
	);
}

#[test]
fn an_unfilled_place_and_a_set_name_with_no_place_are_refused_by_name() {
	let unit = parse_unit("bump", BUMP).unwrap();
	assert_eq!(
		fill_unit("bump", &unit, &set(&[("crate", "serde"), ("dollars", "8")])).unwrap_err(),
		"unit bump has a place {{version}} that isn't set; give it with set (--set version=<value>)"
	);
	assert_eq!(
		fill_unit("bump", &unit, &set(&[("crate", "a"), ("version", "1"), ("dollars", "2"), ("crat", "b")]))
			.unwrap_err(),
		"unit bump has no place {{crat}}; its places are crate, version, dollars"
	);
}

#[test]
fn a_unit_has_only_a_starts_keys_and_needs_a_title_and_a_brief() {
	assert_eq!(
		parse_unit("x", "title: T\nbrief: B\nmodel: fable\n").unwrap_err(),
		"unit x has the key model, which a unit can't have; its keys are title, brief, done_when, heavy, budget, paths, mine, after, priority"
	);
	assert_eq!(parse_unit("x", "title: T\n").unwrap_err(), "unit x needs brief, as text");
	assert_eq!(parse_unit("x", "- a\n").unwrap_err(), "unit x must be a mapping of a start's arguments");
}

#[test]
fn units_are_read_from_the_projects_units_folder_by_a_good_name_and_listed_in_order() {
	let _env = temp_jocasta();
	let dir = units_dir("p-1");
	std::fs::create_dir_all(&dir).unwrap();
	std::fs::write(dir.join("bump.yml"), BUMP).unwrap();
	std::fs::write(dir.join("broken.yml"), "title: T\n").unwrap();
	std::fs::write(dir.join("notes.txt"), "not a unit").unwrap();
	assert_eq!(read_unit("p-1", "bump").unwrap()["priority"], "whenever");
	assert!(read_unit("p-1", "gone").unwrap_err().starts_with("there is no unit gone: "));
	assert_eq!(
		read_unit("p-1", "../bump").unwrap_err(),
		"../bump isn't a unit's name: lower-case letters, digits and -"
	);
	let listed: Vec<(String, bool)> = list_units("p-1").into_iter().map(|(name, read)| (name, read.is_ok())).collect();
	assert_eq!(listed, [("broken".to_owned(), false), ("bump".to_owned(), true)]);
}
