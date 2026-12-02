//! The network log (0729): one proxy per pane, on a loopback port of its own, so the port names the pane. Panes get
//! `HTTPS_PROXY`, `HTTP_PROXY` (and their lower-case forms), `PI_PROXY` (omp's model calls ignore the standard
//! variables, spike 2026-12-01) and `NO_PROXY`; every connection the pane makes through it is one line in the pane's
//! `egress.jsonl`: `{at, host, port, up, down, ms}`. The proxy tunnels `CONNECT host:port` and forwards a plain
//! `http://` request on a connection of its own; it refuses nothing (the fence, 0730, makes it enforce the list).
//! A connection that can't reach its host is answered `502`.
//!
//! A pane's proxy listens from the first launch of its omp until the pane is gone for good (a thread closed or
//! removed, the service stopped); a launch again reuses it, and the port is chosen from the pane's key, so an omp that
//! outlives a service restart finds its proxy at the same port when it is free.

use std::collections::HashMap;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener as StdListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

#[cfg(unix)]
use crate::frontier::server::egress_fence::serve_unix;
use crate::frontier::server::egress_fence::{Enforce, FenceHooks};
use crate::frontier::server::egress_list::{EgressLine, Lists};
use crate::frontier::server::surface::Env;
use crate::frontier::server::task_file::task_dir;
use crate::shared::clock::now_ms;
use crate::shared::errors::Result;
use crate::shared::log::{LogLevel, log};
use crate::shared::pathkey::path_key;
use crate::shared::paths::data_dir;

#[cfg(test)]
#[path = "egress_tests.rs"]
mod tests;

/// The log's file name: in a thread's folder, and in `<data>/egress/` as `<pane>.jsonl` for the boss and project panes.
pub const EGRESS_LOG: &str = "egress.jsonl";

/// What a pane need not send through its proxy: itself and the loopback.
pub const NO_PROXY: &str = "localhost,127.0.0.1,::1";

/// The variables that name a pane's proxy, upper and lower case, and omp's own.
const PROXY_VARS: [&str; 5] = ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy", "PI_PROXY"];

/// The ports a pane's proxy is chosen from, and how many it tries before taking any free one.
const FIRST_PORT: u16 = 49_152;
const PORT_SPAN: u64 = 16_000;
const PORT_TRIES: u64 = 64;

/// The longest a request head may be, and how long a client has to send one.
const MAX_HEAD: usize = 16 * 1024;
const HEAD_WAIT: Duration = Duration::from_secs(30);
/// How long a connection to the asked host may take.
const CONNECT_WAIT: Duration = Duration::from_secs(15);

const BAD_GATEWAY: &[u8] = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const BAD_REQUEST: &[u8] = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const ESTABLISHED: &[u8] = b"HTTP/1.1 200 Connection Established\r\n\r\n";

/// The pane a proxy belongs to.
#[derive(Debug, Clone, Copy)]
pub enum Subject<'a> {
	/// The boss pane.
	Boss,
	/// A project's own pane, by project id.
	Project(&'a str),
	/// A thread's pane: its worktree, and its task when it has one (its folder holds the log).
	Thread { project: &'a str, task: Option<&'a str>, path: &'a Path },
}

impl Subject<'_> {
	/// What names the pane's proxy: a thread by its worktree's path key.
	pub fn key(&self) -> String {
		match self {
			Self::Boss => "boss".to_owned(),
			Self::Project(id) => format!("project:{id}"),
			Self::Thread { path, .. } => thread_key(path),
		}
	}

	/// The pane's log: `<data>/projects/<pid>/threads/<id>/egress.jsonl` for a thread with a task, else a file of its
	/// own in `<data>/egress/`.
	pub fn log_file(&self) -> PathBuf {
		match self {
			Self::Thread { project, task: Some(task), .. } => task_dir(project, task).join(EGRESS_LOG),
			_ => {
				let name = match self {
					Self::Boss => "boss".to_owned(),
					Self::Project(id) => format!("project-{id}"),
					Self::Thread { .. } => format!("thread-{}", &hex_hash(&self.key())[..12]),
				};
				data_dir().join("egress").join(format!("{name}.jsonl"))
			}
		}
	}
}

fn thread_key(path: &Path) -> String {
	format!("thread:{}", path_key(path))
}

fn hex_hash(text: &str) -> String {
	Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The variables that send a pane's traffic through its proxy at `port`.
pub fn proxy_env(port: u16) -> Env {
	let url = format!("http://127.0.0.1:{port}");
	let mut env: Env = PROXY_VARS.iter().map(|name| ((*name).to_owned(), url.clone())).collect();
	env.push(("NO_PROXY".to_owned(), NO_PROXY.to_owned()));
	env.push(("no_proxy".to_owned(), NO_PROXY.to_owned()));
	env
}

/// A pane's proxy that is listening.
struct Listening {
	port: u16,
	/// Where its connections are logged; a launch again may know the task and set it.
	log: Arc<Mutex<PathBuf>>,
	task: JoinHandle<()>,
	/// The listener on the fenced pane's Unix socket, and the socket's file (0730).
	fence: Option<JoinHandle<()>>,
	socket: Option<PathBuf>,
}

impl Listening {
	/// Ends both listeners with their tunnels, and removes the socket's file.
	fn end(self) {
		self.task.abort();
		if let Some(fence) = self.fence {
			fence.abort();
		}
		if let Some(socket) = self.socket {
			let _ = std::fs::remove_file(socket);
		}
	}
}

/// Every pane's proxy. Dropping it ends them all, with the tunnels they hold.
#[derive(Default)]
pub struct Egress {
	panes: Mutex<HashMap<String, Listening>>,
}

impl Egress {
	fn panes(&self) -> MutexGuard<'_, HashMap<String, Listening>> {
		self.panes.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// The pane's proxy port, listening from now: the one it has, else a new one. Needs the service's runtime.
	pub fn open(&self, subject: &Subject<'_>) -> Result<u16> {
		let key = subject.key();
		let log = subject.log_file();
		let mut panes = self.panes();
		if let Some(have) = panes.get(&key).filter(|have| !have.task.is_finished()) {
			*have.log.lock().unwrap_or_else(PoisonError::into_inner) = log;
			return Ok(have.port);
		}
		let listener = bind(&key)?;
		let port = listener.local_addr()?.port();
		let log = Arc::new(Mutex::new(log));
		let task = tokio::spawn(serve(TcpListener::from_std(listener)?, Arc::clone(&log)));
		panes.insert(key, Listening { port, log, task, fence: None, socket: None });
		Ok(port)
	}

	/// `env` for the pane: its proxy variables, or none when no proxy could be opened (said in the log; the pane then
	/// reaches the network as it did before the log).
	pub fn env(&self, subject: &Subject<'_>) -> Env {
		match self.open(subject) {
			Ok(port) => proxy_env(port),
			Err(error) => {
				log(LogLevel::Warn, "egress", &format!("no proxy for {}: {error}", subject.key()), None);
				Env::new()
			}
		}
	}

	/// Ends the proxy of the thread pane in `path`, with its tunnels: the pane is gone.
	pub fn close_thread(&self, path: &Path) {
		if let Some(gone) = self.panes().remove(&thread_key(path)) {
			gone.end();
		}
	}

	/// Makes the thread pane's proxy also listen on the Unix socket at `socket`, where it enforces the allowlist for
	/// the fenced pane (0730) and hands its refusals to `hooks`. A pane that is fenced already keeps its socket.
	#[cfg(unix)]
	pub fn fence(&self, subject: &Subject<'_>, socket: &Path, hooks: Arc<dyn FenceHooks>) -> Result<()> {
		self.open(subject)?;
		let mut panes = self.panes();
		let Some(have) = panes.get_mut(&subject.key()) else { return Ok(()) };
		if have.fence.as_ref().is_some_and(|fence| !fence.is_finished()) {
			return Ok(());
		}
		if let Some(dir) = socket.parent() {
			std::fs::create_dir_all(dir)?;
		}
		let _ = std::fs::remove_file(socket);
		let listener = tokio::net::UnixListener::bind(socket)?;
		std::fs::set_permissions(
			socket,
			<std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600),
		)?;
		let rule = Arc::new(Enforce::new(hooks));
		have.fence = Some(tokio::spawn(serve_unix(listener, Arc::clone(&have.log), rule)));
		have.socket = Some(socket.to_path_buf());
		Ok(())
	}

	/// The fence is Linux's: elsewhere no pane is fenced.
	#[cfg(not(unix))]
	pub fn fence(&self, _subject: &Subject<'_>, _socket: &Path, _hooks: Arc<dyn FenceHooks>) -> Result<()> {
		Err(crate::shared::errors::Error::other("the fence is Linux only"))
	}

	/// The port of the pane's proxy, when it listens.
	pub fn port_of(&self, subject: &Subject<'_>) -> Option<u16> {
		self.panes().get(&subject.key()).map(|have| have.port)
	}
}

impl Drop for Egress {
	fn drop(&mut self) {
		for (_, gone) in self.panes().drain() {
			gone.end();
		}
	}
}

/// A loopback listener for the pane `key`: a port from its hash when free, else the next ones, else any.
fn bind(key: &str) -> std::io::Result<StdListener> {
	let hash = Sha256::digest(key.as_bytes());
	let start = u64::from_be_bytes(hash[..8].try_into().expect("a hash has 32 bytes")) % PORT_SPAN;
	let ports = (0..PORT_TRIES).map(|step| FIRST_PORT + ((start + step) % PORT_SPAN) as u16);
	let listener = ports
		.filter_map(|port| StdListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
		.next()
		.map_or_else(|| StdListener::bind((Ipv4Addr::LOCALHOST, 0)), Ok)?;
	listener.set_nonblocking(true)?;
	Ok(listener)
}

/// Accepts connections for one pane until it is aborted; its tunnels end with it.
async fn serve(listener: TcpListener, log: Arc<Mutex<PathBuf>>) {
	let mut tunnels = JoinSet::new();
	loop {
		tokio::select! {
			accepted = listener.accept() => match accepted {
				Ok((client, _)) => {
					tunnels.spawn(tunnel(client, Arc::clone(&log), None));
				}
				Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
			},
			Some(_) = tunnels.join_next(), if !tunnels.is_empty() => {}
		}
	}
}

/// What a client asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Want {
	/// `CONNECT host:port`: a tunnel.
	Tunnel { host: String, port: u16 },
	/// A plain `http://` request: the request head to send to the host instead, with one request per connection.
	Forward { host: String, port: u16, head: Vec<u8> },
}

/// Where a request head ends in `bytes`: the length up to and including its blank line, once that has arrived.
fn head_len(bytes: &[u8]) -> Option<usize> {
	bytes.windows(4).position(|window| window == b"\r\n\r\n").map(|at| at + 4)
}

/// What the client asked for in `head` (a request head up to its blank line); none for anything the proxy can't serve.
pub fn want(head: &[u8]) -> Option<Want> {
	let end = head_len(head)?.checked_sub(4)?;
	let text = std::str::from_utf8(&head[..end]).ok()?;
	let mut lines = text.split("\r\n");
	let mut first = lines.next()?.split(' ');
	let (method, target, version) = (first.next()?, first.next()?, first.next()?);
	if method.eq_ignore_ascii_case("CONNECT") {
		let (host, port) = authority(target)?;
		return Some(Want::Tunnel { host, port });
	}
	let url = url::Url::parse(target).ok().filter(|url| url.scheme() == "http")?;
	let host = url.host_str()?.trim_matches(['[', ']']).to_owned();
	let port = url.port_or_known_default()?;
	let mut forwarded =
		format!("{method} {}{} {version}\r\n", url.path(), url.query().map_or(String::new(), |q| format!("?{q}")));
	for line in lines {
		let name = line.split(':').next().unwrap_or_default().trim().to_ascii_lowercase();
		if !["connection", "proxy-connection", "proxy-authorization", "keep-alive"].contains(&name.as_str()) {
			forwarded.push_str(line);
			forwarded.push_str("\r\n");
		}
	}
	forwarded.push_str("Connection: close\r\n\r\n");
	Some(Want::Forward { host, port, head: forwarded.into_bytes() })
}

/// `host:port` or `[v6]:port` as a CONNECT target spells it.
fn authority(target: &str) -> Option<(String, u16)> {
	let (host, port) = match target.strip_prefix('[') {
		Some(rest) => {
			let (host, after) = rest.split_once(']')?;
			(host, after.strip_prefix(':')?)
		}
		None => target.rsplit_once(':')?,
	};
	(!host.is_empty()).then_some(())?;
	Some((host.to_owned(), port.parse().ok()?))
}

/// The request head from `client`: everything up to and including the blank line, and what came after it.
async fn read_head<C: AsyncRead + Unpin>(client: &mut C) -> Option<Vec<u8>> {
	let mut bytes = Vec::new();
	let mut chunk = [0_u8; 4096];
	while head_len(&bytes).is_none() {
		if bytes.len() > MAX_HEAD {
			return None;
		}
		match client.read(&mut chunk).await.ok()? {
			0 => return None,
			n => bytes.extend_from_slice(&chunk[..n]),
		}
	}
	Some(bytes)
}

/// One client connection: read its request, refuse it when the pane is fenced and the host is off the list, else reach
/// the host and carry the bytes both ways, then log the connection.
pub(crate) async fn tunnel<C: AsyncRead + AsyncWrite + Unpin + Send>(
	mut client: C,
	log: Arc<Mutex<PathBuf>>,
	rule: Option<Arc<Enforce>>,
) {
	let began = Instant::now();
	let Ok(Some(bytes)) = tokio::time::timeout(HEAD_WAIT, read_head(&mut client)).await else { return };
	let Some(asked) = want(&bytes) else {
		let _ = client.write_all(BAD_REQUEST).await;
		return;
	};
	let (host, port) = match &asked {
		Want::Tunnel { host, port } | Want::Forward { host, port, .. } => (host.clone(), *port),
	};
	// The credential broker's gateway (0758) passes by its reserved name and port, and is reached on the loopback.
	let to_gateway = rule.as_ref().is_some_and(|rule| rule.to_gateway(&host, port));
	let refused = rule.filter(|_| !to_gateway).and_then(|rule| rule.judge(&Lists::load(), &host));
	let reach = if to_gateway { "127.0.0.1" } else { host.as_str() };
	let (mut up, mut down) = (0_u64, 0_u64);
	if let Some(answer) = refused {
		let _ = client.write_all(&answer).await;
	} else {
		match tokio::time::timeout(CONNECT_WAIT, TcpStream::connect((reach, port))).await {
			Ok(Ok(mut upstream)) => (up, down) = carry(&mut client, &mut upstream, &asked, &bytes).await,
			_ => {
				let _ = client.write_all(BAD_GATEWAY).await;
			}
		}
	}
	let line = EgressLine { at: now_ms(), host, port, up, down, ms: began.elapsed().as_millis() as u64 };
	let file = log.lock().unwrap_or_else(PoisonError::into_inner).clone();
	append(&file, &line);
}

/// Answers a tunnel `200` or sends a forwarded request on, then carries the bytes both ways until both sides are done;
/// the bytes sent up and down. `bytes` is what was read from the client: the request head and whatever followed it.
async fn carry<C: AsyncRead + AsyncWrite + Unpin>(
	client: &mut C,
	upstream: &mut TcpStream,
	asked: &Want,
	bytes: &[u8],
) -> (u64, u64) {
	let mut up = 0_u64;
	match asked {
		Want::Forward { head, .. } => {
			if upstream.write_all(head).await.is_err() {
				return (0, 0);
			}
			up += head.len() as u64;
		}
		Want::Tunnel { .. } => {
			if client.write_all(ESTABLISHED).await.is_err() {
				return (0, 0);
			}
		}
	}
	let after = &bytes[head_len(bytes).unwrap_or(bytes.len())..];
	if !after.is_empty() {
		if upstream.write_all(after).await.is_err() {
			return (up, 0);
		}
		up += after.len() as u64;
	}
	let (mut from_client, mut to_client) = tokio::io::split(&mut *client);
	let (mut from_host, mut to_host) = upstream.split();
	let (mut sent, mut got) = (0_u64, 0_u64);
	{
		let client_side = pump(&mut from_client, &mut to_host, &mut sent);
		let host_side = pump(&mut from_host, &mut to_client, &mut got);
		tokio::pin!(client_side, host_side);
		if matches!(asked, Want::Tunnel { .. }) {
			tokio::join!(client_side, host_side);
		} else {
			// One request per connection: the connection is over when the host has answered and closed, whatever the client
			// still holds open.
			tokio::select! {
				() = &mut host_side => {}
				() = &mut client_side => host_side.await,
			}
		}
	}
	(up + sent, got)
}

/// Copies `from` to `to` until either ends, adding the bytes to `total`, then closes `to`'s write side.
async fn pump<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(from: &mut R, to: &mut W, total: &mut u64) {
	let mut chunk = vec![0_u8; 16 * 1024];
	loop {
		let n = match from.read(&mut chunk).await {
			Ok(0) | Err(_) => break,
			Ok(n) => n,
		};
		if to.write_all(&chunk[..n]).await.is_err() {
			break;
		}
		*total += n as u64;
	}
	let _ = to.shutdown().await;
}

/// Adds `line` to the log at `path`, which is made with its folder when it isn't there; a failure is said in the log.
fn append(path: &Path, line: &EgressLine) {
	let written = path
		.parent()
		.map_or(Ok(()), std::fs::create_dir_all)
		.and_then(|()| std::fs::OpenOptions::new().create(true).append(true).open(path))
		.and_then(|mut file| {
			let mut text = serde_json::to_string(line).unwrap_or_default();
			text.push('\n');
			file.write_all(text.as_bytes())
		});
	if let Err(error) = written {
		log(LogLevel::Warn, "egress", &format!("{} isn't written: {error}", path.display()), None);
	}
}
