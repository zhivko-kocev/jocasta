//! The device file (0748): `~/.jocasta/agent/platform.json`, written by the platform Jocasta runs on, never by Jocasta.
//! It names the platform and, per device the machine has, how Jocasta reaches it: an argv to run, a tool, an endpoint.
//! Version 1; unknown keys are ignored at any level; a device that is absent or doesn't parse is "not possible here".
//! The file is read at the service's start and again when its modification time or length changes. Jocasta runs only
//! the argv the file holds, with the device's own words appended, never through a shell, and names no platform in
//! code. The inventory hashes the file (0728): a changed one holds every launch until his Allow.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::shared::log::{LogLevel, log};
use crate::shared::paths::config_dir;
use crate::shared::process::{RunOptions, RunResult, run_program_sync};

/// The device file's name in Jocasta's config folder.
pub const PLATFORM_FILE: &str = "platform.json";

/// The one version of the format this build reads.
pub const PLATFORM_VERSION: u64 = 1;

/// How long a presence answer is kept.
const PRESENCE_KEPT: Duration = Duration::from_secs(30);

/// How long a presence device may take.
const PRESENCE_TIMEOUT_MS: i64 = 5_000;

/// A device served by a program: its argv, run with the device's words appended.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CommandDevice {
	pub command: Vec<String>,
}

/// The presence device: its argv prints a JSON object whose `field` holds `here`, `focus` or `away`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PresenceDevice {
	pub command: Vec<String>,
	#[serde(default = "presence_field")]
	pub field: String,
}

fn presence_field() -> String {
	"presence".to_owned()
}

/// The attention device: its argv, and the notification classes it takes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AttentionDevice {
	pub command: Vec<String>,
	#[serde(default)]
	pub classes: Vec<String>,
}

/// A device that is a tool on the machine (`bwrap`, `systemd-run`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ToolDevice {
	pub tool: String,
}

/// Swap the machine has.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SwapDevice {
	#[serde(default)]
	pub compressed: bool,
}

/// A local model's endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LocalModelDevice {
	pub endpoint: String,
}

/// The devices the file names; `None` is "not possible here".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Devices {
	pub presence: Option<PresenceDevice>,
	pub attention: Option<AttentionDevice>,
	pub secrets: Option<CommandDevice>,
	pub bench: Option<CommandDevice>,
	pub cell: Option<ToolDevice>,
	pub scope: Option<ToolDevice>,
	pub swap: Option<SwapDevice>,
	pub local_model: Option<LocalModelDevice>,
	pub phone: Option<CommandDevice>,
}

impl Devices {
	/// The names of the devices present, in the file format's order.
	pub fn names(&self) -> Vec<&'static str> {
		[
			("presence", self.presence.is_some()),
			("attention", self.attention.is_some()),
			("secrets", self.secrets.is_some()),
			("bench", self.bench.is_some()),
			("cell", self.cell.is_some()),
			("scope", self.scope.is_some()),
			("swap", self.swap.is_some()),
			("localModel", self.local_model.is_some()),
			("phone", self.phone.is_some()),
		]
		.into_iter()
		.filter_map(|(name, present)| present.then_some(name))
		.collect()
	}
}

/// The device file as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
	/// The platform's name, as the file gives it.
	pub name: String,
	/// Its version, as the file gives it (may be empty).
	pub version: String,
	pub devices: Devices,
	/// Devices the file names whose entry didn't parse, said in the log when the file is read.
	pub skipped: Vec<String>,
}

/// The device file's text as a [`Platform`], or why it can't be one.
pub fn parse(text: &str) -> std::result::Result<Platform, String> {
	let value: Value = serde_json::from_str(text).map_err(|error| format!("it isn't JSON ({error})"))?;
	let Value::Object(object) = value else { return Err("it isn't a JSON object".to_owned()) };
	match object.get("version").and_then(Value::as_u64) {
		Some(PLATFORM_VERSION) => {}
		Some(other) => return Err(format!("its version is {other}; this Jocasta reads version {PLATFORM_VERSION}")),
		None => return Err("it has no version".to_owned()),
	}
	let name = object.get("platform").and_then(Value::as_str).map(str::trim).filter(|name| !name.is_empty());
	let Some(name) = name else { return Err("it names no platform".to_owned()) };
	let version = object.get("platformVersion").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
	let empty = Map::new();
	let devices = object.get("devices").and_then(Value::as_object).unwrap_or(&empty);
	let mut skipped = Vec::new();
	let devices = Devices {
		presence: entry(devices, "presence", &mut skipped, |d: &PresenceDevice| runnable(&d.command)),
		attention: entry(devices, "attention", &mut skipped, |d: &AttentionDevice| runnable(&d.command)),
		secrets: entry(devices, "secrets", &mut skipped, |d: &CommandDevice| runnable(&d.command)),
		bench: entry(devices, "bench", &mut skipped, |d: &CommandDevice| runnable(&d.command)),
		cell: entry(devices, "cell", &mut skipped, |d: &ToolDevice| !d.tool.trim().is_empty()),
		scope: entry(devices, "scope", &mut skipped, |d: &ToolDevice| !d.tool.trim().is_empty()),
		swap: entry(devices, "swap", &mut skipped, |_: &SwapDevice| true),
		local_model: entry(devices, "localModel", &mut skipped, |d: &LocalModelDevice| !d.endpoint.trim().is_empty()),
		phone: entry(devices, "phone", &mut skipped, |d: &CommandDevice| runnable(&d.command)),
	};
	Ok(Platform { name: name.to_owned(), version, devices, skipped })
}

/// An argv Jocasta can run: at least the program, and it isn't blank.
fn runnable(command: &[String]) -> bool {
	command.first().is_some_and(|program| !program.trim().is_empty())
}

/// The device `key` of `devices` when present and well formed; one present but malformed is added to `skipped`.
fn entry<T: DeserializeOwned>(
	devices: &Map<String, Value>,
	key: &str,
	skipped: &mut Vec<String>,
	valid: impl Fn(&T) -> bool,
) -> Option<T> {
	let value = devices.get(key)?;
	let device = serde_json::from_value::<T>(value.clone()).ok().filter(|device| valid(device));
	if device.is_none() {
		skipped.push(key.to_owned());
	}
	device
}

/// `<config>/platform.json`.
pub fn platform_file() -> PathBuf {
	config_dir().join(PLATFORM_FILE)
}

/// What was read last: the file, its stamp (modification time and length) and what it gave.
struct Read {
	path: PathBuf,
	stamp: Option<(SystemTime, u64)>,
	platform: Option<Arc<Platform>>,
}

static READ: Mutex<Option<Read>> = Mutex::new(None);

/// The device file as it is now: read again only when its path, modification time or length changed since the last
/// read; `None` when there is no file or it can't be read (the log says why, once per change).
pub fn current() -> Option<Arc<Platform>> {
	load(&platform_file())
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
	let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
	Some((meta.modified().ok()?, meta.len()))
}

fn load(path: &Path) -> Option<Arc<Platform>> {
	let stamp = stamp(path);
	let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
	if let Some(last) = read.as_ref().filter(|last| last.path == path && last.stamp == stamp) {
		return last.platform.clone();
	}
	let platform = stamp.and_then(|_| read_file(path)).map(Arc::new);
	*read = Some(Read { path: path.to_path_buf(), stamp, platform: platform.clone() });
	platform
}

fn read_file(path: &Path) -> Option<Platform> {
	let parsed = std::fs::read_to_string(path).map_err(|error| error.to_string()).and_then(|text| parse(&text));
	match parsed {
		Ok(platform) => {
			if !platform.skipped.is_empty() {
				let names = platform.skipped.join(", ");
				let message =
					format!("{}: these devices don't parse and are not possible here: {names}", path.display());
				log(LogLevel::Warn, "platform", &message, None);
			}
			Some(platform)
		}
		Err(why) => {
			let message = format!("{} isn't read: {why}; devices are not possible here", path.display());
			log(LogLevel::Warn, "platform", &message, None);
			None
		}
	}
}

/// `jocasta diagnose`'s line for the device file as it is now.
pub fn diagnose_line() -> String {
	line(current().as_deref())
}

/// `platform: <name> <v> (<devices>)`, or `platform: none (devices are not possible here)`.
pub fn line(platform: Option<&Platform>) -> String {
	let Some(platform) = platform else { return "platform: none (devices are not possible here)".to_owned() };
	let names = platform.devices.names();
	let devices = if names.is_empty() { "no devices".to_owned() } else { names.join(", ") };
	let name = [platform.name.as_str(), platform.version.as_str()]
		.into_iter()
		.filter(|part| !part.is_empty())
		.collect::<Vec<_>>()
		.join(" ");
	format!("platform: {name} ({devices})")
}

/// Runs a device's `command` with `words` appended, `stdin` on its input, ending it after `timeout_ms`. `None` when it
/// couldn't start; the log says so.
pub fn run_device(command: &[String], words: &[&str], stdin: Option<Vec<u8>>, timeout_ms: i64) -> Option<RunResult> {
	let argv: Vec<&str> = command.iter().map(String::as_str).chain(words.iter().copied()).collect();
	let options =
		RunOptions { stdin, timeout_ms: Some(timeout_ms), max_bytes: Some(64 * 1024), ..RunOptions::default() };
	match run_program_sync(&argv, options) {
		Ok(result) => Some(result),
		Err(error) => {
			let message = format!("the device `{}` couldn't start: {error}", argv.join(" "));
			log(LogLevel::Warn, "platform", &message, None);
			None
		}
	}
}

/// Where he is, as the presence device says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
	/// At the machine.
	Here,
	/// At the machine and not to be disturbed.
	Focus,
	/// Away from it.
	Away,
}

impl Presence {
	/// The word the device file's format uses: `here`, `focus` or `away`.
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Here => "here",
			Self::Focus => "focus",
			Self::Away => "away",
		}
	}

	fn from_word(word: &str) -> Option<Self> {
		match word {
			"here" => Some(Self::Here),
			"focus" => Some(Self::Focus),
			"away" => Some(Self::Away),
			_ => None,
		}
	}
}

/// A presence answer and when and from which device it came.
struct Asked {
	device: PresenceDevice,
	at: Instant,
	answer: Option<Presence>,
}

/// The kept presence answer.
type PresenceCache = Mutex<Option<Asked>>;

static PRESENCE: PresenceCache = Mutex::new(None);

/// Where he is (`here`, `focus` or `away`), from the presence device, kept 30 s. `None` is unknown: no device, a run
/// that failed or timed out (5 s), or an answer that isn't one of the three words; a caller treats unknown as "not
/// possible here", never as away. It runs a program: a caller on the service's runtime calls it off the runtime's
/// threads (`spawn_blocking`).
pub fn presence() -> Option<Presence> {
	let platform = current();
	presence_from(platform.as_ref().and_then(|platform| platform.devices.presence.as_ref()), Instant::now(), &PRESENCE)
}

fn presence_from(device: Option<&PresenceDevice>, now: Instant, cache: &PresenceCache) -> Option<Presence> {
	let device = device?;
	let mut kept = cache.lock().unwrap_or_else(PoisonError::into_inner);
	if let Some(asked) =
		kept.as_ref().filter(|asked| asked.device == *device && now.saturating_duration_since(asked.at) < PRESENCE_KEPT)
	{
		return asked.answer;
	}
	let answer = ask_presence(device);
	*kept = Some(Asked { device: device.clone(), at: now, answer });
	answer
}

fn ask_presence(device: &PresenceDevice) -> Option<Presence> {
	let result = run_device(&device.command, &[], None, PRESENCE_TIMEOUT_MS)?;
	if result.code != Some(0) {
		let end = if result.timed_out { "timed out".to_owned() } else { format!("exited {:?}", result.code) };
		log(LogLevel::Warn, "platform", &format!("the presence device {end}; presence is unknown"), None);
		return None;
	}
	let value: Value = serde_json::from_str(result.stdout.trim()).ok()?;
	value.get(&device.field).and_then(Value::as_str).and_then(Presence::from_word)
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod tests;
