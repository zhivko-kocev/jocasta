//! The merge train (0751): a project's finishes by merge land one at a time. A finish joins its project's train after
//! his Allow, as a [`Car`] in `<data>/projects/<pid>/train.json`; the first car lands (`Finisher::land`: trunk merged
//! into the branch, the door's checks on the merged tree, the squash), leaves, and the next one goes. When trunk moved
//! under the car in a way its review never saw ([`Moved`]: files both sides changed, or commits no reviewed thread
//! landed), the car leaves and the thread is reviewed again on the merged tree instead. A restart reads the file and
//! goes on once the threads are found again.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::frontier::protocol::ToastPriority;
use crate::frontier::server::context::{Link, ServiceContext};
use crate::frontier::server::finish::thread_of;
use crate::frontier::server::pending::door_of;
use crate::frontier::server::thread::{Thread, ThreadRef, subject};
use crate::frontier::server::worktrees::git_out;
use crate::shared::clock::now_ms;
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::log::{LogLevel, log};
use crate::shared::paths::{data_dir, project_dir};

/// The file in a project's folder.
const TRAIN_FILE: &str = "train.json";

/// The file's format version.
const VERSION: u32 = 1;

/// One finish waiting in its project's train.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Car {
	/// The thread's task id (its pane id when it has no task).
	pub thread: String,
	/// `<project>/<title>`, as he reads it.
	pub title: String,
	pub branch: String,
	/// The branch's commit when it joined: a car whose branch moved since doesn't land.
	pub head: String,
	/// The door its finish came through, as `pending.rs` stores one: `boss`, `cli` or `key`.
	pub door: String,
	pub joined_at_ms: i64,
}

/// `train.json`.
#[derive(Serialize, Deserialize)]
struct TrainFile {
	version: u32,
	cars: Vec<Car>,
}

#[derive(Default)]
struct State {
	/// Each project's cars, in line order.
	lines: BTreeMap<String, Vec<Car>>,
	/// The projects whose first car is landing now.
	landing: HashSet<String>,
	loaded: bool,
}

/// What names a thread in the train.
fn key_of(t: &Thread) -> String {
	t.task.as_ref().map_or_else(|| t.pane_id.clone(), |task| task.id.clone())
}

fn read_project(project_id: &str) -> Vec<Car> {
	let file = project_dir(project_id).join(TRAIN_FILE);
	let Ok(text) = std::fs::read_to_string(&file) else { return Vec::new() };
	match serde_json::from_str::<TrainFile>(&text) {
		Ok(train) => train.cars,
		Err(error) => {
			log(LogLevel::Warn, "train", &format!("{} isn't read: {error}", file.display()), None);
			Vec::new()
		}
	}
}

/// A merge's words as the thread's line: its first letter lowered.
fn lowered(said: &str) -> String {
	let mut chars = said.chars();
	chars.next().map(|first| first.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// How trunk moved under a car since the branch left it (0751, his answer of 2026-12-02): the files both sides changed
/// since their merge base, and whether a commit on trunk since then carries no `Jocasta-Thread` trailer, so no
/// reviewed thread landed it. Neither means the two changes are independent and the checks on the merged tree are
/// enough; either sends the thread back to review on the merged tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moved {
	pub shared: Vec<String>,
	pub outside: bool,
}

impl Moved {
	/// The journal's `rereview`: `overlap` when files are shared, else `outside` when someone else pushed; `None` for
	/// independent changes.
	pub fn rereview(&self) -> Option<&'static str> {
		if !self.shared.is_empty() {
			Some("overlap")
		} else if self.outside {
			Some("outside")
		} else {
			None
		}
	}

	/// Why the thread is reviewed again, as his line says it.
	pub fn why(&self) -> String {
		let mut why = Vec::new();
		if !self.shared.is_empty() {
			why.push(format!("shared files {}", self.shared.join(", ")));
		}
		if self.outside {
			why.push("commits not from a reviewed thread".to_owned());
		}
		why.join("; ")
	}
}

/// How `trunk` moved under `head` in the repo at `cwd` since their merge base ([`Moved`]).
pub async fn moved_under(cwd: &Path, trunk: &str, head: &str) -> Result<Moved> {
	let base = git_out(cwd, &["merge-base", trunk, head])
		.await?
		.filter(|base| !base.is_empty())
		.ok_or_else(|| Error::user(format!("{trunk} and the branch have no merge base; nothing was merged.")))?;
	let range = format!("{base}..{trunk}");
	let log = ["log", "-z", "--format=%H%n%B", range.as_str()];
	let (ours, theirs, commits) =
		tokio::try_join!(changed(cwd, &base, head), changed(cwd, &base, trunk), git_out(cwd, &log))?;
	let ours: BTreeSet<&str> = ours.lines().collect();
	let shared = theirs.lines().filter(|file| ours.contains(file)).map(str::to_owned).collect();
	// Each commit is its sha then its message; one without the trailer came from outside a reviewed thread.
	let outside = commits.is_none_or(|commits| {
		commits.split('\0').filter(|commit| !commit.trim().is_empty()).any(|commit| thread_of(commit).is_none())
	});
	Ok(Moved { shared, outside })
}

/// The files changed from `base` to `tip`, one a line, a rename as both its paths.
async fn changed(cwd: &Path, base: &str, tip: &str) -> Result<String> {
	Ok(git_out(cwd, &["diff", "--name-only", "--no-renames", base, tip]).await?.unwrap_or_default())
}

/// Every project's merge train.
pub struct MergeTrain {
	link: Link,
	st: Mutex<State>,
}

impl MergeTrain {
	/// An empty train; every project's file is read on first use.
	pub fn new(link: Link) -> Self {
		Self { link, st: Mutex::new(State::default()) }
	}

	fn st(&self) -> MutexGuard<'_, State> {
		let mut st = self.st.lock().unwrap_or_else(PoisonError::into_inner);
		if !st.loaded {
			st.loaded = true;
			for entry in std::fs::read_dir(data_dir().join("projects")).into_iter().flatten().flatten() {
				let project_id = entry.file_name().to_string_lossy().into_owned();
				let cars = read_project(&project_id);
				if !cars.is_empty() {
					st.lines.insert(project_id, cars);
				}
			}
		}
		st
	}

	/// Writes `project_id`'s line; its file goes when the line is empty.
	fn save(st: &State, project_id: &str) -> Result<()> {
		let file = project_dir(project_id).join(TRAIN_FILE);
		let cars = st.lines.get(project_id).filter(|cars| !cars.is_empty());
		let Some(cars) = cars else {
			return match std::fs::remove_file(&file) {
				Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
				_ => Ok(()),
			};
		};
		let train = TrainFile { version: VERSION, cars: cars.clone() };
		let text = serde_json::to_string_pretty(&train).map_err(|error| Error::other(error.to_string()))?;
		write_atomically(&file, text, None)
	}

	/// The thread's place in its project's train, 1 for the first; `None` when it isn't in one.
	pub fn place_of(&self, thread: &ThreadRef) -> Option<usize> {
		let (project_id, key) = thread.with(|t| (t.project.id.clone(), key_of(t)));
		self.st().lines.get(&project_id)?.iter().position(|car| car.thread == key).map(|at| at + 1)
	}

	/// Whether `project_id`'s train holds a car: one is landing or waits to.
	pub fn busy(&self, project_id: &str) -> bool {
		self.st().lines.get(project_id).is_some_and(|line| !line.is_empty())
	}

	/// A finish by merge, after his Allow (0751): the thread joins the end of its project's train (journal `train
	/// {pos}`). When the train was empty it lands now and the reply is the merge's; otherwise the reply says its place.
	pub async fn join(&self, thread: &ThreadRef, door: &str) -> Result<String> {
		let c = self.link.ctx();
		if let Some(pos) = self.place_of(thread) {
			let name = thread.with(|t| subject(t));
			return Err(Error::user(format!("{name} is already in the merge train ({pos} in line).")));
		}
		let t = thread.get();
		let head = git_out(&t.path, &["rev-parse", "HEAD"]).await?.unwrap_or_default();
		let car = Car {
			thread: key_of(&t),
			title: subject(&t),
			branch: t.branch.clone(),
			head,
			door: door.to_owned(),
			joined_at_ms: now_ms(),
		};
		let project_id = t.project.id.clone();
		let (pos, ahead, lands_now) = {
			let mut st = self.st();
			let line = st.lines.entry(project_id.clone()).or_default();
			line.push(car.clone());
			let pos = line.len();
			let ahead: Vec<String> = line[..pos - 1].iter().map(|car| car.title.clone()).collect();
			if let Err(error) = Self::save(&st, &project_id) {
				if let Some(line) = st.lines.get_mut(&project_id) {
					line.pop();
				}
				return Err(error);
			}
			let lands_now = pos == 1 && st.landing.insert(project_id.clone());
			(pos, ahead, lands_now)
		};
		c.journal.thread("train", &t, json!({ "pos": pos }));
		if !lands_now {
			return Ok(format!(
				"{} joined {}'s merge train, {pos} in line after {}; it lands when they have, and you hear either way.",
				car.title,
				t.project.name,
				ahead.join(", ")
			));
		}
		let landed = self.land(&c, thread, &car, &project_id).await;
		self.tick();
		landed
	}

	/// Lands `car`, whose project this call has marked landing, then takes it off the line.
	async fn land(&self, c: &ServiceContext, thread: &ThreadRef, car: &Car, project_id: &str) -> Result<String> {
		let landed = Box::pin(c.finisher.land(thread, &car.head, door_of(&car.door))).await;
		self.leave(project_id, &car.thread);
		landed
	}

	/// Takes the car of `key` off `project_id`'s line; the project lands nothing now.
	fn leave(&self, project_id: &str, key: &str) {
		let mut st = self.st();
		st.landing.remove(project_id);
		if let Some(line) = st.lines.get_mut(project_id) {
			line.retain(|car| car.thread != key);
		}
		if st.lines.get(project_id).is_some_and(Vec::is_empty) {
			st.lines.remove(project_id);
		}
		if let Err(error) = Self::save(&st, project_id) {
			self.link.ctx().warn(format!("the merge train of {project_id} wasn't saved: {error}"));
		}
	}

	/// Moves every train on (the refresh tick, a landing): each project's first car whose thread is open lands on its
	/// own task, and its outcome is the thread's line. A first car whose thread is no longer open once the service has
	/// found its threads leaves, and he hears it.
	pub fn tick(&self) {
		let c = self.link.ctx();
		if c.stopping() {
			return;
		}
		let heads: Vec<(String, Car)> = {
			let st = self.st();
			st.lines
				.iter()
				.filter(|(project_id, _)| !st.landing.contains(*project_id))
				.filter_map(|(project_id, line)| Some((project_id.clone(), line.first()?.clone())))
				.collect()
		};
		for (project_id, car) in heads {
			let open = c.threads.all().into_iter().find(|thread| thread.with(|t| key_of(t) == car.thread));
			let Some(thread) = open else {
				if c.warmed() {
					self.leave(&project_id, &car.thread);
					let line = format!(
						"[event] {} left the merge train: it is no longer open; nothing was merged.",
						car.title
					);
					let ctx = Arc::clone(&c);
					c.calls.spawn(async move { ctx.events.tell(&line, ToastPriority::Normal, None).await });
				}
				continue;
			};
			if !self.st().landing.insert(project_id.clone()) {
				continue;
			}
			let ctx = Arc::clone(&c);
			c.calls.spawn(async move {
				let line = match ctx.train.land(&ctx, &thread, &car, &project_id).await {
					Ok(said) => lowered(&said),
					Err(error) => format!("not merged: {error}"),
				};
				ctx.events.thread(&thread, &line, ToastPriority::Normal, None).await;
				ctx.train.tick();
			});
		}
	}
}

#[cfg(test)]
#[path = "train_tests.rs"]
mod tests;
