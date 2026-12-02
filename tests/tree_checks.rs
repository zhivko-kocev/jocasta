//! 0610's three syntax-tree checks over the Rust sources (0645), the twin of `test/quality/tree-checks.ts`: what clippy
//! can't see in `src`, `bench` and `evals`, read with `syn`. They fail on new cases only; today's are the baseline,
//! `tree-baseline.txt` beside this file, one key a line. Each finding is keyed by file, kind and qualified name, never
//! by line, so moving code keeps its key:
//! - `flag-parameter`: a `bool` parameter that an `if`, or the left side of `&&` or `||`, tests;
//! - `forwarding`: a function whose whole body is one call with exactly its own parameters as arguments, or a method
//!   without parameters that only calls `self.<path>()`;
//! - `undocumented-export`: a `pub` item, or a `pub` method of an inherent `impl`, without a doc comment.
//!
//! A fourth check holds 0681's one-way doors: `HumanView::for_his_eyes()`, the proof that code draws for his eyes, may be
//! called only under `src/frontier/today/` and `src/frontier/brief/`, and `Private::for_storage` only by the event
//! queue; any other caller fails the test with its file and line.
//!
//! Only the product's code counts: the walk follows `mod` declarations from the crate roots, so a `#[cfg(test)]` module
//! and its files are never read, and trait impls (their signatures are the trait's) are skipped.
//!
//! 0740's kernel line: `omp_names` holds 0684 (the files under `src/` whose code names omp are `omp-names.txt`);
//! `kernel_imports` keeps the kernel's modules (`kernel-modules.txt`, all under `src/kernel/`) from new `use`s of
//! `crate::frontier` and the pollers beyond today's pairs (`kernel-imports.txt`, which only shrinks); and
//! `kernel_lines` holds the kernel's lines under the ceiling in `kernel-lines.txt`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
use syn::{
	Attribute, BinOp, Block, Expr, ExprBinary, ExprIf, ExprMethodCall, ExprPath, FnArg, ImplItemFn, ItemConst,
	ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUnion, Pat, Signature, Stmt,
	Type, Visibility,
};

/// The crate roots the module walk starts from, relative to the package.
const ROOTS: [&str; 3] = ["src/lib.rs", "src/main.rs", "bench/main.rs"];

/// Whether `attrs` mark an item as compiled only for tests (`#[cfg(test)]`, `#[cfg(any(test, …))]`, `#[test]`).
fn test_only(attrs: &[Attribute]) -> bool {
	attrs.iter().any(|attr| {
		let path = attr.path();
		if path.segments.last().is_some_and(|segment| segment.ident == "test") {
			return true;
		}
		if !path.is_ident("cfg") {
			return false;
		}
		let tokens = attr.meta.require_list().map(|list| list.tokens.to_string()).unwrap_or_default();
		tokens == "test" || tokens.starts_with("any (test")
	})
}

fn has_doc(attrs: &[Attribute]) -> bool {
	attrs.iter().any(|attr| attr.path().is_ident("doc"))
}

/// Whether the expression names the local `name`.
struct Mentions<'a> {
	name: &'a str,
	found: bool,
}

impl<'ast> Visit<'ast> for Mentions<'_> {
	fn visit_expr_path(&mut self, path: &'ast ExprPath) {
		self.found |= path.path.is_ident(self.name);
	}
}

fn mentions(expr: &Expr, name: &str) -> bool {
	let mut visitor = Mentions { name, found: false };
	visitor.visit_expr(expr);
	visitor.found
}

/// Whether a branch tests the local `name`: an `if` on it, or it on the left of `&&` or `||`.
struct Tests<'a> {
	name: &'a str,
	found: bool,
}

impl<'ast> Visit<'ast> for Tests<'_> {
	fn visit_expr_if(&mut self, branch: &'ast ExprIf) {
		self.found |= mentions(&branch.cond, self.name);
		visit::visit_expr_if(self, branch);
	}

	fn visit_expr_binary(&mut self, binary: &'ast ExprBinary) {
		self.found |= matches!(binary.op, BinOp::And(_) | BinOp::Or(_)) && mentions(&binary.left, self.name);
		visit::visit_expr_binary(self, binary);
	}
}

/// The `bool` parameters of a function that its body tests.
fn flag_parameters(sig: &Signature, body: &Block) -> Vec<String> {
	let mut flags = Vec::new();
	for input in &sig.inputs {
		let FnArg::Typed(typed) = input else { continue };
		let (Pat::Ident(name), Type::Path(ty)) = (&*typed.pat, &*typed.ty) else { continue };
		if !ty.path.is_ident("bool") {
			continue;
		}
		let name = name.ident.to_string();
		let mut tests = Tests { name: &name, found: false };
		tests.visit_block(body);
		if tests.found {
			flags.push(name);
		}
	}
	flags
}

/// The name a call argument passes on: a parameter, possibly borrowed.
fn passed_on(arg: &Expr) -> Option<String> {
	match arg {
		Expr::Path(path) => path.path.get_ident().map(ToString::to_string),
		Expr::Reference(reference) => passed_on(&reference.expr),
		Expr::Paren(paren) => passed_on(&paren.expr),
		_ => None,
	}
}

/// Whether `expr` is `self` or a field path of it.
fn is_self_chain(expr: &Expr) -> bool {
	match expr {
		Expr::Path(path) => path.path.is_ident("self"),
		Expr::Field(field) => is_self_chain(&field.base),
		Expr::Paren(paren) => is_self_chain(&paren.expr),
		_ => false,
	}
}

/// The only expression of a body, `return`, `.await` and parentheses looked through.
fn only_expression(body: &Block) -> Option<&Expr> {
	let [Stmt::Expr(only, _)] = body.stmts.as_slice() else { return None };
	let mut expr = only;
	loop {
		expr = match expr {
			Expr::Return(returned) => returned.expr.as_deref()?,
			Expr::Await(awaited) => &awaited.base,
			Expr::Paren(paren) => &paren.expr,
			Expr::Group(group) => &group.expr,
			_ => return Some(expr),
		};
	}
}

/// Whether the function only forwards: its body is one call whose arguments are exactly its own parameters, or a method
/// without parameters that calls `self.<path>()` with none.
fn forwards(sig: &Signature, body: &Block) -> bool {
	let Some(call) = only_expression(body) else { return false };
	let mut params = Vec::new();
	let mut has_receiver = false;
	for input in &sig.inputs {
		match input {
			FnArg::Receiver(_) => has_receiver = true,
			FnArg::Typed(typed) => match &*typed.pat {
				Pat::Ident(name) => params.push(name.ident.to_string()),
				_ => return false,
			},
		}
	}
	let args: Vec<&Expr> = match call {
		Expr::Call(call) => call.args.iter().collect(),
		Expr::MethodCall(call) => {
			if params.is_empty() {
				return has_receiver && call.args.is_empty() && is_self_chain(&call.receiver);
			}
			call.args.iter().collect()
		}
		_ => return false,
	};
	if params.is_empty() || args.len() != params.len() {
		return false;
	}
	args.iter().all(|arg| passed_on(arg).is_some_and(|name| params.contains(&name)))
}

/// One file's findings, and the files its `mod` declarations name.
struct Checker<'a> {
	file: &'a str,
	/// The folder a `mod x;` of this file's top level looks in, and the inline modules entered since.
	dir: PathBuf,
	inline: Vec<String>,
	children: Vec<PathBuf>,
	findings: Vec<String>,
	/// The inherent `impl`'s type while inside one.
	owner: Option<String>,
	/// How deep inside function bodies: an item there is exported by no one.
	in_body: usize,
}

impl Checker<'_> {
	fn found(&mut self, kind: &str, name: &str) {
		self.findings.push(format!("{} {kind} {name}", self.file));
	}

	fn qualified(&self, name: &str) -> String {
		self.owner.as_ref().map_or_else(|| name.to_owned(), |owner| format!("{owner}.{name}"))
	}

	fn check_documented(&mut self, vis: &Visibility, attrs: &[Attribute], name: &str) {
		if self.in_body == 0 && matches!(vis, Visibility::Public(_)) && !has_doc(attrs) {
			let name = self.qualified(name);
			self.found("undocumented-export", &name);
		}
	}

	fn check_function(&mut self, sig: &Signature, body: &Block) {
		let name = self.qualified(&sig.ident.to_string());
		for flag in flag_parameters(sig, body) {
			self.found("flag-parameter", &format!("{name}({flag})"));
		}
		if forwards(sig, body) {
			self.found("forwarding", &name);
		}
	}

	/// The file a `mod name;` declaration names: its `#[path]`, else `name.rs` or `name/mod.rs` in the module's folder.
	fn module_file(&self, name: &str, attrs: &[Attribute], file_dir: &Path) -> Option<PathBuf> {
		let mut dir = self.dir.clone();
		dir.extend(&self.inline);
		for attr in attrs.iter().filter(|attr| attr.path().is_ident("path")) {
			let syn::Meta::NameValue(value) = &attr.meta else { continue };
			let Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(path), .. }) = &value.value else { continue };
			let mut base = file_dir.to_path_buf();
			base.extend(&self.inline);
			return Some(base.join(path.value()));
		}
		[dir.join(format!("{name}.rs")), dir.join(name).join("mod.rs")].into_iter().find(|candidate| candidate.exists())
	}
}

/// Every item the checks look at.
impl<'ast> Visit<'ast> for Checker<'_> {
	fn visit_item_mod(&mut self, item: &'ast ItemMod) {
		if !test_only(&item.attrs) {
			visit::visit_item_mod(self, item);
		}
	}

	fn visit_item_fn(&mut self, item: &'ast ItemFn) {
		if test_only(&item.attrs) {
			return;
		}
		self.check_documented(&item.vis, &item.attrs, &item.sig.ident.to_string());
		self.check_function(&item.sig, &item.block);
		self.in_body += 1;
		visit::visit_item_fn(self, item);
		self.in_body -= 1;
	}

	fn visit_item_struct(&mut self, item: &'ast ItemStruct) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_enum(&mut self, item: &'ast ItemEnum) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_union(&mut self, item: &'ast ItemUnion) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_trait(&mut self, item: &'ast ItemTrait) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_type(&mut self, item: &'ast ItemType) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_const(&mut self, item: &'ast ItemConst) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_static(&mut self, item: &'ast ItemStatic) {
		if !test_only(&item.attrs) {
			self.check_documented(&item.vis, &item.attrs, &item.ident.to_string());
		}
	}

	fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
		if item.trait_.is_some() || test_only(&item.attrs) {
			return;
		}
		let owner = match &*item.self_ty {
			Type::Path(path) => path.path.segments.last().map(|segment| segment.ident.to_string()),
			_ => None,
		};
		self.owner = Some(owner.unwrap_or_else(|| "<type>".to_owned()));
		visit::visit_item_impl(self, item);
		self.owner = None;
	}

	fn visit_impl_item_fn(&mut self, item: &'ast ImplItemFn) {
		if test_only(&item.attrs) {
			return;
		}
		self.check_documented(&item.vis, &item.attrs, &item.sig.ident.to_string());
		self.check_function(&item.sig, &item.block);
		self.in_body += 1;
		visit::visit_impl_item_fn(self, item);
		self.in_body -= 1;
	}
}

/// The findings of one source text, keyed under the file name `at`, and the module files it declares (found from
/// `file_dir`, the folder of the file itself, and `dir`, the folder its child modules live in).
fn read_source(at: &str, source: &str, dir: &Path, file_dir: &Path) -> (Vec<String>, Vec<PathBuf>) {
	let file = syn::parse_file(source).unwrap_or_else(|error| panic!("{at} doesn't parse: {error}"));
	let mut checker = Checker {
		file: at,
		dir: dir.to_path_buf(),
		inline: Vec::new(),
		children: Vec::new(),
		findings: Vec::new(),
		owner: None,
		in_body: 0,
	};
	checker.visit_file(&file);
	checker.visit_modules(&file.items, file_dir);
	(checker.findings, checker.children)
}

impl Checker<'_> {
	/// Follows the `mod` declarations in `items`, inline modules too; a test-only module is left alone.
	fn visit_modules(&mut self, items: &[syn::Item], file_dir: &Path) {
		for item in items {
			let syn::Item::Mod(module) = item else { continue };
			self.visit_module(module, file_dir);
		}
	}

	fn visit_module(&mut self, module: &ItemMod, file_dir: &Path) {
		if test_only(&module.attrs) {
			return;
		}
		let name = module.ident.to_string();
		match &module.content {
			Some((_, items)) => {
				self.inline.push(name);
				self.visit_modules(items, file_dir);
				self.inline.pop();
			}
			None => self.children.extend(self.module_file(&name, &module.attrs, file_dir)),
		}
	}
}

/// Every finding in the product's Rust sources under `root`, sorted.
fn tree_findings(root: &Path) -> Vec<String> {
	let mut findings = Vec::new();
	let mut seen = HashSet::new();
	let mut queue: Vec<PathBuf> = ROOTS.iter().map(|path| root.join(path)).filter(|path| path.exists()).collect();
	while let Some(path) = queue.pop() {
		let path = fs::canonicalize(&path).expect("resolving a module file");
		if !seen.insert(path.clone()) {
			continue;
		}
		let at = path
			.strip_prefix(fs::canonicalize(root).expect("resolving the package"))
			.expect("a module file inside the package")
			.to_string_lossy()
			.replace('\\', "/");
		let file_dir = path.parent().expect("a file has a folder").to_path_buf();
		let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
		let own_folder = matches!(stem, "mod" | "lib" | "main");
		let dir = if own_folder { file_dir.clone() } else { file_dir.join(stem) };
		let source = fs::read_to_string(&path).expect("reading a module file");
		let (found, children) = read_source(&at, &source, &dir, &file_dir);
		findings.extend(found);
		queue.extend(children);
	}
	findings.sort();
	findings
}

/// The keys of `found` beyond what `baseline` holds, counting repeats.
fn beyond(found: &[String], baseline: &[&str]) -> Vec<String> {
	let mut left: HashMap<&str, i64> = HashMap::new();
	for key in baseline {
		*left.entry(key).or_default() += 1;
	}
	found
		.iter()
		.filter(|key| {
			let count = left.entry(key.as_str()).or_default();
			*count -= 1;
			*count < 0
		})
		.cloned()
		.collect()
}

#[test]
fn the_rust_sources_have_no_flag_parameter_forwarding_function_or_undocumented_export_beyond_the_baseline() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	let baseline = fs::read_to_string(root.join("tests").join("tree-baseline.txt")).expect("reading the baseline");
	let baseline: Vec<&str> = baseline.lines().filter(|line| !line.is_empty()).collect();
	let new = beyond(&tree_findings(root), &baseline);
	assert!(new.is_empty(), "new cases beyond tests/tree-baseline.txt:\n{}", new.join("\n"));
}

#[test]
fn each_check_finds_its_case_and_a_commented_branch_free_working_function_passes() {
	let source = [
		"pub fn loud(text: &str, shout: bool) -> String {",
		"\tif shout { text.to_uppercase() } else { text.to_owned() }",
		"}",
		"/// Says it.",
		"pub struct Speaker;",
		"impl Speaker {",
		"\tpub fn say(&self, text: &str) -> String {",
		"\t\tloud(text, false)",
		"\t}",
		"\t/// The same, louder.",
		"\tpub fn yell(&self, text: &str) -> String {",
		"\t\tself.say(text)",
		"\t}",
		"}",
		"/// Trimmed.",
		"pub fn trimmed(text: &str) -> &str {",
		"\ttext.trim()",
		"}",
		"impl Drop for Speaker {",
		"\tfn drop(&mut self) {}",
		"}",
		"#[cfg(test)]",
		"mod tests {",
		"\tpub fn helper(flag: bool) -> bool { if flag { true } else { false } }",
		"}",
	]
	.join("\n");
	let (mut found, children) = read_source("a.rs", &source, Path::new("."), Path::new("."));
	found.sort();
	assert_eq!(
		found,
		[
			"a.rs flag-parameter loud(shout)",
			"a.rs forwarding Speaker.yell",
			"a.rs undocumented-export Speaker.say",
			"a.rs undocumented-export loud",
		]
	);
	assert!(children.is_empty());
}

/// Where each of 0681's one-way doors may be used: the function's name, and the files (or folders, ending in `/`) that
/// may use it. `src/shared/private.rs` defines both and tests them.
const DOORS: [(&str, &[&str]); 2] = [
	("for_his_eyes", &["src/frontier/today/", "src/frontier/brief/", "src/shared/private.rs"]),
	("for_storage", &["src/shared/events/queue.rs", "src/shared/private.rs"]),
];

/// Whether a function named `name` is called or named in a file.
struct Names<'a> {
	name: &'a str,
	found: bool,
}

impl<'ast> Visit<'ast> for Names<'_> {
	fn visit_path(&mut self, path: &'ast syn::Path) {
		self.found |= path.segments.last().is_some_and(|segment| segment.ident == self.name);
		visit::visit_path(self, path);
	}

	fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
		self.found |= call.method == self.name;
		visit::visit_expr_method_call(self, call);
	}
}

/// The `.rs` files under `dir`, as paths relative to `root` with `/`.
fn rust_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
	let Ok(entries) = fs::read_dir(dir) else { return };
	for entry in entries.flatten() {
		let path = entry.path();
		if path.is_dir() {
			rust_files(root, &path, out);
		} else if path.extension().is_some_and(|ext| ext == "rs") {
			let relative = path.strip_prefix(root).expect("a file inside the package");
			out.push(relative.to_string_lossy().replace('\\', "/"));
		}
	}
}

/// Every use of a door outside the files that may use it, as `<file>:<line>: <name>`. `syn` finds the files that
/// name the function (a call, a path or a method, whatever the alias in front of it); the lines come from the text.
fn door_violations(root: &Path) -> Vec<String> {
	let mut files = Vec::new();
	for dir in ["src", "bench", "evals", "tests"] {
		rust_files(root, &root.join(dir), &mut files);
	}
	files.sort();
	let mut found = Vec::new();
	for file in files {
		let source = fs::read_to_string(root.join(&file)).expect("reading a source file");
		for (name, allowed) in DOORS {
			if allowed.iter().any(|allowed| file == *allowed || (allowed.ends_with('/') && file.starts_with(allowed))) {
				continue;
			}
			if !source.contains(name) {
				continue;
			}
			let tree = syn::parse_file(&source).unwrap_or_else(|error| panic!("{file} doesn't parse: {error}"));
			let mut names = Names { name, found: false };
			names.visit_file(&tree);
			if !names.found {
				continue;
			}
			for (at, line) in source.lines().enumerate() {
				if line.contains(name) && !line.trim_start().starts_with("//") {
					found.push(format!("{file}:{}: {name}", at + 1));
				}
			}
		}
	}
	found
}

#[test]
fn no_code_outside_the_doors_asks_for_a_human_view_or_a_private_value_for_storage() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	let found = door_violations(root);
	assert!(
		found.is_empty(),
		"0681: `HumanView::for_his_eyes()` belongs only to src/frontier/today/ and src/frontier/brief/, `for_storage` only to \
		 the event queue:\n{}",
		found.join("\n")
	);
}

#[test]
fn a_door_used_in_a_file_that_may_not_names_that_file_and_line_while_the_allowed_files_pass() {
	let temp = jocasta::shared::testing::temp_dir("doors");
	let write = |file: &str, text: &str| {
		let path = temp.path().join(file);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, text).unwrap();
	};
	let call = "fn show() {\n\t// HumanView::for_his_eyes() in a comment is fine.\n\tlet view = HumanView::for_his_eyes();\n}\n";
	write("src/frontier/server/tools.rs", call);
	write("src/frontier/today/view.rs", call);
	write("src/frontier/brief/model.rs", call);
	write("src/shared/private.rs", call);
	// An alias in front of it doesn't hide it.
	write("src/frontier/server/day.rs", "use x::HumanView as H;\nfn f() {\n\tlet _ = H::for_his_eyes();\n}\n");
	write("src/shared/events/queue.rs", "fn f(p: &P) {\n\tp.for_storage();\n}\n");
	write("src/frontier/server/day_view.rs", "fn f(p: &P) {\n\tp.map(P::for_storage);\n}\n");
	// A file that only mentions the name in a string or a comment never parses into a use.
	write("src/shared/log.rs", "fn f() {\n\tlet _ = \"for_his_eyes\";\n}\n");
	assert_eq!(
		door_violations(temp.path()),
		[
			"src/frontier/server/day.rs:3: for_his_eyes",
			"src/frontier/server/day_view.rs:2: for_storage",
			"src/frontier/server/tools.rs:3: for_his_eyes",
		]
	);
}

/// 0732's motion rule: the folders whose timing comes from `src/frontier/motion_tokens.rs`.
const MOTION_DIRS: [&str; 4] = ["src/frontier/view", "src/frontier/today", "src/frontier/ask", "src/frontier/shell"];

/// Finds `Duration::from_millis(<number>)` outside a named constant (`const NAME: Duration = …` or an associated
/// one) and outside test code: a timing written inline, where the tokens or a named tick constant belong.
struct Timings {
	found: Vec<String>,
}

impl<'ast> Visit<'ast> for Timings {
	fn visit_item_const(&mut self, _: &'ast ItemConst) {}

	fn visit_item_static(&mut self, _: &'ast ItemStatic) {}

	fn visit_impl_item_const(&mut self, _: &'ast syn::ImplItemConst) {}

	fn visit_item_mod(&mut self, module: &'ast ItemMod) {
		if !test_only(&module.attrs) {
			visit::visit_item_mod(self, module);
		}
	}

	fn visit_item_fn(&mut self, function: &'ast ItemFn) {
		if !test_only(&function.attrs) {
			visit::visit_item_fn(self, function);
		}
	}

	fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
		if let Expr::Path(ExprPath { path, .. }) = &*call.func {
			let names: Vec<String> = path.segments.iter().map(|segment| segment.ident.to_string()).collect();
			if names.ends_with(&["Duration".to_owned(), "from_millis".to_owned()])
				&& let Some(Expr::Lit(syn::ExprLit { lit: syn::Lit::Int(number), .. })) = call.args.first()
			{
				self.found.push(format!("Duration::from_millis({})", number.base10_digits()));
			}
		}
		visit::visit_expr_call(self, call);
	}
}

/// Every inline `Duration::from_millis(<number>)` in the product code of the motion folders, as `<file>:<line>: <call>`.
fn timing_violations(root: &Path) -> Vec<String> {
	let mut files = Vec::new();
	for dir in MOTION_DIRS {
		rust_files(root, &root.join(dir), &mut files);
	}
	files.sort();
	let mut found = Vec::new();
	for file in files {
		if file.ends_with("tests.rs") {
			continue;
		}
		let source = fs::read_to_string(root.join(&file)).expect("reading a source file");
		if !source.contains("from_millis") {
			continue;
		}
		let tree = syn::parse_file(&source).unwrap_or_else(|error| panic!("{file} doesn't parse: {error}"));
		let mut timings = Timings { found: Vec::new() };
		timings.visit_file(&tree);
		for call in timings.found {
			let at = source.lines().position(|line| line.contains(&call)).map_or(0, |at| at + 1);
			found.push(format!("{file}:{at}: {call}"));
		}
	}
	found
}

#[test]
fn no_motion_timing_is_written_inline_in_the_windows_or_the_terminal_surfaces() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	let found = timing_violations(root);
	assert!(
		found.is_empty(),
		"0732: a duration in src/frontier/{{view,today,ask,shell}} is a token of motion_tokens.rs or a named constant \
		 (`const TICK: Duration = Duration::from_millis(..)`):\n{}",
		found.join("\n")
	);
}

#[test]
fn an_inline_timing_names_its_file_and_line_while_named_constants_and_tests_pass() {
	let temp = jocasta::shared::testing::temp_dir("timings");
	let write = |file: &str, text: &str| {
		let path = temp.path().join(file);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, text).unwrap();
	};
	write(
		"src/frontier/shell/app.rs",
		"const TICK: Duration = Duration::from_millis(16);\nfn wait() {\n\tsleep(Duration::from_millis(40));\n}\n\
		 fn later(n: u64) {\n\tsleep(Duration::from_millis(n));\n\tsleep(Duration::from_secs(1));\n}\n\
		 #[cfg(test)]\nmod tests {\n\tfn t() {\n\t\tDuration::from_millis(5);\n\t}\n}\n",
	);
	write("src/frontier/view/app_tests.rs", "fn t() {\n\tDuration::from_millis(9);\n}\n");
	write("src/frontier/server/slow.rs", "fn s() {\n\tDuration::from_millis(7);\n}\n");
	assert_eq!(timing_violations(temp.path()), ["src/frontier/shell/app.rs:3: Duration::from_millis(40)"]);
}

/// 0684 held by a test (0740): the files under `src/` whose code names omp. Strings, `omp_*` names, `Omp*` types,
/// `PINNED_OMP` and `.omp` paths count; comments and doc comments don't.
const OMP_NAME: &str = r#""[^"]*\bomp\b[^"]*"|\bomp_[a-z_]+\b|\bOmp[A-Z]\w+|PINNED_OMP|\.omp\b"#;

/// Whether `chars[at]` may start a raw string (`r"`, `r#"`, `br"`): an `r` that ends no identifier, then hashes and a quote.
fn raw_string_at(chars: &[char], at: usize) -> Option<usize> {
	let ident = |c: char| c.is_alphanumeric() || c == '_';
	let before = at.checked_sub(1).map(|i| chars[i]);
	let starts = match before {
		Some('b') => at.checked_sub(2).is_none_or(|i| !ident(chars[i])),
		Some(c) => !ident(c),
		None => true,
	};
	if !starts {
		return None;
	}
	let hashes = chars[at + 1..].iter().take_while(|c| **c == '#').count();
	(chars.get(at + 1 + hashes) == Some(&'"')).then_some(hashes)
}

/// A Rust source without its comments (line, block and doc comments); strings, raw strings and characters stay whole,
/// so a `//` inside a string is kept.
fn code_only(source: &str) -> String {
	let chars: Vec<char> = source.chars().collect();
	let mut out = String::with_capacity(source.len());
	let mut at = 0;
	while at < chars.len() {
		let next = chars.get(at + 1).copied();
		match chars[at] {
			'/' if next == Some('/') => {
				while at < chars.len() && chars[at] != '\n' {
					at += 1;
				}
			}
			'/' if next == Some('*') => {
				let mut depth = 0;
				while at < chars.len() {
					if chars[at] == '/' && chars.get(at + 1) == Some(&'*') {
						depth += 1;
						at += 2;
					} else if chars[at] == '*' && chars.get(at + 1) == Some(&'/') {
						depth -= 1;
						at += 2;
						if depth == 0 {
							break;
						}
					} else {
						at += 1;
					}
				}
				out.push(' ');
			}
			'"' => {
				out.push('"');
				at += 1;
				while at < chars.len() {
					let c = chars[at];
					out.push(c);
					at += 1;
					if c == '\\' {
						if let Some(escaped) = chars.get(at) {
							out.push(*escaped);
						}
						at += 1;
					} else if c == '"' {
						break;
					}
				}
			}
			'r' if let Some(hashes) = raw_string_at(&chars, at) => {
				let start = at;
				at += hashes + 2;
				while at < chars.len() {
					if chars[at] == '"' && chars[at + 1..].iter().take(hashes).filter(|c| **c == '#').count() == hashes
					{
						at += 1 + hashes;
						break;
					}
					at += 1;
				}
				out.extend(&chars[start..at.min(chars.len())]);
			}
			'\'' => {
				// A character literal (`'x'`, `'"'`, `'\''`) is copied whole; a lifetime is just its quote.
				let end = if next == Some('\\') {
					chars[at + 2..].iter().position(|c| *c == '\'').map(|i| at + 3 + i)
				} else {
					(chars.get(at + 2) == Some(&'\'')).then_some(at + 3)
				};
				let end = end.unwrap_or(at + 1).min(chars.len());
				out.extend(&chars[at..end]);
				at = end;
			}
			c => {
				out.push(c);
				at += 1;
			}
		}
	}
	out
}

/// The non-test files under `src/` (not `*_tests.rs`) whose code matches [`OMP_NAME`], sorted.
fn omp_files(root: &Path) -> Vec<String> {
	let pattern = regex::Regex::new(OMP_NAME).expect("the omp pattern compiles");
	let mut files = Vec::new();
	rust_files(root, &root.join("src"), &mut files);
	files.retain(|file| !file.ends_with("_tests.rs"));
	files.sort();
	files.retain(|file| {
		let source = fs::read_to_string(root.join(file)).expect("reading a source file");
		pattern.is_match(&code_only(&source))
	});
	files
}

/// The lines of a list file beside this one: blank lines and `#` comments skipped.
fn listed(text: &str) -> Vec<&str> {
	text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).collect()
}

/// What differs between the files that name omp and the list: a new file, or a listed one that no longer names it.
fn omp_name_problems(root: &Path, list: &[&str]) -> Vec<String> {
	let found = omp_files(root);
	let mut problems: Vec<String> = found
		.iter()
		.filter(|file| !list.contains(&file.as_str()))
		.map(|file| format!("omp is named in a new file: {file} (0684, 0740)"))
		.collect();
	problems.extend(
		list.iter()
			.filter(|file| !found.iter().any(|found| found == *file))
			.map(|file| format!("remove {file} from tests/omp-names.txt")),
	);
	problems
}

#[test]
fn omp_names() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	let list = fs::read_to_string(root.join("tests").join("omp-names.txt")).expect("reading tests/omp-names.txt");
	let problems = omp_name_problems(root, &listed(&list));
	assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_new_file_naming_omp_fails_and_a_listed_file_that_stopped_naming_it_must_leave_the_list() {
	let temp = jocasta::shared::testing::temp_dir("omp-names");
	let write = |file: &str, text: &str| {
		let path = temp.path().join(file);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, text).unwrap();
	};
	write("src/a.rs", "fn f() {\n\tlet _ = \"start omp now\";\n}\n");
	write(
		"src/b.rs",
		"//! omp's own screen.\n/// Runs \"omp\".\nfn f() {\n\t/* \"omp\" */\n\tlet url = \"https://x\"; // \"omp\"\n}\n",
	);
	write("src/c.rs", "fn f(omp_session: u8) {}\n");
	write("src/d.rs", "struct OmpPane;\n");
	write("src/e.rs", "fn f() {\n\tlet _ = r#\"a \"quoted\" omp\"#;\n}\n");
	write("src/f.rs", "fn f() {\n\tlet c = '\"'; let s = \"compact\"; let p = home.join(\".omp\");\n}\n");
	write("src/g.rs", "fn f<'a>(x: &'a str) -> char {\n\t'/'\n}\n// \"omp\"\n");
	write("src/a_tests.rs", "fn t() {\n\tlet _ = \"omp\";\n}\n");
	assert_eq!(
		omp_name_problems(temp.path(), &["src/a.rs", "src/b.rs", "src/c.rs"]),
		[
			"omp is named in a new file: src/d.rs (0684, 0740)",
			"omp is named in a new file: src/e.rs (0684, 0740)",
			"omp is named in a new file: src/f.rs (0684, 0740)",
			"remove src/b.rs from tests/omp-names.txt",
		]
	);
}

/// 0740's kernel imports: the pollers' folder, the one module outside `crate::frontier` the kernel may not import.
const POLLERS: &str = "crate::shared::pollers";

/// The module path of a source file under `src/`: `src/kernel/thread.rs` is `crate::kernel::thread`.
fn module_path(file: &str) -> Vec<String> {
	let inner = file.trim_start_matches("src/").trim_end_matches(".rs");
	let mut path = vec!["crate".to_owned()];
	path.extend(inner.split('/').filter(|part| !matches!(*part, "mod" | "lib" | "main")).map(str::to_owned));
	path
}

/// The paths of the `use` items of a file outside its test code, each as written (`super`, `self` and all).
struct Uses {
	paths: Vec<Vec<String>>,
}

impl Uses {
	fn flatten(&mut self, prefix: &mut Vec<String>, tree: &syn::UseTree) {
		match tree {
			syn::UseTree::Path(path) => {
				prefix.push(path.ident.to_string());
				self.flatten(prefix, &path.tree);
				prefix.pop();
			}
			syn::UseTree::Name(name) => self.push(prefix, name.ident.to_string()),
			syn::UseTree::Rename(rename) => self.push(prefix, rename.ident.to_string()),
			syn::UseTree::Glob(_) => self.push(prefix, "*".to_owned()),
			syn::UseTree::Group(group) => group.items.iter().for_each(|item| self.flatten(prefix, item)),
		}
	}

	fn push(&mut self, prefix: &[String], last: String) {
		let mut path = prefix.to_vec();
		if last != "self" {
			path.push(last);
		}
		self.paths.push(path);
	}
}

impl<'ast> Visit<'ast> for Uses {
	fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
		self.flatten(&mut Vec::new(), &item.tree);
	}

	fn visit_item_mod(&mut self, module: &'ast ItemMod) {
		if !test_only(&module.attrs) {
			visit::visit_item_mod(self, module);
		}
	}

	fn visit_item_fn(&mut self, function: &'ast ItemFn) {
		if !test_only(&function.attrs) {
			visit::visit_item_fn(self, function);
		}
	}
}

/// `path` as seen from the module `at`, from the crate's root; `None` for another crate's path.
fn resolve(at: &[String], path: &[String]) -> Option<Vec<String>> {
	let mut resolved = match path.first().map(String::as_str) {
		Some("crate") => Vec::new(),
		Some("self" | "super") => at.to_vec(),
		_ => return None,
	};
	for segment in path {
		match segment.as_str() {
			"crate" => resolved.push("crate".to_owned()),
			"self" => {}
			"super" => {
				resolved.pop();
			}
			_ => resolved.push(segment.clone()),
		}
	}
	Some(resolved)
}

/// The module outside the kernel that `path` reaches, if any: [`POLLERS`], or the folder or file under
/// `crate::frontier` that exists, and within the service its module (`crate::frontier::brief::model::Section` reaches
/// `crate::frontier::brief`, `crate::frontier::server::day::Day` reaches `crate::frontier::server::day`, an item of
/// `crate::frontier::server` itself reaches `crate::frontier::server`).
fn outside_kernel(root: &Path, path: &[String]) -> Option<String> {
	let joined = path.join("::");
	if joined == POLLERS || joined.starts_with(&format!("{POLLERS}::")) {
		return Some(POLLERS.to_owned());
	}
	if path.get(..2)? != ["crate", "frontier"] {
		return None;
	}
	let exists = |folder: &Path, name: &str| folder.join(name).is_dir() || folder.join(format!("{name}.rs")).is_file();
	let frontier = root.join("src").join("frontier");
	let mut reached = 2;
	if let Some(top) = path.get(2).filter(|top| exists(&frontier, top)) {
		reached = 3;
		if top == "server" && path.get(3).is_some_and(|module| exists(&frontier.join("server"), module)) {
			reached = 4;
		}
	}
	Some(path[..reached].join("::"))
}

/// Every `<kernel file> <module>` pair where a kernel module's `use` reaches a module outside the kernel, sorted.
fn kernel_import_pairs(root: &Path, kernel: &[&str]) -> Vec<String> {
	let mut pairs = std::collections::BTreeSet::new();
	for file in kernel {
		let source = fs::read_to_string(root.join(file))
			.unwrap_or_else(|_| panic!("remove {file} from tests/kernel-modules.txt"));
		let tree = syn::parse_file(&source).unwrap_or_else(|error| panic!("{file} doesn't parse: {error}"));
		let mut uses = Uses { paths: Vec::new() };
		uses.visit_file(&tree);
		let at = module_path(file);
		for path in uses.paths {
			let Some(resolved) = resolve(&at, &path) else { continue };
			if let Some(module) = outside_kernel(root, &resolved) {
				pairs.insert(format!("{file} {module}"));
			}
		}
	}
	pairs.into_iter().collect()
}

/// What differs between the kernel and its rules: a listed file outside `src/kernel/`, a new import, or a listed pair
/// that no longer occurs (the list may only shrink).
fn kernel_import_problems(root: &Path, kernel: &[&str], allowed: &[&str]) -> Vec<String> {
	let found = kernel_import_pairs(root, kernel);
	let mut problems: Vec<String> = kernel
		.iter()
		.filter(|file| !file.starts_with("src/kernel/"))
		.map(|file| format!("{file} is in tests/kernel-modules.txt but not under src/kernel/ (0740)"))
		.collect();
	problems.extend(found.iter().filter(|pair| !allowed.contains(&pair.as_str())).map(|pair| {
		let (file, module) = pair.split_once(' ').expect("a pair");
		format!("{file} imports {module}, which is outside the kernel (0740)")
	}));
	problems.extend(
		allowed
			.iter()
			.filter(|pair| !found.iter().any(|found| found == *pair))
			.map(|pair| format!("remove `{pair}` from tests/kernel-imports.txt")),
	);
	problems
}

#[test]
fn kernel_imports() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	let kernel =
		fs::read_to_string(root.join("tests").join("kernel-modules.txt")).expect("reading tests/kernel-modules.txt");
	let allowed =
		fs::read_to_string(root.join("tests").join("kernel-imports.txt")).expect("reading tests/kernel-imports.txt");
	let problems = kernel_import_problems(root, &listed(&kernel), &listed(&allowed));
	assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_kernel_module_importing_the_frontier_or_a_poller_off_the_list_fails_and_a_gone_pair_must_leave() {
	let temp = jocasta::shared::testing::temp_dir("kernel-imports");
	let write = |file: &str, text: &str| {
		let path = temp.path().join(file);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, text).unwrap();
	};
	write(
		"src/kernel/thread.rs",
		"use crate::frontier::server::{day::Day, State};\nuse crate::frontier::brief::Brief;\nuse super::pending;\n\
		 use crate::shared::env;\nuse std::fs;\n#[cfg(test)]\nmod tests {\n\tuse crate::frontier::view::View;\n}\n",
	);
	write("src/kernel/pending.rs", "use super::super::frontier::today::Today;\nuse super::thread;\n");
	write("src/kernel/git.rs", "use crate::shared::pollers::gmail;\nuse super::process;\n");
	write("src/shared/old.rs", "");
	write("src/frontier/server/day.rs", "");
	for folder in ["brief", "today", "view"] {
		write(&format!("src/frontier/{folder}/mod.rs"), "");
	}
	let kernel = ["src/kernel/thread.rs", "src/kernel/pending.rs", "src/kernel/git.rs", "src/shared/old.rs"];
	assert_eq!(
		kernel_import_problems(
			temp.path(),
			&kernel,
			&["src/kernel/git.rs crate::shared::pollers", "src/kernel/git.rs crate::frontier::ask"]
		),
		[
			"src/shared/old.rs is in tests/kernel-modules.txt but not under src/kernel/ (0740)",
			"src/kernel/pending.rs imports crate::frontier::today, which is outside the kernel (0740)",
			"src/kernel/thread.rs imports crate::frontier::brief, which is outside the kernel (0740)",
			"src/kernel/thread.rs imports crate::frontier::server, which is outside the kernel (0740)",
			"src/kernel/thread.rs imports crate::frontier::server::day, which is outside the kernel (0740)",
			"remove `src/kernel/git.rs crate::frontier::ask` from tests/kernel-imports.txt",
		]
	);
}

/// The kernel's lines as `mise run kernel-lines` counts them: every line of the files of `kernel-modules.txt`.
fn kernel_line_count(root: &Path, kernel: &[&str]) -> usize {
	kernel
		.iter()
		.map(|file| fs::read_to_string(root.join(file)).unwrap_or_else(|_| panic!("reading {file}")).lines().count())
		.sum()
}

/// The ceiling problem, if the kernel is over it.
fn kernel_lines_problem(lines: usize, ceiling: usize) -> Option<String> {
	(lines > ceiling).then(|| {
		format!(
			"the kernel has {lines} lines, over the ceiling of {ceiling} in tests/kernel-lines.txt (0740); shrink it, \
			 or raise the ceiling in a commit that says why"
		)
	})
}

#[test]
fn kernel_lines() {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	let kernel =
		fs::read_to_string(root.join("tests").join("kernel-modules.txt")).expect("reading tests/kernel-modules.txt");
	let ceiling =
		fs::read_to_string(root.join("tests").join("kernel-lines.txt")).expect("reading tests/kernel-lines.txt");
	let ceiling: usize =
		listed(&ceiling).first().and_then(|line| line.parse().ok()).expect("tests/kernel-lines.txt holds one number");
	let problem = kernel_lines_problem(kernel_line_count(root, &listed(&kernel)), ceiling);
	assert!(problem.is_none(), "{}", problem.unwrap_or_default());
}

#[test]
fn the_kernel_may_reach_its_ceiling_but_not_pass_it() {
	assert_eq!(kernel_lines_problem(100, 100), None);
	assert!(
		kernel_lines_problem(101, 100)
			.is_some_and(|problem| problem.contains("has 101 lines, over the ceiling of 100"))
	);
}
