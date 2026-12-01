use std::time::Duration;

use super::*;
use crate::frontier::server::egress_list::read_log;
use crate::shared::testing::{TempJocasta, temp_jocasta};

fn env_value(env: &Env, name: &str) -> Option<String> {
	env.iter().find(|(have, _)| have == name).map(|(_, value)| value.clone())
}

/// A local TCP server that echoes what it is sent until the client closes; its port.
async fn echo_server() -> u16 {
	let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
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

/// Reads from `stream` until the blank line that ends a response head; the head.
async fn response_head(stream: &mut TcpStream) -> String {
	let mut bytes = Vec::new();
	let mut byte = [0_u8; 1];
	while !bytes.ends_with(b"\r\n\r\n") {
		assert_eq!(stream.read(&mut byte).await.unwrap(), 1, "the head ended early: {bytes:?}");
		bytes.push(byte[0]);
	}
	String::from_utf8(bytes).unwrap()
}

/// The log's lines once there are `n` of them.
async fn logged(file: &Path, n: usize) -> Vec<EgressLine> {
	for _ in 0..200 {
		let lines = read_log(file);
		if lines.len() >= n {
			return lines;
		}
		tokio::time::sleep(Duration::from_millis(25)).await;
	}
	panic!("{} has {} lines, not {n}", file.display(), read_log(file).len());
}

fn world() -> (TempJocasta, Egress, PathBuf) {
	let jocasta = temp_jocasta();
	let file = Subject::Boss.log_file();
	(jocasta, Egress::default(), file)
}

#[test]
fn a_connect_target_is_a_host_and_a_port_and_an_ipv6_one_has_brackets() {
	let tunnel = |host: &str, port: u16| Some(Want::Tunnel { host: host.to_owned(), port });
	assert_eq!(want(b"CONNECT example.org:443 HTTP/1.1\r\nHost: example.org:443\r\n\r\n"), tunnel("example.org", 443));
	assert_eq!(want(b"connect [::1]:8443 HTTP/1.1\r\n\r\n"), tunnel("::1", 8443));
	assert_eq!(want(b"CONNECT example.org HTTP/1.1\r\n\r\n"), None);
	assert_eq!(want(b"CONNECT :443 HTTP/1.1\r\n\r\n"), None);
	assert_eq!(want(b"CONNECT example.org:99999 HTTP/1.1\r\n\r\n"), None);
}

#[test]
fn a_plain_http_request_is_forwarded_in_origin_form_on_a_connection_of_its_own_and_anything_else_is_refused() {
	let head = b"GET http://example.org:8080/a/b?x=1 HTTP/1.1\r\nHost: example.org:8080\r\nProxy-Connection: keep-alive\r\nConnection: keep-alive\r\nProxy-Authorization: Basic eA==\r\nAccept: */*\r\n\r\n";
	let Some(Want::Forward { host, port, head }) = want(head) else { panic!("a forward") };
	assert_eq!((host.as_str(), port), ("example.org", 8080));
	assert_eq!(
		String::from_utf8(head).unwrap(),
		"GET /a/b?x=1 HTTP/1.1\r\nHost: example.org:8080\r\nAccept: */*\r\nConnection: close\r\n\r\n"
	);
	let Some(Want::Forward { port, .. }) = want(b"GET http://example.org/ HTTP/1.1\r\n\r\n") else {
		panic!("a forward")
	};
	assert_eq!(port, 80);
	assert_eq!(want(b"GET https://example.org/ HTTP/1.1\r\n\r\n"), None, "a TLS request is a CONNECT");
	assert_eq!(want(b"GET /path HTTP/1.1\r\nHost: example.org\r\n\r\n"), None, "not a proxy request");
	assert_eq!(want(b"GET http://example.org/ HTTP/1.1\r\n"), None, "no end of head yet");
	assert_eq!(want(b"\xff\xfe\r\n\r\n"), None);
}

#[test]
fn a_panes_variables_are_the_seven_that_name_its_proxy_and_what_stays_off_it() {
	let env = proxy_env(50123);
	let names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
	assert_eq!(names, ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy", "PI_PROXY", "NO_PROXY", "no_proxy"]);
	for name in &names[..5] {
		assert_eq!(env_value(&env, name).as_deref(), Some("http://127.0.0.1:50123"), "{name}");
	}
	assert_eq!(env_value(&env, "NO_PROXY").as_deref(), Some("localhost,127.0.0.1,::1"));
	assert_eq!(env_value(&env, "no_proxy").as_deref(), Some("localhost,127.0.0.1,::1"));
}

#[test]
fn a_thread_is_logged_in_its_task_folder_and_the_boss_and_project_panes_in_the_data_folder() {
	let _jocasta = temp_jocasta();
	let path = Path::new("work").join("demo.wt").join("one");
	let thread = Subject::Thread { project: "p1", task: Some("t-9"), path: &path };
	assert_eq!(thread.log_file(), task_dir("p1", "t-9").join("egress.jsonl"));
	let bare = Subject::Thread { project: "p1", task: None, path: &path };
	assert_eq!(bare.key(), thread.key());
	let name = bare.log_file().file_name().unwrap().to_string_lossy().into_owned();
	assert!(name.starts_with("thread-") && name.ends_with(".jsonl"), "{name}");
	assert_eq!(bare.log_file().parent().unwrap(), data_dir().join("egress"));
	assert_eq!(Subject::Boss.log_file(), data_dir().join("egress").join("boss.jsonl"));
	assert_eq!(Subject::Project("p1").log_file(), data_dir().join("egress").join("project-p1.jsonl"));
	assert_ne!(Subject::Boss.key(), Subject::Project("p1").key());
}

#[tokio::test]
async fn a_pane_gets_one_proxy_port_that_a_launch_again_reuses_and_a_closed_thread_gives_up() {
	let (_jocasta, egress, _) = world();
	let path = Path::new("work").join("demo.wt").join("one");
	let first = egress.open(&Subject::Thread { project: "p1", task: None, path: &path }).unwrap();
	let again = egress.open(&Subject::Thread { project: "p1", task: Some("t-1"), path: &path }).unwrap();
	assert_eq!(first, again);
	let other = egress.open(&Subject::Boss).unwrap();
	assert_ne!(first, other, "the port names the pane");
	let env = egress.env(&Subject::Boss);
	assert_eq!(env_value(&env, "PI_PROXY"), Some(format!("http://127.0.0.1:{other}")));
	egress.close_thread(&path);
	assert_eq!(egress.port_of(&Subject::Thread { project: "p1", task: None, path: &path }), None);
	assert_eq!(egress.port_of(&Subject::Boss), Some(other));
	for _ in 0..100 {
		if TcpStream::connect((Ipv4Addr::LOCALHOST, first)).await.is_err() {
			return;
		}
		tokio::time::sleep(Duration::from_millis(25)).await;
	}
	panic!("the closed pane's proxy still listens on {first}");
}

#[tokio::test]
async fn a_connect_is_tunnelled_to_a_local_server_and_its_host_port_bytes_and_time_are_logged() {
	let (_jocasta, egress, file) = world();
	let echo = echo_server().await;
	let proxy = egress.open(&Subject::Boss).unwrap();
	let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy)).await.unwrap();
	client
		.write_all(format!("CONNECT 127.0.0.1:{echo} HTTP/1.1\r\nHost: 127.0.0.1:{echo}\r\n\r\n").as_bytes())
		.await
		.unwrap();
	assert!(response_head(&mut client).await.starts_with("HTTP/1.1 200"));
	client.write_all(b"hello").await.unwrap();
	let mut back = [0_u8; 5];
	client.read_exact(&mut back).await.unwrap();
	assert_eq!(&back, b"hello");
	client.write_all(b" again").await.unwrap();
	let mut more = [0_u8; 6];
	client.read_exact(&mut more).await.unwrap();
	client.shutdown().await.unwrap();
	let mut rest = Vec::new();
	client.read_to_end(&mut rest).await.unwrap();
	assert!(rest.is_empty());
	let lines = logged(&file, 1).await;
	let [line] = lines.as_slice() else { panic!("one line, got {lines:?}") };
	assert_eq!((line.host.as_str(), line.port), ("127.0.0.1", echo));
	assert_eq!((line.up, line.down), (11, 11));
	assert!(line.at > 0 && line.ms < 10_000, "{line:?}");
}

#[tokio::test]
async fn a_connect_to_a_host_that_cant_be_reached_is_answered_502_and_logged_without_bytes() {
	let (_jocasta, egress, file) = world();
	let closed = {
		let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
		listener.local_addr().unwrap().port()
	};
	let proxy = egress.open(&Subject::Boss).unwrap();
	let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy)).await.unwrap();
	client.write_all(format!("CONNECT 127.0.0.1:{closed} HTTP/1.1\r\n\r\n").as_bytes()).await.unwrap();
	assert!(response_head(&mut client).await.starts_with("HTTP/1.1 502"));
	let lines = logged(&file, 1).await;
	assert_eq!((lines[0].host.as_str(), lines[0].port, lines[0].up, lines[0].down), ("127.0.0.1", closed, 0, 0));
}

#[tokio::test]
async fn a_plain_http_request_reaches_its_server_in_origin_form_and_the_answer_comes_back() {
	let (_jocasta, egress, file) = world();
	let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
	let target = server.local_addr().unwrap().port();
	let served = tokio::spawn(async move {
		let (mut stream, _) = server.accept().await.unwrap();
		let head = response_head(&mut stream).await;
		stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").await.unwrap();
		head
	});
	let proxy = egress.open(&Subject::Boss).unwrap();
	let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy)).await.unwrap();
	let request = format!(
		"GET http://127.0.0.1:{target}/p?q=1 HTTP/1.1\r\nHost: 127.0.0.1:{target}\r\nProxy-Connection: keep-alive\r\n\r\n"
	);
	client.write_all(request.as_bytes()).await.unwrap();
	let mut answer = String::new();
	client.read_to_string(&mut answer).await.unwrap();
	assert!(answer.starts_with("HTTP/1.1 200 OK") && answer.ends_with("ok"), "{answer}");
	let head = served.await.unwrap();
	assert!(head.starts_with("GET /p?q=1 HTTP/1.1\r\n"), "{head}");
	assert!(head.contains("Connection: close") && !head.contains("Proxy-Connection"), "{head}");
	let lines = logged(&file, 1).await;
	assert_eq!((lines[0].host.as_str(), lines[0].port), ("127.0.0.1", target));
	assert_eq!(lines[0].up, head.len() as u64, "the request as forwarded");
	assert!(lines[0].down > 0);
}

#[tokio::test]
async fn a_request_that_is_neither_a_connect_nor_an_http_forward_is_answered_400_and_not_logged() {
	let (_jocasta, egress, file) = world();
	let proxy = egress.open(&Subject::Boss).unwrap();
	let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy)).await.unwrap();
	client.write_all(b"GET /not-a-proxy-request HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
	assert!(response_head(&mut client).await.starts_with("HTTP/1.1 400"));
	tokio::time::sleep(Duration::from_millis(100)).await;
	assert!(read_log(&file).is_empty());
}
