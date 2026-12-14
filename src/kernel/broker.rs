//! The credential broker (0758): a fenced thread's omp reaches its models without his logins in its sandbox. The service
//! runs `omp auth-broker serve` on his own login store and `omp auth-gateway serve` beside it, both outside every fence,
//! from the first fenced launch until the service stops. Each served thread gets a client token of its own (its
//! SHA-256 in `<data>/gateway/clients.json`, which the gateway re-reads within 10 s) and an agent folder of its own,
//! `<thread dir>/agent`: his settings bound read-only, a copy of his model catalog (`models.db`, no logins), and a
//! generated `models.yml` that sends every provider the gateway serves to the gateway's reserved name
//! ([`GATEWAY_HOST`]) with the thread's token. The pane reaches that name through its proxy, so each model call is a
//! line of its network log. A broker he runs himself (`OMP_AUTH_BROKER_URL`) is used instead of starting one.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::process::{Child, Command};

use crate::kernel::egress_fence::GATEWAY_HOST;
use crate::kernel::fence::Served;
use crate::kernel::process::{RunOptions, run_program};
use crate::shared::env;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::log::{LogLevel, log};
use crate::shared::pathkey::real_path;
use crate::shared::paths::{data_dir, omp_agent_dir, omp_config_root};

#[cfg(test)]
#[path = "broker_tests.rs"]
mod tests;

/// A served thread's agent folder, in its thread folder.
pub const AGENT_DIR: &str = "agent";

/// The gateway's scoped clients, in `<data>/gateway/`.
pub const CLIENTS_FILE: &str = "clients.json";

/// The generated model providers in a served thread's agent folder.
pub const MODELS_FILE: &str = "models.yml";

/// omp's model catalog cache: copied from his agent folder, so the pane's omp doesn't probe the catalog hosts again.
const MODELS_DB: &str = "models.db";

/// The names in his agent folder a served pane's omp loads: the snapshot's settings files and skills, and the files and
/// folders the inventory (0728) hashes. Each that exists is bound read-only into the thread's agent folder.
pub const SETTINGS: [&str; 16] = [
	"config.yml",
	"config.yaml",
	"settings.json",
	"keybindings.yml",
	"lsp.json",
	"secrets.yml",
	"WATCHDOG.md",
	"mcp.json",
	".mcp.json",
	"extensions",
	"skills",
	"agents",
	"commands",
	"hooks",
	"tools",
	"rules",
];

/// The variables that carry a model provider's key, send a provider elsewhere than the gateway, or name his broker; a
/// served pane loses them (and any `*_API_KEY`).
const PROVIDER_VARS: [&str; 19] = [
	"ANTHROPIC_API_KEY",
	"ANTHROPIC_BASE_URL",
	"ANTHROPIC_AUTH_TOKEN",
	"ANTHROPIC_OAUTH_TOKEN",
	"ANTHROPIC_FOUNDRY_API_KEY",
	"OPENAI_API_KEY",
	"AZURE_OPENAI_API_KEY",
	"GEMINI_API_KEY",
	"GOOGLE_API_KEY",
	"GOOGLE_CLOUD_API_KEY",
	"OPENROUTER_API_KEY",
	"XAI_API_KEY",
	"GROQ_API_KEY",
	"MISTRAL_API_KEY",
	"DEEPSEEK_API_KEY",
	"CEREBRAS_API_KEY",
	"COPILOT_GITHUB_TOKEN",
	BROKER_URL,
	BROKER_TOKEN,
];

/// omp's variables naming the broker a gateway (or a client) uses.
const BROKER_URL: &str = "OMP_AUTH_BROKER_URL";
const BROKER_TOKEN: &str = "OMP_AUTH_BROKER_TOKEN";

/// The token files omp keeps in its config root.
const BROKER_TOKEN_FILE: &str = "auth-broker.token";
const GATEWAY_TOKEN_FILE: &str = "auth-gateway.token";

/// How long each of the pair has to answer its health check after it starts.
const START_WAIT: Duration = Duration::from_secs(20);
/// How long the gateway has to end after SIGTERM, and the broker: up to 125 s while it finishes a token refresh in
/// flight (a refresh cut short could lose his rotated login), so it is never killed sooner.
const GATEWAY_STOP_WAIT: Duration = Duration::from_secs(10);
const BROKER_STOP_WAIT: Duration = Duration::from_secs(130);
/// How long a launch waits for the gateway to take a new thread's token (it re-reads its clients every 10 s).
const TOKEN_WAIT: Duration = Duration::from_secs(15);

/// The ports the pair is tried on first, from the data folder's hash, so a pane that outlives a service restart finds
/// the gateway at the same port when it is free.
const FIRST_PORT: u16 = 40_000;
const PORT_SPAN: u64 = 8_000;
const PORT_TRIES: u64 = 32;

/// What the running gateway serves: its loopback port and the providers his logins cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Serving {
	pub port: u16,
	pub providers: Vec<String>,
}

/// The pair while it runs; `broker` is none when he runs his own.
struct Running {
	broker: Option<Child>,
	gateway: Child,
	serving: Serving,
}

/// The credential broker in the service.
#[derive(Default)]
pub struct Broker {
	running: tokio::sync::Mutex<Option<Running>>,
	/// The gateway's port while it runs (0: none), for the proxy's connections.
	port: AtomicU16,
	/// Tests: the gateway as if it ran. A test never starts omp.
	pretend: Mutex<Option<Serving>>,
}

impl Broker {
	/// The gateway's loopback port while it runs.
	pub fn gateway_port(&self) -> Option<u16> {
		Some(self.port.load(Ordering::SeqCst)).filter(|port| *port != 0)
	}

	/// Tests: the gateway as if it ran on `port`, serving `providers`.
	#[cfg(test)]
	pub fn pretend(&self, port: u16, providers: &[&str]) {
		let providers = providers.iter().map(|name| (*name).to_owned()).collect();
		*self.pretend.lock().unwrap_or_else(PoisonError::into_inner) = Some(Serving { port, providers });
		self.port.store(port, Ordering::SeqCst);
	}

	/// The agent folder the thread `task` of `project` (its folder `thread_dir`) runs from, served by the gateway: the
	/// pair started first when it isn't running (`omp` is how omp starts), the thread's client token (the one its agent
	/// folder already holds while the clients file still names it for the same providers, so a relaunch doesn't wait
	/// for the gateway's next read; else a new one), its agent folder written, the worktree's session folder made. An
	/// error leaves the thread to run as before, with his logins.
	pub async fn serve(
		&self,
		omp: &[String],
		(project, task): (&str, &str),
		thread_dir: &Path,
		worktree: &Path,
	) -> Result<Served> {
		let serving = self.ensure(omp).await?;
		let clients = clients_file();
		let name = client_name(project, task);
		let dir = thread_dir.join(AGENT_DIR);
		let token = match held_token(&dir.join(MODELS_FILE), &clients, &name, &serving.providers) {
			Some(token) => token,
			None => {
				let token = new_token();
				set_client(&clients, &name, Some((&token_sha256(&token), &serving.providers)))?;
				token
			}
		};
		// The gateway reads a new client within 10 s; a model call before that gets `401` and the first turn fails. A
		// held token is known already: the first look answers.
		if !token_taken(serving.port, &token, TOKEN_WAIT).await {
			let line = format!("the credential gateway didn't take {task}'s token in {} s", TOKEN_WAIT.as_secs());
			log(LogLevel::Warn, "broker", &line, None);
		}
		std::fs::create_dir_all(&dir)?;
		write_atomically(&dir.join(MODELS_FILE), models_yml(serving.port, &token, &serving.providers), Some(0o600))?;
		let his = omp_agent_dir(None);
		if let Err(error) = seed_models_db(&his.join(MODELS_DB), &dir.join(MODELS_DB)) {
			log(LogLevel::Warn, "broker", &format!("{MODELS_DB} wasn't copied for {task}: {error}"), None);
		}
		let home = std::env::home_dir().ok_or_else(|| Error::other("no home folder"))?;
		let tmp = env::var_nonempty("TMPDIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
		let sessions = session_dir_name(worktree, &home, &tmp);
		std::fs::create_dir_all(his.join("sessions").join(&sessions))?;
		std::fs::create_dir_all(dir.join("sessions").join(&sessions))?;
		let names = env::vars().into_iter().map(|(name, _)| name.to_string_lossy().into_owned());
		Ok(Served {
			dir,
			settings: SETTINGS.map(str::to_owned).to_vec(),
			sessions,
			config_root: omp_config_root(),
			unset: provider_vars(names),
		})
	}

	/// The thread is gone for good: its token is taken out of the gateway's clients (it gets `401` within 10 s).
	pub fn forget(&self, project: &str, task: &str) {
		let file = clients_file();
		if file.exists()
			&& let Err(error) = set_client(&file, &client_name(project, task), None)
		{
			log(LogLevel::Warn, "broker", &format!("{task}'s gateway token wasn't removed: {error}"), None);
		}
	}

	/// Ends the pair: SIGTERM, then the gateway's wait and the broker's (bounded), then SIGKILL.
	pub async fn stop(&self) {
		let Some(running) = self.running.lock().await.take() else { return };
		self.port.store(0, Ordering::SeqCst);
		let Running { broker, mut gateway, .. } = running;
		end(&mut gateway, GATEWAY_STOP_WAIT).await;
		if let Some(mut broker) = broker {
			end(&mut broker, BROKER_STOP_WAIT).await;
		}
	}

	/// What the gateway serves, started first when it isn't running (or ended since).
	async fn ensure(&self, omp: &[String]) -> Result<Serving> {
		if cfg!(test) {
			let pretend = self.pretend.lock().unwrap_or_else(PoisonError::into_inner).clone();
			return pretend.ok_or_else(|| Error::other("no credential broker runs in a test"));
		}
		let mut running = self.running.lock().await;
		if let Some(have) = running.as_mut() {
			if matches!(have.gateway.try_wait(), Ok(None)) {
				return Ok(have.serving.clone());
			}
			log(LogLevel::Warn, "broker", "the credential gateway ended; starting it again", None);
		}
		if let Some(old) = running.take() {
			let Running { broker, mut gateway, .. } = old;
			end(&mut gateway, GATEWAY_STOP_WAIT).await;
			if let Some(mut broker) = broker {
				end(&mut broker, BROKER_STOP_WAIT).await;
			}
		}
		let started = start(omp).await?;
		self.port.store(started.serving.port, Ordering::SeqCst);
		let serving = started.serving.clone();
		*running = Some(started);
		Ok(serving)
	}
}

/// Tests: a gateway on a loopback port that, as omp's does, re-reads the clients file only every `reload`: `GET
/// /v1/models` answers `200` to a bearer whose digest it has read, else `401`. Ends with the test's runtime.
#[cfg(test)]
pub(crate) async fn fake_gateway(reload: Duration) -> u16 {
	use std::collections::HashSet;
	use std::sync::Arc;
	use std::time::Instant;

	use axum::http::{HeaderMap, StatusCode, header};

	let file = clients_file();
	let read = move || -> HashSet<String> {
		let clients: Map<String, Value> =
			std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
		clients.values().filter_map(|client| client["tokenSha256"].as_str().map(str::to_owned)).collect()
	};
	let known = Arc::new(Mutex::new((Instant::now(), read())));
	let models = move |headers: HeaderMap| {
		let (known, read) = (Arc::clone(&known), read.clone());
		async move {
			let bearer = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
			let digest = bearer.and_then(|value| value.strip_prefix("Bearer ")).map(token_sha256);
			let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
			if known.0.elapsed() >= reload {
				*known = (Instant::now(), read());
			}
			if digest.is_some_and(|digest| known.1.contains(&digest)) {
				(StatusCode::OK, axum::Json(json!({ "data": [] })))
			} else {
				(StatusCode::UNAUTHORIZED, axum::Json(json!({ "error": "unauthorized" })))
			}
		}
	};
	let app = axum::Router::new().route("/v1/models", axum::routing::get(models));
	let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");
	let port = listener.local_addr().expect("its address").port();
	tokio::spawn(async move { axum::serve(listener, app).await });
	port
}

/// `<data>/gateway`: the clients file and the pair's logs.
pub fn gateway_dir() -> PathBuf {
	data_dir().join("gateway")
}

fn clients_file() -> PathBuf {
	gateway_dir().join(CLIENTS_FILE)
}

/// The client's name in `clients.json`, which the gateway logs with each request.
pub fn client_name(project: &str, task: &str) -> String {
	format!("thread-{project}-{task}")
}

/// 32 random bytes as hex.
fn new_token() -> String {
	let mut bytes = [0_u8; 32];
	getrandom::fill(&mut bytes).expect("the OS has random bytes");
	hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
	bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The hex SHA-256 of a bearer token, as `clients.json` holds it.
pub fn token_sha256(token: &str) -> String {
	hex(&Sha256::digest(token.as_bytes()))
}

/// The clients file at `file`, as a map; an empty one when it is missing or unreadable.
fn read_clients(file: &Path) -> Map<String, Value> {
	std::fs::read_to_string(file)
		.ok()
		.and_then(|text| serde_json::from_str::<Value>(&text).ok())
		.and_then(|value| value.as_object().cloned())
		.unwrap_or_default()
}

/// A client's entry: its token's digest, and each provider as `<provider>/*`.
fn client_entry(digest: &str, providers: &[String]) -> Value {
	let models: Vec<String> = providers.iter().map(|provider| format!("{provider}/*")).collect();
	json!({ "tokenSha256": digest, "models": models })
}

/// Sets the client `name` in the clients file at `file` (its token's digest, and each provider as `<provider>/*`), or
/// removes it with `None`; the other clients are kept. Written atomically, 0600.
pub fn set_client(file: &Path, name: &str, entry: Option<(&str, &[String])>) -> Result<()> {
	let mut clients = read_clients(file);
	match entry {
		Some((digest, providers)) => {
			clients.insert(name.to_owned(), client_entry(digest, providers));
		}
		None => {
			clients.remove(name);
		}
	}
	write_atomically(file, format!("{}\n", serde_json::to_string_pretty(&clients)?), Some(0o600))
}

/// The token a thread's `models.yml` at `models` holds, while the clients file at `clients` names it for the client
/// `name` with exactly `providers`: the gateway knows it already, so a relaunch keeps it. None for any other.
fn held_token(models: &Path, clients: &Path, name: &str, providers: &[String]) -> Option<String> {
	let text = std::fs::read_to_string(models).ok()?;
	let token = text.lines().find_map(|line| line.trim().strip_prefix("apiKey: "))?.trim();
	let entry = read_clients(clients).remove(name)?;
	(!token.is_empty() && entry == client_entry(&token_sha256(token), providers)).then(|| token.to_owned())
}

/// A served thread's `models.yml`: each provider the gateway serves, sent to the gateway's reserved name with the
/// thread's token in omp's own wire format.
pub fn models_yml(port: u16, token: &str, providers: &[String]) -> String {
	let mut text = String::from(
		"# Written by Jocasta for this thread (0758): every model goes through the credential gateway; no login is here.\nproviders:\n",
	);
	for provider in providers {
		text.push_str(&format!(
			"  {}:\n    baseUrl: http://{GATEWAY_HOST}:{port}\n    apiKey: {token}\n    transport: pi-native\n",
			serde_json::to_string(provider).unwrap_or_default()
		));
	}
	text
}

/// The variables a served pane loses: the known provider keys and the broker's, and every `*_API_KEY` of `names`.
pub fn provider_vars(names: impl IntoIterator<Item = String>) -> Vec<String> {
	let mut vars: Vec<String> = PROVIDER_VARS.map(str::to_owned).to_vec();
	vars.extend(names.into_iter().filter(|name| name.ends_with("_API_KEY")));
	vars.sort();
	vars.dedup();
	vars
}

/// The name of omp's session folder for `cwd` (omp's `getDefaultSessionDirName`): under the temp root `-tmp-<rest>`,
/// under home `-<rest>`, else `--<whole path>--` without its first separator, the separators and `:` as `-`; every
/// path made real first as omp's `realpath` spells it (on Windows a drive path without `\\?\`, a rooted one on the
/// current drive), its longest existing part since a worktree is named before it is made.
pub fn session_dir_name(cwd: &Path, home: &Path, tmp: &Path) -> String {
	let (cwd, home, tmp) = (real_path(cwd), real_path(home), real_path(tmp));
	let encode = |path: &Path| path.to_string_lossy().replace(['/', '\\', ':'], "-");
	if let Ok(rest) = cwd.strip_prefix(&tmp) {
		let rest = encode(rest);
		return if rest.is_empty() { "-tmp".to_owned() } else { format!("-tmp-{rest}") };
	}
	if let Ok(rest) = cwd.strip_prefix(&home) {
		return format!("-{}", encode(rest));
	}
	let whole = cwd.to_string_lossy();
	let whole = whole.strip_prefix(['/', '\\']).unwrap_or(&whole);
	format!("--{}--", whole.replace(['/', '\\', ':'], "-"))
}

/// Copies his model catalog cache to `to` once, as one consistent file (`VACUUM INTO` reads through its write-ahead
/// log); nothing when `to` is there or he has none.
fn seed_models_db(his: &Path, to: &Path) -> Result<()> {
	if to.exists() || !his.exists() {
		return Ok(());
	}
	let source = rusqlite::Connection::open_with_flags(his, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
		.map_err(|error| Error::other(error.to_string()))?;
	source.execute("VACUUM INTO ?1", [to.display().to_string()]).map_err(|error| Error::other(error.to_string()))?;
	Ok(())
}

/// Starts the pair: his broker when he runs none, then the gateway with the clients file; ready when both answer their
/// health check and the gateway names at least one provider.
async fn start(omp: &[String]) -> Result<Running> {
	let dir = gateway_dir();
	std::fs::create_dir_all(&dir)?;
	let clients = dir.join(CLIENTS_FILE);
	if !clients.exists() {
		write_atomically(&clients, "{}\n", Some(0o600))?;
	}
	let root = omp_config_root();
	let (url, token, mut broker) = match env::var_nonempty(BROKER_URL) {
		Some(url) => (url, env::var_nonempty(BROKER_TOKEN), None),
		None => {
			let port = free_port("broker")?;
			let bind = format!("--bind=127.0.0.1:{port}");
			let mut child = spawn(omp, &["auth-broker", "serve", &bind], &[], &dir.join("broker.log"))?;
			let url = format!("http://127.0.0.1:{port}");
			if let Err(error) = healthy(&format!("{url}/v1/healthz"), &mut child, "auth-broker").await {
				end(&mut child, BROKER_STOP_WAIT).await;
				return Err(error);
			}
			let token = std::fs::read_to_string(root.join(BROKER_TOKEN_FILE)).map(|text| text.trim().to_owned()).ok();
			(url, token, Some(child))
		}
	};
	let port = free_port("gateway")?;
	let bind = format!("--bind=127.0.0.1:{port}");
	let clients_arg = clients.display().to_string();
	let mut vars = vec![(BROKER_URL, url)];
	vars.extend(token.map(|token| (BROKER_TOKEN, token)));
	let argv = ["auth-gateway", "serve", &bind, "--clients", &clients_arg];
	match start_gateway(omp, &argv, &vars, port, &root).await {
		Ok((gateway, providers)) => {
			log(
				LogLevel::Info,
				"broker",
				&format!("the credential gateway serves {} on {port}", providers.join(", ")),
				None,
			);
			Ok(Running { broker, gateway, serving: Serving { port, providers } })
		}
		Err(error) => {
			if let Some(child) = broker.as_mut() {
				end(child, BROKER_STOP_WAIT).await;
			}
			Err(error)
		}
	}
}

/// Starts the gateway with `argv` and `vars` and waits for it: its process and the providers it serves (one at least).
async fn start_gateway(
	omp: &[String],
	argv: &[&str],
	vars: &[(&str, String)],
	port: u16,
	root: &Path,
) -> Result<(Child, Vec<String>)> {
	let mut gateway = spawn(omp, argv, vars, &gateway_dir().join("gateway.log"))?;
	let ready = match healthy(&format!("http://127.0.0.1:{port}/healthz"), &mut gateway, "auth-gateway").await {
		Ok(()) => served_providers(port, root).await,
		Err(error) => Err(error),
	};
	match ready {
		Ok(providers) if !providers.is_empty() => Ok((gateway, providers)),
		other => {
			end(&mut gateway, GATEWAY_STOP_WAIT).await;
			Err(other.err().unwrap_or_else(|| Error::other("the gateway serves no model: omp holds no login of yours")))
		}
	}
}

/// Starts `omp` with `words`, its output to `log_file`; it ends with Jocasta on Linux.
fn spawn(omp: &[String], words: &[&str], vars: &[(&str, String)], log_file: &Path) -> Result<Child> {
	let (program, first) = omp.split_first().ok_or_else(|| Error::other("no omp command"))?;
	let mut command = Command::new(program);
	command.args(first).args(words);
	env::apply_to_tokio(&mut command);
	for (name, value) in vars {
		command.env(name, value);
	}
	let out = std::fs::OpenOptions::new().create(true).append(true).open(log_file)?;
	command.stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
	#[cfg(target_os = "linux")]
	crate::kernel::process::end_with_parent(&mut command);
	Ok(command.spawn()?)
}

/// Waits until `url` answers `200`, for [`START_WAIT`]; an error when `child` ended or the time is up.
async fn healthy(url: &str, child: &mut Child, name: &str) -> Result<()> {
	let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build()?;
	let until = tokio::time::Instant::now() + START_WAIT;
	while tokio::time::Instant::now() < until {
		if let Ok(Some(status)) = child.try_wait() {
			return Err(Error::other(format!("omp {name} ended at its start ({status})")));
		}
		if client.get(url).send().await.is_ok_and(|answer| answer.status().is_success()) {
			return Ok(());
		}
		tokio::time::sleep(Duration::from_millis(200)).await;
	}
	Err(Error::other(format!("omp {name} didn't answer {url} in {} s", START_WAIT.as_secs())))
}

/// Waits until the gateway on `port` answers `GET /v1/models` with `token` as a success, up to `wait`.
async fn token_taken(port: u16, token: &str, wait: Duration) -> bool {
	let Ok(client) = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build() else {
		return false;
	};
	let until = tokio::time::Instant::now() + wait;
	loop {
		let answer = client.get(format!("http://127.0.0.1:{port}/v1/models")).bearer_auth(token).send().await;
		if answer.is_ok_and(|answer| answer.status().is_success()) {
			return true;
		}
		if tokio::time::Instant::now() >= until {
			return false;
		}
		tokio::time::sleep(Duration::from_millis(250)).await;
	}
}

/// The providers the gateway on `port` serves: the `<provider>/` of each model `GET /v1/models` lists, asked with the
/// gateway's own token from omp's config root.
async fn served_providers(port: u16, root: &Path) -> Result<Vec<String>> {
	let token = std::fs::read_to_string(root.join(GATEWAY_TOKEN_FILE))?;
	let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build()?;
	let answer = client
		.get(format!("http://127.0.0.1:{port}/v1/models"))
		.bearer_auth(token.trim())
		.send()
		.await?
		.error_for_status()?;
	Ok(providers_of(&answer.json::<Value>().await?))
}

/// The providers of a `/v1/models` answer (`{data: [{id: "<provider>/<model>"}]}`), each once, in order.
pub fn providers_of(answer: &Value) -> Vec<String> {
	let mut providers: Vec<String> = Vec::new();
	let rows = answer.get("data").and_then(Value::as_array).into_iter().flatten();
	for id in rows.filter_map(|row| row.get("id").and_then(Value::as_str)) {
		if let Some((provider, _)) = id.split_once('/')
			&& !providers.iter().any(|have| have == provider)
		{
			providers.push(provider.to_owned());
		}
	}
	providers
}

/// A loopback port for `which`: one from the data folder's hash when free, else the next ones, else any.
fn free_port(which: &str) -> Result<u16> {
	let key = format!("{}:{which}", data_dir().display());
	let hash = Sha256::digest(key.as_bytes());
	let start = u64::from_be_bytes(hash[..8].try_into().expect("a hash has 32 bytes")) % PORT_SPAN;
	let ports = (0..PORT_TRIES).map(|step| FIRST_PORT + ((start + step) % PORT_SPAN) as u16);
	let listener = ports
		.filter_map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).ok())
		.next()
		.map_or_else(|| std::net::TcpListener::bind(("127.0.0.1", 0)), Ok)?;
	Ok(listener.local_addr()?.port())
}

/// SIGTERM to `child`, then up to `wait` for it to end, then SIGKILL.
async fn end(child: &mut Child, wait: Duration) {
	let asked = match child.id() {
		Some(pid) => run_program(&["kill", "-TERM", &pid.to_string()], RunOptions::default())
			.await
			.is_ok_and(|done| done.code == Some(0)),
		None => return,
	};
	if !asked || tokio::time::timeout(wait, child.wait()).await.is_err() {
		let _ = child.kill().await;
	}
}
