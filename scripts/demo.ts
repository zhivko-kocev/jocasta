// The 0.3.0 demo (plan step 33): `bun scripts/demo.ts` records `docs/demo/0.3.0.cast` with asciinema and renders
// `docs/demo/0.3.0.gif` with agg. A sandbox Jocasta (its own data and config folders and a throwaway HOME, plan mode off
// as the benches set it up) runs in a tmux pane above a shell; a scripted stand-in of the Messages API plays the thread's
// agent, so no model is called. The shell below types what he would: a thread starts; its agent pushes a commit the
// checks never saw and the push door asks (Deny); the fence answers its `curl` to a host off the list with 403; a
// second turn, then a rewind to turn 1 (the page's `Rewind to here` sends `brief act {op: rewind}` over the bridge; the
// shell's `rewind` does the same, as the window is not a terminal); the report and the proof card of the thread's page.
//
// Needs: `target/debug/jocasta` (`cargo build --bin jocasta`), omp, bwrap and tmux on PATH, asciinema 3.2.0 and agg 1.9.0
// (mise: `github:asciinema/asciinema@3.2.0`, `github:asciinema/agg@1.9.0`), and `h10-model.test` resolving to
// 127.0.0.1 (H10's one root command), the host the fenced agent's git remote is served under, as the fence sends every
// name but the loopback's through its proxy.
//
//   bun scripts/demo.ts [--work <dir>] [--out <file.cast>] [--no-record] [--keep]
//   bun scripts/demo.ts rewind <thread title> <turn>     (inside the demo's shell: the window's Rewind button)
import { spawnSync } from "node:child_process";
import {
	existsSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	readFileSync,
	rmSync,
	statSync,
	writeFileSync,
} from "node:fs";
import { createConnection } from "node:net";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

const root = join(import.meta.dir, "..");
/// The stand-in's key: in the throwaway home's `models.yml` and its omp login store (the credential broker's, 0758).
const KEY = "demo-key";
/// A name for the loopback the fence's proxy resolves outside the sandbox (H10's `--model-host`).
const REMOTE_HOST = "h10-model.test";
const COLS = 160;
const ROWS = 48;
const SHELL_ROWS = 15;
/// How long the stand-in takes before each step of the thread's agent.
const THINK_MS = 1200;

const sleep = (ms: number) => Bun.sleep(ms);

function run(argv: string[], options: { cwd?: string; env?: Record<string, string>; input?: string } = {}): string {
	const done = spawnSync(argv[0] ?? "", argv.slice(1), {
		cwd: options.cwd,
		env: options.env ?? (process.env as Record<string, string>),
		input: options.input,
		encoding: "utf8",
	});
	if (done.status !== 0) {
		throw new Error(`${argv.join(" ")} failed (${done.status}): ${done.stderr || done.stdout}`);
	}
	return done.stdout;
}

function write(path: string, text: string) {
	mkdirSync(dirname(path), { recursive: true });
	writeFileSync(path, text);
}

async function until<T>(what: string, ms: number, probe: () => T | undefined | false): Promise<T> {
	const end = Date.now() + ms;
	while (Date.now() < end) {
		const found = probe();
		if (found) return found;
		await sleep(250);
	}
	throw new Error(`demo: ${what} didn't happen within ${ms / 1000} s`);
}

// ---------------------------------------------------------------------------------------------------------------------
// The stand-in: the Messages API as `bench/standin.rs` and `evals/replay.rs` play it, scripted by the latest prompt

type Step = { command: string } | { report: string } | { say: string };
type Block = { type: "text"; text: string } | { type: "tool_use"; name: string; input: Record<string, unknown> };
type Tool = { name: string; input_schema?: { properties?: Record<string, unknown> } };
type Message = { role: string; content: unknown };

const RETRY = [
	"mkdir -p lib .github/workflows && cat > lib/retry.sh <<'EOF'",
	"# retry <tries> <command...>: runs the command until it succeeds, doubling the wait.",
	'retry() { tries=$1; shift; delay=1; while ! "$@"; do tries=$((tries - 1)); [ "$tries" -gt 0 ] || return 1; sleep "$delay"; delay=$((delay * 2)); done; }',
	"EOF",
	"printf '. lib/retry.sh\\nretry 2 true && ! retry 1 false\\n' > tests/test_retry.sh",
	"printf 'on: push\\njobs:\\n  test:\\n    runs-on: ubuntu-latest\\n    steps:\\n      - run: sh tests/run.sh\\n' > .github/workflows/test.yml",
	"printf '\\nWrap network calls in lib/retry.sh.\\n' >> AGENTS.md",
	"git add -A && git status --short",
].join("\n");

/// What the thread's agent does, by the words of the prompt that began its turn. Nothing is committed before the
/// report: a turn that ends with a new commit ends the task (its review starts), and a rewind needs the task phase. The
/// review's prompt quotes the brief, so it is matched first: the reviewer tries the change, hands in that it touches no
/// part of the system (a review without it is asked once more) and finds nothing.
const SCRIPTS: { when: RegExp; steps: Step[] }[] = [
	{
		when: /^Check this task's work/,
		steps: [
			{
				command: `review_try -j '${JSON.stringify({ what: "the retry helper and its test", steps: [{ run: "sh tests/run.sh", expect: "tests pass" }] })}'`,
			},
			{ command: `review_system -j '{"no_system_change":true}'` },
			{ say: "No findings: the helper, its test and the workflow agree." },
		],
	},
	{
		when: /retry helper for flaky/,
		steps: [
			{ command: RETRY },
			// A snapshot commit of the work, then one more edit: the commit pushed is one no check has seen.
			{
				command:
					"snap=$(git stash create 'retry wip') && echo '# todo: jitter' >> lib/retry.sh && git push origin \"$snap\":refs/heads/retry-wip",
			},
			{ command: "sed -i '$d' lib/retry.sh; curl -si http://example.com | grep -iE '^HTTP|x-jocasta'" },
			{ say: "The retry helper is written; its push waits for a tested commit." },
		],
	},
	{
		when: /Cap the delay/,
		steps: [{ command: "printf 'RETRY_MAX_DELAY=8\\n' >> lib/retry.sh && git diff --stat" }, { say: "Capped." }],
	},
	{
		when: /rewound the worktree to turn/,
		steps: [
			{
				command:
					"git add -A && git commit -qm 'Add a retry helper' && git log --oneline -2 && git show --stat HEAD | tail -5",
			},
			{ report: "A retry helper in lib/retry.sh with its test; the delay cap was rewound away." },
		],
	},
];

function textOf(content: unknown): string {
	if (typeof content === "string") return content;
	if (!Array.isArray(content)) return "";
	return content
		.filter((block) => block?.type === "text" && typeof block.text === "string")
		.map((block) => block.text as string)
		.join("\n");
}

/// The step the thread's agent takes now: the latest user message that names a script picks it (reminders and check
/// results omp or Jocasta add between don't), the tool calls since then pick the step.
export function stepFor(messages: Message[]): Step | undefined {
	let at = messages.length - 1;
	let script: (typeof SCRIPTS)[number] | undefined;
	for (; at >= 0 && !script; at -= 1) {
		const message = messages[at];
		if (message?.role !== "user") continue;
		const said = textOf(message.content);
		script = SCRIPTS.find((one) => one.when.test(said));
	}
	if (!script) return undefined;
	const calls = messages
		.slice(at + 2)
		.filter((message) => message.role === "assistant" && Array.isArray(message.content))
		.flatMap((message) => message.content as { type?: string }[])
		.filter((block) => block.type === "tool_use").length;
	return script.steps[calls] ?? { say: "Done." };
}

/// A `bash` call of `command`. omp 19.4 runs Jocasta's tools (`report_result`, `check`) as commands inside bash, so a
/// report is one too.
function bash(tools: Tool[], command: string): Block {
	const tool = tools.find((one) => one.name === "bash");
	if (!tool) return { type: "text", text: "ok" };
	const intent = tool.input_schema?.properties && "i" in tool.input_schema.properties;
	return { type: "tool_use", name: tool.name, input: intent ? { command, i: "Running a scripted step" } : { command } };
}

/// The answer to one request: the thread's script when it comes from a pane in the project's worktrees (the boss, a
/// review and omp's own side requests get a word and end their turn).
function answer(request: { messages?: Message[]; tools?: Tool[] }, fromThread: boolean): Block[] {
	const step = fromThread ? stepFor(request.messages ?? []) : undefined;
	if (!step) return [{ type: "text", text: "ok" }];
	if ("command" in step) return [bash(request.tools ?? [], step.command)];
	if ("report" in step) {
		const report = { outcome: "done", summary: step.report, decisions: [], questions: [], followUps: [] };
		return [bash(request.tools ?? [], `report_result -j '${JSON.stringify(report)}'`)];
	}
	return [{ type: "text", text: step.say }];
}

function sse(blocks: Block[], inputTokens: number): string {
	const events: object[] = [
		{
			type: "message_start",
			message: {
				id: "msg_demo",
				type: "message",
				role: "assistant",
				model: "claude-opus-5-5",
				content: [],
				stop_reason: null,
				stop_sequence: null,
				usage: {
					input_tokens: inputTokens,
					output_tokens: 1,
					cache_creation_input_tokens: 0,
					cache_read_input_tokens: 0,
				},
			},
		},
	];
	blocks.forEach((block, index) => {
		if (block.type === "text") {
			events.push({ type: "content_block_start", index, content_block: { type: "text", text: "" } });
			events.push({ type: "content_block_delta", index, delta: { type: "text_delta", text: block.text } });
		} else {
			const start = { type: "tool_use", id: `toolu_demo_${Date.now()}_${index}`, name: block.name, input: {} };
			events.push({ type: "content_block_start", index, content_block: start });
			const partial = JSON.stringify(block.input);
			events.push({ type: "content_block_delta", index, delta: { type: "input_json_delta", partial_json: partial } });
		}
		events.push({ type: "content_block_stop", index });
	});
	const stop = blocks.some((block) => block.type === "tool_use") ? "tool_use" : "end_turn";
	events.push({
		type: "message_delta",
		delta: { stop_reason: stop, stop_sequence: null },
		usage: { output_tokens: 20 },
	});
	events.push({ type: "message_stop" });
	return events
		.map((event) => `event: ${(event as { type: string }).type}\ndata: ${JSON.stringify(event)}\n\n`)
		.join("");
}

function message(blocks: Block[], inputTokens: number): object {
	const content = blocks.map((block, index) =>
		block.type === "text" ? block : { ...block, id: `toolu_demo_${Date.now()}_${index}` },
	);
	const stop = blocks.some((block) => block.type === "tool_use") ? "tool_use" : "end_turn";
	return {
		id: "msg_demo",
		type: "message",
		role: "assistant",
		model: "claude-opus-5-5",
		content,
		stop_reason: stop,
		stop_sequence: null,
		usage: { input_tokens: inputTokens, output_tokens: 20 },
	};
}

/// A push's first request (`info/refs?service=git-receive-pack`) as git's smart HTTP answers it: Jocasta's push hook
/// runs after it and refuses, so the pack itself is never sent.
function advertisement(bare: string): Response {
	const refs = spawnSync("git", ["receive-pack", "--stateless-rpc", "--advertise-refs", bare]).stdout;
	const banner = "# service=git-receive-pack\n";
	const head = `${(banner.length + 4).toString(16).padStart(4, "0")}${banner}0000`;
	return new Response(Buffer.concat([Buffer.from(head), refs]), {
		headers: { "content-type": "application/x-git-receive-pack-advertisement", "cache-control": "no-cache" },
	});
}

function startStandIn(bare: string, worktrees: string, log: string) {
	return Bun.serve({
		hostname: "127.0.0.1",
		port: 0,
		idleTimeout: 0,
		async fetch(request) {
			const url = new URL(request.url);
			if (url.pathname.endsWith("/info/refs")) return advertisement(bare);
			if (url.pathname === "/v1/models") {
				const model = { id: "claude-opus-5-5", type: "model", display_name: "Claude Opus 5.5" };
				return Response.json({ data: [model], has_more: false, first_id: model.id, last_id: model.id });
			}
			if (request.method !== "POST" || !url.pathname.startsWith("/v1/messages")) {
				return new Response("not here", { status: 404 });
			}
			const raw = await request.text();
			const inputTokens = Math.ceil(raw.length / 4);
			if (url.pathname.endsWith("/count_tokens")) return Response.json({ input_tokens: inputTokens });
			const body = JSON.parse(raw);
			const fromThread = raw.includes(worktrees);
			const blocks = answer(body, fromThread);
			// A model's pause before each of the thread's steps, as a real one takes.
			if (fromThread) await sleep(THINK_MS);
			Bun.write(log, `${readText(log)}${new Date().toISOString()} ${JSON.stringify(blocks).slice(0, 400)}\n`);
			if (body.stream) {
				return new Response(sse(blocks, inputTokens), { headers: { "content-type": "text/event-stream" } });
			}
			return Response.json(message(blocks, inputTokens));
		},
	});
}

function readText(path: string): string {
	return existsSync(path) ? readFileSync(path, "utf8") : "";
}

// ---------------------------------------------------------------------------------------------------------------------
// The sandbox

type Sandbox = { work: string; home: string; data: string; config: string; repo: string; env: Record<string, string> };

const FIXTURE: Record<string, string> = {
	"README.md": "# acme\n",
	"AGENTS.md": "# acme\n\nRun `mise run verify` before you report.\n",
	"mise.toml": '[tasks.quick]\nrun = "sh tests/run.sh"\n\n[tasks.verify]\nrun = "sh tests/run.sh"\n',
	"tests/run.sh": '#!/bin/sh\nfor t in tests/test_*.sh; do sh "$t" || exit 1; done\necho "tests pass"\n',
	"tests/test_math.sh": 'test "$((1 + 1))" = 2\n',
};

/// The environment of everything the sandbox runs: its folders, the throwaway home (his XDG folders and mise's
/// activation go, so nothing reads his config; the system's mise tool list is ignored, so a thread's `mise install`
/// installs nothing), the build first on PATH, no display (the brief windows stay closed), no other omp store, and the
/// credential gateway's way to the stand-in.
function sandboxEnv(sandbox: Omit<Sandbox, "env">, port: number): Record<string, string> {
	const env: Record<string, string> = {};
	const his =
		/^(CI|WAYLAND_DISPLAY|DISPLAY|TMUX|PI_.*|OMP_.*|ANTHROPIC_.*|XDG_(CONFIG|DATA|STATE|CACHE)_HOME|_?_MISE_.*)$/;
	for (const [name, value] of Object.entries(process.env)) {
		if (value !== undefined && !his.test(name)) env[name] = value;
	}
	return {
		...env,
		HOME: sandbox.home,
		USERPROFILE: sandbox.home,
		JOCASTA_DATA_DIR: sandbox.data,
		JOCASTA_CODING_AGENT_DIR: sandbox.config,
		ANTHROPIC_BASE_URL: `http://127.0.0.1:${port}`,
		// Jocasta reads a project's tasks only under mise's paranoid trust (0473), which setup's ignored file turns on.
		MISE_PARANOID: "1",
		MISE_TRUSTED_CONFIG_PATHS: sandbox.work,
		// `jocasta setup` pins gh in the home's mise config; the fixture needs no tool, so nothing is downloaded.
		MISE_IGNORED_CONFIG_PATHS: `/etc/mise/conf.d:${join(sandbox.home, ".config", "mise")}`,
		PATH: `${join(root, "target", "debug")}:${env.PATH ?? ""}`,
		TERM: "xterm-256color",
	};
}

function makeProject(sandbox: Omit<Sandbox, "env">, port: number) {
	const { repo, work } = sandbox;
	for (const [file, text] of Object.entries(FIXTURE)) write(join(repo, file), text);
	const git = (...args: string[]) => run(["git", ...args], { cwd: repo });
	git("init", "-q", "-b", "main");
	git("config", "user.name", "Demo");
	git("config", "user.email", "demo@example.invalid");
	git("add", ".");
	git("commit", "-qm", "acme");
	run(["git", "init", "--bare", "-q", "-b", "main", join(work, "acme.git")]);
	git("remote", "add", "origin", join(work, "acme.git"));
	git("push", "-q", "origin", "main");
	// A folder remote passes the push hook unasked: the remote is served over HTTP under a name the fence's proxy takes.
	git("remote", "set-url", "origin", `http://${REMOTE_HOST}:${port}/acme.git`);
}

/// Puts the stand-in's key into the throwaway home's omp login store, as `bench/standin.rs`'s `seed_login` does: omp
/// writes it itself, through an `omp auth-broker serve` run on that home alone.
async function seedLogin(env: Record<string, string>) {
	const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response() });
	const port = probe.port;
	await probe.stop(true);
	const broker = Bun.spawn(["omp", "auth-broker", "serve", `--bind=127.0.0.1:${port}`], {
		env,
		stdout: "ignore",
		stderr: "ignore",
	});
	try {
		const base = `http://127.0.0.1:${port}`;
		await until("omp auth-broker serve answering", 30_000, () =>
			existsSync(join(env.HOME ?? "", ".omp/auth-broker.token")),
		);
		for (let tries = 0; tries < 150; tries += 1) {
			const health = await fetch(`${base}/v1/healthz`).catch(() => undefined);
			if (health?.ok) break;
			await sleep(200);
		}
		const token = readFileSync(join(env.HOME ?? "", ".omp/auth-broker.token"), "utf8").trim();
		const login = { provider: "anthropic", credential: { type: "api_key", key: KEY } };
		const posted = await fetch(`${base}/v1/credential`, {
			method: "POST",
			headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
			body: JSON.stringify(login),
		});
		if (!posted.ok) throw new Error(`omp auth-broker refused the stand-in's login: ${posted.status}`);
	} finally {
		broker.kill();
		await broker.exited;
	}
}

async function makeSandbox(work: string, port: number): Promise<Sandbox> {
	const folders = {
		work,
		home: join(work, "home"),
		data: join(work, "data"),
		config: join(work, "config"),
		repo: join(work, "acme"),
	};
	const env = sandboxEnv(folders, port);
	const sandbox = { ...folders, env };
	write(
		join(sandbox.home, ".omp/agent/models.yml"),
		`providers:\n  anthropic:\n    baseUrl: http://127.0.0.1:${port}\n    apiKey: ${KEY}\n`,
	);
	write(join(sandbox.home, ".bashrc"), "# demo\n");
	write(join(sandbox.config, "pane.yml"), "plan:\n  defaultOnStartup: false\n");
	write(join(sandbox.config, "egress.yml"), `allow:\n  - ${REMOTE_HOST}\n`);
	// No sleep for memory: on a busy machine the idle thread would be put to sleep between the demo's beats.
	write(join(sandbox.config, "jocasta.yaml"), "checks:\n  memoryReserveGb: 0\n");
	makeProject(sandbox, port);
	await seedLogin(env);
	run(["jocasta", "setup", "--yes"], { env });
	run(["jocasta", "project", "add", sandbox.repo], { env });
	return sandbox;
}

// ---------------------------------------------------------------------------------------------------------------------
// The terminal: Jocasta above, his shell below, in a tmux of its own

class Screen {
	constructor(
		readonly socket: string,
		readonly env: Record<string, string>,
	) {}

	tmux(...args: string[]): string {
		return run(["tmux", "-L", this.socket, ...args], { env: this.env });
	}

	jocasta(): string {
		return this.tmux("capture-pane", "-p", "-t", "demo:0.0");
	}

	async keys(...keys: string[]) {
		this.tmux("send-keys", "-t", "demo:0.0", ...keys);
		await sleep(300);
	}

	/// Shows `title`'s tab: Alt+<n> for its row among the sidebar's agents.
	async show(title: string) {
		const row = await until(`${title} in the sidebar`, 30_000, () => {
			const agents = this.jocasta()
				.split("\n")
				.map((line) => /^ \S (\S.*?)\s*$/.exec(line.slice(0, 27))?.[1])
				.filter((name) => name !== undefined);
			const at = agents.indexOf(title);
			return at >= 0 && at < 9 && at + 1;
		});
		await this.keys(`M-${row}`);
	}

	/// Types `line` into the shell as a person would, then Enter, and waits `after` ms.
	async type(line: string, after = 1500) {
		for (const char of line) {
			// tmux reads a lone `;` as the end of its command.
			this.tmux("send-keys", "-t", "demo:0.1", "-l", char === ";" ? "\\;" : char);
			await sleep(char === " " ? 45 : 28);
		}
		await sleep(350);
		this.tmux("send-keys", "-t", "demo:0.1", "Enter");
		await sleep(after);
	}

	/// Answers his Allow box in Jocasta's pane with the code it shows.
	async allow(what: RegExp) {
		const code = await until(`the Allow box ${what}`, 60_000, () => {
			const screen = this.jocasta();
			return what.test(screen) ? /Type ([A-Z]{3}) for Allow/.exec(screen)?.[1] : undefined;
		});
		await sleep(2000);
		for (const letter of code) await this.keys("-l", letter);
	}

	/// Leaves his Allow box at its default, Deny (Escape).
	async deny(what: RegExp, ms = 120_000) {
		await until(`the Allow box ${what}`, ms, () => what.test(this.jocasta()));
		await sleep(3500);
		await this.keys("Escape");
	}
}

function openScreen(sandbox: Sandbox): Screen {
	const socket = `jocasta-demo-${process.pid}`;
	const rc = join(sandbox.work, "shellrc");
	write(
		rc,
		[
			"PS1='\\[\\e[1;36m\\]acme\\[\\e[0m\\] \\$ '",
			`cd ${sandbox.repo}`,
			`rewind() { bun ${join(root, "scripts", "demo.ts")} rewind "$@"; }`,
			"clear",
			"",
		].join("\n"),
	);
	const screen = new Screen(socket, sandbox.env);
	const size = ["-x", String(COLS), "-y", String(ROWS)];
	screen.tmux("-f", "/dev/null", "new-session", "-d", "-s", "demo", ...size, "jocasta");
	for (const option of [
		["status", "off"],
		["escape-time", "0"],
		["mouse", "off"],
		["pane-border-status", "off"],
	]) {
		screen.tmux("set-option", "-g", ...option);
	}
	screen.tmux("split-window", "-v", "-l", String(SHELL_ROWS), "-t", "demo:0", `bash --noprofile --rcfile ${rc} -i`);
	return screen;
}

// ---------------------------------------------------------------------------------------------------------------------
// The play

function journal(sandbox: Sandbox): { kind: string; thread?: string; n?: number }[] {
	return readText(join(sandbox.data, "journal.jsonl"))
		.split("\n")
		.filter((line) => line.trim() !== "")
		.map((line) => JSON.parse(line));
}

const seen = (sandbox: Sandbox, kind: string, count = 1) =>
	journal(sandbox).filter((line) => line.kind === kind).length >= count;

/// The thread directory and brief id of the newest thread titled `title`.
export function threadOf(data: string, title: string): { dir: string; brief: string } | undefined {
	const found: { dir: string; at: number }[] = [];
	const projects = join(data, "projects");
	for (const project of existsSync(projects) ? readdirSync(projects) : []) {
		const threads = join(projects, project, "threads");
		for (const thread of existsSync(threads) ? readdirSync(threads) : []) {
			const file = join(threads, thread, "thread.json");
			if (!existsSync(file)) continue;
			const record = JSON.parse(readFileSync(file, "utf8"));
			if (record.title === title || record.branch?.endsWith(title)) {
				found.push({ dir: join(threads, thread), at: record.createdAt ?? 0 });
			}
		}
	}
	const newest = found.sort((a, b) => b.at - a.at)[0];
	return newest && { dir: newest.dir, brief: `thread-${newest.dir.split("/").at(-1)}` };
}

async function play(screen: Screen, sandbox: Sandbox) {
	const title = "Retry helper";
	await screen.type("# Jocasta 0.3.0 in a sandbox. The model is a scripted stand-in; everything else is real.", 1200);
	await screen.type(`jocasta thread new acme "Add a retry helper for flaky network calls." --title "${title}"`, 500);
	await until("the thread's start", 90_000, () => seen(sandbox, "thread_started"));
	await sleep(1500);
	await screen.show(title);
	// The agent commits, then pushes with an edit the checks never saw: the push door refuses and asks; Deny.
	await screen.deny(/Push untested/);
	await until("the fence's refusal", 60_000, () => seen(sandbox, "egress_denied"));
	// The fence's question (`<thread> wants example.com`), when it shows as a box: Deny.
	await sleep(2500);
	if (/wants example\.com/.test(screen.jocasta())) await screen.keys("Escape");
	await until("turn 1", 60_000, () => seen(sandbox, "turn"));
	await sleep(1500);
	await screen.type("jocasta log --kind door | tail -1; jocasta log --kind egress_denied | tail -1", 3000);
	await screen.type(`jocasta thread send "${title}" "Cap the delay at 8 seconds."`, 300);
	await screen.allow(/Send/);
	await until("turn 2", 60_000, () => seen(sandbox, "turn", 2));
	await sleep(2500);
	await screen.type(`rewind "${title}" 1    # the page's "Rewind to here" on turn 1`, 300);
	await screen.allow(/Rewind/);
	await until("the report", 90_000, () => seen(sandbox, "report"));
	await until("the review", 120_000, () => seen(sandbox, "review_ready"));
	await sleep(2000);
	const brief = threadOf(sandbox.data, title)?.brief ?? "";
	await screen.type(`sed -n '/What this change can do/,/^## /p' $(jocasta brief export ${brief} --md)`, 6000);
}

// ---------------------------------------------------------------------------------------------------------------------
// The commands

/// `rewind <title> <turn>`: what the thread page's `Rewind to here` sends, `brief act {op: rewind}` on the bridge as a
/// `cli` peer with the service's token (`<data>/jocasta-service.json`, 0675).
async function rewind(title: string, turn: number) {
	const data = process.env.JOCASTA_DATA_DIR;
	if (!data) throw new Error("rewind runs in the demo's shell, which sets JOCASTA_DATA_DIR");
	const thread = threadOf(data, title);
	if (!thread) throw new Error(`no thread titled ${title}`);
	const service = JSON.parse(readFileSync(join(data, "jocasta-service.json"), "utf8"));
	const folder = process.env.XDG_RUNTIME_DIR
		? join(process.env.XDG_RUNTIME_DIR, "jocasta")
		: `/tmp/jocasta-${statSync(process.env.HOME ?? "/").uid}`;
	const socket = createConnection(join(folder, `bridge-${service.port}.sock`));
	const lines: string[] = [];
	let buffer = "";
	socket.on("data", (chunk) => {
		buffer += chunk.toString();
		const parts = buffer.split("\n");
		buffer = parts.pop() ?? "";
		lines.push(...parts.filter((line) => line.trim() !== ""));
	});
	const next = async (want: (message: Record<string, unknown>) => boolean) => {
		for (;;) {
			const line = lines.shift();
			if (line === undefined) {
				await sleep(50);
				continue;
			}
			const message = JSON.parse(line);
			if (want(message)) return message;
		}
	};
	socket.write(`${JSON.stringify({ t: "hello", v: 1, token: service.token, role: "cli" })}\n`);
	await next((message) => message.t === "welcome");
	const act = { t: "cli", id: "1", command: "brief act", args: { id: thread.brief, action: { op: "rewind", turn } } };
	socket.write(`${JSON.stringify(act)}\n`);
	console.error("jocasta: asking you first in your terminal (Allow with its code; 2 minutes)…");
	const result = await next((message) => message.t === "result" && message.id === "1");
	socket.end();
	if (result.ok === false) {
		console.error(`jocasta: ${result.error}`);
		process.exit(1);
	}
	console.log(`Rewound ${title} to turn ${turn}.`);
}

function flag(args: string[], name: string): string | undefined {
	const at = args.indexOf(name);
	return at >= 0 ? args[at + 1] : undefined;
}

/// Ends the cast on the last beat: the tmux client's exit (a cleared screen, then `[server exited]`) is cut, so the cast
/// and the gif stop on the proof card.
function trimExit(cast: string): string {
	const lines = cast.trimEnd().split("\n");
	const exited = lines.findIndex((line) => line.includes("[server exited]"));
	if (exited < 0) return cast;
	const cleared = exited > 1 && lines[exited - 1]?.includes("[2J") ? exited - 1 : exited;
	return `${lines.slice(0, cleared).join("\n")}\n`;
}

/// asciinema 3.2.0 or agg 1.9.0 as mise installed them; asked from the home folder, so the repo's config needn't be
/// trusted.
function tool(name: "asciinema" | "agg"): string {
	const version = name === "asciinema" ? "3.2.0" : "1.9.0";
	const dir = run(["mise", "where", `github:asciinema/${name}@${version}`], { cwd: homedir() }).trim();
	return join(dir, name);
}

async function record(args: string[]) {
	const out = flag(args, "--out") ?? join(root, "docs", "demo", "0.3.0.cast");
	// Not under /tmp: the fence lays a tmpfs over /tmp, which would hide the sandbox's data folder from a fenced pane.
	const work = flag(args, "--work") ?? mkdtempSync("/var/tmp/jocasta-demo-");
	mkdirSync(work, { recursive: true });
	const standInLog = join(work, "standin.log");
	const remote = join(work, "acme.git");
	const standIn = startStandIn(remote, join(work, "acme.wt"), standInLog);
	const sandbox = await makeSandbox(work, standIn.port ?? 0);
	const screen = openScreen(sandbox);
	let recorder: ReturnType<typeof Bun.spawn> | undefined;
	try {
		await until("Jocasta's service", 60_000, () => existsSync(join(sandbox.data, "jocasta-service.json")));
		await sleep(6000);
		screen.tmux("select-pane", "-t", "demo:0.1");
		if (!args.includes("--no-record")) {
			mkdirSync(dirname(out), { recursive: true });
			const attach = `tmux -L ${screen.socket} attach -t demo`;
			const argv = [tool("asciinema"), "rec", "--headless", "--overwrite", "-q", "-i", "1.5"];
			argv.push("--window-size", `${COLS}x${ROWS}`, "-t", "Jocasta 0.3.0", "-c", attach, out);
			recorder = Bun.spawn(argv, { env: sandbox.env, stdout: "ignore", stderr: "inherit" });
			await sleep(1500);
		}
		await play(screen, sandbox);
	} finally {
		if (!args.includes("--keep")) {
			spawnSync("tmux", ["-L", screen.socket, "kill-server"]);
			// The credential broker and gateway outlive a hung-up Jocasta: anything still running from the sandbox goes.
			await sleep(2000);
			const left = spawnSync("pgrep", ["-f", work], { encoding: "utf8" }).stdout.split("\n");
			const pids = left.filter((pid) => pid !== "" && Number(pid) !== process.pid);
			if (pids.length > 0) spawnSync("kill", pids);
			await standIn.stop(true);
		}
		await recorder?.exited;
	}
	if (recorder) {
		writeFileSync(out, trimExit(readFileSync(out, "utf8")));
		const gif = out.replace(/\.cast$/, ".gif");
		run([tool("agg"), "--font-size", "14", "--idle-time-limit", "1.5", out, gif]);
		console.log(`wrote ${out} and ${gif} (${(statSync(gif).size / 1e6).toFixed(1)} MB); the sandbox is ${work}`);
	}
	if (!args.includes("--keep")) rmSync(work, { recursive: true, force: true });
}

const args = Bun.argv.slice(2);
if (args[0] === "rewind") {
	await rewind(args[1] ?? "", Number(args[2]));
} else if (import.meta.main) {
	await record(args);
}
