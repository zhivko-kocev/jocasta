//! Cold thread (0734, "warm worktrees, measure first"): how long a thread takes from its start to its first passing
//! quick check in this repository, cold and with the main checkout's `target/` cloned into the worktree first.
//!
//!   jocasta-bench cold-thread [--repo <dir>] [--work <dir>] [--runs <n>] [--out <dir>] [--dry-run]
//!
//! A run creates a detached worktree of `HEAD` in a temp folder, runs `mise run quick` there and removes the worktree;
//! the clock covers the worktree's creation, the clone (warm only) and the check. The warm case clones with
//! `cp -a --reflink=always`, which fails on a file system that cannot share blocks: then the run is reported as
//! `clone unsupported` with the reason and only the cold case is measured. Nothing is ever copied for real. On Windows
//! no clone is made: the scratch volume's file system is read through .NET's `DriveInfo` and named in the reason (the
//! ReFS block-cloning call is not made by this bench). Writes `cold-thread.json`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

use serde_json::{Value, json};

use crate::lib::args::{ArgSpec, BenchUsageError, flag, parse_bench_args, run_script};
use crate::lib::output::{conditions, print_plan, write_json};
use crate::lib::stats::median;
use crate::lib::temp::mkdtemp;
use jocasta::shared::errors::{Error, Result};
use jocasta::shared::pathkey::resolve;

/// The share of the cold time a clone must save before 0734's warm part ships.
pub const SHIPS_AT: f64 = 0.30;

/// Whether a clone of `target/` can be made on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneSupport {
	Supported,
	Unsupported(String),
}

/// The drive letter a Windows path starts with (`C:\x`, `d:/y`).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn drive_letter(path: &str) -> Option<char> {
	let mut chars = path.chars();
	let letter = chars.next().filter(char::is_ascii_alphabetic)?;
	(chars.next() == Some(':')).then_some(letter.to_ascii_uppercase())
}

/// The fraction of `cold` a `warm` run saves: 0.25 is 25 % faster. `None` without a cold time.
pub fn faster(cold: f64, warm: f64) -> Option<f64> {
	(cold > 0.0).then(|| (cold - warm) / cold)
}

/// `cold-thread.json`'s measurements: every run's seconds, the medians and the saving.
pub fn summary(cold: &[f64], warm: &[f64], clone: &CloneSupport) -> Value {
	let cold_median = (!cold.is_empty()).then(|| median(cold));
	let warm_median = (!warm.is_empty()).then(|| median(warm));
	let saving = cold_median.zip(warm_median).and_then(|(cold, warm)| faster(cold, warm));
	json!({
		"coldSeconds": cold,
		"warmSeconds": warm,
		"coldMedianSeconds": cold_median,
		"warmMedianSeconds": warm_median,
		"speedup": cold_median.zip(warm_median).map(|(cold, warm)| if warm > 0.0 { cold / warm } else { 0.0 }),
		"fasterPct": saving.map(|share| (share * 1000.0).round() / 10.0),
		"clone": match clone {
			CloneSupport::Supported => json!({"supported": true}),
			CloneSupport::Unsupported(why) => json!({"supported": false, "reason": why}),
		},
		"shipsAtPct": SHIPS_AT * 100.0,
		"warmShips": saving.is_some_and(|share| share >= SHIPS_AT),
	})
}

fn output(command: &mut Command) -> std::io::Result<(bool, String)> {
	let out = command.stdin(Stdio::null()).output()?;
	let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
	Ok((out.status.success(), text.trim().to_owned()))
}

fn git(repo: &Path, args: &[&str]) -> Result<String> {
	let (ok, text) = output(Command::new("git").current_dir(repo).args(args))
		.map_err(|error| Error::other(format!("git {}: {error}", args.join(" "))))?;
	if ok {
		Ok(text)
	} else {
		Err(Error::other(format!("git {} failed in {}: {text}", args.join(" "), repo.display())))
	}
}

/// A quick check's command line in `dir`: the repo's `quick` task. Only a `mise.toml` that defines it is measured.
fn quick(dir: &Path) -> Command {
	let mut command = Command::new("mise");
	command.current_dir(dir).args(["run", "quick"]).env_remove("CARGO_TARGET_DIR").stdin(Stdio::null());
	command
}

/// Clones `from` into `to` with `cp -a --reflink=always`: `Ok` only when the file system shared the blocks.
#[cfg(not(windows))]
fn clone_dir(from: &Path, to: &Path) -> std::result::Result<(), String> {
	let (ok, text) = output(Command::new("cp").args(["-a", "--reflink=always"]).arg(from).arg(to))
		.map_err(|error| format!("cp: {error}"))?;
	if ok { Ok(()) } else { Err(text) }
}

#[cfg(windows)]
fn clone_dir(_: &Path, _: &Path) -> std::result::Result<(), String> {
	Err("no clone is made on Windows".to_owned())
}

/// Whether a folder can be cloned on the file system of `scratch`: tried on a one-file folder.
#[cfg(not(windows))]
fn probe(scratch: &Path) -> CloneSupport {
	let from = scratch.join("probe-from");
	let result = std::fs::create_dir_all(&from)
		.and_then(|()| std::fs::write(from.join("f"), b"clone"))
		.map_err(|error| error.to_string())
		.and_then(|()| clone_dir(&from, &scratch.join("probe-to")));
	match result {
		Ok(()) => CloneSupport::Supported,
		Err(why) => CloneSupport::Unsupported(why),
	}
}

#[cfg(windows)]
fn probe(scratch: &Path) -> CloneSupport {
	// `fsutil fsinfo volumeinfo` needs an administrator; .NET's DriveInfo does not.
	let drive = drive_letter(&scratch.to_string_lossy());
	let name = drive
		.and_then(|letter| {
			let script = format!("[System.IO.DriveInfo]::new('{letter}').DriveFormat");
			output(Command::new("powershell").args(["-NoProfile", "-Command", &script])).ok()
		})
		.and_then(|(ok, text)| (ok && !text.is_empty()).then_some(text))
		.unwrap_or_else(|| "unknown".to_owned());
	CloneSupport::Unsupported(format!(
		"clone unsupported: the scratch volume {} is {name}; the bench makes no ReFS block clone and never copies for real",
		drive.map_or_else(|| "?".to_owned(), |letter| format!("{letter}:"))
	))
}

/// One run: a fresh worktree of `HEAD`, optionally the folder `clone_from` cloned in as `target/`, then the quick check; seconds from the
/// worktree's creation to the check's exit. The worktree is removed whatever happened.
fn run_once(repo: &Path, scratch: &Path, label: &str, clone_from: Option<&Path>) -> Result<f64> {
	let tree = scratch.join(label);
	let tree_text = tree.to_string_lossy().into_owned();
	let result = (|| {
		let started = Instant::now();
		git(repo, &["worktree", "add", "--detach", "--quiet", &tree_text, "HEAD"])?;
		// Jocasta trusts a worktree's unchanged config itself (0596); here mise is told, outside the clock.
		let began = started.elapsed();
		let _ = output(Command::new("mise").current_dir(&tree).args(["trust", "--quiet"]));
		let trusted = Instant::now();
		if let Some(target) = clone_from {
			clone_dir(target, &tree.join("target")).map_err(|why| Error::other(format!("clone: {why}")))?;
		}
		let (ok, text) = output(&mut quick(&tree)).map_err(|error| Error::other(format!("mise run quick: {error}")))?;
		if !ok {
			let tail: Vec<&str> = text.lines().rev().take(15).collect();
			return Err(Error::other(format!(
				"the quick check failed in {label}:\n{}",
				tail.into_iter().rev().collect::<Vec<_>>().join("\n")
			)));
		}
		Ok(began.as_secs_f64() + trusted.elapsed().as_secs_f64())
	})();
	let _ = git(repo, &["worktree", "remove", "--force", &tree_text]);
	result
}

/// `jocasta-bench cold-thread`.
pub async fn main(argv: Vec<String>) -> ExitCode {
	run_script(async { run(argv) }).await
}

fn run(argv: Vec<String>) -> Result<()> {
	let spec = ArgSpec { default_runs: 3, valued: &["--repo", "--work"], ..ArgSpec::default() };
	let args = parse_bench_args(&argv, &spec)?;
	let repo: PathBuf = match flag(&args, "repo") {
		Some(dir) => resolve(Path::new(dir)),
		None => PathBuf::from(git(&std::env::current_dir()?, &["rev-parse", "--show-toplevel"])?),
	};
	if args.dry_run {
		print_plan(
			"cold-thread",
			&[format!(
				"{} times: a detached worktree of HEAD of {}, `mise run quick` there cold; then again with target/ cloned in (if the file system can)",
				args.runs,
				repo.display()
			)],
			args.out.as_deref(),
		);
		return Ok(());
	}
	let out = args.out.clone().expect("a real run has --out");
	if !repo.join("mise.toml").is_file() {
		return Err(BenchUsageError::err(format!("{} has no mise.toml with a quick task", repo.display())));
	}
	let started = conditions(&[] as &[&str]);
	let scratch = match flag(&args, "work") {
		Some(dir) => {
			let dir = resolve(Path::new(dir))
				.join(format!("jocasta-cold-thread-{}", &uuid::Uuid::new_v4().simple().to_string()[..6]));
			std::fs::create_dir_all(&dir)?;
			dir
		}
		None => mkdtemp("jocasta-cold-thread-")?,
	};
	let clone = probe(&scratch);
	if clone == CloneSupport::Supported && !repo.join("target").is_dir() {
		return Err(BenchUsageError::err("build the main checkout first: it has no target/ to clone"));
	}
	let (mut cold, mut warm) = (Vec::new(), Vec::new());
	for run in 1..=args.runs {
		let seconds = run_once(&repo, &scratch, &format!("cold-{run}"), None)?;
		println!("cold {run}: {seconds:.1} s");
		cold.push(seconds);
		if clone == CloneSupport::Supported {
			let seconds = run_once(&repo, &scratch, &format!("warm-{run}"), Some(&repo.join("target")))?;
			println!("warm {run}: {seconds:.1} s");
			warm.push(seconds);
		}
	}
	let _ = std::fs::remove_dir_all(&scratch);
	let mut value = summary(&cold, &warm, &clone);
	value["repo"] = json!(repo.to_string_lossy().replace('\\', "/"));
	value["runs"] = json!(args.runs);
	value["conditions"] = serde_json::to_value(started.finished())?;
	let file = write_json(&out, "cold-thread", &value)?;
	println!("wrote {}", file.display());
	Ok(())
}

#[cfg(test)]
#[path = "cold_thread_tests.rs"]
mod tests;
