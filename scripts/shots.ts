// `mise run shots` (0736): every surface in every fixture state, written to `target/shots/`.
//
//   mise run shots              write the shots and the contact sheet `target/shots/index.html`
//   mise run shots -- --check   also compare each shot's SHA-256 with `tests/shots/accepted.<os>.json`; on a
//                               difference write `target/shots/diff/<name>.html` (the accepted and the new shot side by
//                               side) and exit 1
//   mise run shots -- --accept  write the list, and keep the shots in `target/shots/accepted/` as what a later
//                               difference is shown against
//
// The shots come from the ignored `*_shots` tests: the iced windows as PNG, the terminal surfaces as HTML (each cell a
// coloured span). The repository keeps only hashes, so a difference shows the accepted shot only on a machine that
// accepted it; elsewhere the diff page says so. Hashes are per OS (the windows draw with the system's fonts); the
// Linux list is made by running `--accept` in WSL.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dir, "..");
const SHOTS = join(ROOT, "target", "shots");
const KEPT = join(SHOTS, "accepted");
const DIFF = join(SHOTS, "diff");

export type Hashes = Record<string, string>;

/** `windows`, `linux` or `macos`: the suffix of the accepted list. */
export function osName(platform: string): string {
	return platform === "win32" ? "windows" : platform === "darwin" ? "macos" : "linux";
}

export interface Verdict {
	/** Shots whose hash differs from the accepted one. */
	changed: string[];
	/** Shots no list entry accepts. */
	added: string[];
	/** Accepted shots no test wrote any more. */
	missing: string[];
}

/** Compares the hashes of this run with the accepted list. */
export function compare(accepted: Hashes, current: Hashes): Verdict {
	const names = Object.keys(current).sort();
	return {
		changed: names.filter((name) => name in accepted && accepted[name] !== current[name]),
		added: names.filter((name) => !(name in accepted)),
		missing: Object.keys(accepted)
			.filter((name) => !(name in current))
			.sort(),
	};
}

export function ok(verdict: Verdict): boolean {
	return verdict.changed.length + verdict.added.length + verdict.missing.length === 0;
}

const sha256 = (path: string): string => createHash("sha256").update(readFileSync(path)).digest("hex");
const escapeHtml = (text: string): string => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** One shot as HTML to embed: an image, or the terminal shot's own markup. */
export function embed(path: string, name: string): string {
	return name.endsWith(".png")
		? `<img src="${pathToUrl(path)}" alt="${escapeHtml(name)}">`
		: readFileSync(path, "utf8");
}

function pathToUrl(path: string): string {
	return `file:///${path.replace(/\\/g, "/").replace(/^\//, "")}`;
}

const PAGE_STYLE =
	"body{background:#16161e;color:#c0caf5;font:14px sans-serif;margin:24px}h2{margin:24px 0 8px}img{max-width:100%}" +
	"pre.shot{font:13px/1.25 Consolas,'DejaVu Sans Mono',monospace;margin:0;display:inline-block;border:1px solid #3b4261}" +
	".pair{display:flex;gap:24px;align-items:flex-start}.pair>div{min-width:0}";

function page(title: string, body: string): string {
	return `<!doctype html><meta charset="utf-8"><title>${escapeHtml(title)}</title><style>${PAGE_STYLE}</style>${body}\n`;
}

/** The shots' names: every `.png` and `.html` directly in the folder, except the pages this script writes. */
function shotNames(): string[] {
	return readdirSync(SHOTS)
		.filter((file) => (file.endsWith(".png") || file.endsWith(".html")) && file !== "index.html")
		.sort();
}

function writeIndex(names: string[]): void {
	const body = names
		.map((name) => `<h2 id="${escapeHtml(name)}">${escapeHtml(name)}</h2>\n${embed(join(SHOTS, name), name)}`)
		.join("\n");
	writeFileSync(join(SHOTS, "index.html"), page("Jocasta shots", `<h1>Jocasta shots (${names.length})</h1>\n${body}`));
}

function writeDiff(name: string, current: string, acceptedHash: string | undefined): void {
	const old = join(KEPT, name);
	const have = existsSync(old) && sha256(old) === acceptedHash;
	const before = have
		? embed(old, name)
		: `<p>The accepted shot is not on this machine: the repository keeps only its hash (${escapeHtml(
				acceptedHash ?? "none",
			)}). Run <code>mise run shots -- --accept</code> on the accepted commit to keep it.</p>`;
	mkdirSync(DIFF, { recursive: true });
	writeFileSync(
		join(DIFF, `${name}.html`),
		page(
			name,
			`<h1>${escapeHtml(name)}</h1><div class="pair"><div><h2>accepted</h2>${before}</div><div><h2>new</h2>${embed(current, name)}</div></div>`,
		),
	);
}

function main(argv: string[]): number {
	const flags = new Set(argv);
	const unknown = argv.filter((arg) => arg !== "--check" && arg !== "--accept");
	if (unknown.length > 0 || (flags.has("--check") && flags.has("--accept"))) {
		console.error("usage: mise run shots [-- --check | --accept]");
		return 2;
	}
	mkdirSync(SHOTS, { recursive: true });
	for (const file of readdirSync(SHOTS)) {
		if (file.endsWith(".png") || file.endsWith(".html")) rmSync(join(SHOTS, file));
	}
	rmSync(DIFF, { recursive: true, force: true });
	const run = spawnSync(
		"cargo",
		["nextest", "run", "--locked", "--run-ignored", "only", "--no-tests", "fail", "-E", "test(/_shots$/)"],
		{ cwd: ROOT, stdio: "inherit", env: { ...process.env, JOCASTA_SHOTS_DIR: SHOTS } },
	);
	if (run.status !== 0) return run.status ?? 1;
	const names = shotNames();
	if (names.length === 0) {
		console.error("shots: the tests wrote nothing");
		return 1;
	}
	writeIndex(names);
	const current: Hashes = Object.fromEntries(names.map((name) => [name, sha256(join(SHOTS, name))]));
	const list = join(ROOT, "tests", "shots", `accepted.${osName(process.platform)}.json`);
	if (flags.has("--accept")) {
		mkdirSync(join(ROOT, "tests", "shots"), { recursive: true });
		writeFileSync(list, `${JSON.stringify(current, null, "\t")}\n`);
		rmSync(KEPT, { recursive: true, force: true });
		mkdirSync(KEPT, { recursive: true });
		for (const name of names) copyFileSync(join(SHOTS, name), join(KEPT, name));
		console.log(`shots: accepted ${names.length} shots in ${list}`);
		return 0;
	}
	console.log(`shots: ${names.length} shots in ${join(SHOTS, "index.html")}`);
	if (!flags.has("--check")) return 0;
	if (!existsSync(list)) {
		console.error(`shots: no accepted list ${list}; run \`mise run shots -- --accept\` here`);
		return 1;
	}
	const accepted = JSON.parse(readFileSync(list, "utf8")) as Hashes;
	const verdict = compare(accepted, current);
	for (const name of [...verdict.changed, ...verdict.added]) {
		writeDiff(name, join(SHOTS, name), accepted[name]);
	}
	if (ok(verdict)) {
		console.log("shots: every shot is as accepted");
		return 0;
	}
	for (const name of verdict.changed) console.error(`shots: changed ${name} (see target/shots/diff/${name}.html)`);
	for (const name of verdict.added) console.error(`shots: new ${name} (not in the accepted list)`);
	for (const name of verdict.missing) console.error(`shots: gone ${name} (in the accepted list, not drawn)`);
	console.error("shots: look at target/shots/index.html; if the change is meant, run `mise run shots -- --accept`");
	return 1;
}

if (import.meta.main) process.exit(main(process.argv.slice(2)));
