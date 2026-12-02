use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::frontier::server::task_file::task_dir;
use crate::shared::testing::{temp_dir, temp_jocasta};

#[test]
fn a_threads_models_yml_sends_every_served_provider_to_the_gateway_with_its_token_and_no_login() {
	let providers = ["anthropic".to_owned(), "openai-codex".to_owned()];
	let text = models_yml(41_234, "abc123", &providers);
	assert!(text.contains("providers:\n"));
	for provider in providers {
		assert!(
			text.contains(&format!(
				"  \"{provider}\":\n    baseUrl: http://gateway.jocasta.internal:41234\n    apiKey: abc123\n    transport: pi-native\n"
			)),
			"{text}"
		);
	}
}

#[test]
fn a_client_token_is_added_by_its_digest_and_removed_and_the_other_clients_stay() {
	let dir = temp_dir("broker-clients");
	let file = dir.path().join(CLIENTS_FILE);
	let anthropic = ["anthropic".to_owned()];
	set_client(&file, "thread-p1-t1", Some((&token_sha256("one"), &anthropic))).unwrap();
	set_client(&file, "thread-p1-t2", Some((&token_sha256("two"), &anthropic))).unwrap();
	let read = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&file).unwrap()).unwrap();
	assert_eq!(
		read()["thread-p1-t1"],
		json!({ "tokenSha256": "7692c3ad3540bb803c020b3aee66cd8887123234ea0c6e7143c0add73ff431ed", "models": ["anthropic/*"] })
	);
	set_client(&file, "thread-p1-t1", None).unwrap();
	let left = read();
	assert!(left.get("thread-p1-t1").is_none());
	assert_eq!(left["thread-p1-t2"]["tokenSha256"], token_sha256("two"));
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
	}
}

#[test]
fn a_served_pane_loses_the_known_provider_keys_the_broker_and_every_api_key_variable() {
	let vars = provider_vars(["PATH".to_owned(), "ACME_API_KEY".to_owned(), "HOME".to_owned()]);
	for name in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "OMP_AUTH_BROKER_TOKEN", "ACME_API_KEY"] {
		assert!(vars.iter().any(|var| var == name), "{name}: {vars:?}");
	}
	assert!(!vars.iter().any(|var| var == "PATH" || var == "HOME"));
}

#[test]
fn the_session_folder_is_named_as_omp_names_it_under_home_the_temp_root_and_elsewhere() {
	let home = Path::new("/nonexistent-home/acme");
	let tmp = Path::new("/nonexistent-tmp");
	assert_eq!(session_dir_name(&home.join("Projects/app.wt/readme"), home, tmp), "-Projects-app.wt-readme");
	assert_eq!(session_dir_name(&tmp.join("bench/wt"), home, tmp), "-tmp-bench-wt");
	// A rooted path elsewhere is on the current drive on Windows, as Node's `path.resolve` puts it: `--D--srv-work-app--`.
	let root = std::path::absolute("/").unwrap().to_string_lossy().trim_start_matches('/').replace(['\\', ':'], "-");
	assert_eq!(session_dir_name(Path::new("/srv/work/app"), home, tmp), format!("--{root}srv-work-app--"));
}

#[test]
fn the_providers_are_read_once_each_from_the_gateways_model_list() {
	let answer = json!({ "data": [
		{ "id": "anthropic/claude-haiku-5-5" }, { "id": "openai/gpt-6" }, { "id": "anthropic/claude-opus-5-5" }, { "id": "bare" }
	]});
	assert_eq!(providers_of(&answer), ["anthropic", "openai"]);
	assert!(providers_of(&json!({})).is_empty());
}

#[tokio::test]
async fn serving_a_thread_writes_its_token_its_models_and_its_session_folder_and_forgetting_it_ends_the_token() {
	let _jocasta = temp_jocasta();
	let broker = Broker::default();
	assert!(
		broker.serve(&["omp".to_owned()], ("p1", "t1"), &task_dir("p1", "t1"), Path::new("/w")).await.is_err(),
		"no broker in a test"
	);
	let port = fake_gateway(Duration::ZERO).await;
	broker.pretend(port, &["anthropic"]);
	let home = std::env::home_dir().unwrap();
	let worktree = home.join("Projects/app.wt/readme");
	let served = broker.serve(&["omp".to_owned()], ("p1", "t1"), &task_dir("p1", "t1"), &worktree).await.unwrap();
	assert_eq!(served.dir, task_dir("p1", "t1").join(AGENT_DIR));
	assert_eq!(served.sessions, session_dir_name(&worktree, &home, &std::env::temp_dir()));
	assert!(omp_agent_dir(None).join("sessions").join(&served.sessions).is_dir());
	assert!(served.dir.join("sessions").join(&served.sessions).is_dir());
	assert_eq!(served.config_root, omp_config_root());
	let models = std::fs::read_to_string(served.dir.join(MODELS_FILE)).unwrap();
	let token = models.lines().find_map(|line| line.trim().strip_prefix("apiKey: ")).unwrap().to_owned();
	let clients = gateway_dir().join(CLIENTS_FILE);
	let read = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&clients).unwrap()).unwrap();
	assert_eq!(read()["thread-p1-t1"]["tokenSha256"], token_sha256(&token));
	assert_eq!(broker.gateway_port(), Some(port));
	broker.forget("p1", "t1");
	assert!(read().get("thread-p1-t1").is_none(), "its token stops");
}

#[tokio::test]
async fn a_launch_waits_until_the_gateway_has_read_the_threads_new_token() {
	let _jocasta = temp_jocasta();
	let broker = Broker::default();
	let port = fake_gateway(Duration::from_millis(1_500)).await;
	broker.pretend(port, &["anthropic"]);
	let started = Instant::now();
	let served = broker.serve(&["omp".to_owned()], ("p1", "t1"), &task_dir("p1", "t1"), Path::new("/w")).await.unwrap();
	assert!(started.elapsed() >= Duration::from_millis(1_000), "served before the gateway re-read its clients");
	let models = std::fs::read_to_string(served.dir.join(MODELS_FILE)).unwrap();
	let token = models.lines().find_map(|line| line.trim().strip_prefix("apiKey: ")).unwrap().to_owned();
	let answer = reqwest::Client::builder()
		.no_proxy()
		.build()
		.unwrap()
		.get(format!("http://127.0.0.1:{port}/v1/models"))
		.bearer_auth(&token)
		.send()
		.await
		.unwrap();
	assert!(answer.status().is_success(), "the pane's first model call gets {}", answer.status());
}
