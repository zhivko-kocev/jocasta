//! The internal role `jocasta fence-bridge --socket <path> --port <n> -- <command…>` (0730): the program that runs
//! inside a fenced pane's private network in front of omp. The sandbox has no route out, so the bridge listens on
//! `127.0.0.1:<port>` (bubblewrap brings `lo` up with the network namespace), carries every accepted connection
//! byte for byte to the pane's proxy in the service over the Unix socket at `<path>`, and runs the command as its child
//! with the proxy variables pointing at that port. The child's exit code is the bridge's.
//!
//! Terminal signals (Ctrl+C, a hang-up) reach the child itself, in the same foreground group; the bridge ignores them
//! and waits. A `SIGTERM` to the bridge is passed on to the child.

use std::path::PathBuf;

/// What the role was started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeArgs {
	/// The Unix socket of the pane's proxy.
	pub socket: PathBuf,
	/// The loopback port to listen on.
	pub port: u16,
	/// The command to run, and its words.
	pub command: Vec<String>,
}

const USAGE: &str = "usage: jocasta fence-bridge --socket <path> --port <n> -- <command> [args…]";

/// The words after the role: `--socket <path> --port <n> -- <command…>`.
pub fn parse_args(args: &[String]) -> Result<BridgeArgs, String> {
	let mut socket = None;
	let mut port = None;
	let mut words = args.iter();
	let mut command = Vec::new();
	while let Some(word) = words.next() {
		match word.as_str() {
			"--socket" => socket = Some(PathBuf::from(words.next().ok_or(USAGE)?)),
			"--port" => port = Some(words.next().ok_or(USAGE)?.parse::<u16>().map_err(|_| USAGE.to_owned())?),
			"--" => {
				command = words.by_ref().cloned().collect();
				break;
			}
			_ => return Err(USAGE.to_owned()),
		}
	}
	match (socket, port, command.is_empty()) {
		(Some(socket), Some(port), false) => Ok(BridgeArgs { socket, port, command }),
		_ => Err(USAGE.to_owned()),
	}
}

fn say(line: &str) {
	use std::io::Write;
	let _ = writeln!(std::io::stderr(), "jocasta fence-bridge: {line}");
}

/// Runs the role: listens, relays, runs the command with `env` added to its environment; the command's exit code, 2 for
/// a usage error and 1 when the listener or the command can't start (or off Linux, where nothing is fenced).
pub async fn run_fence_bridge(args: &[String], env: Vec<(String, String)>) -> i32 {
	match parse_args(args) {
		Ok(parsed) => run_parsed(parsed, env).await,
		Err(usage) => {
			say(&usage);
			2
		}
	}
}

#[cfg(unix)]
async fn run_parsed(parsed: BridgeArgs, env: Vec<(String, String)>) -> i32 {
	use std::net::Ipv4Addr;
	use tokio::net::{TcpListener, UnixStream};
	use tokio::signal::unix::{SignalKind, signal};

	let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, parsed.port)).await {
		Ok(listener) => listener,
		Err(error) => {
			say(&format!("can't listen on 127.0.0.1:{}: {error}", parsed.port));
			return 1;
		}
	};
	let socket = parsed.socket.clone();
	let relay = tokio::spawn(async move {
		while let Ok((mut client, _)) = listener.accept().await {
			let socket = socket.clone();
			tokio::spawn(async move {
				if let Ok(mut proxy) = UnixStream::connect(&socket).await {
					let _ = tokio::io::copy_bidirectional(&mut client, &mut proxy).await;
				}
			});
		}
	});
	let mut command = tokio::process::Command::new(&parsed.command[0]);
	command.args(&parsed.command[1..]).envs(env);
	let mut child = match command.spawn() {
		Ok(child) => child,
		Err(error) => {
			say(&format!("{} didn't start: {error}", parsed.command[0]));
			relay.abort();
			return 127;
		}
	};
	let pid = child.id();
	let (Ok(mut term), Ok(mut int), Ok(mut hup), Ok(mut quit)) = (
		signal(SignalKind::terminate()),
		signal(SignalKind::interrupt()),
		signal(SignalKind::hangup()),
		signal(SignalKind::quit()),
	) else {
		say("can't watch signals");
		return 1;
	};
	let code = loop {
		tokio::select! {
			status = child.wait() => break exit_code(status.ok()),
			_ = term.recv() => pass_term(pid),
			_ = int.recv() => {}
			_ = hup.recv() => {}
			_ = quit.recv() => {}
		}
	};
	relay.abort();
	code
}

/// The exit code of `status`: its own, or 128 plus the signal that ended it.
#[cfg(unix)]
fn exit_code(status: Option<std::process::ExitStatus>) -> i32 {
	use std::os::unix::process::ExitStatusExt;
	let Some(status) = status else { return 1 };
	status.code().or_else(|| status.signal().map(|signal| 128 + signal)).unwrap_or(1)
}

/// Sends `SIGTERM` to the child.
#[cfg(unix)]
fn pass_term(pid: Option<u32>) {
	if let Some(pid) = pid {
		let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).status();
	}
}

/// The fence is Linux's: elsewhere the role says so.
#[cfg(not(unix))]
async fn run_parsed(_parsed: BridgeArgs, _env: Vec<(String, String)>) -> i32 {
	say("the fence is Linux only");
	1
}

#[cfg(test)]
#[path = "fence_bridge_tests.rs"]
mod tests;
