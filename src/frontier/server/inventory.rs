//! The inventory (0728): what omp would load from outside its own install, hashed, and the hashes he approved. A new or
//! changed file holds the launch of the omp that would load it until his Allow; the state is `<data>/inventory.json`,
//! `{version: 1, approvedAt, entries: {<key>: <sha256>}}`.
//!
//! A key is the file's absolute path (`/`-separated) for a file under omp's agent folder, and `project:<project id>/<path
//! under the pane's folder>` for a file of a project, so a thread's worktree and the main checkout share one entry. A
//! file whose bytes are what this build ships (the omp snapshot, the shipped skills, the bridge extension) or what setup
//! wrote (a marker's fingerprint) approves itself. An approved file that is gone is dropped from the state without a
//! word: removing a file is not a new load.
//!
//! The device file (`<config>/platform.json`, 0748) is hashed with them, by its absolute path: Jocasta runs the argv it
//! names, so a new or changed one holds every launch until his Allow.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::frontier::server::allow::{AllowGate, Confirmation};
use crate::frontier::server::journal::{About, Journal};
use crate::frontier::server::wording::Door;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::{read_json_object, write_atomically};
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::data_dir;
use crate::shared::platform::PLATFORM_FILE;

/// The approved state's file name in the data folder.
pub const INVENTORY_FILE: &str = "inventory.json";

/// The folders of omp's agent folder whose files omp loads: extensions, skills, agents, slash commands, and the hooks and
/// tools omp runs.
const USER_DIRS: [&str; 6] = ["extensions", "skills", "agents", "commands", "hooks", "tools"];
/// The single files of omp's agent folder it loads as settings or servers.
const USER_FILES: [&str; 5] = ["mcp.json", ".mcp.json", "config.yml", "config.yaml", "settings.json"];
/// A project's own folder for omp, and the one file beside it.
const PROJECT_DIR: &str = ".omp";
const PROJECT_FILE: &str = ".mcp.json";
/// Folders a scan never enters: they hold no file omp loads, and can hold thousands.
const SKIPPED_DIRS: [&str; 2] = [".git", "node_modules"];

/// The approved state, as `<data>/inventory.json` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryState {
	/// Always 1.
	pub version: u32,
	/// When he last approved something (ISO 8601).
	#[serde(default)]
	pub approved_at: String,
	/// The key of each approved file and its SHA-256 (lower-case hex).
	#[serde(default)]
	pub entries: BTreeMap<String, String>,
}

impl Default for InventoryState {
	fn default() -> Self {
		Self { version: 1, approved_at: String::new(), entries: BTreeMap::new() }
	}
}

/// The approved state in the data folder `dir`; empty when there is none or it can't be read.
fn read_state(dir: &Path) -> InventoryState {
	let Some(object) = read_json_object(&dir.join(INVENTORY_FILE)) else { return InventoryState::default() };
	serde_json::from_value(serde_json::Value::Object(object)).unwrap_or_default()
}

fn write_state(state: &InventoryState) -> Result<()> {
	write_atomically(&data_dir().join(INVENTORY_FILE), format!("{}\n", serde_json::to_string_pretty(state)?), None)
}

/// The line `jocasta diagnose` prints for the data folder `dir`: how many files are approved and since when.
pub fn diagnose_line(dir: &Path) -> String {
	let state = read_state(dir);
	if state.entries.is_empty() {
		return "inventory: none approved yet".to_owned();
	}
	let date: String = state.approved_at.chars().take(10).collect();
	format!("inventory: {} files, approved {date}", state.entries.len())
}

/// Where a launch looks: omp's agent folder, and the folder of a project pane, with what ships.
pub struct Scope<'a> {
	/// omp's agent folder (`~/.omp/agent`).
	pub agent_dir: &'a Path,
	/// The project's id and the folder the pane starts in; none for the boss and for omp runs outside a project.
	pub project: Option<(&'a str, &'a Path)>,
	/// The shipped `config/` folder: what it holds approves itself.
	pub assets_dir: &'a Path,
	/// Jocasta's config folder, whose `setup/` markers fingerprint what setup wrote.
	pub config_dir: &'a Path,
}

/// One file omp would load.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
	path: PathBuf,
	hash: String,
}

/// What a scope holds now, by key.
type Files = BTreeMap<String, Found>;

fn key_of(path: &Path) -> String {
	path.display().to_string().replace('\\', "/")
}

/// The SHA-256 of the file's bytes, lower-case hex; none when it can't be read.
fn hash_file(path: &Path) -> Option<String> {
	let mut file = fs::File::open(path).ok()?;
	let mut hasher = Sha256::new();
	let mut chunk = [0_u8; 64 * 1024];
	loop {
		let read = file.read(&mut chunk).ok()?;
		if read == 0 {
			break;
		}
		hasher.update(&chunk[..read]);
	}
	Some(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Every file under `dir`, not following symbolic links to folders and skipping [`SKIPPED_DIRS`].
fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
	let Ok(entries) = fs::read_dir(dir) else { return };
	let mut entries: Vec<_> = entries.filter_map(std::result::Result::ok).collect();
	entries.sort_by_key(fs::DirEntry::file_name);
	for entry in entries {
		let path = entry.path();
		let Ok(kind) = entry.file_type() else { continue };
		if kind.is_dir() {
			if !SKIPPED_DIRS.iter().any(|skipped| entry.file_name() == *skipped) {
				files_under(&path, out);
			}
		} else if kind.is_file() || (kind.is_symlink() && path.is_file()) {
			out.push(path);
		}
	}
}

fn scan(scope: &Scope<'_>) -> Files {
	let mut found = Files::new();
	let mut add = |key: String, path: PathBuf| {
		if let Some(hash) = hash_file(&path) {
			found.insert(key, Found { path, hash });
		}
	};
	let mut user = Vec::new();
	for dir in USER_DIRS {
		files_under(&scope.agent_dir.join(dir), &mut user);
	}
	user.extend(USER_FILES.iter().map(|file| scope.agent_dir.join(file)).filter(|path| path.is_file()));
	user.extend(Some(scope.config_dir.join(PLATFORM_FILE)).filter(|path| path.is_file()));
	for path in user {
		add(key_of(&path), path);
	}
	if let Some((id, root)) = scope.project {
		let mut project = Vec::new();
		files_under(&root.join(PROJECT_DIR), &mut project);
		project.extend(Some(root.join(PROJECT_FILE)).filter(|path| path.is_file()));
		for path in project {
			let relative = key_of(path.strip_prefix(root).unwrap_or(&path));
			add(format!("project:{id}/{relative}"), path);
		}
	}
	found
}

/// The SHA-256 of every file this build ships that omp could load, and the fingerprints (the first 16 hex digits) of the
/// omp files setup wrote.
fn shipped(scope: &Scope<'_>) -> (BTreeSet<String>, BTreeSet<String>) {
	let mut files = Vec::new();
	for dir in ["omp", "skills", "boss-skills"] {
		files_under(&scope.assets_dir.join(dir), &mut files);
	}
	files.push(scope.assets_dir.join("bridge-extension.ts"));
	let hashes = files.iter().filter_map(|file| hash_file(file)).collect();
	let mut prints = BTreeSet::new();
	if let Ok(markers) = fs::read_dir(crate::setup::markers::markers_dir(scope.config_dir)) {
		for marker in markers.filter_map(std::result::Result::ok) {
			let Some(object) = read_json_object(&marker.path()) else { continue };
			let undo = object.get("undo").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
			for entry in undo {
				if entry.get("kind").and_then(serde_json::Value::as_str) == Some("restore")
					&& let Some(print) = entry.get("fingerprint").and_then(serde_json::Value::as_str)
				{
					prints.insert(print.to_owned());
				}
			}
		}
	}
	(hashes, prints)
}

/// What differs from the approved state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
	/// New or changed files: key, path and hash.
	pub held: Vec<(String, PathBuf, String)>,
	/// Approved keys in this scope whose file is gone.
	pub gone: Vec<String>,
}

fn in_scope(key: &str, scope: &Scope<'_>) -> bool {
	match key.strip_prefix("project:") {
		Some(rest) => scope.project.is_some_and(|(id, _)| rest.starts_with(&format!("{id}/"))),
		None => true,
	}
}

fn diff(scope: &Scope<'_>, state: &InventoryState) -> Changes {
	let now = scan(scope);
	let (hashes, prints) = shipped(scope);
	let mut changes = Changes::default();
	for (key, found) in &now {
		let own = hashes.contains(&found.hash) || prints.contains(&found.hash[..16]);
		if !own && state.entries.get(key) != Some(&found.hash) {
			changes.held.push((key.clone(), found.path.clone(), found.hash.clone()));
		}
	}
	changes.gone =
		state.entries.keys().filter(|key| in_scope(key, scope) && !now.contains_key(*key)).cloned().collect();
	changes
}

/// The inventory's gate: one at a time, and a Deny remembered for the set it refused.
#[derive(Default)]
pub struct Inventory {
	/// The files a Deny refused in this run (key and hash): the same set is not asked again.
	denied: tokio::sync::Mutex<BTreeMap<String, String>>,
}

impl Inventory {
	/// Lets a launch go on when every file omp would load in `scope` is approved or ships with this build. A new or
	/// changed file raises one Allow box listing them (`omp would load a changed file: <path>`): Allow records the hashes
	/// and returns; Deny, and every other end, returns the refusal `… nothing was started.` Journals `inventory`.
	pub async fn gate(&self, allow: &AllowGate, journal: &Journal, scope: &Scope<'_>) -> Result<()> {
		let mut denied_set = self.denied.lock().await;
		let mut state = read_state(&data_dir());
		let changes = diff(scope, &state);
		let about = scope.project.map_or_else(|| About::project(""), |(id, _)| About::project(id));
		if changes.held.is_empty() {
			if !changes.gone.is_empty() {
				for key in &changes.gone {
					state.entries.remove(key);
				}
				save(&state);
			}
			return Ok(());
		}
		let paths: Vec<String> = changes.held.iter().map(|(_, path, _)| key_of(path)).collect();
		let set: BTreeMap<String, String> =
			changes.held.iter().map(|(key, _, hash)| (key.clone(), hash.clone())).collect();
		let nothing = "nothing was started";
		if *denied_set == set {
			return Err(Error::user(format!("You chose Deny; {nothing}.")));
		}
		let detail: Vec<String> = changes
			.held
			.iter()
			.map(|(key, path, _)| {
				format!("{} ({})", key_of(path), if state.entries.contains_key(key) { "changed" } else { "new" })
			})
			.collect();
		let platform = scope.config_dir.join(PLATFORM_FILE);
		let message = match (paths.as_slice(), changes.held.as_slice()) {
			([one], [(_, path, _)]) if *path == platform => {
				format!("Jocasta would run devices from a changed file: {one}")
			}
			([one], _) => format!("omp would load a changed file: {one}"),
			(many, _) => format!("omp would load {} changed files:", many.len()),
		};
		let ask = Confirmation {
			message,
			detail: format!(
				"{}\nAllow records what is in {}; the launch goes on. Deny starts nothing.",
				detail.join("\n"),
				if paths.len() == 1 { "it" } else { "them" }
			),
		};
		match allow.ask(&ask, nothing, Door::Key).await {
			Ok(()) => {
				for (key, _, hash) in &changes.held {
					state.entries.insert(key.clone(), hash.clone());
				}
				for key in &changes.gone {
					state.entries.remove(key);
				}
				state.approved_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
				write_state(&state)?;
				denied_set.clear();
				journal.append("inventory", about, json!({"verdict": "allowed", "paths": paths}));
				Ok(())
			}
			Err(error) => {
				// Only his own Deny is remembered: a timeout or a closed box asks again at the next launch.
				if matches!(&error, crate::frontier::server::allow::AskError::Denied(denied) if denied.chose) {
					*denied_set = set;
				}
				journal.append("inventory", about, json!({"verdict": "denied", "paths": paths}));
				Err(error.into())
			}
		}
	}
}

/// Writes `state` when only files left it; a failure is logged and never stops a launch.
fn save(state: &InventoryState) {
	if let Err(error) = write_state(state) {
		log(LogLevel::Warn, "inventory", &format!("{INVENTORY_FILE} wasn't written: {error}"), None);
	}
}

#[cfg(test)]
#[path = "inventory_tests.rs"]
mod tests;
