//! What a thread's change brings that the codebase hasn't had (0760): its review page's `New to this codebase` (the
//! new dependencies the proof card finds, 0727, then each import no file of the base has, by the `use`, `import` and
//! `from … import` lines of Rust, TypeScript, JavaScript, Python and Go) and `Ten lines to read` (the first added line
//! of each of the ten largest hunks). Worked out by code; with the platform's `localModel` device (0748) each new item
//! gains two lines from that model, which is told only the item's sealed name and language.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::frontier::brief::model::{DiffFile, ListRow, Section};
use crate::frontier::server::change_surface::redact;
use crate::frontier::server::worktrees::git_out;
use crate::shared::platform;

#[cfg(test)]
#[path = "new_to_codebase_tests.rs"]
mod tests;

/// The first section's heading.
pub const NEW: &str = "New to this codebase";
/// The second section's heading.
pub const TEN: &str = "Ten lines to read";
/// What `New to this codebase` says when the change brings nothing new.
pub const NOTHING_NEW: &str = "Nothing new: no dependency or import the base doesn't have.";

/// The most hunks `Ten lines to read` reads from, and the most items the local model is asked about.
const TEN_LINES: usize = 10;
const ASKED: usize = 10;
/// A line of `Ten lines to read` or of the model's answer is cut at this many characters.
const LINE_CHARS: usize = 200;
/// Each request to the local model waits this long at most.
const MODEL_MS: u64 = 20_000;

/// A language whose imports are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
	Rust,
	Script,
	Python,
	Go,
}

impl Lang {
	/// The language of a file by its extension.
	pub fn of(path: &str) -> Option<Self> {
		let extension = path.rsplit_once('.').map(|(_, extension)| extension)?;
		match extension {
			"rs" => Some(Self::Rust),
			"ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => Some(Self::Script),
			"py" => Some(Self::Python),
			"go" => Some(Self::Go),
			_ => None,
		}
	}

	/// How the item is named to him and to the model.
	pub fn said(self) -> &'static str {
		match self {
			Self::Rust => "Rust crate",
			Self::Script => "JavaScript package",
			Self::Python => "Python package",
			Self::Go => "Go package",
		}
	}
}

/// The first `"…"` or `'…'` string in `line`.
fn quoted(line: &str) -> Option<&str> {
	let start = line.find(['"', '\''])?;
	let quote = line[start..].chars().next()?;
	let rest = &line[start + 1..];
	Some(&rest[..rest.find(quote)?])
}

/// A JavaScript module specifier as a package: none for a relative or absolute path, `@scope/name` whole, else its
/// first part (`lodash/fp` is `lodash`); `node:fs` stays as written.
fn package(specifier: &str) -> Option<String> {
	if specifier.is_empty() || specifier.starts_with(['.', '/']) {
		return None;
	}
	let mut parts = specifier.split('/');
	let first = parts.next()?;
	if first.starts_with('@') {
		return Some(format!("{first}/{}", parts.next()?));
	}
	Some(first.to_owned())
}

/// The items a source line of `lang` imports: a Rust `use`'s crate (not `crate`, `self` or `super`) or an
/// `extern crate`; a JavaScript `import … from`, `import "…"`, `export … from`, `import(…)` or `require(…)` package;
/// a Python `import` or `from … import` top package (not a relative one); a Go import's path, on its own line or in an
/// `import ( … )` block.
pub fn imports_of(lang: Lang, line: &str) -> Vec<String> {
	let line = line.trim();
	match lang {
		Lang::Rust => {
			let rest = line.strip_prefix("pub ").or_else(|| line.strip_prefix("pub(crate) ")).unwrap_or(line);
			let path = rest.strip_prefix("use ").or_else(|| rest.strip_prefix("extern crate "));
			let Some(path) = path else { return Vec::new() };
			let path = path.trim_start_matches("::");
			let end = path.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(path.len());
			let name = &path[..end];
			if name.is_empty() || matches!(name, "crate" | "self" | "super") {
				return Vec::new();
			}
			vec![name.to_owned()]
		}
		Lang::Script => {
			let starts =
				|word: &str| line.strip_prefix(word).is_some_and(|rest| rest.starts_with([' ', '{', '*', '"', '\'']));
			let specifier = if let Some(at) = line.find("require(").or_else(|| line.find("import(")) {
				quoted(&line[at..])
			} else if starts("import") || starts("export") {
				line.rfind(" from ")
					.map_or_else(|| if starts("import") { quoted(line) } else { None }, |at| quoted(&line[at..]))
			} else if line.starts_with("} from ") || line.starts_with("from ") {
				quoted(line)
			} else {
				None
			};
			specifier.and_then(package).into_iter().collect()
		}
		Lang::Python => {
			let top = |module: &str| {
				let module = module.trim();
				let name = module.split([' ', '.']).next().unwrap_or_default();
				(!name.is_empty() && !module.starts_with('.')).then(|| name.to_owned())
			};
			if let Some(rest) = line.strip_prefix("from ") {
				let module = rest.split(" import").next().unwrap_or_default();
				return if rest.contains(" import") { top(module).into_iter().collect() } else { Vec::new() };
			}
			let Some(rest) = line.strip_prefix("import ") else { return Vec::new() };
			rest.split(',').filter_map(top).collect()
		}
		Lang::Go => {
			let rest = line.strip_prefix("import").map_or(line, str::trim_start);
			let rest = rest.strip_prefix('(').map_or(rest, str::trim_start);
			// `"path"`, or `alias "path"`, `_ "path"`, `. "path"`, and nothing after but a comment.
			let (alias, quoted_path) = match rest.find('"') {
				Some(at) => rest.split_at(at),
				None => return Vec::new(),
			};
			let alias_ok = alias.trim().is_empty()
				|| alias.trim().chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') && alias.ends_with(' ');
			let Some(path) = quoted_path.strip_prefix('"').and_then(|path| path.split_once('"')) else {
				return Vec::new();
			};
			let tail = path.1.trim();
			if !alias_ok || path.0.is_empty() || !(tail.is_empty() || tail.starts_with("//") || tail == ")") {
				return Vec::new();
			}
			vec![path.0.to_owned()]
		}
	}
}

/// An import the change adds: what, in which language, and where first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewImport {
	pub lang: Lang,
	pub name: String,
	pub file: String,
	pub line: usize,
}

/// The imports the added lines of `files` hold, each once, in the order they first appear. A Go line that is only a
/// quoted path counts inside an `import (` block the hunk shows, since elsewhere it is a string.
pub fn added_imports(files: &[DiffFile]) -> Vec<NewImport> {
	let mut seen: HashSet<(Lang, String)> = HashSet::new();
	let mut out = Vec::new();
	for file in files {
		let Some(lang) = Lang::of(&file.path) else { continue };
		// A hunk with no header is the diff's note before the first one (a new file's lines of git's own), not code.
		for hunk in file.hunks.iter().filter(|hunk| !hunk.header.is_empty()) {
			let mut in_block = false;
			for line in hunk.lines.iter().filter(|line| line.kind != "-") {
				let text = line.text.trim();
				let bare = lang == Lang::Go && !text.starts_with("import");
				if lang == Lang::Go && text.starts_with("import") && text.ends_with('(') {
					in_block = true;
				} else if text == ")" {
					in_block = false;
				}
				if line.kind != "+" || (bare && !in_block) {
					continue;
				}
				for name in imports_of(lang, text) {
					if seen.insert((lang, name.clone())) {
						out.push(NewImport { lang, name, file: file.path.clone(), line: line.new.unwrap_or(0) });
					}
				}
			}
		}
	}
	out
}

/// The globs of the files whose imports are read.
const SOURCE_GLOBS: [&str; 11] =
	["*.rs", "*.ts", "*.tsx", "*.mts", "*.cts", "*.js", "*.jsx", "*.mjs", "*.cjs", "*.py", "*.go"];

/// What `git grep -z` at a commit prints for the lines that may import: `<rev>:<path>\0<line>` per line.
pub fn base_imports(grep: &str) -> HashSet<(Lang, String)> {
	let mut out = HashSet::new();
	for entry in grep.lines() {
		let Some((name, line)) = entry.split_once('\0') else { continue };
		let path = name.split_once(':').map_or(name, |(_, path)| path);
		let Some(lang) = Lang::of(path) else { continue };
		out.extend(imports_of(lang, line).into_iter().map(|import| (lang, import)));
	}
	out
}

/// The imports every source file at `base` holds, read with one `git grep` in `cwd`; none when git can't tell.
async fn imports_at(cwd: &Path, base: &str) -> Option<HashSet<(Lang, String)>> {
	let pattern = r#"use |import|from |require\(|extern crate|^[[:space:]]*([A-Za-z_.]+[[:space:]]+)?"[^"]+""#;
	let mut args: Vec<&str> = vec!["grep", "-I", "-z", "-E", "-e", pattern, base, "--"];
	args.extend(SOURCE_GLOBS);
	// No line matches: git grep exits 1, and the base imports nothing.
	Some(git_out(cwd, &args).await.ok()?.map(|out| base_imports(&out)).unwrap_or_default())
}

/// `Ten lines to read`: the first added line (not blank) of each of the ten largest hunks by changed lines, each with
/// `<file>:<line>`; ties keep the diff's order.
pub fn ten_lines(files: &[DiffFile]) -> Vec<ListRow> {
	let mut hunks: Vec<(usize, &str, usize, &str)> = Vec::new();
	for file in files {
		for hunk in file.hunks.iter().filter(|hunk| !hunk.header.is_empty()) {
			let size = hunk.lines.iter().filter(|line| line.kind == "+" || line.kind == "-").count();
			let first = hunk.lines.iter().find(|line| line.kind == "+" && !line.text.trim().is_empty());
			if let Some(first) = first {
				hunks.push((size, &file.path, first.new.unwrap_or(0), first.text.trim()));
			}
		}
	}
	hunks.sort_by_key(|(size, ..)| std::cmp::Reverse(*size));
	hunks
		.into_iter()
		.take(TEN_LINES)
		.map(|(_, file, line, text)| ListRow {
			text: text.chars().take(LINE_CHARS).collect(),
			url: None,
			note: Some(format!("{file}:{line}")),
		})
		.collect()
}

/// One row of `New to this codebase`: the item, its note, and the model's two lines under it when there are.
fn row(name: &str, note: String, lines: Option<&[String; 2]>) -> ListRow {
	let text = match lines {
		Some([one, two]) => format!("{name}\n{one}\n{two}"),
		None => name.to_owned(),
	};
	ListRow { text, url: None, note: Some(note) }
}

/// The items to explain and how each is shown: `(name, what it is, note)`.
fn items(dependencies: &[String], imports: &[NewImport]) -> Vec<(String, &'static str, String)> {
	let mut out: Vec<(String, &'static str, String)> =
		dependencies.iter().map(|name| (name.clone(), "package", "new dependency".to_owned())).collect();
	out.extend(imports.iter().map(|import| {
		(import.name.clone(), import.lang.said(), format!("new import · {}:{}", import.file, import.line))
	}));
	out
}

/// Both sections, worked out from the change: `dependencies` the proof card's new ones, `files` the parsed diff
/// against trunk, `base_has` the base's imports, `explained` the model's two lines per name.
pub fn sections(
	dependencies: &[String],
	files: &[DiffFile],
	base_has: &HashSet<(Lang, String)>,
	explained: &HashMap<String, [String; 2]>,
) -> Vec<Section> {
	let imports: Vec<NewImport> = added_imports(files)
		.into_iter()
		.filter(|import| !base_has.contains(&(import.lang, import.name.clone())))
		.filter(|import| !dependencies.contains(&import.name))
		.collect();
	let mut rows: Vec<ListRow> = items(dependencies, &imports)
		.into_iter()
		.map(|(name, _, note)| row(&name, note, explained.get(&name)))
		.collect();
	if rows.is_empty() {
		rows.push(ListRow { text: NOTHING_NEW.to_owned(), url: None, note: None });
	}
	let mut out = vec![Section::List { heading: Some(NEW.to_owned()), rows }];
	let ten = ten_lines(files);
	if !ten.is_empty() {
		out.push(Section::List { heading: Some(TEN.to_owned()), rows: ten });
	}
	out
}

/// The sections for a thread's page: the base is the merge base of `trunk` and `HEAD` in `cwd`; without one, or
/// when git can't read the base's imports, every import of the change counts as new.
pub async fn read(
	cwd: &Path,
	trunk: &str,
	dependencies: &[String],
	files: &[DiffFile],
	secrets: &[String],
) -> Vec<Section> {
	let base = git_out(cwd, &["merge-base", trunk, "HEAD"]).await.ok().flatten();
	let base_has = match base {
		Some(base) => imports_at(cwd, &base).await.unwrap_or_default(),
		None => HashSet::new(),
	};
	let imports: Vec<NewImport> = added_imports(files)
		.into_iter()
		.filter(|import| !base_has.contains(&(import.lang, import.name.clone())))
		.collect();
	let explained = match platform::current().and_then(|platform| platform.devices.local_model.clone()) {
		Some(device) => explain(&device.endpoint, &items(dependencies, &imports), secrets).await,
		None => HashMap::new(),
	};
	sections(dependencies, files, &base_has, &explained)
}

/// The model's lines, per endpoint and item, kept for the service's run: a page built again after each action asks
/// once.
static ASKED_LINES: LazyLock<Mutex<Explained>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Two lines per `(endpoint, name)`.
type Explained = HashMap<(String, String), [String; 2]>;

/// The base of the model's OpenAI-compatible API: the endpoint as given, ending in `/v1`.
fn api_base(endpoint: &str) -> String {
	let endpoint = endpoint.trim().trim_end_matches('/');
	if endpoint.ends_with("/v1") { endpoint.to_owned() } else { format!("{endpoint}/v1") }
}

/// The first two lines of an answer that hold words, each without a list mark and cut to [`LINE_CHARS`]; none when the
/// answer has fewer than two.
pub fn two_lines(answer: &str) -> Option<[String; 2]> {
	let mut lines = answer
		.lines()
		.map(|line| line.trim().trim_start_matches(['-', '*', '•']).trim())
		.filter(|line| !line.is_empty())
		.map(|line| line.chars().take(LINE_CHARS).collect::<String>());
	Some([lines.next()?, lines.next()?])
}

/// Two lines from the local model at `endpoint` for each of the first [`ASKED`] `items` (`(name, what it is, _)`), by
/// name; an item it didn't answer, or answered with fewer than two lines, has none. Only the sealed name and what it is
/// leave Jocasta.
pub async fn explain(
	endpoint: &str,
	items: &[(String, &'static str, String)],
	secrets: &[String],
) -> HashMap<String, [String; 2]> {
	let mut out = HashMap::new();
	let mut wanted = Vec::new();
	{
		let known = ASKED_LINES.lock().unwrap_or_else(PoisonError::into_inner);
		for (name, what, _) in items.iter().take(ASKED) {
			if let Some(lines) = known.get(&(endpoint.to_owned(), name.clone())) {
				out.insert(name.clone(), lines.clone());
			} else {
				wanted.push((name.clone(), *what));
			}
		}
	}
	if wanted.is_empty() {
		return out;
	}
	let Ok(client) = reqwest::Client::builder().no_proxy().timeout(Duration::from_millis(MODEL_MS)).build() else {
		return out;
	};
	let base = api_base(endpoint);
	let Some(model) = first_model(&client, &base).await else { return out };
	let asks = wanted.iter().map(|(name, what)| {
		let (client, base, model) = (&client, &base, &model);
		async move {
			let sealed = redact(name, secrets);
			let prompt = format!(
				"In exactly two short lines, say what the {what} `{sealed}` is and what a codebase uses it for. No preamble, no list marks."
			);
			let body = json!({
				"model": model,
				"messages": [{"role": "user", "content": prompt}],
				"max_tokens": 120,
				"temperature": 0,
			});
			let answer: Value =
				client.post(format!("{base}/chat/completions")).json(&body).send().await.ok()?.json().await.ok()?;
			let text = answer.pointer("/choices/0/message/content")?.as_str()?;
			Some((name.clone(), two_lines(&redact(text, secrets))?))
		}
	});
	let answered: Vec<(String, [String; 2])> =
		futures_util::future::join_all(asks).await.into_iter().flatten().collect();
	let mut known = ASKED_LINES.lock().unwrap_or_else(PoisonError::into_inner);
	for (name, lines) in answered {
		known.insert((endpoint.to_owned(), name.clone()), lines.clone());
		out.insert(name, lines);
	}
	out
}

/// The first model the endpoint lists (`GET <base>/models`).
async fn first_model(client: &reqwest::Client, base: &str) -> Option<String> {
	let models: Value = client.get(format!("{base}/models")).send().await.ok()?.json().await.ok()?;
	Some(models.pointer("/data/0/id")?.as_str()?.to_owned())
}
