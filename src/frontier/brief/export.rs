//! `jocasta brief export <id> [--md] [--out <file>]` (0737, 0760): a stored brief as one HTML file with inline styles
//! and no script, readable offline and mailable, or with `--md` as one Markdown file (`markdown.rs`). Every string passes
//! the same sealing as what a model reads: the stored secrets and the shapes of keys the proof card names
//! (`change_surface::redact`), each blanked to `[secret]`. Screenshots are not carried, since a picture can't be sealed;
//! a page says how many were left out. Links are kept only when they are `http` or `https`.

use std::fmt::Write as _;
use std::path::PathBuf;

use ratatui::style::Color as Tui;

use crate::frontier::brief::model::{
	Anchor, Brief, Card, CheckRow, DiffFile, Fact, FlowEdge, FlowNode, ListRow, MapGroup, Mark, NodeState, RanProof,
	Section, SystemNode, TimelineRow, WorksRow, WorksState,
};
use crate::frontier::brief::store;
use crate::frontier::server::change_surface::redact;
use crate::frontier::tui::{Palette, palette};
use crate::shared::errors::{Error, Result};
use crate::shared::fsx::write_atomically;
use crate::shared::paths::data_dir;

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;

/// `<data>/exports`.
pub fn export_dir() -> PathBuf {
	data_dir().join("exports")
}

/// What an export writes (0737, 0760).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
	Html,
	Markdown,
}

/// Writes brief `id` as `format` to `out`, or to `<data>/exports/<id>.html` (`<id>.md` for Markdown); the path
/// written. `secrets` are the stored values to blank. An id with no stored brief is an error with exit 1, as
/// `jocasta view`'s.
pub fn export(id: &str, out: Option<&str>, secrets: &[String], format: Format) -> Result<PathBuf> {
	let Some(brief) = store::valid_id(id).then(|| store::load(id)).flatten() else {
		return Err(Error::user_with_code(format!("no brief {id} is stored."), 1));
	};
	let markdown = format == Format::Markdown;
	let extension = if markdown { "md" } else { "html" };
	let file = out.map_or_else(|| export_dir().join(format!("{id}.{extension}")), PathBuf::from);
	let text =
		if markdown { crate::frontier::brief::markdown::markdown(&brief, secrets) } else { html(&brief, secrets) };
	write_atomically(&file, text, None)?;
	Ok(std::path::absolute(&file).unwrap_or(file))
}

/// `ms` in his local time, `YYYY-MM-DD HH:MM`; empty for no time.
pub(super) fn when(ms: i64) -> String {
	chrono::DateTime::from_timestamp_millis(ms)
		.map(|at| at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
		.unwrap_or_default()
}

/// The page: the brief's title and sections, top to bottom, in the palette this run draws with.
pub fn html(brief: &Brief, secrets: &[String]) -> String {
	let page = Page { secrets, p: palette() };
	let mut out = String::with_capacity(16 * 1024);
	let title = page.s(&brief.title);
	let _ = write!(
		out,
		"<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<style>{}</style>\n</head>\n<body>\n<main>\n",
		page.css()
	);
	let _ = write!(out, "<header>\n<h1>{title}</h1>\n");
	if !brief.subtitle.is_empty() {
		let _ = writeln!(out, "<p class=\"sub\">{}</p>", page.s(&brief.subtitle));
	}
	let _ = writeln!(out, "<p class=\"meta\">{} · {}</p>\n</header>", page.s(&brief.kind), when(brief.generated_at_ms));
	for section in &brief.sections {
		page.section(&mut out, section);
	}
	let _ = writeln!(out, "<footer>Exported from Jocasta · {}</footer>\n</main>\n</body>\n</html>", page.s(&brief.id));
	out
}

struct Page<'a> {
	secrets: &'a [String],
	p: &'a Palette,
}

/// `#rrggbb` of a palette colour.
fn hex(colour: Tui) -> String {
	match colour {
		Tui::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
		_ => "#c0caf5".to_owned(),
	}
}

fn escape(text: &str) -> String {
	let mut out = String::with_capacity(text.len());
	for c in text.chars() {
		match c {
			'&' => out.push_str("&amp;"),
			'<' => out.push_str("&lt;"),
			'>' => out.push_str("&gt;"),
			'"' => out.push_str("&quot;"),
			'\'' => out.push_str("&#39;"),
			c => out.push(c),
		}
	}
	out
}

impl Page<'_> {
	/// `text` sealed, then escaped: the one way a string reaches the page.
	fn s(&self, text: &str) -> String {
		escape(&redact(text, self.secrets))
	}

	fn css(&self) -> String {
		let p = self.p;
		let add_bg = format!("{}22", hex(p.green));
		let del_bg = format!("{}22", hex(p.red));
		format!(
			"*{{box-sizing:border-box}}body{{margin:0;background:{bg};color:{fg};font:15px/1.5 system-ui,sans-serif}}\
main{{max-width:60rem;margin:0 auto;padding:2rem 1.25rem 4rem}}h1{{font-size:26px;margin:0 0 .25rem}}\
h2{{font-size:18px;margin:2rem 0 .75rem;color:{fg}}}.sub{{color:{fg2};margin:0}}.meta,footer,.dim{{color:{muted};font-size:12px}}\
footer{{margin-top:3rem;border-top:1px solid {line};padding-top:1rem}}section{{margin-bottom:1.5rem}}\
p{{margin:.5rem 0;white-space:pre-wrap}}a{{color:{blue}}}table{{border-collapse:collapse;width:100%}}\
th,td{{text-align:left;padding:.3rem .75rem .3rem 0;vertical-align:top;border-bottom:1px solid {line}}}th{{color:{muted};font-weight:normal;font-size:12px}}\
code,pre,.mono{{font:13px/1.45 ui-monospace,Consolas,monospace}}pre{{background:{panel};border:1px solid {line};border-radius:6px;padding:.6rem .8rem;overflow-x:auto;margin:.4rem 0}}\
.box{{background:{raised};border:1px solid {line};border-radius:6px;padding:.6rem .8rem;margin:.5rem 0}}\
.file{{margin:1rem 0 .25rem;font:13px ui-monospace,Consolas,monospace;color:{fg2}}}.hunk{{color:{purple}}}\
.add{{color:{green};background:{add_bg}}}.del{{color:{red};background:{del_bg}}}.ctx{{color:{fg2}}}\
.ok,.done,.passed,.added{{color:{green}}}.bad,.failed,.removed{{color:{red}}}.warn,.active,.not_run,.pending{{color:{yellow}}}.kept{{color:{fg2}}}\
.badge{{display:inline-block;border:1px solid {line};border-radius:6px;padding:0 .4rem;font-size:12px;margin-right:.4rem}}\
.layers{{display:flex;gap:1rem;overflow-x:auto;align-items:flex-start}}.layer{{display:flex;flex-direction:column;gap:.5rem;min-width:10rem}}\
.node{{background:{raised};border:1px solid {line};border-left-width:4px;border-radius:6px;padding:.4rem .6rem}}\
.node.done{{border-left-color:{green}}}.node.active{{border-left-color:{blue}}}.node.failed{{border-left-color:{red}}}.node.pending{{border-left-color:{muted}}}\
.node.added{{border-left-color:{green}}}.node.removed{{border-left-color:{red}}}.node.kept{{border-left-color:{muted}}}\
ul{{margin:.4rem 0;padding-left:1.25rem}}li{{margin:.15rem 0}}",
			bg = hex(p.bg0),
			raised = hex(p.bg1),
			panel = hex(p.bg2),
			line = hex(p.bg3),
			fg = hex(p.fg),
			fg2 = hex(p.fg2),
			muted = hex(p.fg3),
			blue = hex(p.blue),
			green = hex(p.green),
			yellow = hex(p.yellow),
			red = hex(p.red),
			purple = hex(p.purple),
		)
	}

	fn heading(&self, out: &mut String, heading: Option<&String>, fallback: &str) {
		let _ = writeln!(out, "<h2>{}</h2>", self.s(heading.map_or(fallback, String::as_str)));
	}

	/// A link when `url` is http(s); the plain text otherwise.
	fn link(&self, text: &str, url: Option<&String>) -> String {
		match url.filter(|url| url.starts_with("https://") || url.starts_with("http://")) {
			Some(url) => format!("<a href=\"{}\">{}</a>", self.s(url), self.s(text)),
			None => self.s(text),
		}
	}

	fn section(&self, out: &mut String, section: &Section) {
		out.push_str("<section>\n");
		match section {
			Section::Text { heading, body } => {
				self.heading(out, heading.as_ref(), "");
				let _ = writeln!(out, "<p>{}</p>", self.s(body));
			}
			Section::Facts { heading, rows } => {
				self.heading(out, heading.as_ref(), "Facts");
				self.facts(out, rows);
			}
			Section::Checks { heading, rows } => {
				self.heading(out, heading.as_ref(), "Checks");
				self.checks(out, rows);
			}
			Section::Flow { heading, nodes, edges } => {
				self.heading(out, heading.as_ref(), "Flow");
				self.flow(out, nodes, edges);
			}
			Section::Map { heading, groups, links } => {
				self.heading(out, heading.as_ref(), "Map");
				self.map(out, groups, links.iter().map(|link| (link.a.as_str(), link.b.as_str())));
			}
			Section::Diff { heading, files } => {
				self.heading(out, heading.as_ref(), "Diff");
				self.diff(out, files);
			}
			Section::Cards { heading, cards } => {
				self.heading(out, heading.as_ref(), "Review notes");
				for card in cards {
					self.card(out, card);
				}
			}
			Section::Works { heading, rows } => {
				self.heading(out, heading.as_ref(), "Does it work");
				self.works(out, rows);
			}
			Section::System { heading, .. } => {
				self.heading(out, heading.as_ref(), "The system");
				self.system(out, section);
			}
			Section::Verdict { heading, summary, submitted } => {
				self.heading(out, heading.as_ref(), "Verdict");
				if !summary.is_empty() {
					let _ = writeln!(out, "<p>{}</p>", self.s(summary));
				}
				if let Some(submitted) = submitted {
					let _ = writeln!(
						out,
						"<p><span class=\"badge\">{}</span>{} <span class=\"dim\">{}</span></p>",
						self.s(&submitted.verdict),
						self.link(&submitted.url, Some(&submitted.url)),
						when(submitted.at_ms)
					);
				}
			}
			Section::List { heading, rows } => {
				self.heading(out, heading.as_ref(), "");
				self.list(out, rows);
			}
			Section::Timeline { heading, rows } => {
				self.heading(out, heading.as_ref(), "Timeline");
				self.timeline(out, rows);
			}
		}
		out.push_str("</section>\n");
	}

	fn facts(&self, out: &mut String, rows: &[Fact]) {
		out.push_str("<table>\n");
		for row in rows {
			let _ = writeln!(
				out,
				"<tr><th>{}</th><td>{}</td></tr>",
				self.s(&row.label),
				self.link(&row.value, row.url.as_ref())
			);
		}
		out.push_str("</table>\n");
	}

	fn checks(&self, out: &mut String, rows: &[CheckRow]) {
		out.push_str("<table>\n<tr><th>Command</th><th>Result</th><th>Time</th></tr>\n");
		for row in rows {
			let (class, said) = match row.exit {
				Some(0) => ("ok", "passed".to_owned()),
				Some(code) => ("bad", format!("failed (exit {code})")),
				None => ("warn", "didn't run".to_owned()),
			};
			let _ = writeln!(
				out,
				"<tr><td class=\"mono\">{}</td><td class=\"{class}\">{said}</td><td>{}</td></tr>",
				self.s(&row.command),
				seconds(row.ms)
			);
		}
		out.push_str("</table>\n");
	}

	fn flow(&self, out: &mut String, nodes: &[FlowNode], edges: &[FlowEdge]) {
		let layers = nodes.iter().map(|node| node.layer).max().map_or(0, |top| top + 1);
		out.push_str("<div class=\"layers\">\n");
		for layer in 0..layers {
			out.push_str("<div class=\"layer\">\n");
			let mut here: Vec<&FlowNode> = nodes.iter().filter(|node| node.layer == layer).collect();
			here.sort_by_key(|node| node.order);
			for node in here {
				let state = match node.state {
					NodeState::Done => "done",
					NodeState::Active => "active",
					NodeState::Failed => "failed",
					NodeState::Pending => "pending",
				};
				let group = node
					.group
					.as_deref()
					.map(|group| format!(" <span class=\"dim\">{}</span>", self.s(group)))
					.unwrap_or_default();
				let detail = node
					.detail
					.as_deref()
					.map(|detail| format!("<div class=\"dim\">{}</div>", self.s(detail)))
					.unwrap_or_default();
				let _ = writeln!(
					out,
					"<div class=\"node {state}\"><b>{}</b>{group} <span class=\"dim {state}\">{state}</span>{detail}</div>",
					self.s(&node.label)
				);
			}
			out.push_str("</div>\n");
		}
		out.push_str("</div>\n");
		let name =
			|id: &str| nodes.iter().find(|node| node.id == id).map_or_else(|| id.to_owned(), |node| node.label.clone());
		if !edges.is_empty() {
			out.push_str("<ul>\n");
			for edge in edges {
				let label = edge
					.label
					.as_deref()
					.map(|label| format!(" <span class=\"dim\">({})</span>", self.s(label)))
					.unwrap_or_default();
				let _ = writeln!(out, "<li>{} → {}{label}</li>", self.s(&name(&edge.from)), self.s(&name(&edge.to)));
			}
			out.push_str("</ul>\n");
		}
	}

	fn map<'l>(&self, out: &mut String, groups: &[MapGroup], links: impl Iterator<Item = (&'l str, &'l str)>) {
		out.push_str("<div class=\"layers\">\n");
		for group in groups {
			let _ = writeln!(out, "<div class=\"layer\"><b>{}</b>", self.s(&group.label));
			for item in &group.items {
				let _ = writeln!(
					out,
					"<div class=\"node\">{} <span class=\"add\">+{}</span> <span class=\"del\">−{}</span></div>",
					self.s(&item.label),
					item.added,
					item.removed
				);
			}
			out.push_str("</div>\n");
		}
		out.push_str("</div>\n");
		let label = |id: &str| {
			groups
				.iter()
				.flat_map(|group| group.items.iter())
				.find(|item| item.id == id)
				.map_or_else(|| id.to_owned(), |item| item.label.clone())
		};
		let links: Vec<_> = links.collect();
		if !links.is_empty() {
			out.push_str("<p class=\"dim\">Files that go together</p>\n<ul>\n");
			for (a, b) in links {
				let _ = writeln!(out, "<li>{} ↔ {}</li>", self.s(&label(a)), self.s(&label(b)));
			}
			out.push_str("</ul>\n");
		}
	}

	fn diff(&self, out: &mut String, files: &[DiffFile]) {
		for file in files {
			let _ = writeln!(out, "<div class=\"file\">{}</div>", self.s(&file.path));
			for hunk in &file.hunks {
				let _ = write!(out, "<pre><span class=\"hunk\">{}</span>", self.s(&hunk.header));
				for line in &hunk.lines {
					let class = match line.kind.as_str() {
						"+" => "add",
						"-" => "del",
						_ => "ctx",
					};
					let mark = if line.kind == "+" || line.kind == "-" { line.kind.as_str() } else { " " };
					let number = line.new.or(line.old).map(|n| n.to_string()).unwrap_or_default();
					let _ = write!(out, "\n<span class=\"{class}\">{number:>5} {mark} {}</span>", self.s(&line.text));
				}
				out.push_str("</pre>\n");
			}
		}
	}

	fn ran(&self, out: &mut String, ran: &RanProof) {
		let exit = ran.exit.map_or("didn't run".to_owned(), |code| format!("exit {code}"));
		let _ = writeln!(
			out,
			"<div class=\"dim\">Ran <code>{}</code>, expected {}: {exit}</div>",
			self.s(&ran.run),
			self.s(&ran.expect)
		);
		if !ran.tail.is_empty() {
			let _ = writeln!(out, "<pre>{}</pre>", self.s(&ran.tail));
		}
	}

	fn anchor(&self, anchor: &Anchor) -> String {
		format!("{}:{}", self.s(&anchor.file), anchor.line)
	}

	fn card(&self, out: &mut String, card: &Card) {
		let proof = if card.proof.ok {
			"<span class=\"ok\">quote found</span>"
		} else {
			"<span class=\"warn\">quote not found</span>"
		};
		let _ = writeln!(
			out,
			"<div class=\"box\"><span class=\"badge\">{}</span><span class=\"badge\">{}</span><span class=\"mono\">{}:{}</span> {proof}",
			card.severity.as_str(),
			card.kind.as_str(),
			self.s(&card.file),
			card.line
		);
		let text = card.edited.as_deref().unwrap_or(&card.text);
		let _ = writeln!(out, "<p>{}</p>", self.s(text));
		if !card.quote.is_empty() {
			let _ = writeln!(out, "<pre>{}</pre>", self.s(&card.quote));
		}
		if let Some(ran) = &card.ran {
			self.ran(out, ran);
		}
		if let Some(published) = &card.published {
			let _ = writeln!(
				out,
				"<div class=\"dim\">Published {}: {}</div>",
				when(published.at_ms),
				self.link(&published.url, Some(&published.url))
			);
		}
		out.push_str("</div>\n");
	}

	fn works(&self, out: &mut String, rows: &[WorksRow]) {
		let mut left_out = 0;
		for row in rows {
			let (class, said) = match row.state {
				WorksState::Passed => ("passed", "passed"),
				WorksState::Failed => ("failed", "failed"),
				WorksState::NotRun => ("not_run", "didn't run"),
			};
			let ms = row.ms.map(|ms| format!(" · {}", seconds(ms))).unwrap_or_default();
			let _ = writeln!(
				out,
				"<div class=\"box\"><b>{}</b> <span class=\"{class}\">{said}</span><span class=\"dim\">{ms}</span>",
				self.s(&row.label)
			);
			if !row.tail.is_empty() {
				let _ = writeln!(out, "<pre>{}</pre>", self.s(&row.tail));
			}
			left_out += row.screenshots.len();
			out.push_str("</div>\n");
		}
		if left_out > 0 {
			let _ = writeln!(
				out,
				"<p class=\"dim\">{left_out} screenshot{} not included in this file.</p>",
				if left_out == 1 { "" } else { "s" }
			);
		}
	}

	fn system(&self, out: &mut String, section: &Section) {
		let Section::System { nodes, edges, brings, takes, no_change, .. } = section else { return };
		let no_change = *no_change;
		if no_change {
			out.push_str("<p>This change leaves the system as it was.</p>\n");
		}
		let layers = nodes.iter().map(|node| node.layer).max().map_or(0, |top| top + 1);
		out.push_str("<div class=\"layers\">\n");
		for layer in 0..layers {
			out.push_str("<div class=\"layer\">\n");
			let mut here: Vec<&SystemNode> = nodes.iter().filter(|node| node.layer == layer).collect();
			here.sort_by_key(|node| node.order);
			for node in here {
				let mark = node.mark.as_str();
				let _ = writeln!(
					out,
					"<div class=\"node {mark}\"><b>{}</b> <span class=\"{mark}\">{mark}</span><div class=\"dim\">{}</div></div>",
					self.s(&node.label),
					self.anchor(&node.anchor)
				);
			}
			out.push_str("</div>\n");
		}
		out.push_str("</div>\n");
		let name =
			|id: &str| nodes.iter().find(|node| node.id == id).map_or_else(|| id.to_owned(), |node| node.label.clone());
		if !edges.is_empty() {
			out.push_str("<ul>\n");
			for edge in edges {
				let label = edge.label.as_deref().map(|label| format!(" ({})", self.s(label))).unwrap_or_default();
				let mark = match edge.mark {
					Mark::Kept => "kept",
					Mark::Added => "added",
					Mark::Removed => "removed",
				};
				let _ = writeln!(
					out,
					"<li class=\"{mark}\">{} → {}{label} · {mark}</li>",
					self.s(&name(&edge.from)),
					self.s(&name(&edge.to))
				);
			}
			out.push_str("</ul>\n");
		}
		for (title, rows) in [("Brings", brings), ("Takes away", takes)] {
			if rows.is_empty() {
				continue;
			}
			let _ = writeln!(out, "<h3>{title}</h3>\n<ul>");
			for row in rows {
				let _ = write!(out, "<li>{}", self.s(&row.text));
				if let Some(anchor) = &row.anchor {
					let _ = write!(out, " <span class=\"dim\">{}</span>", self.anchor(anchor));
				}
				if let Some(ran) = &row.ran {
					self.ran(out, ran);
				}
				out.push_str("</li>\n");
			}
			out.push_str("</ul>\n");
		}
	}

	fn list(&self, out: &mut String, rows: &[ListRow]) {
		out.push_str("<ul>\n");
		for row in rows {
			let note = row
				.note
				.as_deref()
				.map(|note| format!(" <span class=\"dim\">{}</span>", self.s(note)))
				.unwrap_or_default();
			let _ = writeln!(out, "<li>{}{note}</li>", self.link(&row.text, row.url.as_ref()));
		}
		out.push_str("</ul>\n");
	}

	fn timeline(&self, out: &mut String, rows: &[TimelineRow]) {
		out.push_str("<table>\n");
		for row in rows {
			let _ = write!(out, "<tr><th>{}</th><td>{}", when(row.at_ms), self.s(&row.text));
			if let Some(turn) = &row.turn
				&& !turn.files.is_empty()
			{
				out.push_str("<ul class=\"dim\">");
				for file in &turn.files {
					let _ = write!(out, "<li class=\"mono\">{}</li>", self.s(file));
				}
				out.push_str("</ul>");
			}
			out.push_str("</td></tr>\n");
		}
		out.push_str("</table>\n");
	}
}

/// `1.4 s`, `230 ms`.
pub(super) fn seconds(ms: i64) -> String {
	if ms >= 1000 { format!("{}.{} s", ms / 1000, ms % 1000 / 100) } else { format!("{ms} ms") }
}
