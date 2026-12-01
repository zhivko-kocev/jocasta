import { expect, test } from "bun:test";
import { compare, ok, osName } from "../../scripts/shots.ts";

test("compare names the changed, new and gone shots, and an equal list is ok", () => {
	const accepted = { "a.png": "1", "b.html": "2", "c.html": "3" };
	expect(ok(compare(accepted, accepted))).toBe(true);
	const verdict = compare(accepted, { "a.png": "1", "b.html": "9", "d.png": "4" });
	expect(verdict).toEqual({ changed: ["b.html"], added: ["d.png"], missing: ["c.html"] });
	expect(ok(verdict)).toBe(false);
});

test("the accepted list is named by the operating system", () => {
	expect([osName("win32"), osName("darwin"), osName("linux")]).toEqual(["windows", "macos", "linux"]);
});
