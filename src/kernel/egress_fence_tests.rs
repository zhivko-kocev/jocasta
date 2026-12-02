use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;
use crate::kernel::egress_list::{EGRESS_FILE, allow_host};
use crate::shared::paths::config_dir;
use crate::shared::testing::temp_jocasta;

/// Hooks that record what the proxy hands them, each refusal with whether it was for outside text; asking writes his
/// answer, Allow, into his `egress.yml` as the service's hooks do. `model_only` is the thread's class as the test sets it.
#[derive(Default)]
struct Recorded {
	model_only: AtomicBool,
	denied: Mutex<Vec<(String, bool)>>,
	asked: AtomicUsize,
}

impl Recorded {
	fn hosts_denied(&self) -> Vec<String> {
		self.denied.lock().unwrap().iter().map(|(host, _)| host.clone()).collect()
	}
}

impl FenceHooks for Recorded {
	fn model_only(&self) -> bool {
		self.model_only.load(Ordering::SeqCst)
	}

	fn denied(&self, host: &str, outside: bool) {
		self.denied.lock().unwrap().push((host.to_owned(), outside));
	}

	fn ask(&self, host: &str) -> BoxFuture<'static, ()> {
		self.asked.fetch_add(1, Ordering::SeqCst);
		let host = host.to_owned();
		Box::pin(async move {
			allow_host(&config_dir().join(EGRESS_FILE), &host).unwrap();
		})
	}
}

fn list(text: &str) -> Lists {
	Lists::from_texts([("test", text)])
}

#[test]
fn the_refusal_is_a_403_that_names_the_host_and_the_list_in_its_body_and_a_header() {
	let text = String::from_utf8(refusal("example.org")).unwrap();
	let (head, body) = text.split_once("\r\n\r\n").unwrap();
	assert!(head.starts_with("HTTP/1.1 403 Forbidden\r\n"));
	assert_eq!(body, "Jocasta: example.org is not in the network allowlist (egress.yml)");
	assert!(head.contains(&format!("X-Jocasta-Fence: {body}")));
	assert!(head.contains(&format!("Content-Length: {}", body.len())));
}

#[tokio::test]
async fn a_host_off_the_list_is_refused_and_journaled_each_time_and_asked_about_once_per_host() {
	let _jocasta = temp_jocasta();
	let hooks = Arc::new(Recorded::default());
	let rule = Enforce::new(hooks.clone());
	let allowed = list("allow:\n  - api.example.com\n");
	assert_eq!(rule.judge(&allowed, "API.example.com."), None, "a listed host passes");
	assert!(hooks.denied.lock().unwrap().is_empty());
	for _ in 0..2 {
		let answer = rule.judge(&allowed, "evil.example.org").expect("refused");
		assert_eq!(answer, refusal("evil.example.org"));
	}
	assert!(rule.judge(&allowed, "other.example.org").is_some());
	assert_eq!(hooks.hosts_denied(), ["evil.example.org", "evil.example.org", "other.example.org"]);
	assert!(hooks.denied.lock().unwrap().iter().all(|(_, outside)| !outside));
	assert_eq!(hooks.asked.load(Ordering::SeqCst), 2, "one question per host");
}

#[tokio::test]
async fn a_thread_that_reads_outside_text_reaches_only_the_model_hosts_and_its_refusals_ask_nothing() {
	let _jocasta = temp_jocasta();
	let hooks = Arc::new(Recorded::default());
	let rule = Enforce::new(hooks.clone());
	let lists = list("model:\n  - \"*.anthropic.com\"\nallow:\n  - github.com\n");
	// A thread of class `list` passes both lists.
	assert_eq!(rule.judge(&lists, "github.com"), None);
	assert_eq!(rule.judge(&lists, "api.anthropic.com"), None);
	// Handed outside text: GitHub is refused with the fence's 403, journaled as outside, and never asked about.
	hooks.model_only.store(true, Ordering::SeqCst);
	assert_eq!(rule.judge(&lists, "github.com"), Some(refusal("github.com")));
	assert_eq!(rule.judge(&lists, "github.com"), Some(refusal("github.com")));
	assert_eq!(rule.judge(&lists, "api.anthropic.com"), None, "a model host passes");
	assert_eq!(*hooks.denied.lock().unwrap(), [("github.com".to_owned(), true), ("github.com".to_owned(), true)]);
	assert_eq!(hooks.asked.load(Ordering::SeqCst), 0, "no question for a thread that reads outside text");
}

#[cfg(unix)]
mod over_a_socket {
	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::{TcpListener, UnixStream};

	use super::*;
	use crate::kernel::egress::{Egress, Subject};
	use crate::shared::testing::temp_dir;

	/// A local TCP server that echoes what it is sent; its port.
	async fn echo_server() -> u16 {
		let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.unwrap();
		let port = listener.local_addr().unwrap().port();
		tokio::spawn(async move {
			while let Ok((mut stream, _)) = listener.accept().await {
				tokio::spawn(async move {
					let (mut read, mut write) = stream.split();
					let _ = tokio::io::copy(&mut read, &mut write).await;
				});
			}
		});
		port
	}

	/// Everything the proxy sends on `stream` until the blank line that ends a response head.
	async fn head(stream: &mut UnixStream) -> String {
		let mut bytes = Vec::new();
		let mut byte = [0_u8; 1];
		while !bytes.ends_with(b"\r\n\r\n") {
			assert_eq!(stream.read(&mut byte).await.unwrap(), 1, "the head ended early: {bytes:?}");
			bytes.push(byte[0]);
		}
		String::from_utf8(bytes).unwrap()
	}

	#[tokio::test]
	async fn a_fenced_pane_is_refused_a_host_off_the_list_and_tunnelled_to_one_he_allowed() {
		let _jocasta = temp_jocasta();
		let dir = temp_dir("fence");
		// As the service places it: beside the bridge when the test folder is too deep for a Unix socket (macOS).
		let socket = crate::kernel::fence::socket_path(dir.path(), Some(&crate::kernel::bridge_wire::bridge_dir()));
		let hooks = Arc::new(Recorded::default());
		let egress = Egress::default();
		let path = dir.path().join("worktree");
		let subject = Subject::Thread { project: "p1", task: Some("t1"), path: &path };
		egress.fence(&subject, &socket, hooks.clone()).unwrap();
		let echo = echo_server().await;
		let target = format!("CONNECT 127.0.0.1:{echo} HTTP/1.1\r\nHost: 127.0.0.1:{echo}\r\n\r\n");

		let mut refused = UnixStream::connect(&socket).await.unwrap();
		refused.write_all(target.as_bytes()).await.unwrap();
		let mut answer = String::new();
		refused.read_to_string(&mut answer).await.unwrap();
		assert!(answer.starts_with("HTTP/1.1 403 Forbidden"), "{answer}");
		assert!(answer.ends_with("Jocasta: 127.0.0.1 is not in the network allowlist (egress.yml)"), "{answer}");

		// His Allow appends the host to his file; the next connection is let through.
		for _ in 0..200 {
			if Lists::load().all.allows("127.0.0.1") {
				break;
			}
			tokio::time::sleep(std::time::Duration::from_millis(25)).await;
		}
		assert!(std::fs::read_to_string(config_dir().join(EGRESS_FILE)).unwrap().contains("127.0.0.1"));
		let mut allowed = UnixStream::connect(&socket).await.unwrap();
		allowed.write_all(target.as_bytes()).await.unwrap();
		assert!(head(&mut allowed).await.starts_with("HTTP/1.1 200"));
		allowed.write_all(b"ping").await.unwrap();
		let mut echoed = [0_u8; 4];
		allowed.read_exact(&mut echoed).await.unwrap();
		assert_eq!(&echoed, b"ping");
		assert_eq!(hooks.asked.load(Ordering::SeqCst), 1);

		egress.close_thread(&path);
		assert!(!socket.exists(), "a closed thread's socket is removed");
	}
}

/// Hooks of a thread the broker serves through the gateway on `port`.
struct Gateway(u16);

impl FenceHooks for Gateway {
	fn model_only(&self) -> bool {
		true
	}

	fn denied(&self, _host: &str, _outside: bool) {}

	fn ask(&self, _host: &str) -> BoxFuture<'static, ()> {
		Box::pin(async {})
	}

	fn gateway(&self) -> Option<u16> {
		Some(self.0)
	}
}

#[test]
fn the_gateways_reserved_name_passes_only_at_its_port_and_only_for_a_served_thread() {
	let served = Enforce::new(Arc::new(Gateway(41_234)));
	assert!(served.to_gateway("gateway.jocasta.internal", 41_234));
	assert!(served.to_gateway("Gateway.Jocasta.Internal.", 41_234));
	assert!(!served.to_gateway("gateway.jocasta.internal", 22), "another loopback port is not the gateway");
	assert!(!served.to_gateway("api.anthropic.com", 41_234));
	let unserved = Enforce::new(Arc::new(Recorded::default()));
	assert!(!unserved.to_gateway("gateway.jocasta.internal", 41_234));
}
