// Reads the seam table of tests/seams.rs, appendix I, route.rs, bench/main.rs and the sources' environment variables
// for seams.test.ts (0736).
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dir, "..", "..");
const read = (file: string) => readFileSync(join(ROOT, file), "utf8");

/** The rows of `SEAMS` in `tests/seams.rs`: `("id", "status", "note"),`. */
export function tableSeams(): { id: string; status: string; note: string }[] {
	const table = /pub const SEAMS: &\[\(&str, &str, &str\)\] = &\[([\s\S]*?)\n\];/.exec(read("tests/seams.rs"));
	if (!table) throw new Error("tests/seams.rs has no `pub const SEAMS` table");
	return [...(table[1] ?? "").matchAll(/\(\s*"((?:[^"\\]|\\.)*)",\s*"([a-z]+)",\s*"((?:[^"\\]|\\.)*)",?\s*\)/g)].map(
		(m) => ({ id: m[1] ?? "", status: m[2] ?? "", note: m[3] ?? "" }),
	);
}

/** Appendix I's text, from its heading to the end of the file. */
export function appendix(): string {
	const plan = read("docs/plan.md");
	const start = plan.indexOf("\n## Appendix I");
	if (start < 0) throw new Error("docs/plan.md has no `## Appendix I` heading");
	return plan.slice(start);
}

/** What appendix I must say for `id` to count as named: the word with its binary, the flag, the variable, "exit N", the path. */
export function needle(id: string): RegExp {
	const [kind, rest] = [id.slice(0, id.indexOf(":")), id.slice(id.indexOf(":") + 1)];
	const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
	switch (kind) {
		case "command": {
			// A bench word may be named by itself (a range such as `h2-toast … h9-footprint`, a script's file name).
			const word = rest.replace(/^jocasta-bench (?:evals )?/, "");
			return rest.startsWith("jocasta-bench ")
				? new RegExp(`(?<![\\w-])${esc(word).replace(/-/g, "[-_]")}(?![\\w-])`)
				: new RegExp(`(?<![\\w-])${esc(rest)}(?![\\w-])`);
		}
		case "flag":
			return new RegExp(`${esc(rest)}(?![\\w-])`);
		case "exit":
			return new RegExp(`\\bexit(?:s|ed)?(?: code)? ${rest}\\b`);
		default:
			return new RegExp(esc(rest));
	}
}

/** The words `enum <name>` declares, as the command line spells them (`PushHook` is `push-hook` unless renamed). */
function variants(source: string, name: string): string[] {
	const body = new RegExp(`enum ${name} \\{([\\s\\S]*?)\\n\\}`).exec(source)?.[1];
	if (body === undefined) throw new Error(`no enum ${name}`);
	const out: string[] = [];
	let depth = 0;
	let attrs = "";
	for (const line of body.split("\n")) {
		const text = line.trim();
		if (depth === 0 && /^#\[/.test(text)) attrs += text;
		if (depth === 0 && /^[A-Z][A-Za-z0-9]*/.test(text)) {
			const ident = /^[A-Z][A-Za-z0-9]*/.exec(text)?.[0] ?? "";
			const renamed = /name = "([^"]+)"/.exec(attrs)?.[1];
			out.push(renamed ?? ident.replace(/(?<=[a-z0-9])([A-Z])/g, "-$1").toLowerCase());
			attrs = "";
		}
		depth += (text.match(/[({]/g) ?? []).length - (text.match(/[)}]/g) ?? []).length;
	}
	return out;
}

/** Every command row the current routes need: `route.rs`'s words (and `brief open`) and `bench/main.rs`'s. */
export function routeSeams(): string[] {
	const route = read("src/shared/route.rs");
	const bench = read("bench/main.rs");
	const words = variants(route, "Word").flatMap((w) => (w === "brief" ? ["brief open", "brief export"] : [w]));
	const evals = variants(bench, "EvalsCommand").map((w) => `command:jocasta-bench evals ${w}`);
	return [
		...words.map((w) => `command:jocasta ${w}`),
		...variants(bench, "Command").map((w) => `command:jocasta-bench ${w}`),
		...evals,
	];
}

/** The names the Rust unit tests' stand-ins and probes read are no setting. */
const TEST_ONLY = /^JOCASTA_(?:TEST|TESTING|FAKE)_/;

/** Every environment variable a non-test source of the product, the bench or the installers reads. */
export function envSeams(): string[] {
	const found = new Set<string>();
	const walk = (dir: string) => {
		for (const entry of readdirSync(join(ROOT, dir))) {
			const path = `${dir}/${entry}`;
			if (statSync(join(ROOT, path)).isDirectory()) walk(path);
			else if (/\.rs$/.test(entry) && !/_tests\.rs$|^testing\.rs$/.test(entry)) scan(read(path));
		}
	};
	const scan = (text: string) => {
		const declared = new Set(
			[...text.matchAll(/\b(?:const|static|let|fn|type|struct|enum)\s+(JOCASTA_[A-Z0-9_]*[A-Z0-9])/g)].map((m) => m[1]),
		);
		for (const [name] of text.matchAll(/JOCASTA_[A-Z0-9_]*[A-Z0-9](?![A-Z0-9_])/g))
			if (!declared.has(name) && !TEST_ONLY.test(name)) found.add(`env:${name}`);
	};
	for (const dir of ["src", "bench", "evals"]) walk(dir);
	scan(read("scripts/install.ps1"));
	scan(read("scripts/install.sh"));
	return [...found].sort();
}

/** `docs/abi.md`, the interface file (0739). */
export function abi(): string {
	return read("docs/abi.md");
}
