use std::path::PathBuf;

use super::*;
use crate::kernel::service_file::{ServiceFile, write_service_file};
use crate::shared::fsx::held_port;
use crate::shared::testing::temp_jocasta;

const TOKEN: &str = "t0ken";

/// Names the stand-in on `port` in `jocasta-service.json` with this process's (live) pid.
fn name_service(port: u16) {
	write_service_file(&ServiceFile { port, token: TOKEN.to_owned(), pid: std::process::id() }, None).unwrap();
}

fn push() -> PushRequest {
	PushRequest { dir: PathBuf::from("."), remote: "origin".to_owned(), refs: Vec::new(), pane_key: None }
}

#[tokio::test]
async fn a_service_file_whose_process_is_gone_means_no_service_the_one_not_running_text_0581() {
	let _j = temp_jocasta();
	write_service_file(&ServiceFile { port: 1, token: TOKEN.to_owned(), pid: 2_u32.pow(31) - 2 }, None).unwrap();
	assert_eq!(ask_push(&push()).await.unwrap_err(), "Jocasta isn't running; start it with jocasta.");
}

#[tokio::test]
async fn a_service_file_naming_a_live_process_with_nothing_listening_on_its_port_is_the_same_text_0581_ux_13() {
	let _j = temp_jocasta();
	// The port is held, so no service started meanwhile serves a bridge of that name.
	let (_hold, port) = held_port().unwrap();
	name_service(port);
	assert_eq!(ask_push(&push()).await.unwrap_err(), NOT_RUNNING);
}

/// A bridge on `port` that welcomes a CLI peer and lets its one push go; it keeps `hold`, the port's listener, until
/// its socket is gone, as a service does.
#[cfg(unix)]
fn fake_bridge(hold: std::net::TcpListener, port: u16) -> tokio::task::JoinHandle<()> {
	use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

	let address = crate::kernel::bridge_wire::bridge_address(port);
	std::fs::create_dir_all(std::path::Path::new(&address).parent().unwrap()).unwrap();
	let _ = std::fs::remove_file(&address);
	let listener = tokio::net::UnixListener::bind(&address).unwrap();
	tokio::spawn(async move {
		let (stream, _) = listener.accept().await.unwrap();
		let (read, mut write) = tokio::io::split(stream);
		let mut lines = BufReader::new(read).lines();
		let hello: serde_json::Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
		assert_eq!(hello["token"], TOKEN);
		write.write_all(b"{\"t\":\"welcome\"}\n").await.unwrap();
		let push: serde_json::Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
		assert_eq!(push["t"], "push");
		let answer = json!({ "t": "result", "id": push["id"], "ok": true, "allow": true });
		write.write_all(format!("{answer}\n").as_bytes()).await.unwrap();
		let _ = std::fs::remove_file(&address);
		drop(hold);
	})
}

#[cfg(unix)]
#[tokio::test]
async fn in_a_fenced_pane_where_the_services_pid_isnt_visible_the_bridge_decides_whether_jocasta_runs() {
	use crate::kernel::service_file::running_service_where;

	let _j = temp_jocasta();
	let (hold, port) = held_port().unwrap();
	write_service_file(&ServiceFile { port, token: TOKEN.to_owned(), pid: 2_u32.pow(31) - 2 }, None).unwrap();
	assert_eq!(
		ask_push_at(running_service_where(|_| true), &push()).await.unwrap_err(),
		NOT_RUNNING,
		"nothing listens"
	);
	let bridge = fake_bridge(hold, port);
	let answer = ask_push_at(running_service_where(|_| true), &push()).await.unwrap();
	assert!(answer.allow, "the service was asked and its answer kept");
	bridge.await.unwrap();
}
