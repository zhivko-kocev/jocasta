//! Thread units (0755): a thread start kept as a file, `<data>/projects/<pid>/units/<name>.yml`, with `{{name}}` places
//! that `set` fills. A unit is his, written by hand; Jocasta only reads it. Its keys are `thread_start`'s own (`title`,
//! `brief`, `done_when`, `heavy`, `budget`, `paths`, `mine`, `after`, `priority`); the start checks their values as it
//! checks any start's.

use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::shared::paths::project_dir;
use crate::shared::yaml::parse_value;

/// The folder in a project's data folder.
pub const UNITS_DIR: &str = "units";

/// The keys a unit may have.
const KEYS: [&str; 9] = ["title", "brief", "done_when", "heavy", "budget", "paths", "mine", "after", "priority"];

/// A place: `{{name}}`, the name letters, digits, `_` and `-`.
static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{([A-Za-z0-9_-]+)\}\}").expect("a valid pattern"));

/// A unit's name: lower-case letters, digits and `-`.
fn good_name(name: &str) -> bool {
	!name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `<data>/projects/<pid>/units/`.
pub fn units_dir(project_id: &str) -> PathBuf {
	project_dir(project_id).join(UNITS_DIR)
}

/// A unit's text as its start's arguments: a mapping of the unit's keys only, `title` and `brief` text. A problem names
/// the unit.
pub fn parse_unit(name: &str, source: &str) -> Result<Map<String, Value>, String> {
	let Value::Object(map) = parse_value(source).map_err(|error| format!("unit {name}: {error}"))? else {
		return Err(format!("unit {name} must be a mapping of a start's arguments"));
	};
	if let Some(key) = map.keys().find(|key| !KEYS.contains(&key.as_str())) {
		return Err(format!(
			"unit {name} has the key {key}, which a unit can't have; its keys are {}",
			KEYS.join(", ")
		));
	}
	for key in ["title", "brief"] {
		if !map.get(key).and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty()) {
			return Err(format!("unit {name} needs {key}, as text"));
		}
	}
	Ok(map)
}

/// The unit `name` of the project whose data folder is `project_id`'s, read and checked.
pub fn read_unit(project_id: &str, name: &str) -> Result<Map<String, Value>, String> {
	if !good_name(name) {
		return Err(format!("{name} isn't a unit's name: lower-case letters, digits and -"));
	}
	let file = units_dir(project_id).join(format!("{name}.yml"));
	match std::fs::read_to_string(&file) {
		Ok(source) => parse_unit(name, &source),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
			Err(format!("there is no unit {name}: {} doesn't exist", file.display()))
		}
		Err(error) => Err(format!("unit {name}: {}: {error}", file.display())),
	}
}

/// A unit as read: its start's arguments, or its problem.
pub type ReadUnit = Result<Map<String, Value>, String>;

/// Every unit of the project, by name, each read or its problem; none without the folder.
pub fn list_units(project_id: &str) -> Vec<(String, ReadUnit)> {
	let mut names: Vec<String> = std::fs::read_dir(units_dir(project_id))
		.into_iter()
		.flatten()
		.flatten()
		.filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".yml").map(str::to_owned))
		.filter(|name| good_name(name))
		.collect();
	names.sort();
	names
		.into_iter()
		.map(|name| {
			let read = read_unit(project_id, &name);
			(name, read)
		})
		.collect()
}

/// The texts of a value: itself, or a list's items.
fn texts(value: &Value) -> Vec<&str> {
	match value {
		Value::String(text) => vec![text],
		Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
		_ => Vec::new(),
	}
}

/// The unit's places in the order they first appear.
pub fn places_of(unit: &Map<String, Value>) -> Vec<String> {
	let mut places: Vec<String> = Vec::new();
	for text in unit.values().flat_map(texts) {
		for found in PLACE.captures_iter(text) {
			let place = found[1].to_owned();
			if !places.contains(&place) {
				places.push(place);
			}
		}
	}
	places
}

/// `text` with each place's value from `set`; the first place `set` lacks is the error.
fn fill_text(text: &str, set: &Map<String, Value>) -> Result<String, String> {
	if let Some(missing) = PLACE.captures_iter(text).find(|found| !set.contains_key(&found[1])) {
		return Err(missing[1].to_owned());
	}
	Ok(PLACE
		.replace_all(text, |found: &regex::Captures<'_>| match &set[&found[1]] {
			Value::String(value) => value.clone(),
			other => other.to_string(),
		})
		.into_owned())
}

/// The unit `name` with its places filled from `set` (`{name: value}`): a start's arguments. A place `set` doesn't
/// give, or a `set` name the unit has no place for, is the error, named. A filled `budget` or `heavy` that was a place
/// reads as the number or the true or false it now says.
pub fn fill_unit(
	name: &str,
	unit: &Map<String, Value>,
	set: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
	let places = places_of(unit);
	if let Some(extra) = set.keys().find(|key| !places.contains(key)) {
		let have = if places.is_empty() {
			"it has no places".to_owned()
		} else {
			format!("its places are {}", places.join(", "))
		};
		return Err(format!("unit {name} has no place {{{{{extra}}}}}; {have}"));
	}
	let unset = |place: String| {
		format!("unit {name} has a place {{{{{place}}}}} that isn't set; give it with set (--set {place}=<value>)")
	};
	let mut filled = Map::new();
	for (key, value) in unit {
		let value = match value {
			Value::String(text) => Value::String(fill_text(text, set).map_err(unset)?),
			Value::Array(items) => Value::Array(
				items
					.iter()
					.map(|item| match item {
						Value::String(text) => fill_text(text, set).map(Value::String),
						other => Ok(other.clone()),
					})
					.collect::<Result<_, _>>()
					.map_err(unset)?,
			),
			other => other.clone(),
		};
		let value = match (key.as_str(), value) {
			("budget", Value::String(text)) => text.trim().parse::<f64>().ok().map_or(Value::String(text), Value::from),
			("heavy", Value::String(text)) => match text.trim() {
				"true" => Value::Bool(true),
				"false" => Value::Bool(false),
				_ => Value::String(text),
			},
			(_, value) => value,
		};
		filled.insert(key.clone(), value);
	}
	Ok(filled)
}

#[cfg(test)]
#[path = "units_tests.rs"]
mod tests;
