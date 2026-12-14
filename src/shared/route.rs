//! The `jocasta` command's words, kept apart from what each runs so `entry` loads only the one it routes to (PM-11).
//! clap parses them (0637): its help and its usage errors replace the hand-written usage text; the words and flags, the
//! internal roles kept out of the help and the exit codes (0140) stay as decided.

use clap::{Parser, Subcommand};

use crate::shared::words_cli::{LessonWords, LogWords, WordCall};

/// The `jocasta` command's words (0387, 0467, 0468, 0472, 0544, 0694, 0700, 0716, 0718, 0721, 0737, 0741): open the work
/// surface, `setup [--refresh <file> | --yes]`, `uninstall`, `diagnose`, `status --json`, `project …`, `thread …`,
/// `worktree leftover|remove <path>`, `view <brief-id>`, `brief open <spec.json | ->`, `brief export <id> [--out <file>]`,
/// `board` (and `top`), `today`, `ps`, `log`, `why`, `note`, `remind`, `inbox done`, `worklog`, `review big-picture`,
/// `lesson`, `try [graduate]` (0756), `usage [--days <n>]` (0770), `--version`;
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
		md: bool,
	},
	/// `jocasta board` starts the window on its own and returns; `--window` (hidden) is that window's process.
	Board {
		window: bool,
	},
	/// A word of 0741 that goes to the running service.
	Word(WordCall),
	/// `jocasta log`: the journal, read here.
	Log(LogWords),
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
	/// new <project> "<brief>" [--title <t>] [--done-when "<cmd>"]... [--heavy] [--whenever] [--when away]
	/// [--path <glob>]... [--mine <name>]... | new <project> --from <unit> [--set <name>=<value>]... |
	/// units <project> | list [<project>] | status <thread> | send <thread> "<text>" | stop <thread> |
	/// finish <thread> merge|pr | pause <thread> | resume <thread>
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
	/// Today as the dock shows it, as text: what needs you, what's underway, the inbox and the calendar
	Today,
	/// Where the spend of the last days went, the parts at 10% or more with what to change, and the context files'
	/// weight
	Usage {
		/// The days to look back, 1 to 366
		#[arg(long, default_value_t = 7, value_parser = clap::value_parser!(u32).range(1..=366))]
		days: u32,
	},
	/// The threads and the waiting starts, one line each (as `thread list`)
	Ps,
	/// The board (as `jocasta board`)
	Top,
	/// Print the journal, `<data>/journal.jsonl`, one JSON line per event; works without Jocasta running
	Log {
		/// Keep printing new lines as they are written, until Ctrl+C
		#[arg(short = 'f', long)]
		follow: bool,
		/// Only the lines of this thread (its task id, as the journal names it)
		#[arg(long, value_name = "THREAD", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		thread: Option<String>,
		/// Only the lines of this kind (`queued`, `report`, `stuck`, …)
		#[arg(long, value_name = "KIND", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		kind: Option<String>,
	},
	/// Why a thread or a waiting start waits, and what moves it
	Why {
		/// The thread's title or branch, or a waiting start's id or title
		#[arg(value_name = "THREAD", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		thread: String,
	},
	/// File a note into a project's next work; asks you first
	Note {
		/// Project name or id
		#[arg(value_name = "PROJECT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		project: String,
		/// The note, in your words
		#[arg(value_name = "TEXT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		text: String,
	},
	/// File a reminder into today at a time; it is raised when due; asks you first
	Remind {
		/// What to remind you of
		#[arg(value_name = "TEXT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		text: String,
		/// HH:MM (the next time it comes) or YYYY-MM-DD HH:MM, your local time
		#[arg(long, value_name = "TIME", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		at: String,
		/// The project it belongs to
		#[arg(long, value_name = "PROJECT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		project: Option<String>,
	},
	/// The inbox: done <id> marks a note or reminder done; asks you first
	Inbox {
		#[command(subcommand)]
		word: InboxWord,
	},
	/// Write the worklog: one entry per project, with time per project; asks you first
	Worklog {
		/// One project, by name or id; every project when left out
		#[arg(long, value_name = "PROJECT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		project: Option<String>,
		/// The day; today when left out
		#[arg(long, value_name = "YYYY-MM-DD", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		date: Option<String>,
	},
	/// Reviews: big-picture <project> starts a project's review of its past 7 days; asks you first
	Review {
		#[command(subcommand)]
		word: ReviewWord,
	},
	/// Save a lesson for a project; its Allow box shows you its text first
	Lesson {
		/// Project name or id
		#[arg(value_name = "PROJECT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		project: String,
		/// Short title; it names the lesson's file
		#[arg(long, value_name = "TITLE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		title: String,
		/// When it applies, e.g. "adding a git call to the service"
		#[arg(long = "when", value_name = "APPLIES-WHEN", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		applies_when: String,
		/// The rule in 1–3 lines, then why: what went wrong
		#[arg(long, value_name = "RULE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		rule: String,
		/// Where it came from, e.g. <project>/<thread title>, commit <sha>
		#[arg(long, value_name = "SOURCE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		source: Option<String>,
		/// An outside condition that makes it obsolete
		#[arg(long, value_name = "CONDITION", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		retire_when: Option<String>,
	},
	/// Try an idea as a quick sketch on its own branch, never merged (0756); asks you first. try graduate <sketch> makes a
	/// thread from one
	#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
	Try {
		#[command(subcommand)]
		word: Option<TryWord>,
		/// Project name or id
		#[arg(value_name = "PROJECT", required = true, value_parser = clap::builder::NonEmptyStringValueParser::new())]
		project: Option<String>,
		/// The idea, in your words: "what if …"
		#[arg(value_name = "WHAT-IF", required = true, value_parser = clap::builder::NonEmptyStringValueParser::new())]
		what_if: Option<String>,
		/// How many sketches try it, each its own way (1 to 3; 1 when left out)
		#[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=3))]
		n: Option<u8>,
	},
}

#[derive(Subcommand)]
enum TryWord {
	/// Start a thread from a sketch: its idea, told to read the sketch's diff and build it properly; it plans first
	Graduate {
		/// The sketch's title or branch
		#[arg(value_name = "SKETCH", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		sketch: String,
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
	/// Write a stored brief as one HTML file with inline styles and no script, or Markdown with --md; prints the path,
	/// exit 1 when none is stored
	Export {
		/// The brief's id (`thread-…`, `pr-…`, `morning-…`, `weekly-…`, `show-…`)
		#[arg(value_name = "BRIEF-ID")]
		id: String,
		/// Where to write it; by default `<data>/exports/<id>.html` (`<id>.md` with --md)
		#[arg(long, value_name = "FILE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		out: Option<String>,
		/// Write Markdown instead of HTML, sealed the same way
		#[arg(long)]
		md: bool,
	},
}

#[derive(Subcommand)]
enum InboxWord {
	/// Mark an inbox note or reminder done (its number, as `today` shows it: #N)
	Done {
		#[arg(value_name = "ID", value_parser = clap::value_parser!(u64).range(1..))]
		id: u64,
	},
}

#[derive(Subcommand)]
enum ReviewWord {
	/// Start a project's big-picture review of everything merged into its trunk in the past 7 days; its result comes to
	/// the boss as an [event]
	#[command(name = "big-picture")]
	BigPicture {
		/// Project name or id
		#[arg(value_name = "PROJECT", value_parser = clap::builder::NonEmptyStringValueParser::new())]
		project: String,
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
			Word::Brief { word: BriefWord::Export { id, out, md } } => Self::BriefExport { id, out, md },
			Word::Top => Self::Board { window: false },
			Word::Today => Self::Word(WordCall::Today),
			Word::Ps => Self::Word(WordCall::Ps),
			Word::Log { follow, thread, kind } => Self::Log(LogWords { follow, thread, kind }),
			Word::Why { thread } => Self::Word(WordCall::Why { thread }),
			Word::Usage { days } => Self::Word(WordCall::Usage { days }),
			Word::Note { project, text } => Self::Word(WordCall::Note { project, text }),
			Word::Remind { text, at, project } => Self::Word(WordCall::Remind { text, at, project }),
			Word::Inbox { word: InboxWord::Done { id } } => Self::Word(WordCall::InboxDone { id }),
			Word::Worklog { project, date } => Self::Word(WordCall::Worklog { project, date }),
			Word::Review { word: ReviewWord::BigPicture { project } } => Self::Word(WordCall::BigPicture { project }),
			Word::Lesson { project, title, applies_when, rule, source, retire_when } => {
				Self::Word(WordCall::Lesson(LessonWords { project, title, applies_when, rule, source, retire_when }))
			}
			Word::Try { word: Some(TryWord::Graduate { sketch }), .. } => Self::Word(WordCall::Graduate { sketch }),
			Word::Try { word: None, project, what_if, n } => Self::Word(WordCall::Try {
				project: project.unwrap_or_default(),
				what_if: what_if.unwrap_or_default(),
				n,
			}),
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
