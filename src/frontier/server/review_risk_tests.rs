use super::*;
use crate::frontier::server::change_surface::{Dependencies, Surface};

/// A proof of `added`/`deleted` lines in `files` files with an empty proof card.
fn proof(added: usize, deleted: usize, files: usize) -> ReviewProof {
	ReviewProof {
		added,
		deleted,
		files,
		removed_tests: Some(Vec::new()),
		fewer_assertions: Some(Vec::new()),
		surface: Some(Surface::default()),
		..ReviewProof::default()
	}
}

/// How the review's checks came out.
#[derive(Clone, Copy)]
enum Run {
	/// The tests pass and every check exited 0.
	Pass,
	/// The tests failed.
	TestsFail,
	/// The tests pass but a done-when check exited 1.
	CheckFails,
	/// The project has no tests.
	NoTests,
}

fn judged(proof: &ReviewProof, run: Run) -> Risk {
	let exit = |code: i32| CheckExit { command: "mise run verify".to_owned(), exit: Some(code) };
	match run {
		Run::Pass => risk(proof, TestsResult::Pass, &[exit(0)]),
		Run::TestsFail => risk(proof, TestsResult::Fail, &[exit(1)]),
		Run::CheckFails => risk(proof, TestsResult::Pass, &[exit(0), exit(1)]),
		Run::NoTests => risk(proof, TestsResult::None, &[]),
	}
}

#[test]
fn the_tier_follows_the_rules_table_0752() {
	let deps = ReviewProof {
		surface: Some(Surface {
			dependencies: Dependencies { count: 1, first: vec!["left-pad".to_owned()] },
			..Surface::default()
		}),
		..proof(3, 0, 1)
	};
	let removed = ReviewProof { removed_tests: Some(vec!["src/a_tests.rs".to_owned()]), ..proof(3, 1, 1) };
	let fewer = ReviewProof { fewer_assertions: Some(vec!["src/a_tests.rs".to_owned()]), ..proof(3, 1, 1) };
	let skipped = ReviewProof { skipped: vec!["src/a_tests.rs".to_owned()], ..proof(3, 1, 1) };
	let tests_added = ReviewProof { test_files: vec!["src/a_tests.rs".to_owned()], ..proof(40, 0, 2) };
	let unread = ReviewProof { surface: None, ..proof(3, 0, 1) };
	let cases: [(&str, ReviewProof, Run, Tier); 16] = [
		("small, clean, passing", proof(30, 30, 5), Run::Pass, Tier::Low),
		("tests added, none weakened", tests_added, Run::Pass, Tier::Low),
		("small but the tests fail", proof(10, 0, 1), Run::TestsFail, Tier::Normal),
		("small but a check fails", proof(10, 0, 1), Run::CheckFails, Tier::Normal),
		("small with no tests to pass", proof(10, 0, 1), Run::NoTests, Tier::Normal),
		("61 lines", proof(61, 0, 1), Run::Pass, Tier::Normal),
		("6 files", proof(10, 0, 6), Run::Pass, Tier::Normal),
		("400 lines is not over 400", proof(200, 200, 15), Run::Pass, Tier::Normal),
		("the card wasn't read", unread, Run::Pass, Tier::Normal),
		("401 lines", proof(401, 0, 3), Run::Pass, Tier::High),
		("16 files", proof(16, 0, 16), Run::Pass, Tier::High),
		("a new dependency", deps, Run::Pass, Tier::High),
		("a removed test", removed, Run::Pass, Tier::High),
		("fewer assertions", fewer, Run::Pass, Tier::High),
		("an added skip", skipped, Run::Pass, Tier::High),
		("high whatever the checks say", proof(500, 0, 1), Run::TestsFail, Tier::High),
	];
	for (case, proof, run, want) in cases {
		assert_eq!(judged(&proof, run).tier, want, "{case}");
	}
}

#[test]
fn the_fact_says_why_each_tier() {
	assert_eq!(
		judged(&proof(12, 3, 2), Run::Pass).said(),
		"low (15 changed lines in 2 files, nothing on the proof card, tests untouched, the checks pass)"
	);
	assert_eq!(
		judged(&proof(100, 0, 7), Run::TestsFail).said(),
		"normal (100 changed lines, 7 files, the checks didn't pass)"
	);
	let secret = ReviewProof {
		surface: Some(Surface { secrets: vec!["src/a.rs:3".to_owned()], ..Surface::default() }),
		removed_tests: Some(vec!["b_tests.rs".to_owned()]),
		..proof(450, 0, 20)
	};
	assert_eq!(
		judged(&secret, Run::Pass).said(),
		"high (proof card: Secrets, tests weakened in b_tests.rs, 450 changed lines, 20 files)"
	);
}

#[test]
fn skip_low_risk_is_said_and_never_acted_on_before_m2() {
	let low = judged(&proof(1, 0, 1), Run::Pass);
	assert_eq!(low.said_with_skip(), format!("{} · {SKIP_WAITS}", low.said()));
	let normal = judged(&proof(100, 0, 1), Run::Pass);
	assert_eq!(normal.said_with_skip(), normal.said());
}
