//! The bets file (0754): the repo's six bets read against the snapshot, "due" by the role's model, and arms that no
//! variant file matches.

use std::collections::HashMap;

use super::bets::{Show, parse_bets, report, snapshot_roles};
use crate::lib::args::REPO_ROOT;
use jocasta::shared::testing::temp_dir;

fn roles(pairs: &[(&str, &str)]) -> HashMap<String, String> {
	pairs.iter().map(|(role, model)| ((*role).to_owned(), (*model).to_owned())).collect()
}

const TWO: &str = "\
- policy: Measured
  role: default
  weakness: w
  arm: here
  last: {date: \"2026-11-27\", result: r, model: m-1}
  retest_when: t
- policy: Never
  role: default
  weakness: w
  arm: missing
  last: {date: null, result: never measured, model: null}
  retest_when: t
";

#[test]
fn the_repos_six_bets_read_against_the_snapshot_and_an_arm_without_a_variant_reads_none_yet() {
	let bets = parse_bets(&std::fs::read_to_string(REPO_ROOT.join("evals/bets.yml")).unwrap(), "bets.yml").unwrap();
	let policies: Vec<&str> = bets.iter().map(|bet| bet.policy.as_str()).collect();
	assert_eq!(
		policies,
		["Ponytail", "The advisor", "The plan gate", "Works-first", "The rubric", "The boss's tool diet"]
	);
	let printed =
		report(&bets, &snapshot_roles(&REPO_ROOT).unwrap(), &REPO_ROOT.join("evals/variants"), Show::All).unwrap();
	for bet in &bets {
		let exists = REPO_ROOT.join("evals/variants").join(format!("{}.yaml", bet.arm)).is_file();
		let arm = if exists { bet.arm.as_str() } else { "none yet" };
		assert!(printed.contains(&format!("{} · role {} (", bet.policy, bet.role)), "{printed}");
		assert!(printed.contains(&format!("  Arm: {arm}\n")), "{}: {printed}", bet.policy);
	}
	assert!(printed.contains("  Arm: ponytail\n") && printed.contains("  Arm: none yet\n"), "{printed}");
}

#[test]
fn due_means_last_measured_on_a_model_other_than_the_roles_now_and_an_unrecorded_model_is_always_due() {
	let dir = temp_dir("jocasta-bets");
	std::fs::write(dir.path().join("here.yaml"), "extends: [a1]\n").unwrap();
	let bets = parse_bets(TWO, "two").unwrap();
	let same = report(&bets, &roles(&[("default", "m-1")]), dir.path(), Show::Due).unwrap();
	assert!(same.starts_with("2 bets, 1 due.\n") && !same.contains("Measured ·"), "{same}");
	let never = "Never · role default (m-1) · due\n  Weakness: w\n  Arm: none yet\n  Last: never measured\n";
	assert!(same.contains(never), "{same}");
	let moved = report(&bets, &roles(&[("default", "m-2")]), dir.path(), Show::Due).unwrap();
	assert!(
		moved.starts_with("2 bets, 2 due.\n") && moved.contains("Measured · role default (m-2) · due\n"),
		"{moved}"
	);
	assert!(moved.contains("  Arm: here\n  Last: 2026-11-27, on m-1: r\n"), "{moved}");
	let all = report(&bets, &roles(&[("default", "m-1")]), dir.path(), Show::All).unwrap();
	assert!(all.contains("Measured · role default (m-1) · not due\n"), "{all}");
	let measured = &bets[..1];
	assert_eq!(
		report(measured, &roles(&[("default", "m-1")]), dir.path(), Show::Due).unwrap(),
		"No bet is due: each was last measured on its role's model now.\n"
	);
}

#[test]
fn a_role_the_snapshot_doesnt_name_and_an_unknown_key_are_refused() {
	let bets = parse_bets(TWO, "two").unwrap();
	let error = report(&bets, &roles(&[("plan", "m-1")]), REPO_ROOT.as_path(), Show::All).unwrap_err();
	assert_eq!(error.to_string(), "bets: Measured's role default isn't in the snapshot's modelRoles");
	let extra = TWO.replacen("  retest_when: t\n", "  retest_when: t\n  owner: him\n", 1);
	assert!(parse_bets(&extra, "two").unwrap_err().to_string().contains("unknown field `owner`"));
}
