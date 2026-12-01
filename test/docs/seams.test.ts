// Plan appendix I and `tests/seams.rs` agree on the seams (0736): every row of the table is named in appendix I, and
// every command word of `route.rs` and `bench/main.rs` and every `JOCASTA_*` variable a non-test source reads has a
// row, and `docs/abi.md` names every row too (0739). A difference is printed one line per seam.
import { expect, test } from "bun:test";
import { abi, appendix, envSeams, needle, routeSeams, tableSeams } from "./seams-parse";

test("every seam row of tests/seams.rs is named in appendix I", () => {
	const text = appendix();
	const problems: string[] = [];
	for (const { id } of tableSeams()) {
		const named = needle(id).test(text);
		if (!named) problems.push(`appendix I doesn't name ${id}`);
	}
	expect(problems).toEqual([]);
});

test("every seam row of tests/seams.rs is named in docs/abi.md (0739)", () => {
	const text = abi();
	const problems = tableSeams()
		.filter(({ id }) => !needle(id).test(text))
		.map(({ id }) => `docs/abi.md doesn't name ${id}`);
	expect(problems).toEqual([]);
});

test("every command of route.rs and bench/main.rs and every non-test JOCASTA_* variable has a row", () => {
	const have = new Set(tableSeams().map((row) => row.id));
	const problems = [...routeSeams(), ...envSeams()]
		.filter((id) => !have.has(id))
		.map((id) => `tests/seams.rs has no row for ${id}`);
	expect(problems).toEqual([]);
});

test("every seam row is listed once, is live or presence, and a presence row says why", () => {
	const problems: string[] = [];
	const seen = new Set<string>();
	for (const { id, status, note } of tableSeams()) {
		if (seen.has(id)) problems.push(`${id}: listed twice`);
		seen.add(id);
		if (!["live", "presence"].includes(status)) problems.push(`${id}: status ${status} is neither live nor presence`);
		if (status === "presence" && note.trim() === "") problems.push(`${id}: presence without a reason`);
	}
	expect(problems).toEqual([]);
});
