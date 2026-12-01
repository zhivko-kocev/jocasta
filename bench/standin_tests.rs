//! The stand-in's answers carry the usage a case gives, and the request-size guess when it gives none.

use super::*;

const MARKER: &str = "0123456789ab";

fn shared() -> Arc<StandInShared> {
	let shared = Arc::new(StandInShared { canaries: BTreeMap::new(), seen: Mutex::default() });
	shared.lock().scripts.insert(MARKER.to_owned(), Script { commands: vec!["true".to_owned()], report: false });
	shared
}

async fn ask(shared: &Arc<StandInShared>, stream: bool) -> (String, u64) {
	let request = json!({
		"stream": stream,
		"tools": [{ "name": "bash" }],
		"messages": [{ "role": "user", "content": format!("H11-CASE lim-2 {MARKER}. Run") }],
	});
	let body = Bytes::from(request.to_string());
	let size_guess = body.len() as u64 / 4;
	let response = messages(State(shared.clone()), Uri::from_static("/v1/messages"), body).await;
	let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("a body");
	(String::from_utf8(bytes.to_vec()).expect("text"), size_guess)
}

/// The `data:` line of the stream's event `kind`.
fn event(stream: &str, kind: &str) -> Value {
	let line = stream
		.lines()
		.filter_map(|line| line.strip_prefix("data: "))
		.find(|data| data.contains(&format!("\"type\":\"{kind}\"")))
		.unwrap_or_else(|| panic!("no {kind} event in {stream}"));
	serde_json::from_str(line).expect("json")
}

#[tokio::test]
async fn a_cases_usage_reaches_the_answer_whole_and_streamed() {
	let shared = shared();
	shared.lock().usage.insert(MARKER.to_owned(), Usage { input_tokens: 120_000, output_tokens: 9_000 });

	let (whole, _) = ask(&shared, false).await;
	let whole: Value = serde_json::from_str(&whole).expect("json");
	assert_eq!(whole["usage"], json!({ "input_tokens": 120_000, "output_tokens": 9_000 }));
	assert_eq!(whole["content"][0]["input"]["command"], "true");

	let (stream, _) = ask(&shared, true).await;
	assert_eq!(event(&stream, "message_start")["message"]["usage"]["input_tokens"], 120_000);
	assert_eq!(event(&stream, "message_delta")["usage"]["output_tokens"], 9_000);
}

#[tokio::test]
async fn a_case_without_usage_answers_with_the_size_guess() {
	let (whole, guess) = ask(&shared(), false).await;
	let whole: Value = serde_json::from_str(&whole).expect("json");
	assert_eq!(whole["usage"], json!({ "input_tokens": guess, "output_tokens": 20 }));
}

#[tokio::test]
async fn every_answer_naming_a_marker_is_tallied_with_the_usage_it_reported() {
	let shared = shared();
	shared.lock().usage.insert(MARKER.to_owned(), Usage { input_tokens: 1_000, output_tokens: 7 });
	ask(&shared, false).await;
	ask(&shared, true).await;
	assert_eq!(shared.lock().served[MARKER], Served { requests: 2, input: 2_000, output: 14 });
}

#[test]
fn an_every_turn_command_runs_once_per_prompt_and_its_result_ends_the_turn() {
	let tools = vec![json!({ "name": "bash" })];
	let prompt = answer_every_turn("echo 1 >> f", &[], &tools);
	assert!(matches!(&prompt[..], [Block::Tool { input, .. }] if input["command"] == "echo 1 >> f"));
	let after = answer_every_turn("echo 1 >> f", &["ok".to_owned()], &tools);
	assert!(matches!(&after[..], [Block::Text(text)] if text == "done"));
}
