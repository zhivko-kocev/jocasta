//! The `jocasta` command's words, kept apart from what each runs so `entry` loads only the one it routes to (PM-11).
//! clap parses them (0637): its help and its usage errors replace the hand-written usage text; the words and flags, the
//! internal roles kept out of the help and the exit codes (0140) stay as decided.

use clap::{Parser, Subcommand};

/// The `jocasta` command's words (0387, 0467, 0468, 0472, 0544, 0694, 0700, 0716, 0718, 0721, 0737): open the work surface,
/// `setup [--refresh <file> | --yes]`, `uninstall`, `diagnose`, `status --json`, `project …`, `thread …`,
/// `worktree leftover|remove <path>`, `view <brief-id>`, `brief open <spec.json | ->`, `brief export <id> [--out <file>]`,
/// `board`, `--version`;
/// and, not listed in the help, `push-hook <remote> <address>`, the `pre-push` hook git runs in every Jocasta pane
/// (0613), and `fence-bridge --socket <path> --port <n> -- <command…>`, which runs inside a fenced pane's sandbox
/// (0730). `--help` and a word that is no command are not routes: [`route`] returns clap's error for them. The shell is
/// Jocasta's own (0683), so herdr's words are gone; a sleeping pane is drawn by the shell (0689), so no role runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
	Surface,
	Setup {
		refresh: Option<String>,
		yes: bool,
	},
	Uninstall,
	Diagnose,
	Status,
	Project {
		args: Vec<String>,
	},
	Thread {
		args: Vec<String>,
	},
	Worktree {
		args: Vec<String>,
	},
	PushHook {
		args: Vec<String>,
	},
	FenceBridge {
		args: Vec<String>,
	},
	View {
		id: String,
	},
	BriefOpen {
		spec: String,
	},
	BriefExport {
		id: String,
		out: Option<String>,
	},
	/// `jocasta board` starts the window on its own and returns; `--window` (hidden) is that window's process.
	Board {
		window: bool,
	},
	Version,
}

#[derive(Parser)]
#[command(
	name = "jocasta",
	about = "Open the work surface (Jocasta's own shell; starts the Jocasta service)",
	override_usage = "jocasta [COMMAND]",
	disable_help_subcommand = true,
	disable_version_flag = true,
	args_conflicts_with_subcommands = true
)]
struct Cli {
	/// Print the versions of Jocasta and omp
	#[arg(short = 'v', long = "version")]
	version: bool,
	#[command(subcommand)]
	command: Option<Word>,
}

#[derive(Subcommand)]
enum Word {
	/// Show what Jocasta adds to omp, Windows Terminal and mise; write after `y`
	Setup {
		/// Reset one Jocasta-owned file to the shipped version, keeping a backup: jocasta.json
		#[arg(long, value_name = "FILE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		refresh: Option<String>,
		/// Write every pending change without asking
		#[arg(short = 'y', long, conflicts_with = "refresh")]
		yes: bool,
	},
	/// Remove what install and setup added, after `y`
	Uninstall,
	/// A read-only pane that explains what went wrong from Jocasta's log
	Diagnose,
	/// The running service's counts, today's spend and open threads as one JSON line; exit 3 when it isn't running
	Status {
		/// Print JSON (the only form)
		#[arg(long, required = true)]
		json: bool,
	},
	/// Open a stored brief in its own window
	View {
		/// The brief's id (`thread-…`, `pr-…`, `morning-…`, `show-…`)
		#[arg(value_name = "BRIEF-ID")]
		id: String,
	},
	/// Open the board: the open threads, live, in their own window (one at a time); returns at once
	Board {
		/// Run the board window in this process (what `jocasta board` starts on its own)
		#[arg(long, hide = true)]
		window: bool,
	},
	/// Briefs: open <spec.json | -> checks a `show` spec and opens it in its own window; export <id> writes one as a page
	Brief {
		#[command(subcommand)]
		word: BriefWord,
	},
	/// list | add <path> | remove <name|id>
	#[command(disable_help_flag = true)]
	Project {
		#[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "ARGS")]
		args: Vec<String>,
	},
	/// Threads through the running service; changes ask you first
	///
	/// new <project> "<brief>" [--title <t>] [--done-when "<cmd>"]... [--heavy] | list [<project>] | status <thread> |
	/// send <thread> "<text>" | stop <thread> | finish <thread> merge|pr
	#[command(disable_help_flag = true)]
	Thread {
		#[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "ARGS")]
		args: Vec<String>,
	},
	/// Leftover worktrees through the running service; changes ask you first
	///
	/// leftover | remove <path>
	#[command(disable_help_flag = true)]
	Worktree {
		#[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "ARGS")]
		args: Vec<String>,
	},
	/// Git's `pre-push` hook in every Jocasta pane (0613)
	#[command(name = "push-hook", hide = true, disable_help_flag = true)]
	PushHook {
		#[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "ARGS")]
		args: Vec<String>,
	},
	/// Runs a fenced pane's command inside its sandbox, relaying its network to the service (0730)
	#[command(name = "fence-bridge", hide = true, disable_help_flag = true)]
	FenceBridge {
		#[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "ARGS")]
		args: Vec<String>,
	},
}

#[derive(Subcommand)]
enum BriefWord {
	/// Check a `show` spec and open it in its own window; exit 2 with the reason when it is refused
	Open {
		/// The spec's JSON file, or `-` for standard input
		#[arg(value_name = "SPEC")]
		spec: String,
	},
	/// Write a stored brief as one HTML file with inline styles and no script; prints the path, exit 1 when none is stored
	Export {
		/// The brief's id (`thread-…`, `pr-…`, `morning-…`, `weekly-…`, `show-…`)
		#[arg(value_name = "BRIEF-ID")]
		id: String,
		/// Where to write it; by default `<data>/exports/<id>.html`
		#[arg(long, value_name = "FILE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		out: Option<String>,
	},
}

impl From<Word> for Route {
	fn from(word: Word) -> Self {
		match word {
			Word::Setup { refresh, yes } => Self::Setup { refresh, yes },
			Word::Uninstall => Self::Uninstall,
			Word::Diagnose => Self::Diagnose,
			Word::Status { .. } => Self::Status,
			Word::Project { args } => Self::Project { args },
			Word::Thread { args } => Self::Thread { args },
			Word::Worktree { args } => Self::Worktree { args },
			Word::PushHook { args } => Self::PushHook { args },
			Word::FenceBridge { args } => Self::FenceBridge { args },
			Word::View { id } => Self::View { id },
			Word::Board { window } => Self::Board { window },
			Word::Brief { word: BriefWord::Open { spec } } => Self::BriefOpen { spec },
			Word::Brief { word: BriefWord::Export { id, out } } => Self::BriefExport { id, out },
		}
	}
}

/// Routes argv, the program's name left out (0387). `Err` is clap's help (`--help`, `-h`: exit 0, to stdout) or its
/// usage error (exit 2, to stderr, 0140); `error.print()` writes either and `error.exit_code()` is its code.
pub fn route(args: &[String]) -> Result<Route, clap::Error> {
	let cli = Cli::try_parse_from(std::iter::once("jocasta").chain(args.iter().map(String::as_str)))?;
	Ok(match (cli.version, cli.command) {
		(true, _) => Route::Version,
		(false, None) => Route::Surface,
		(false, Some(word)) => word.into(),
	})
}

#[cfg(test)]
#[path = "route_tests.rs"]
mod tests;
