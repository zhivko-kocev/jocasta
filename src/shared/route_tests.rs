use clap::error::ErrorKind;

use super::*;
use crate::kernel::push_hook::PUSH_HOOK_ROLE;

fn words(args: &[&str]) -> Vec<String> {
	args.iter().map(|word| (*word).to_owned()).collect()
}

fn go(args: &[&str]) -> Route {
	route(&words(args)).unwrap_or_else(|error| panic!("{args:?}: {error}"))
}

fn refused(args: &[&str]) -> clap::Error {
	match route(&words(args)) {
		Ok(route) => panic!("{args:?} routed to {route:?}"),
		Err(error) => error,
	}
}

/// What `jocasta --help` prints.
fn help() -> String {
	refused(&["--help"]).to_string()
}

#[test]
fn the_jocasta_commands_words_0387_0467_0468_0472_0544_0694_anything_else_is_a_usage_error() {
	assert_eq!(go(&[]), Route::Surface);
	assert_eq!(go(&["setup"]), Route::Setup { refresh: None, yes: false });
	assert_eq!(
		go(&["setup", "--refresh", "herdr.toml"]),
		Route::Setup { refresh: Some("herdr.toml".to_owned()), yes: false }
	);
	assert_eq!(go(&["setup", "--yes"]), Route::Setup { refresh: None, yes: true });
	assert_eq!(go(&["setup", "-y"]), Route::Setup { refresh: None, yes: true });
	assert_eq!(go(&["uninstall"]), Route::Uninstall);
	assert_eq!(go(&["diagnose"]), Route::Diagnose);
	assert_eq!(go(&["status", "--json"]), Route::Status);
	assert_eq!(go(&["project", "list"]), Route::Project { args: words(&["list"]) });
	assert_eq!(go(&["thread", "list"]), Route::Thread { args: words(&["list"]) });
	assert_eq!(go(&["worktree", "remove", "x"]), Route::Worktree { args: words(&["remove", "x"]) });
	assert_eq!(go(&["brief", "open", "-"]), Route::BriefOpen { spec: "-".to_owned() });
	assert_eq!(go(&["brief", "open", "plan.json"]), Route::BriefOpen { spec: "plan.json".to_owned() });
	assert_eq!(
		go(&["brief", "export", "show-1"]),
		Route::BriefExport { id: "show-1".to_owned(), out: None, md: false }
	);
	assert_eq!(
		go(&["brief", "export", "show-1", "--out", "page.html"]),
		Route::BriefExport { id: "show-1".to_owned(), out: Some("page.html".to_owned()), md: false }
	);
	assert_eq!(
		go(&["brief", "export", "show-1", "--md"]),
		Route::BriefExport { id: "show-1".to_owned(), out: None, md: true }
	);
	assert_eq!(refused(&["brief", "open"]).kind(), ErrorKind::MissingRequiredArgument);
	assert_eq!(refused(&["brief", "render", "-"]).kind(), ErrorKind::InvalidSubcommand);
	assert_eq!(go(&["board"]), Route::Board { window: false });
	assert_eq!(go(&["board", "--window"]), Route::Board { window: true });
	assert!(!refused(&["board", "--help"]).to_string().contains("--window"), "the window's own flag is hidden");
	assert_eq!(go(&["--version"]), Route::Version);
	assert_eq!(go(&["-v"]), Route::Version);
	assert_eq!(refused(&["--help"]).kind(), ErrorKind::DisplayHelp);
	assert_eq!(refused(&["-h"]).kind(), ErrorKind::DisplayHelp);
	// Retired words (0387) are no command and are named; stray arguments to a command are invocation errors.
	for args in [&["guard"][..], &["mcp"], &["pane-check"], &["harness"], &["memory", "import"], &["fix it"]] {
		let error = refused(args);
		assert_eq!(error.kind(), ErrorKind::InvalidSubcommand, "{args:?}");
		assert!(error.to_string().contains(&format!("'{}'", args[0])), "{error}");
	}
	for args in [
		&["setup", "now"][..],
		&["setup", "--refresh"],
		&["setup", "--refresh", ""],
		&["setup", "--yes", "--refresh", "jocasta.json"],
		&["uninstall", "--yes"],
		&["diagnose", "now"],
		&["status"],
		&["service"],
		&["--version", "setup"],
		&["--version", "now"],
		&["-x"],
	] {
		let error = refused(args);
		assert!(error.use_stderr(), "{args:?}");
		assert_eq!(error.exit_code(), 2, "{args:?}");
	}
}

#[test]
fn help_is_clap_text_that_lists_the_words_and_exits_0_to_stdout() {
	let error = refused(&["--help"]);
	assert!(!error.use_stderr());
	assert_eq!(error.exit_code(), 0);
	let text = help();
	assert!(text.contains("Usage: jocasta"), "{text}");
	for word in ["setup", "uninstall", "diagnose", "status", "project", "thread", "worktree", "--version", "--help"] {
		assert!(text.contains(word), "{word} missing from {text}");
	}
	assert!(refused(&["setup", "--help"]).to_string().contains("--refresh <FILE>"));
	assert!(refused(&["setup", "--help"]).to_string().contains("--yes"));
	assert!(refused(&["status", "--help"]).to_string().contains("--json"));
}

#[test]
fn project_thread_and_worktree_pass_every_remaining_word_on_unchanged_help_flags_too() {
	assert_eq!(go(&["project"]), Route::Project { args: vec![] });
	assert_eq!(go(&["project", "--help"]), Route::Project { args: words(&["--help"]) });
	assert_eq!(go(&["thread", "-h"]), Route::Thread { args: words(&["-h"]) });
	assert_eq!(
		go(&[
			"thread",
			"new",
			"demo",
			"fix it",
			"--title",
			"T",
			"--done-when",
			"bun test",
			"--done-when",
			"x",
			"--heavy"
		]),
		Route::Thread {
			args: words(&[
				"new",
				"demo",
				"fix it",
				"--title",
				"T",
				"--done-when",
				"bun test",
				"--done-when",
				"x",
				"--heavy"
			])
		}
	);
	assert_eq!(go(&["worktree", "leftover"]), Route::Worktree { args: words(&["leftover"]) });
	assert_eq!(go(&["thread", "finish", "x", "squash"]), Route::Thread { args: words(&["finish", "x", "squash"]) });
}

#[test]
fn the_command_word_routes_to_the_hook_with_gits_arguments_and_stays_out_of_the_help_0613() {
	assert_eq!(PUSH_HOOK_ROLE, "push-hook");
	assert!(!help().contains("push-hook"));
	assert_eq!(
		go(&["push-hook", "origin", "https://example.org/a.git"]),
		Route::PushHook { args: words(&["origin", "https://example.org/a.git"]) }
	);
	assert_eq!(go(&["push-hook"]), Route::PushHook { args: vec![] });
}

#[test]
fn the_service_and_plugin_words_are_hidden_from_the_help() {
	let text = help();
	for line in text.lines().map(str::trim_start) {
		assert!(!line.starts_with("service ") && !line.starts_with("plugin "), "{text}");
	}
}

#[test]
fn herdrs_words_are_gone_and_the_worktree_word_is_jocastas_0683() {
	assert_eq!(go(&["worktree", "leftover"]), Route::Worktree { args: words(&["leftover"]) });
	assert_eq!(go(&["worktree", "remove", "/tmp/w"]), Route::Worktree { args: words(&["remove", "/tmp/w"]) });
	assert_eq!(go(&["worktree", "remove"]), Route::Worktree { args: words(&["remove"]) });
	assert_eq!(go(&["--version"]), Route::Version);
	for args in [&["server"][..], &["pane", "list"], &["plugin", "today"], &["-V"], &["--session", "t"]] {
		assert!(route(&words(args)).is_err(), "{args:?} is no command now");
	}
	assert!(!help().contains("herdr"), "{}", help());
}

#[test]
fn the_words_of_0741_route_with_their_arguments_and_bad_usage_is_clap_s_exit_2() {
	use crate::shared::words_cli::{LessonWords, LogWords, WordCall};
	let s = |text: &str| text.to_owned();
	assert_eq!(go(&["today"]), Route::Word(WordCall::Today));
	assert_eq!(go(&["usage"]), Route::Word(WordCall::Usage { days: 7 }));
	assert_eq!(go(&["usage", "--days", "30"]), Route::Word(WordCall::Usage { days: 30 }));
	assert_eq!(go(&["ps"]), Route::Word(WordCall::Ps));
	assert_eq!(go(&["top"]), Route::Board { window: false });
	assert_eq!(go(&["log"]), Route::Log(LogWords::default()));
	assert_eq!(
		go(&["log", "-f", "--thread", "q-0001", "--kind", "queued"]),
		Route::Log(LogWords { follow: true, thread: Some(s("q-0001")), kind: Some(s("queued")) })
	);
	assert_eq!(go(&["log", "--follow"]), Route::Log(LogWords { follow: true, ..LogWords::default() }));
	assert_eq!(go(&["why", "Retry login"]), Route::Word(WordCall::Why { thread: s("Retry login") }));
	assert_eq!(
		go(&["note", "acme", "Check the retries."]),
		Route::Word(WordCall::Note { project: s("acme"), text: s("Check the retries.") })
	);
	assert_eq!(
		go(&["remind", "Stand-up", "--at", "2026-12-02 09:30", "--project", "acme"]),
		Route::Word(WordCall::Remind { text: s("Stand-up"), at: s("2026-12-02 09:30"), project: Some(s("acme")) })
	);
	assert_eq!(go(&["inbox", "done", "3"]), Route::Word(WordCall::InboxDone { id: 3 }));
	assert_eq!(
		go(&["worklog", "--project", "acme", "--date", "2026-12-01"]),
		Route::Word(WordCall::Worklog { project: Some(s("acme")), date: Some(s("2026-12-01")) })
	);
	assert_eq!(go(&["worklog"]), Route::Word(WordCall::Worklog { project: None, date: None }));
	assert_eq!(go(&["review", "big-picture", "acme"]), Route::Word(WordCall::BigPicture { project: s("acme") }));
	assert_eq!(
		go(&[
			"lesson",
			"acme",
			"--title",
			"Retries",
			"--when",
			"adding a call",
			"--rule",
			"Retry twice.",
			"--source",
			"acme/Retry",
			"--retire-when",
			"the client retries"
		]),
		Route::Word(WordCall::Lesson(LessonWords {
			project: s("acme"),
			title: s("Retries"),
			applies_when: s("adding a call"),
			rule: s("Retry twice."),
			source: Some(s("acme/Retry")),
			retire_when: Some(s("the client retries")),
		}))
	);
	for args in [
		&["today", "now"][..],
		&["ps", "acme"],
		&["why"],
		&["why", ""],
		&["note", "acme"],
		&["remind", "Stand-up"],
		&["remind", "Stand-up", "--at", ""],
		&["inbox"],
		&["inbox", "done"],
		&["inbox", "done", "0"],
		&["inbox", "done", "x"],
		&["worklog", "--date"],
		&["review", "acme"],
		&["review", "big-picture"],
		&["lesson", "acme", "--title", "t", "--when", "w"],
		&["log", "--kind"],
		&["usage", "--days", "0"],
		&["usage", "--days", "367"],
		&["usage", "--days", "x"],
	] {
		let error = refused(args);
		assert!(error.use_stderr(), "{args:?}");
		assert_eq!(error.exit_code(), 2, "{args:?}");
	}
	let text = help();
	for word in ["today", "usage", "ps", "top", "log", "why", "note", "remind", "inbox", "worklog", "review", "lesson"]
	{
		assert!(text.contains(&format!("\n  {word} ")), "{word} missing from {text}");
	}
}
