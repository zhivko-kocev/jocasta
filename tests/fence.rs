//! The fence's bridge (0730) inside a real bubblewrap sandbox, Linux only: `jocasta fence-bridge` listens on the private
//! network's loopback, carries a connection over a Unix socket to a server outside it, and passes its child's exit
//! code on. A system whose `bwrap` can't make its namespaces (or that has no `bash`) skips each test with its reason.

#![cfg(target_os = "linux")]

use std::io::Read;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of the test's own under `/tmp`, removed when it ends: a Unix socket's path is short.
struct Folder(PathBuf);

impl Folder {
	fn new() -> Self {
		static COUNTER: AtomicU32 = AtomicU32::new(0);
		let dir = PathBuf::from(format!("/tmp/jf-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
		std::fs::create_dir_all(&dir).expect("making the test folder");
		Self(dir)
	}

	fn path(&self) -> &Path {
		&self.0
	}
}

impl Drop for Folder {
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.0);
	}
}

/// Why this system can't run the sandbox, or none when it can.
fn cannot_sandbox() -> Option<String> {
	let probe = Command::new("bwrap")
		.args(["--unshare-net", "--ro-bind", "/", "/", "bash", "-c", "true"])
		.stdin(Stdio::null())
		.output();
	match probe {
		Err(error) => Some(format!("bwrap didn't start: {error}")),
		Ok(out) if !out.status.success() => Some(format!(
			"bwrap or bash is not usable here: {}",
			String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("no reason")
		)),
		Ok(_) => None,
	}
}

/// Runs `script` under bash inside `bwrap --unshare-net`, behind the bridge, with `dir` bound for its socket.
fn in_the_fence(dir: &Path, script: &str) -> Output {
	let socket = dir.join("echo.sock");
	Command::new("bwrap")
		.args(["--unshare-net", "--unshare-pid", "--die-with-parent", "--ro-bind", "/", "/", "--dev", "/dev"])
		.args(["--proc", "/proc", "--bind"])
		.arg(dir)
		.arg(dir)
		.arg("--")
		.arg(env!("CARGO_BIN_EXE_jocasta"))
		.args(["fence-bridge", "--socket"])
		.arg(&socket)
		.args(["--port", "3128", "--", "bash", "-c", script])
		.stdin(Stdio::null())
		.output()
		.expect("running bwrap")
}

#[test]
fn the_bridge_relays_a_connection_from_the_private_network_to_a_unix_socket_and_passes_the_exit_code_on() {
	if let Some(why) = cannot_sandbox() {
		eprintln!("skipped: {why}");
		return;
	}
	let folder = Folder::new();
	let listener = UnixListener::bind(folder.path().join("echo.sock")).unwrap();
	std::thread::spawn(move || {
		while let Ok((stream, _)) = listener.accept() {
			std::thread::spawn(move || {
				let mut line = Vec::new();
				let mut byte = [0_u8; 1];
				let mut stream = stream;
				while stream.read(&mut byte).is_ok_and(|n| n == 1) {
					line.push(byte[0]);
					if byte[0] == b'\n' {
						break;
					}
				}
				let _ = std::io::Write::write_all(&mut stream, &line);
			});
		}
	});
	let script = "exec 3<>/dev/tcp/127.0.0.1/3128; printf 'ping\\n' >&3; IFS= read -r line <&3; echo \"got:$line\"; echo \"proxy:$HTTPS_PROXY:$PI_PROXY\"; exit 7";
	let out = in_the_fence(folder.path(), script);
	let text = String::from_utf8_lossy(&out.stdout);
	assert_eq!(out.status.code(), Some(7), "{text} {}", String::from_utf8_lossy(&out.stderr));
	assert!(text.contains("got:ping"), "{text}");
	assert!(text.contains("proxy:http://127.0.0.1:3128:http://127.0.0.1:3128"), "{text}");
}

#[test]
fn the_private_network_has_no_route_out_but_the_bridge() {
	if let Some(why) = cannot_sandbox() {
		eprintln!("skipped: {why}");
		return;
	}
	let folder = Folder::new();
	let out = in_the_fence(folder.path(), "exec 3<>/dev/tcp/93.184.216.34/80");
	assert!(!out.status.success(), "a connection out of the sandbox must fail");
}
