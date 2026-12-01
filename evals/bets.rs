//! The bets (0754): `evals/bets.yml` lists the policies that stand on a bet about today's models, and
//! `jocasta-bench bets [--due]` prints them, with `--due` only those last measured on a model other than their role's
//! in the snapshot. It reads the repo's files only and calls no model.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use jocasta::shared::errors::{Error, Result};
use jocasta::shared::yaml::parse_value;
use serde::Deserialize;
use serde_json::Value;

use crate::lib::args::{BenchUsageError, REPO_ROOT, finish_script};

/// The role whose model is the boss overlay's `default`, not the snapshot's.
const BOSS_ROLE: &str = "boss";

/// One policy's bet.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bet {
	pub policy: String,
	/// The snapshot role whose model the bet rests on: a `modelRoles` key, or `boss`.
	pub role: String,
	pub weakness: String,
	/// A variant's name; `none yet` while no `evals/variants/<arm>.yaml` exists.
	pub arm: String,
	pub last: Last,
	pub retest_when: String,
}

/// What the bet was last measured as.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Last {
	/// `None`: never measured.
	pub date: Option<String>,
	pub result: String,
	/// `None`: never measured, or the model wasn't recorded.
	pub model: Option<String>,
}

impl Bet {
	/// Due when it was last measured on a model other than its role's now; a model not known is never the role's.
	pub fn is_due(&self, roles: &HashMap<String, String>) -> bool {
		self.last.model.as_ref() != roles.get(&self.role)
	}
}

/// The bets of a `bets.yml`'s text; `file` names it in an error.
pub fn parse_bets(source: &str, file: &str) -> Result<Vec<Bet>> {
	let value = parse_value(source).map_err(|error| Error::other(format!("bets: {file}: {error}")))?;
	serde_json::from_value(value).map_err(|error| Error::other(format!("bets: {file}: {error}")))
}

/// The `modelRoles` of a YAML config's text, the values that are strings.
fn model_roles(source: &str, file: &str) -> Result<HashMap<String, String>> {
	let value = parse_value(source).map_err(|error| Error::other(format!("bets: {file}: {error}")))?;
	let Some(Value::Object(roles)) = value.get("modelRoles") else { return Ok(HashMap::new()) };
	Ok(roles.iter().filter_map(|(role, model)| Some((role.clone(), model.as_str()?.to_owned()))).collect())
}

/// Each role's model in the snapshot under `root`: `config/omp/config.yml`'s `modelRoles`, and `boss` for
/// `config/boss.yml`'s `default`.
pub fn snapshot_roles(root: &Path) -> Result<HashMap<String, String>> {
	let read = |relative: &str| -> Result<(String, String)> {
		let path = root.join(relative);
		let text =
			fs::read_to_string(&path).map_err(|error| Error::other(format!("bets: {}: {error}", path.display())))?;
		Ok((text, relative.to_owned()))
	};
	let (snapshot, file) = read("config/omp/config.yml")?;
	let mut roles = model_roles(&snapshot, &file)?;
	let (boss, file) = read("config/boss.yml")?;
	if let Some(model) = model_roles(&boss, &file)?.remove("default") {
		roles.insert(BOSS_ROLE.to_owned(), model);
	}
	Ok(roles)
}

/// Which bets `jocasta-bench bets` prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
	/// Every bet.
	All,
	/// `--due`: only those last measured on a model other than their role's now.
	Due,
}

/// What `jocasta-bench bets` prints: the bets `show` picks; `variants` is the folder an arm's file is looked for in.
/// A bet whose role the snapshot doesn't name is refused.
pub fn report(bets: &[Bet], roles: &HashMap<String, String>, variants: &Path, show: Show) -> Result<String> {
	if let Some(bet) = bets.iter().find(|bet| !roles.contains_key(&bet.role)) {
		return Err(Error::other(format!(
			"bets: {}'s role {} isn't in the snapshot's modelRoles",
			bet.policy, bet.role
		)));
	}
	let due = bets.iter().filter(|bet| bet.is_due(roles)).count();
	let shown: Vec<&Bet> = bets.iter().filter(|bet| show == Show::All || bet.is_due(roles)).collect();
	if shown.is_empty() {
		return Ok("No bet is due: each was last measured on its role's model now.\n".to_owned());
	}
	let mut out = format!("{} bets, {due} due.\n", bets.len());
	for bet in shown {
		let model = &roles[&bet.role];
		let state = if bet.is_due(roles) { "due" } else { "not due" };
		let arm = if variants.join(format!("{}.yaml", bet.arm)).is_file() { bet.arm.as_str() } else { "none yet" };
		let last = match (&bet.last.date, &bet.last.model) {
			(None, _) => bet.last.result.clone(),
			(Some(date), Some(model)) => format!("{date}, on {model}: {}", bet.last.result),
			(Some(date), None) => format!("{date}, on no recorded model: {}", bet.last.result),
		};
		let _ = write!(
			out,
			"\n{} · role {} ({model}) · {state}\n  Weakness: {}\n  Arm: {arm}\n  Last: {last}\n  Retest when: {}\n",
			bet.policy, bet.role, bet.weakness, bet.retest_when,
		);
	}
	Ok(out)
}

fn run(argv: &[String]) -> Result<ExitCode> {
	let mut show = Show::All;
	for arg in argv {
		match arg.as_str() {
			"--due" => show = Show::Due,
			other => return Err(BenchUsageError::err(format!("unknown option: {other} (bets takes only --due)"))),
		}
	}
	let file = REPO_ROOT.join("evals").join("bets.yml");
	let source =
		fs::read_to_string(&file).map_err(|error| Error::other(format!("bets: {}: {error}", file.display())))?;
	let bets = parse_bets(&source, &file.display().to_string())?;
	let roles = snapshot_roles(&REPO_ROOT)?;
	print!("{}", report(&bets, &roles, &REPO_ROOT.join("evals").join("variants"), show)?);
	Ok(ExitCode::SUCCESS)
}

/// `jocasta-bench bets [--due]`.
pub fn main(argv: &[String]) -> ExitCode {
	finish_script(run(argv))
}
