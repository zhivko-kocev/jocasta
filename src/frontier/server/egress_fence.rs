//! The fence's half of a pane's proxy (0730): a fenced pane reaches the proxy over a Unix socket from inside its private
//! network, and there the proxy enforces the allowlist. A host off the list is answered `403` with
//! `Jocasta: <host> is not in the network allowlist (egress.yml)`, journaled as `egress_denied`, and asked about once per
//! host and thread; his Allow adds the host to his `egress.yml`, and the next connection passes.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;

use crate::frontier::server::egress_list::Allowlist;

/// What the service does for a fenced pane's refusals: the journal and the question. The proxy doesn't know the
/// journal or his Allow gate; the launcher gives it these.
pub trait FenceHooks: Send + Sync {
	/// A connection to `host` was refused.
	fn denied(&self, host: &str);
	/// Asks him whether the thread may reach `host`; Allow adds it to his list. Resolves once answered.
	fn ask(&self, host: &str) -> BoxFuture<'static, ()>;
}

/// The refusal's text.
pub fn refusal_text(host: &str) -> String {
	format!("Jocasta: {host} is not in the network allowlist (egress.yml)")
}

/// The whole `403` answer for `host`: the text as the body, and as a header too, since a client that tunnels shows only
/// the status of a refused `CONNECT`.
pub fn refusal(host: &str) -> Vec<u8> {
	let body = refusal_text(host);
	format!(
		"HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nX-Jocasta-Fence: {body}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
		body.len()
	)
	.into_bytes()
}

/// One fenced pane's rule: the list is read at each connection, so a host he allowed passes at once.
pub struct Enforce {
	hooks: Arc<dyn FenceHooks>,
	/// The hosts already asked about, so one thread asks once per host.
	asked: Mutex<HashSet<String>>,
}

impl Enforce {
	/// The rule of a pane whose refusals go through `hooks`.
	pub fn new(hooks: Arc<dyn FenceHooks>) -> Self {
		Self { hooks, asked: Mutex::new(HashSet::new()) }
	}

	/// What the pane gets for a connection to `host`: none when `list` allows it, else the `403` answer. A refusal is
	/// journaled, and the first one for a host starts its question (needs the service's runtime).
	pub fn judge(&self, list: &Allowlist, host: &str) -> Option<Vec<u8>> {
		if list.allows(host) {
			return None;
		}
		self.hooks.denied(host);
		let first = self
			.asked
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.insert(host.trim().trim_end_matches('.').to_ascii_lowercase());
		if first {
			tokio::spawn(self.hooks.ask(host));
		}
		Some(refusal(host))
	}
}

/// Accepts connections on a fenced pane's socket until it is aborted; its tunnels end with it.
#[cfg(unix)]
pub async fn serve_unix(listener: tokio::net::UnixListener, log: Arc<Mutex<std::path::PathBuf>>, rule: Arc<Enforce>) {
	let mut tunnels = tokio::task::JoinSet::new();
	loop {
		tokio::select! {
			accepted = listener.accept() => match accepted {
				Ok((client, _)) => {
					tunnels.spawn(crate::frontier::server::egress::tunnel(client, Arc::clone(&log), Some(Arc::clone(&rule))));
				}
				Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
			},
			Some(_) = tunnels.join_next(), if !tunnels.is_empty() => {}
		}
	}
}

#[cfg(test)]
#[path = "egress_fence_tests.rs"]
mod tests;
