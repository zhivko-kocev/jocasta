// `mise run mutants` (0753): cargo-mutants on the lines of the diff in the file `JOCASTA_DIFF` names, which Jocasta
// writes after a thread's report passes its full checks. The tests run with nextest, the results go to
// `target/mutants/mutants.out/`, and the last line is the one Jocasta reads: `mutants: <killed> of <total> killed`,
// where killed is the mutants the tests caught or timed out on, and total adds the ones they missed (a mutant that
// doesn't build is in neither). Exit 0 whenever cargo-mutants tested the mutants, whatever it found.
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";

const diff = process.env.JOCASTA_DIFF;
if (!diff || !existsSync(diff)) {
	console.error("mutants: JOCASTA_DIFF must name a file holding a git diff (Jocasta sets it after a report)");
	process.exit(2);
}

const out = join("target", "mutants");
const results = join(out, "mutants.out");
rmSync(results, { recursive: true, force: true });
const run = Bun.spawnSync(["cargo", "mutants", "--in-diff", diff, "--test-tool", "nextest", "--output", out], {
	stdout: "inherit",
	stderr: "inherit",
});
// cargo-mutants exits 0 when every mutant was caught, 2 when some were missed and 3 when some timed out; 1 is a usage
// error, 4 a baseline that fails without any mutation, 5 and 6 a diff that doesn't fit the tree. A diff that touches no
// code it can mutate exits 0 without testing anything, and leaves no outcomes.
const file = join(results, "outcomes.json");
if (run.exitCode === 0 && !existsSync(file)) {
	console.log("mutants: 0 of 0 killed");
	process.exit(0);
}
if (![0, 2, 3].includes(run.exitCode ?? -1) || !existsSync(file)) {
	console.error(`mutants: cargo mutants exited ${run.exitCode} without testing the mutants`);
	process.exit(1);
}
const outcomes = JSON.parse(readFileSync(file, "utf8")) as { caught: number; timeout: number; missed: number };
const killed = outcomes.caught + outcomes.timeout;
console.log(`mutants: ${killed} of ${killed + outcomes.missed} killed`);
