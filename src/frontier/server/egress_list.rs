//! What a pane's network log says (0729): the allowlist (`config/egress.yml` and his own `<config>/egress.yml`), the
//! log's lines read back, and the `Network` section of a thread's page, one row per host with its connections and
//! bytes, a host outside the list marked `new`. The matcher is a pure function of the two texts, so the fence (0730) can
//! enforce the same list the page shows. Each file has two keys: `allow:` and `model:`, the model providers (0742),
//! which alone a fenced thread that reads outside text may reach.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::frontier::brief::model::{Fact, Section};
use crate::frontier::server::checks::size_said;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::install::shipped_config_dir;
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::config_dir;
use crate::shared::yaml::parse_value;

#[cfg(test)]
#[path = "egress_list_tests.rs"]
mod tests;

/// The allowlist's file name, in the shipped `config/` and in his config folder.
pub const EGRESS_FILE: &str = "egress.yml";

/// The page section's heading.
pub const NETWORK: &str = "Network";

/// One connection through a pane's proxy, as `egress.jsonl` holds it: when it ended (ms), the host and port the client
/// asked for, the bytes sent up and down, and how long it lasted (ms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgressLine {
	pub at: i64,
	pub host: String,
	pub port: u16,
	pub up: u64,
	pub down: u64,
	pub ms: u64,
}

/// The hosts a pane may reach: exact names and `*.` patterns, from the shipped list and his own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowlist {
	exact: BTreeSet<String>,
	/// Each `*.domain` as `.domain`: a host matches when it ends with it.
	suffixes: Vec<String>,
}

/// Both lists of the files (0742): every host they name, and the model providers alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
	/// The hosts under `allow:` and `model:`: what a fenced thread passes.
	pub all: Allowlist,
	/// The hosts under `model:`: what a fenced thread that reads outside text passes.
	pub model: Allowlist,
}

impl Lists {
	/// The shipped `config/egress.yml` plus his `<config>/egress.yml`, read now; a file that is missing adds nothing.
	pub fn load() -> Self {
		let read = |path: &Path| fs::read_to_string(path).ok().map(|text| (path.display().to_string(), text));
		let shipped = read(&shipped_config_dir(None).join(EGRESS_FILE));
		let own = read(&config_dir().join(EGRESS_FILE));
		Self::from_texts(shipped.iter().chain(own.iter()).map(|(name, text)| (name.as_str(), text.as_str())))
	}

	/// The lists the `(name, text)` YAML documents add up to, each holding `allow:` and `model:` as lists of host
	/// names. A document that doesn't parse is said once in Jocasta's log and adds nothing; a key that is missing or
	/// isn't a list adds nothing.
	pub fn from_texts<'a>(texts: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
		let mut lists = Self::default();
		for (name, text) in texts {
			let value = match parse_value(text) {
				Ok(value) => value,
				Err(problem) => {
					log(LogLevel::Warn, "egress", &format!("{name} isn't read: {problem}"), None);
					continue;
				}
			};
			let hosts = |key: &str| value.get(key).and_then(|list| list.as_array().cloned()).unwrap_or_default();
			for entry in hosts("allow").iter().filter_map(|entry| entry.as_str()) {
				lists.all.add(entry);
			}
			for entry in hosts("model").iter().filter_map(|entry| entry.as_str()) {
				lists.all.add(entry);
				lists.model.add(entry);
			}
		}
		lists
	}
}

impl Allowlist {
	/// Every host the files name (`allow:` and `model:`), read now.
	pub fn load() -> Self {
		Lists::load().all
	}

	fn add(&mut self, entry: &str) {
		let entry = normal(entry);
		match entry.strip_prefix("*.") {
			Some(domain) if !domain.is_empty() => self.suffixes.push(format!(".{domain}")),
			Some(_) => {}
			None if entry.is_empty() => {}
			None => {
				self.exact.insert(entry);
			}
		}
	}

	/// Whether `host` is on the list: an exact name, or under a `*.` domain at any depth. Case and a trailing dot don't
	/// matter.
	pub fn allows(&self, host: &str) -> bool {
		let host = normal(host);
		self.exact.contains(&host) || self.suffixes.iter().any(|suffix| host.ends_with(suffix.as_str()))
	}
}

/// A host or entry as it is compared: trimmed, lower case, without a trailing dot.
fn normal(text: &str) -> String {
	text.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// A host's use in one log: how many connections, the bytes each way, and whether it is off the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostUse {
	pub host: String,
	pub connections: usize,
	pub up: u64,
	pub down: u64,
	pub new: bool,
}

/// The lines of `egress.jsonl`; a missing file is none, a line that doesn't parse is skipped.
pub fn read_log(path: &Path) -> Vec<EgressLine> {
	let Ok(text) = fs::read_to_string(path) else { return Vec::new() };
	text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

/// One entry per host of `lines`, hosts off `list` first, then by name.
pub fn host_uses(lines: &[EgressLine], list: &Allowlist) -> Vec<HostUse> {
	let mut by_host: BTreeMap<String, HostUse> = BTreeMap::new();
	for line in lines {
		let host = normal(&line.host);
		let entry = by_host.entry(host.clone()).or_insert_with(|| HostUse {
			new: !list.allows(&host),
			host,
			connections: 0,
			up: 0,
			down: 0,
		});
		entry.connections += 1;
		entry.up += line.up;
		entry.down += line.down;
	}
	let mut uses: Vec<HostUse> = by_host.into_values().collect();
	uses.sort_by(|a, b| b.new.cmp(&a.new).then_with(|| a.host.cmp(&b.host)));
	uses
}

/// `new · 3 connections · 1.2 KB up · 40 KB down` (without `new` for a host on the list).
fn use_said(host: &HostUse) -> String {
	let plural = if host.connections == 1 { "" } else { "s" };
	let mut parts = Vec::new();
	if host.new {
		parts.push("new".to_owned());
	}
	parts.push(format!("{} connection{plural}", host.connections));
	parts.push(format!("{} up", size_said(host.up as f64)));
	parts.push(format!("{} down", size_said(host.down as f64)));
	parts.join(" · ")
}

/// The page's `Network` section: a row per host, its connections and bytes. None for a thread that reached nothing.
pub fn network_section(uses: &[HostUse]) -> Option<Section> {
	if uses.is_empty() {
		return None;
	}
	let rows = uses.iter().map(|host| Fact { label: host.host.clone(), value: use_said(host), url: None }).collect();
	Some(Section::Facts { heading: Some(NETWORK.to_owned()), rows })
}

/// The `Network` section for the log at `path` against `list`.
pub fn network_of(path: &Path, list: &Allowlist) -> Option<Section> {
	network_section(&host_uses(&read_log(path), list))
}

/// Whether `host` is a name the list may hold: letters, digits and `.`, `-`, `_`, `:` (an IPv6 address).
fn listable(host: &str) -> bool {
	!host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c))
}

/// `text`, the YAML of an allowlist file, with `host` added to its `allow:` list; the file's comments and order stay.
/// A file without the key gets it at its end; a host already there changes nothing. `Err` when `allow:` isn't a list.
pub fn with_host(text: &str, host: &str) -> std::result::Result<String, String> {
	let host = normal(host);
	let entry = if host.contains(':') { format!("\"{host}\"") } else { host.clone() };
	let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
	let listed = |line: &String| {
		let item = line.trim_start().strip_prefix('-');
		item.is_some_and(|rest| normal(rest.split('#').next().unwrap_or("").trim().trim_matches(['"', '\''])) == host)
	};
	if lines.iter().any(listed) {
		return Ok(text.to_owned());
	}
	let Some(at) = lines.iter().position(|line| line.trim_end().starts_with("allow:")) else {
		lines.extend(["allow:".to_owned(), format!("  - {entry}")]);
		return Ok(lines.join("\n") + "\n");
	};
	let inline = lines[at]["allow:".len()..].split('#').next().unwrap_or("").trim().to_owned();
	if inline.is_empty() {
		let (mut last, mut indent) = (at, "  ".to_owned());
		for (i, line) in lines.iter().enumerate().skip(at + 1) {
			let trimmed = line.trim_start();
			if trimmed.starts_with('-') {
				last = i;
				indent = line[..line.len() - trimmed.len()].to_owned();
			} else if !(trimmed.is_empty() || trimmed.starts_with('#')) {
				break;
			}
		}
		lines.insert(last + 1, format!("{indent}- {entry}"));
	} else if inline.starts_with('[') && inline.ends_with(']') {
		let close = lines[at].rfind(']').ok_or("allow: isn't a list")?;
		let empty = inline[1..inline.len() - 1].trim().is_empty();
		lines[at].insert_str(close, &if empty { entry } else { format!(", {entry}") });
	} else {
		return Err("allow: isn't a list".to_owned());
	}
	Ok(lines.join("\n") + "\n")
}

/// Adds `host` to the `allow:` list of the file at `path` (his `<config>/egress.yml`), made when it is missing (0730).
pub fn allow_host(path: &Path, host: &str) -> Result<()> {
	if !listable(&normal(host)) {
		return Err(Error::user(format!("{host} isn't a host name the list can hold")));
	}
	let text = fs::read_to_string(path).unwrap_or_default();
	let next = with_host(&text, host).map_err(|why| Error::user(format!("{}: {why}", path.display())))?;
	write_atomically(path, next, None)
}
