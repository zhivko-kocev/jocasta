// `mise run kernel-lines` (0740): the kernel's size beside the rest of the product, for the thesis. The kernel is the
// module files of `tests/kernel-modules.txt`; the product is every other `.rs` file under `src/` that is not a test
// (`*_tests.rs`). A line is any line; a code line is one that is neither blank nor only a comment.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dir, "..");

const kernel = new Set(
	readFileSync(join(root, "tests", "kernel-modules.txt"), "utf8")
		.split("\n")
		.map((line) => line.trim())
		.filter((line) => line !== "" && !line.startsWith("#")),
);

type Count = { files: number; lines: number; code: number };
const count = (): Count => ({ files: 0, lines: 0, code: 0 });
const kernelCount = count();
const otherCount = count();

const product = readdirSync(join(root, "src"), { recursive: true, encoding: "utf8" })
	.map((file) => `src/${file.replaceAll("\\", "/")}`)
	.filter((file) => file.endsWith(".rs") && !file.endsWith("_tests.rs"));

for (const file of product) {
	const lines = readFileSync(join(root, file), "utf8").split("\n");
	if (lines.at(-1) === "") lines.pop();
	const into = kernel.has(file) ? kernelCount : otherCount;
	into.files += 1;
	into.lines += lines.length;
	into.code += lines.filter((line) => line.trim() !== "" && !line.trim().startsWith("//")).length;
}

const missing = [...kernel].filter((file) => !product.includes(file));
if (missing.length > 0) {
	console.error(`kernel-lines: tests/kernel-modules.txt names files that don't exist: ${missing.join(", ")}`);
	process.exit(1);
}

const row = (name: string, c: Count) =>
	`${name.padEnd(14)}${String(c.files).padStart(6)} files${String(c.lines).padStart(8)} lines${String(c.code).padStart(8)} code lines`;
const share = (100 * kernelCount.lines) / (kernelCount.lines + otherCount.lines);
console.log(row("kernel", kernelCount));
console.log(row("other product", otherCount));
console.log(`the kernel is ${share.toFixed(1)} % of the product's lines`);
