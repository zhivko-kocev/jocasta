//! Warm worktrees (0747): after a thread's worktree exists and before its setup (0734), each of `target`,
//! `node_modules` and `.venv` that the main checkout has and the worktree lacks is cloned into it, block-shared with
//! the main checkout's (`cp -a --reflink=always`; `cp -ac` on macOS, on an APFS volume only, since its `cp -c` falls
//! back to a full copy). Nothing is ever copied for real: the first refusal is remembered for the service's run and
//! nothing is cloned after it. Windows makes no clone. A start that cloned something journals `warm {dirs, ms}`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::frontier::server::checks::CHECK_TIMEOUT_MS;
use crate::shared::log::{LogLevel, log};
use crate::shared::process::{RunOptions, run_program};

/// The folders a start clones, in this order.
pub const WARM_DIRS: [&str; 3] = ["target", "node_modules", ".venv"];

/// The service's one memory of a refusal.
pub static WARM: Warm = Warm::new();

/// Whether this run's volume refused a clone.
pub struct Warm {
	refused: AtomicBool,
}

/// What a start cloned, and how long it took.
#[derive(Debug, PartialEq, Eq)]
pub struct Warmed {
	pub dirs: Vec<&'static str>,
	pub ms: i64,
}

impl Default for Warm {
	fn default() -> Self {
		Self::new()
	}
}

impl Warm {
	/// Nothing refused yet.
	pub const fn new() -> Self {
		Self { refused: AtomicBool::new(false) }
	}

	/// A clone was refused during this run: nothing is cloned again.
	pub fn refused(&self) -> bool {
		self.refused.load(Ordering::SeqCst)
	}

	/// Clones `to_warm(main, worktree)` with `clone` (`clone_dir` in the service), stopping at the first refusal, which
	/// is remembered and whose leftover in the worktree is removed. `None` when nothing was cloned.
	pub async fn warm<F, Fut>(&self, main: &Path, worktree: &Path, clone: F) -> Option<Warmed>
	where
		F: Fn(PathBuf, PathBuf) -> Fut,
		Fut: Future<Output = Result<(), String>>,
	{
		if self.refused() {
			return None;
		}
		let started = Instant::now();
		let mut dirs = Vec::new();
		for dir in to_warm(main, worktree) {
			let to = worktree.join(dir);
			if let Err(why) = clone(main.join(dir), to.clone()).await {
				// The folder was absent before the clone began, so whatever is there now is the refused clone's.
				let _ = std::fs::remove_dir_all(&to);
				self.refused.store(true, Ordering::SeqCst);
				log(
					LogLevel::Warn,
					"warm",
					&format!(
						"{} can't be cloned into a worktree ({why}); worktrees start cold until Jocasta restarts",
						main.display()
					),
					None,
				);
				break;
			}
			dirs.push(dir);
		}
		let ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
		(!dirs.is_empty()).then_some(Warmed { dirs, ms })
	}
}

/// The folders of `WARM_DIRS` that `main` holds and `worktree` lacks (not even as a file or a link).
pub fn to_warm(main: &Path, worktree: &Path) -> Vec<&'static str> {
	WARM_DIRS
		.into_iter()
		.filter(|dir| main.join(dir).is_dir() && std::fs::symlink_metadata(worktree.join(dir)).is_err())
		.collect()
}

/// Clones the folder `from` to the absent `to`, sharing its blocks: `Err` with the reason when the volume refuses.
pub async fn clone_dir(from: PathBuf, to: PathBuf) -> Result<(), String> {
	let flags: &[&str] = if cfg!(target_os = "macos") {
		apfs(&from, &to).await?;
		&["-ac"]
	} else {
		&["-a", "--reflink=always"]
	};
	let mut argv: Vec<OsString> = vec!["cp".into()];
	argv.extend(flags.iter().map(OsString::from));
	argv.extend([from.into_os_string(), to.into_os_string()]);
	let options = RunOptions { timeout_ms: Some(CHECK_TIMEOUT_MS), ..RunOptions::default() };
	let run = run_program(&argv, options).await.map_err(|error| format!("cp: {error}"))?;
	match run.code {
		Some(0) => Ok(()),
		_ if run.timed_out => Err("cp ran past its limit".to_owned()),
		_ => Err(run.stderr.trim().to_owned()),
	}
}

/// macOS: `cp -c` clones only within one APFS volume and copies for real elsewhere, so both folders must be on the
/// same volume and `mount` must name it `apfs`.
async fn apfs(from: &Path, to: &Path) -> Result<(), String> {
	#[cfg(unix)]
	{
		use std::os::unix::fs::MetadataExt;
		let parent = to.parent().unwrap_or(to);
		let device = |path: &Path| std::fs::metadata(path).map(|meta| meta.dev()).map_err(|error| error.to_string());
		if device(from)? != device(parent)? {
			return Err("the worktree is on another volume".to_owned());
		}
	}
	let text = |argv: &[OsString]| {
		let argv = argv.to_vec();
		async move {
			let run = run_program(&argv, RunOptions::default()).await.map_err(|error| error.to_string())?;
			if run.code == Some(0) { Ok(run.stdout) } else { Err(run.stderr.trim().to_owned()) }
		}
	};
	let df = text(&["df".into(), "-P".into(), from.as_os_str().to_owned()]).await?;
	let volume = df.lines().nth(1).and_then(|line| line.split_whitespace().next()).unwrap_or_default().to_owned();
	let mounts = text(&["mount".into()]).await?;
	let on_apfs = mounts.lines().any(|line| line.starts_with(&format!("{volume} on ")) && line.contains("(apfs"));
	if volume.is_empty() || !on_apfs { Err("the volume is not APFS".to_owned()) } else { Ok(()) }
}

#[cfg(test)]
#[path = "warm_tests.rs"]
mod tests;
