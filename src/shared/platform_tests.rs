use std::fs;

use super::*;
use crate::shared::testing::{temp_dir, temp_jocasta};

const FULL: &str = r#"{
	"version": 1,
	"platform": "acme",
	"platformVersion": "1.2",
	"later": {"anything": true},
	"devices": {
		"presence": {"command": ["acme", "info", "--json"], "field": "presence"},
		"attention": {"command": ["acme", "attention", "--raise"], "classes": ["approve", "question"], "colour": "red"},
		"secrets": {"command": ["acme", "secret"]},
		"bench": {"command": ["acme", "bench"]},
		"cell": {"tool": "bwrap"},
		"scope": {"tool": "systemd-run"},
		"swap": {"compressed": true},
		"localModel": {"endpoint": "http://127.0.0.1:11434"},
		"phone": {"command": ["acme", "phone"]},
		"hologram": {"command": ["acme", "holo"]}
	}
}"#;

#[test]
fn every_device_of_the_format_is_read_and_unknown_keys_are_ignored() {
	let platform = parse(FULL).unwrap();
	assert_eq!((platform.name.as_str(), platform.version.as_str()), ("acme", "1.2"));
	let devices = &platform.devices;
	assert_eq!(devices.presence.as_ref().unwrap().command, ["acme", "info", "--json"]);
	assert_eq!(devices.attention.as_ref().unwrap().classes, ["approve", "question"]);
	assert_eq!(devices.cell.as_ref().unwrap().tool, "bwrap");
	assert!(devices.swap.as_ref().unwrap().compressed);
	assert_eq!(devices.local_model.as_ref().unwrap().endpoint, "http://127.0.0.1:11434");
	assert!(platform.skipped.is_empty());
	assert_eq!(
		line(Some(&platform)),
		"platform: acme 1.2 (presence, attention, secrets, bench, cell, scope, swap, localModel, phone)"
	);
}

#[test]
fn a_missing_or_malformed_device_is_not_possible_here_and_the_others_still_count() {
	let text = r#"{"version": 1, "platform": "acme", "devices": {
		"secrets": {"command": []},
		"bench": {"command": "acme bench"},
		"phone": {"command": ["acme", "phone"]}
	}}"#;
	let platform = parse(text).unwrap();
	assert_eq!(platform.devices.names(), ["phone"]);
	assert_eq!(platform.skipped, ["secrets", "bench"]);
	assert!(platform.devices.presence.is_none());
	assert_eq!(platform.devices.presence, None);
	// The presence device's field defaults to `presence`.
	let bare = parse(r#"{"version": 1, "platform": "acme", "devices": {"presence": {"command": ["p"]}}}"#).unwrap();
	assert_eq!(bare.devices.presence.unwrap().field, "presence");
	// No devices at all, and no version of the platform.
	let none = parse(r#"{"version": 1, "platform": "acme"}"#).unwrap();
	assert_eq!(line(Some(&none)), "platform: acme (no devices)");
}

#[test]
fn a_file_of_another_version_or_without_a_platform_is_none() {
	assert_eq!(
		parse(r#"{"version": 2, "platform": "acme"}"#).unwrap_err(),
		"its version is 2; this Jocasta reads version 1"
	);
	assert_eq!(parse(r#"{"platform": "acme"}"#).unwrap_err(), "it has no version");
	assert_eq!(parse(r#"{"version": 1, "platform": " "}"#).unwrap_err(), "it names no platform");
	assert!(parse("not json").unwrap_err().starts_with("it isn't JSON"));
	assert_eq!(parse("[1]").unwrap_err(), "it isn't a JSON object");
	assert_eq!(line(None), "platform: none (devices are not possible here)");
}

#[test]
fn the_file_is_read_again_when_it_changes_and_none_when_it_goes() {
	let _temp = temp_jocasta();
	assert_eq!(current(), None);
	assert_eq!(diagnose_line(), "platform: none (devices are not possible here)");
	let file = platform_file();
	// The platform writes the file into his config folder; only POSIX makes that folder on first use.
	fs::create_dir_all(file.parent().unwrap()).unwrap();
	fs::write(&file, r#"{"version": 1, "platform": "acme", "platformVersion": "1.2"}"#).unwrap();
	assert_eq!(diagnose_line(), "platform: acme 1.2 (no devices)");
	fs::write(&file, r#"{"version": 1, "platform": "acme", "platformVersion": "1.3", "devices": {"swap": {}}}"#)
		.unwrap();
	assert_eq!(diagnose_line(), "platform: acme 1.3 (swap)");
	fs::write(&file, r#"{"version": 9, "platform": "acme"}"#).unwrap();
	assert_eq!(current(), None);
	fs::remove_file(&file).unwrap();
	assert_eq!(current(), None);
}

/// A presence device: a script that counts its runs in `runs` and prints `answer`.
#[cfg(unix)]
fn presence_device(dir: &Path, answer: &str) -> PresenceDevice {
	let script = dir.join("presence.sh");
	let runs = dir.join("runs");
	fs::write(&script, format!("echo run >> '{}'\nprintf '%s' '{answer}'\n", runs.display())).unwrap();
	PresenceDevice { command: vec!["sh".to_owned(), script.display().to_string()], field: "presence".to_owned() }
}

#[cfg(unix)]
fn runs(dir: &Path) -> usize {
	fs::read_to_string(dir.join("runs")).map_or(0, |text| text.lines().count())
}

#[cfg(unix)]
#[test]
fn presence_is_asked_once_per_30_seconds_and_unknown_without_a_device() {
	let dir = temp_dir("presence");
	let device = presence_device(dir.path(), r#"{"presence": "away", "user_state": "idle"}"#);
	let cache = PresenceCache::default();
	let start = Instant::now();
	assert_eq!(presence_from(Some(&device), start, &cache), Some(Presence::Away));
	assert_eq!(presence_from(Some(&device), start + Duration::from_secs(29), &cache), Some(Presence::Away));
	assert_eq!(runs(dir.path()), 1, "kept for 30 s");
	assert_eq!(presence_from(Some(&device), start + Duration::from_secs(31), &cache), Some(Presence::Away));
	assert_eq!(runs(dir.path()), 2, "asked again after 30 s");
	assert_eq!(presence_from(None, start, &cache), None);
	assert_eq!(Presence::Focus.as_str(), "focus");
}

#[cfg(unix)]
#[test]
fn a_failed_device_or_another_word_is_unknown_presence() {
	let dir = temp_dir("presence-odd");
	let cache = PresenceCache::default();
	let odd = presence_device(dir.path(), r#"{"presence": "asleep"}"#);
	assert_eq!(presence_from(Some(&odd), Instant::now(), &cache), None);
	let other_field =
		PresenceDevice { field: "where".to_owned(), ..presence_device(dir.path(), r#"{"where": "here"}"#) };
	assert_eq!(presence_from(Some(&other_field), Instant::now(), &PresenceCache::default()), Some(Presence::Here));
	let failing = PresenceDevice {
		command: vec!["sh".to_owned(), "-c".to_owned(), "exit 3".to_owned()],
		field: "presence".to_owned(),
	};
	assert_eq!(presence_from(Some(&failing), Instant::now(), &PresenceCache::default()), None);
	let missing =
		PresenceDevice { command: vec![dir.path().join("none").display().to_string()], field: "presence".to_owned() };
	assert_eq!(presence_from(Some(&missing), Instant::now(), &PresenceCache::default()), None);
}
