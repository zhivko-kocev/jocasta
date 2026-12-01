use super::*;
use crate::shared::testing::temp_jocasta;

#[test]
fn the_calendars_env_fallback_leaves_the_environment_once_taken_sec_5() {
	let mut temp = temp_jocasta();
	temp.set_var(CALENDAR_ENV, Some("https://calendar.example/secret.ics"));
	assert_eq!(take_calendar_env().as_deref(), Some("https://calendar.example/secret.ics"));
	assert_eq!(env::var(CALENDAR_ENV), None);
	assert_eq!(take_calendar_env().as_deref(), Some("https://calendar.example/secret.ics"));
}

#[test]
fn the_mail_and_jira_env_fallbacks_leave_the_environment_once_taken() {
	let mut temp = temp_jocasta();
	temp.set_var(GMAIL_ENV, Some("abcd efgh ijkl mnop"));
	temp.set_var(JIRA_ENV, Some("jira-token-value"));
	take_source_envs();
	assert_eq!((env::var(GMAIL_ENV), env::var(JIRA_ENV)), (None, None));
	assert_eq!(GMAIL_TAKEN.take().as_deref(), Some("abcd efgh ijkl mnop"));
	assert_eq!(JIRA_TAKEN.take().as_deref(), Some("jira-token-value"));
}

#[test]
fn a_blob_is_utf8_as_written_here_or_utf16le_as_cmdkey_stores_it() {
	assert_eq!(blob_text(b"https://x.example/a.ics"), "https://x.example/a.ics");
	let utf16: Vec<u8> = "pass".encode_utf16().flat_map(u16::to_le_bytes).collect();
	assert_eq!(blob_text(&utf16), "pass");
	assert_eq!(blob_text("é".as_bytes()), "é");
}

#[cfg(windows)]
#[test]
fn credential_manager_round_trip_on_a_throwaway_target_0430() {
	let target = format!("jocasta-test/platform-{}", std::process::id());
	assert_eq!(read_credential(&target), None);
	write_credential(&target, "https://calendar.example/secret.ics").unwrap();
	let read = read_credential(&target);
	delete_credential(&target);
	assert_eq!(read.as_deref(), Some("https://calendar.example/secret.ics"));
	assert_eq!(read_credential(&target), None);
}

/// A secrets device as ultron's `secret` command answers: `get` prints the secret or exits 1, `set` reads stdin, `rm`
/// exits 1 when there was none; one file per name in `<dir>/store`.
#[cfg(unix)]
fn stub_device(dir: &std::path::Path) -> Vec<String> {
	let script = dir.join("secret.sh");
	let store = dir.join("store");
	std::fs::write(
		&script,
		format!(
			r#"store='{}'
mkdir -p "$store"
file="$store/$(printf '%s' "$2" | tr / _)"
case "$1" in
get) [ -f "$file" ] || exit 1; cat "$file" ;;
set) cat > "$file" ;;
rm) [ -f "$file" ] || exit 1; rm "$file" ;;
*) exit 2 ;;
esac
"#,
			store.display()
		),
	)
	.unwrap();
	vec!["sh".to_owned(), script.display().to_string()]
}

#[cfg(unix)]
#[test]
fn the_secrets_device_gets_sets_and_removes_through_its_argv_0748() {
	let dir = crate::shared::testing::temp_dir("secrets");
	let device = stub_device(dir.path());
	assert_eq!(device_get(&device, GMAIL_CREDENTIAL, DEVICE_GET_MS), None, "exit 1 is none");
	device_set(&device, GMAIL_CREDENTIAL, "abcd efgh ijkl mnop").unwrap();
	assert_eq!(device_get(&device, GMAIL_CREDENTIAL, DEVICE_GET_MS).as_deref(), Some("abcd efgh ijkl mnop"));
	assert!(dir.path().join("store").join("jocasta_gmail-app-password").is_file());
	assert!(device_rm(&device, GMAIL_CREDENTIAL));
	assert!(!device_rm(&device, GMAIL_CREDENTIAL));
	assert_eq!(device_get(&device, GMAIL_CREDENTIAL, DEVICE_GET_MS), None);
}

#[cfg(unix)]
#[test]
fn a_secrets_device_that_fails_or_hangs_reads_as_none_and_a_refused_save_says_so() {
	let sh = |script: &str| vec!["sh".to_owned(), "-c".to_owned(), script.to_owned(), "device".to_owned()];
	assert_eq!(device_get(&sh("echo partial; exit 2"), JIRA_CREDENTIAL, DEVICE_GET_MS), None);
	let started = std::time::Instant::now();
	assert_eq!(device_get(&sh("sleep 10; echo late"), JIRA_CREDENTIAL, 300), None);
	assert!(started.elapsed() < std::time::Duration::from_secs(5), "the device is ended at its limit");
	let error = device_set(&sh("exit 5"), JIRA_CREDENTIAL, "token").unwrap_err();
	assert_eq!(error.to_string(), "secrets: the secret store refused to save jocasta/jira-token (exit Some(5))");
}

#[cfg(unix)]
#[test]
fn off_windows_the_three_secrets_come_from_the_platform_device_then_the_env() {
	let mut temp = temp_jocasta();
	assert!(!store_present());
	assert_eq!(read_credential(CALENDAR_CREDENTIAL), None);
	assert!(write_credential(CALENDAR_CREDENTIAL, "x").unwrap_err().to_string().starts_with("secrets: "));
	let dir = crate::shared::testing::temp_dir("secrets-platform");
	let device = stub_device(dir.path());
	let file = serde_json::json!({"version": 1, "platform": "acme", "devices": {"secrets": {"command": device}}});
	std::fs::write(crate::shared::platform::platform_file(), file.to_string()).unwrap();
	assert!(store_present());
	assert_eq!(store_name(), "acme's secret store");
	write_credential(CALENDAR_CREDENTIAL, "https://calendar.example/secret.ics").unwrap();
	assert_eq!(calendar_secret().as_deref(), Some("https://calendar.example/secret.ics"));
	// Not in the store: the env fallback answers.
	temp.set_var(JIRA_ENV, Some("jira-token-value"));
	assert_eq!(jira_secret().as_deref(), Some("jira-token-value"));
	assert!(delete_credential(CALENDAR_CREDENTIAL));
	assert_eq!(read_credential(CALENDAR_CREDENTIAL), None);
}
