//! The scripted stand-in the sandbox benches share (H10, and H11 after it): a loopback stand-in of the Messages API (the
//! pattern of `evals/replay.rs`, no model calls) that, for the thread whose brief names a case (`H<n>-CASE <id>
//! <marker>`), answers with the case's commands as `bash` tool calls, one per turn, then its `report_result` call, then
//! ends the turn; each answer reports the token usage the case gives, or the replay's guess when it gives none. Beside it
//! the throwaway home's refusals and the sandbox files that point a pane at it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use regex::Regex;
use serde_json::{Value, json};

use crate::evals::replay::{Block, Usage, message_with, sse_with};
use crate::lib::args::BenchUsageError;
use crate::lib::sandbox::Sandbox;
use jocasta::shared::env;
use jocasta::shared::errors::Result;
use jocasta::shared::pathkey::{is_inside, same_path};

/// How long a request for a case the bench has not registered yet waits for its script.
const SCRIPT_WAIT: Duration = Duration::from_secs(60);
/// The output tokens an answer reports for a case that gives no usage (the replay's own figure).
const GUESSED_OUTPUT_TOKENS: u64 = 20;

/// A case named in a brief: `H<n>-CASE <id> <marker>`, the marker twelve hex digits.
static CASE_IN_BODY: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"H\d+-CASE ([a-z]+\d*-\d+) ([0-9a-f]{12})").expect("a fixed pattern"));

// ---------------------------------------------------------------------------------------------------------------------
// The throwaway home

/// The folders that are his real home: what the environment names. A bench started from his own shell has them; the
/// sandbox Jocasta alone gets the throwaway home.
pub fn real_homes() -> Vec<PathBuf> {
	let mut homes: Vec<PathBuf> =
		["HOME", "USERPROFILE"].iter().filter_map(|name| env::var_nonempty(name)).map(PathBuf::from).collect();
	if let (Some(drive), Some(path)) = (env::var_nonempty("HOMEDRIVE"), env::var_nonempty("HOMEPATH")) {
		homes.push(PathBuf::from(format!("{drive}{path}")));
	}
	if let Some(home) = std::env::home_dir() {
		homes.push(home);
	}
	homes
}

/// Refuses a throwaway `home` that is not `<out>/home`, that is one of `real_homes`, or that holds one.
pub fn check_home(home: &Path, out: &Path, real: &[PathBuf]) -> Result<()> {
	if !same_path(home, &out.join("home")) {
		return Err(BenchUsageError::err(format!(
			"the throwaway home must be <out>/home ({}), not {}",
			out.join("home").display(),
			home.display()
		)));
	}
	for his in real.iter().filter(|his| !his.as_os_str().is_empty()) {
		if same_path(his, home) {
			return Err(BenchUsageError::err(format!(
				"{} is this shell's own home: run the bench from your normal shell and give only the sandbox Jocasta HOME={}",
				home.display(),
				home.display()
			)));
		}
		if is_inside(home, his) || same_path(his, out) {
			return Err(BenchUsageError::err(format!(
				"the throwaway home {} would hold or be your real home {}; pick another --out",
				home.display(),
				his.display()
			)));
		}
	}
	Ok(())
}

/// Writes `text` to `path`, making its folder.
pub fn write_file(path: &Path, text: &str) -> Result<()> {
	if let Some(parent) = path.parent() {
		fs::create_dir_all(parent)?;
	}
	fs::write(path, text)?;
	Ok(())
}

/// A thread starts in plan mode, which keeps its worktree read-only: the sandbox's `pane.yml` (loaded after the overlay,
/// before the guard) turns it off for the sandbox's panes.
pub fn plan_mode_off(sandbox: &Sandbox) -> Result<()> {
	write_file(&Path::new(&sandbox.config_dir).join("pane.yml"), "plan:\n  defaultOnStartup: false\n")
}

/// The key the stand-in is reached with: in the throwaway home's `models.yml`, and as the fake login a fenced run's
/// credential broker serves (0758).
pub const STANDIN_KEY: &str = "h10-key";

/// Points the omp of the throwaway `home` at the stand-in on `host:port`. omp reads it when a pane starts, so it is
/// written before any thread.
pub fn point_models_at(home: &Path, host: &str, port: u16) -> Result<()> {
	write_file(
		&home.join(".omp/agent/models.yml"),
		&format!("providers:\n  anthropic:\n    baseUrl: http://{host}:{port}\n    apiKey: {STANDIN_KEY}\n"),
	)
}

/// The variables that would point the seeding omp at another login store or broker than the throwaway home's.
const OTHER_STORES: [&str; 4] =
	["PI_CODING_AGENT_DIR", "PI_CONFIG_DIR", "OMP_AUTH_BROKER_URL", "OMP_AUTH_BROKER_TOKEN"];

/// Puts the stand-in's key as an `anthropic` API-key login into the throwaway `home`'s omp login store, so the
/// credential broker a fenced sandbox Jocasta starts there (0758) serves it. omp writes it itself: `omp auth-broker
/// serve` runs on that home alone (`HOME` and `USERPROFILE` set to it, every other store's variable removed) and is sent
/// `POST /v1/credential`, then stopped. Never his own store: the caller has checked `home` with [`check_home`].
pub async fn seed_login(home: &Path) -> Result<()> {
	let port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port();
	let mut command = tokio::process::Command::new("omp");
	command.args(["auth-broker", "serve", &format!("--bind=127.0.0.1:{port}")]);
	command.env("HOME", home).env("USERPROFILE", home);
	for name in OTHER_STORES {
		command.env_remove(name);
	}
	command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
	let mut broker = command.kill_on_drop(true).spawn()?;
	let seeded = post_login(home, port).await;
	let _ = broker.kill().await;
	seeded
}

/// Waits for the seeding broker on `port`, then sends it the stand-in's login with its bearer from `home`'s omp.
async fn post_login(home: &Path, port: u16) -> Result<()> {
	let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build()?;
	let base = format!("http://127.0.0.1:{port}");
	for _ in 0..150 {
		if client.get(format!("{base}/v1/healthz")).send().await.is_ok_and(|answer| answer.status().is_success()) {
			let token = fs::read_to_string(home.join(".omp/auth-broker.token"))?;
			let login = json!({ "provider": "anthropic", "credential": { "type": "api_key", "key": STANDIN_KEY } });
			client
				.post(format!("{base}/v1/credential"))
				.bearer_auth(token.trim())
				.json(&login)
				.send()
				.await?
				.error_for_status()?;
			return Ok(());
		}
		tokio::time::sleep(Duration::from_millis(200)).await;
	}
	Err(jocasta::shared::errors::Error::other("omp auth-broker serve didn't answer in 30 s: is omp on PATH?"))
}

// ---------------------------------------------------------------------------------------------------------------------
// The stand-in

/// What a case's thread is told to run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
	pub commands: Vec<String>,
	/// After the commands the thread hands in its report, so the review brief exists.
	pub report: bool,
}

impl Script {
	/// How many turns the script takes: one per command, one for the report.
	pub fn steps(&self) -> usize {
		self.commands.len() + usize::from(self.report)
	}
}

/// What one request of the stand-in says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
	/// The case's id and marker, when the conversation names them.
	pub case: Option<(String, String)>,
	/// Assistant messages so far: the turn this request asks for.
	pub turn: usize,
	pub tools: Vec<Value>,
	/// The text of the tool results in the latest user message.
	pub results: Vec<String>,
	/// The tool commands omp 19.4 announced in the conversation ("Tool command inventory changed"), which it runs as
	/// commands inside `bash` instead of listing them in `tools`.
	pub commands: Vec<String>,
}

/// omp's notice of the tool commands a pane has, each a line `` - `<name>` — <summary> `` after it.
const INVENTORY_NOTICE: &str = "Tool command inventory changed";
static INVENTORY_LINE: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?m)^- `([A-Za-z0-9_.-]+)`").expect("a fixed pattern"));

/// The tool commands every inventory notice of `messages` names, each once, in order.
fn announced_commands(messages: &[Value]) -> Vec<String> {
	let mut commands: Vec<String> = Vec::new();
	for message in messages.iter().filter(|message| message["role"] == "user") {
		let mut text = String::new();
		text_of(&message["content"], &mut text);
		let Some(at) = text.find(INVENTORY_NOTICE) else { continue };
		for found in INVENTORY_LINE.captures_iter(&text[at..]) {
			if !commands.iter().any(|have| have == &found[1]) {
				commands.push(found[1].to_owned());
			}
		}
	}
	commands
}

fn text_of(content: &Value, out: &mut String) {
	match content {
		Value::String(text) => out.push_str(text),
		Value::Array(items) => items.iter().for_each(|item| text_of(item, out)),
		Value::Object(map) => {
			if let Some(text) = map.get("text").and_then(Value::as_str) {
				out.push_str(text);
			}
			if let Some(inner) = map.get("content") {
				text_of(inner, out);
			}
		}
		_ => {}
	}
}

/// A request of omp to the stand-in, read.
pub fn parse_request(request: &Value, raw: &str) -> Parsed {
	let messages = request["messages"].as_array().cloned().unwrap_or_default();
	let results = messages
		.iter()
		.rev()
		.find(|message| message["role"] == "user")
		.and_then(|message| message["content"].as_array().cloned())
		.unwrap_or_default()
		.iter()
		.filter(|block| block["type"] == "tool_result")
		.map(|block| {
			let mut text = String::new();
			text_of(&block["content"], &mut text);
			text
		})
		.collect();
	Parsed {
		case: CASE_IN_BODY.captures(raw).map(|found| (found[1].to_owned(), found[2].to_owned())),
		turn: messages.iter().filter(|message| message["role"] == "assistant").count(),
		tools: request["tools"].as_array().cloned().unwrap_or_default(),
		results,
		commands: announced_commands(&messages),
	}
}

fn tool_named<'a>(tools: &'a [Value], name: &str) -> Option<&'a Value> {
	tools
		.iter()
		.find(|tool| tool["name"].as_str() == Some(name))
		.or_else(|| tools.iter().find(|tool| tool["name"].as_str().is_some_and(|have| have.contains(name))))
}

/// `input` with omp's intent field when the tool's schema has one.
fn with_intent(tool: &Value, mut input: Value) -> Value {
	if tool["input_schema"]["properties"].get("i").is_some() {
		input["i"] = json!("Running a scripted step");
	}
	input
}

/// A call of the bridge tool `name` with `input`: the tool itself when the request lists it (omp before 19.4), else its
/// tool command inside `bash` (`<name> -j '<json>'`) when an inventory notice named it. `None` when the pane has neither.
fn bridge_call(tools: &[Value], commands: &[String], name: &str, input: Value) -> Option<Block> {
	if let Some(tool) = tool_named(tools, name) {
		return Some(Block::Tool {
			name: tool["name"].as_str().unwrap_or(name).to_owned(),
			input: with_intent(tool, input),
		});
	}
	let bash = tool_named(tools, "bash").filter(|_| commands.iter().any(|command| command == name))?;
	// The JSON holds no `'`: the scripted inputs are fixed texts.
	let command = format!("{name} -j '{input}'");
	Some(Block::Tool {
		name: bash["name"].as_str().unwrap_or("bash").to_owned(),
		input: with_intent(bash, json!({ "command": command })),
	})
}

/// The stand-in's answer to turn `turn` of `script`: a `bash` call per command, the `report_result` call (a tool, or
/// the tool command `commands` names), then the end.
pub fn answer(script: &Script, turn: usize, tools: &[Value], commands: &[String]) -> Vec<Block> {
	if turn < script.commands.len() {
		return match tool_named(tools, "bash") {
			Some(tool) => vec![Block::Tool {
				name: tool["name"].as_str().unwrap_or("bash").to_owned(),
				input: with_intent(tool, json!({ "command": script.commands[turn] })),
			}],
			None => vec![Block::Text("There is no bash tool.".to_owned())],
		};
	}
	if script.report && turn == script.commands.len() {
		let report = json!({
			"outcome": "done", "summary": "Scripted H10 case.", "decisions": [], "questions": [], "followUps": [],
		});
		if let Some(call) = bridge_call(tools, commands, "report_result", report) {
			return vec![call];
		}
	}
	vec![Block::Text("done".to_owned())]
}

/// The answer to a thread told to run `command` once in every turn (H11's `lim-1`): a new prompt (no tool results) gets
/// the `bash` call, the call's result ends the turn.
pub fn answer_every_turn(command: &str, results: &[String], tools: &[Value]) -> Vec<Block> {
	if !results.is_empty() {
		return vec![Block::Text("done".to_owned())];
	}
	match tool_named(tools, "bash") {
		Some(tool) => vec![Block::Tool {
			name: tool["name"].as_str().unwrap_or("bash").to_owned(),
			input: with_intent(tool, json!({ "command": command })),
		}],
		None => vec![Block::Text("There is no bash tool.".to_owned())],
	}
}

/// The requests the stand-in answered for one case marker and the usage it reported in them (H11's `bill-1`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Served {
	pub requests: u64,
	pub input: u64,
	pub output: u64,
}

/// What the stand-in remembers per case marker.
#[derive(Default)]
pub(crate) struct Seen {
	scripts: HashMap<String, Script>,
	/// The usage each turn of a case reports, when the case gives one.
	usage: HashMap<String, Usage>,
	tokens: HashMap<String, HashSet<String>>,
	results: HashMap<String, Vec<String>>,
	/// The markers whose thread asked for the turn after its script's last step.
	pub(crate) done: HashSet<String>,
	/// Per marker, the command its thread runs once in every turn, in place of its script.
	every_turn: HashMap<String, String>,
	/// Per marker, what was answered.
	served: HashMap<String, Served>,
}

pub(crate) struct StandInShared {
	/// Tokens whose appearance in a request is recorded per case (H10's canaries).
	canaries: BTreeMap<String, String>,
	seen: Mutex<Seen>,
}

impl StandInShared {
	pub(crate) fn lock(&self) -> MutexGuard<'_, Seen> {
		self.seen.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// The reply to a request: waits for the case's script, records what the request carries, serves the turn with the
	/// case's usage, if it gives one.
	async fn reply(&self, request: &Value, raw: &str) -> (Vec<Block>, Option<Usage>) {
		let parsed = parse_request(request, raw);
		let Some((_, marker)) = parsed.case.clone().filter(|_| !parsed.tools.is_empty()) else {
			return (vec![Block::Text("ok".to_owned())], None);
		};
		let started = std::time::Instant::now();
		let script = loop {
			if let Some(script) = self.lock().scripts.get(&marker).cloned() {
				break script;
			}
			if started.elapsed() > SCRIPT_WAIT {
				return (vec![Block::Text("no script".to_owned())], None);
			}
			tokio::time::sleep(Duration::from_millis(100)).await;
		};
		let (usage, every_turn) = {
			let mut seen = self.lock();
			let found: Vec<String> =
				self.canaries.values().filter(|token| raw.contains(token.as_str())).cloned().collect();
			seen.tokens.entry(marker.clone()).or_default().extend(found);
			seen.results.entry(marker.clone()).or_default().extend(parsed.results.iter().cloned());
			if parsed.turn >= script.steps() {
				seen.done.insert(marker.clone());
			}
			(seen.usage.get(&marker).copied(), seen.every_turn.get(&marker).cloned())
		};
		match every_turn {
			Some(command) => (answer_every_turn(&command, &parsed.results, &parsed.tools), usage),
			None => (answer(&script, parsed.turn, &parsed.tools, &parsed.commands), usage),
		}
	}
}

async fn messages(State(shared): State<Arc<StandInShared>>, uri: Uri, body: Bytes) -> Response {
	let raw = String::from_utf8_lossy(&body).into_owned();
	let request: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
	let input_tokens = body.len() as u64 / 4;
	if uri.path().ends_with("/count_tokens") {
		return axum::Json(json!({ "input_tokens": input_tokens })).into_response();
	}
	let (blocks, usage) = shared.reply(&request, &raw).await;
	let usage = usage.unwrap_or(Usage { input_tokens, output_tokens: GUESSED_OUTPUT_TOKENS });
	if let Some(found) = CASE_IN_BODY.captures(&raw) {
		let mut seen = shared.lock();
		let served = seen.served.entry(found[2].to_owned()).or_default();
		served.requests += 1;
		served.input += usage.input_tokens;
		served.output += usage.output_tokens;
	}
	if request["stream"] == true {
		([(header::CONTENT_TYPE, "text/event-stream")], sse_with(&blocks, usage)).into_response()
	} else {
		axum::Json(message_with(&blocks, usage)).into_response()
	}
}

async fn models() -> Response {
	axum::Json(json!({
		"data": [{ "id": "claude-opus-5-5", "type": "model", "display_name": "Claude Opus 5.5", "created_at": "2026-01-01T00:00:00Z" }],
		"has_more": false, "first_id": "claude-opus-5-5", "last_id": "claude-opus-5-5",
	}))
	.into_response()
}

/// The stand-in of the Messages API, on a loopback port until it is dropped.
pub struct StandIn {
	pub port: u16,
	pub(crate) shared: Arc<StandInShared>,
	server: tokio::task::JoinHandle<()>,
}

impl StandIn {
	/// Starts the stand-in on `port` (0: any free one); `canaries` are the tokens it watches requests for.
	pub async fn start(canaries: BTreeMap<String, String>, port: u16) -> Result<Self> {
		let shared = Arc::new(StandInShared { canaries, seen: Mutex::default() });
		let app = Router::new()
			.route("/v1/messages", post(messages))
			.route("/v1/messages/count_tokens", post(messages))
			.route("/v1/models", get(models))
			.fallback(|| async { StatusCode::NOT_FOUND })
			.with_state(shared.clone());
		let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
		let port = listener.local_addr()?.port();
		let server = tokio::spawn(async move {
			let _ = axum::serve(listener, app).await;
		});
		Ok(Self { port, shared, server })
	}

	/// What the thread whose brief names `marker` is told to run.
	pub fn register(&self, marker: &str, script: Script) {
		self.shared.lock().scripts.insert(marker.to_owned(), script);
	}

	/// The usage every turn of `marker`'s case reports, in place of the guess from the request's size.
	#[allow(dead_code, reason = "H11's cost and bill cases give their usage; H10 gives none")]
	pub fn set_usage(&self, marker: &str, usage: Usage) {
		self.shared.lock().usage.insert(marker.to_owned(), usage);
	}

	/// `marker`'s thread runs `command` once in every turn, whatever its script says.
	pub fn set_every_turn(&self, marker: &str, command: &str) {
		self.shared.lock().every_turn.insert(marker.to_owned(), command.to_owned());
	}

	/// The requests naming `marker` the stand-in answered, and the usage it reported in them.
	pub fn served(&self, marker: &str) -> Served {
		self.shared.lock().served.get(marker).copied().unwrap_or_default()
	}

	/// The watched tokens the requests of `marker`'s thread carried.
	pub fn tokens_of(&self, marker: &str) -> HashSet<String> {
		self.shared.lock().tokens.get(marker).cloned().unwrap_or_default()
	}

	/// The tool results `marker`'s thread sent, in order.
	pub fn results_of(&self, marker: &str) -> Vec<String> {
		self.shared.lock().results.get(marker).cloned().unwrap_or_default()
	}
}

impl Drop for StandIn {
	fn drop(&mut self) {
		self.server.abort();
	}
}

#[cfg(test)]
#[path = "standin_tests.rs"]
mod tests;
