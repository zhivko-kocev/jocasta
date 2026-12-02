//! `jocasta brief export <id> --md` (0760): a stored brief as one Markdown file, for the places he writes in that take
//! no HTML (a pull request, a note, a chat). Sealed as the HTML page is (0737): every string passes
//! `change_surface::redact`, then is escaped so nothing in it acts as Markdown or HTML; code goes into fences longer than
//! any run of backticks it holds. A link is written only for `http(s)`; screenshots are counted, not carried.

use std::fmt::Write as _;

use crate::frontier::brief::export::{seconds, when};
use crate::frontier::brief::model::{
	Anchor, Brief, Card, CheckRow, DiffFile, Fact, FlowEdge, FlowNode, ListRow, MapGroup, Mark, NodeState, RanProof,
	Section, SystemNode, TimelineRow, WorksRow, WorksState,
};
use crate::frontier::server::change_surface::redact;

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;

/// The brief as Markdown: its title, subtitle and when it was made, then its sections top to bottom.
pub fn markdown(brief: &Brief, secrets: &[String]) -> String {
	let page = Md { secrets };
	let mut out = String::with_capacity(8 * 1024);
	let _ = writeln!(out, "# {}\n", page.s(&brief.title));
	if !brief.subtitle.is_empty() {
		let _ = writeln!(out, "{}\n", page.s(&brief.subtitle));
	}
	let _ = writeln!(out, "_{} · {}_\n", page.s(&brief.kind), when(brief.generated_at_ms));
	for section in &brief.sections {
		page.section(&mut out, section);
	}
	let _ = writeln!(out, "---\n\n_Exported from Jocasta · {}_", page.s(&brief.id));
	out
}

struct Md<'a> {
	secrets: &'a [String],
}

/// `text` with Markdown's inline marks behind a backslash and `<`, `>` and `&` as entities, so it reads as written and
/// nothing in it is a link, a tag or emphasis; a mark that only acts at a line's start (`#`, `-`, `+`, `=`, `1.`) is
/// escaped there. A line break becomes a space (a table cell or a list item is one line).
fn escape(text: &str) -> String {
	let mut out = String::with_capacity(text.len() + 8);
	for c in text.chars() {
		match c {
			'&' => out.push_str("&amp;"),
			'<' => out.push_str("&lt;"),
			'>' => out.push_str("&gt;"),
			'\n' | '\r' => out.push(' '),
			'\\' | '`' | '*' | '_' | '[' | ']' | '|' | '~' => {
				out.push('\\');
				out.push(c);
			}
			c => out.push(c),
		}
	}
	if out.starts_with(['#', '-', '+', '=']) {
		out.insert(0, '\\');
	} else if let Some(digits) = out.find(|c: char| !c.is_ascii_digit()).filter(|&at| at > 0)
		&& out[digits..].starts_with(['.', ')'])
	{
		out.insert(digits, '\\');
	}
	out
}

/// A fence that no run of backticks in `body` closes: three, or one more than its longest run.
fn fence(body: &str) -> String {
	let mut longest = 0;
	let mut run = 0;
	for c in body.chars() {
		run = if c == '`' { run + 1 } else { 0 };
		longest = longest.max(run);
	}
	"`".repeat((longest + 1).max(3))
}

impl Md<'_> {
	/// `text` sealed, then escaped: the one way a string of prose reaches the file.
	fn s(&self, text: &str) -> String {
		escape(&redact(text, self.secrets))
	}

	/// `body` sealed in a fenced block of `lang`; nothing inside a fence is read as Markdown.
	fn code(&self, out: &mut String, lang: &str, body: &str) {
		let body = redact(body, self.secrets);
		let fence = fence(&body);
		let _ = writeln!(out, "{fence}{lang}\n{}\n{fence}\n", body.trim_end_matches('\n'));
	}

	/// A link when `url` is http(s); the plain text otherwise. The address is sealed and its parentheses and spaces
	/// encoded, so it can't end the link early.
	fn link(&self, text: &str, url: Option<&String>) -> String {
		match url.filter(|url| url.starts_with("https://") || url.starts_with("http://")) {
			Some(url) => {
				let target = redact(url, self.secrets).replace(' ', "%20").replace('(', "%28").replace(')', "%29");
				let target = target.replace('<', "%3C").replace('>', "%3E");
				format!("[{}]({target})", self.s(text))
			}
			None => self.s(text),
		}
	}

	fn heading(&self, out: &mut String, heading: Option<&String>, fallback: &str) {
		let heading = heading.map_or(fallback, String::as_str);
		if !heading.is_empty() {
			let _ = writeln!(out, "## {}\n", self.s(heading));
		}
	}

	fn section(&self, out: &mut String, section: &Section) {
		match section {
			Section::Text { heading, body } => {
				self.heading(out, heading.as_ref(), "");
				for paragraph in body.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
					let lines: Vec<String> = paragraph.lines().map(|line| self.s(line)).collect();
					let _ = writeln!(out, "{}\n", lines.join("  \n"));
				}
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
					let _ = writeln!(out, "{}\n", self.s(summary));
				}
				if let Some(submitted) = submitted {
					let _ = writeln!(
						out,
						"**{}** · {} · {}\n",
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
	}

	fn facts(&self, out: &mut String, rows: &[Fact]) {
		out.push_str("| | |\n|---|---|\n");
		for row in rows {
			let _ = writeln!(out, "| {} | {} |", self.s(&row.label), self.link(&row.value, row.url.as_ref()));
		}
		out.push('\n');
	}

	fn checks(&self, out: &mut String, rows: &[CheckRow]) {
		out.push_str("| Command | Result | Time |\n|---|---|---|\n");
		for row in rows {
			let said = match row.exit {
				Some(0) => "passed".to_owned(),
				Some(code) => format!("failed (exit {code})"),
				None => "didn't run".to_owned(),
			};
			let _ = writeln!(out, "| {} | {said} | {} |", self.s(&row.command), seconds(row.ms));
		}
		out.push('\n');
	}

	fn flow(&self, out: &mut String, nodes: &[FlowNode], edges: &[FlowEdge]) {
		let layers = nodes.iter().map(|node| node.layer).max().map_or(0, |top| top + 1);
		for layer in 0..layers {
			let _ = writeln!(out, "- Layer {}", layer + 1);
			let mut here: Vec<&FlowNode> = nodes.iter().filter(|node| node.layer == layer).collect();
			here.sort_by_key(|node| node.order);
			for node in here {
				let state = match node.state {
					NodeState::Done => "done",
					NodeState::Active => "active",
					NodeState::Failed => "failed",
					NodeState::Pending => "pending",
				};
				let group = node.group.as_deref().map(|group| format!(" ({})", self.s(group))).unwrap_or_default();
				let detail = node.detail.as_deref().map(|detail| format!(" · {}", self.s(detail))).unwrap_or_default();
				let _ = writeln!(out, "  - **{}**{group} · {state}{detail}", self.s(&node.label));
			}
		}
		let name =
			|id: &str| nodes.iter().find(|node| node.id == id).map_or_else(|| id.to_owned(), |node| node.label.clone());
		for edge in edges {
			let label = edge.label.as_deref().map(|label| format!(" ({})", self.s(label))).unwrap_or_default();
			let _ = writeln!(out, "- {} → {}{label}", self.s(&name(&edge.from)), self.s(&name(&edge.to)));
		}
		out.push('\n');
	}

	fn map<'l>(&self, out: &mut String, groups: &[MapGroup], links: impl Iterator<Item = (&'l str, &'l str)>) {
		for group in groups {
			let _ = writeln!(out, "- **{}**", self.s(&group.label));
			for item in &group.items {
				let _ = writeln!(out, "  - {} +{} −{}", self.s(&item.label), item.added, item.removed);
			}
		}
		let label = |id: &str| {
			groups
				.iter()
				.flat_map(|group| group.items.iter())
				.find(|item| item.id == id)
				.map_or_else(|| id.to_owned(), |item| item.label.clone())
		};
		let links: Vec<_> = links.collect();
		if !links.is_empty() {
			out.push_str("\nFiles that go together:\n\n");
			for (a, b) in links {
				let _ = writeln!(out, "- {} ↔ {}", self.s(&label(a)), self.s(&label(b)));
			}
		}
		out.push('\n');
	}

	fn diff(&self, out: &mut String, files: &[DiffFile]) {
		for file in files {
			let _ = writeln!(out, "**{}**\n", self.s(&file.path));
			for hunk in &file.hunks {
				let mut body = hunk.header.clone();
				for line in &hunk.lines {
					let mark = if line.kind == "+" || line.kind == "-" { line.kind.as_str() } else { " " };
					let _ = write!(body, "\n{mark}{}", line.text);
				}
				self.code(out, "diff", &body);
			}
		}
	}

	fn ran(&self, out: &mut String, ran: &RanProof) {
		let exit = ran.exit.map_or("didn't run".to_owned(), |code| format!("exit {code}"));
		let _ = writeln!(out, "Ran `{}`, expected {}: {exit}\n", self.inline(&ran.run), self.s(&ran.expect));
		if !ran.tail.is_empty() {
			self.code(out, "", &ran.tail);
		}
	}

	/// `text` sealed for an inline code span: a backtick would end it, so it becomes a quote mark, and a line break a
	/// space.
	fn inline(&self, text: &str) -> String {
		redact(text, self.secrets).replace('`', "'").replace(['\n', '\r'], " ")
	}

	fn anchor(&self, anchor: &Anchor) -> String {
		format!("`{}:{}`", self.inline(&anchor.file), anchor.line)
	}

	fn card(&self, out: &mut String, card: &Card) {
		let proof = if card.proof.ok { "quote found" } else { "quote not found" };
		let _ = writeln!(
			out,
			"### {} · {} · `{}:{}` · {proof}\n",
			card.severity.as_str(),
			card.kind.as_str(),
			self.inline(&card.file),
			card.line
		);
		let text = card.edited.as_deref().unwrap_or(&card.text);
		let _ = writeln!(out, "{}\n", self.s(text));
		if !card.quote.is_empty() {
			self.code(out, "", &card.quote);
		}
		if let Some(ran) = &card.ran {
			self.ran(out, ran);
		}
		if let Some(published) = &card.published {
			let _ = writeln!(
				out,
				"Published {}: {}\n",
				when(published.at_ms),
				self.link(&published.url, Some(&published.url))
			);
		}
	}

	fn works(&self, out: &mut String, rows: &[WorksRow]) {
		let mut left_out = 0;
		for row in rows {
			let said = match row.state {
				WorksState::Passed => "passed",
				WorksState::Failed => "failed",
				WorksState::NotRun => "didn't run",
			};
			let ms = row.ms.map(|ms| format!(" · {}", seconds(ms))).unwrap_or_default();
			let _ = writeln!(out, "- **{}** {said}{ms}", self.s(&row.label));
			if !row.tail.is_empty() {
				out.push('\n');
				self.code(out, "", &row.tail);
			}
			left_out += row.screenshots.len();
		}
		out.push('\n');
		if left_out > 0 {
			let _ = writeln!(
				out,
				"_{left_out} screenshot{} not included in this file._\n",
				if left_out == 1 { "" } else { "s" }
			);
		}
	}

	fn system(&self, out: &mut String, section: &Section) {
		let Section::System { nodes, edges, brings, takes, no_change, .. } = section else { return };
		if *no_change {
			out.push_str("This change leaves the system as it was.\n\n");
		}
		let layers = nodes.iter().map(|node| node.layer).max().map_or(0, |top| top + 1);
		for layer in 0..layers {
			let _ = writeln!(out, "- Layer {}", layer + 1);
			let mut here: Vec<&SystemNode> = nodes.iter().filter(|node| node.layer == layer).collect();
			here.sort_by_key(|node| node.order);
			for node in here {
				let _ = writeln!(
					out,
					"  - **{}** {} · {}",
					self.s(&node.label),
					node.mark.as_str(),
					self.anchor(&node.anchor)
				);
			}
		}
		let name =
			|id: &str| nodes.iter().find(|node| node.id == id).map_or_else(|| id.to_owned(), |node| node.label.clone());
		for edge in edges {
			let label = edge.label.as_deref().map(|label| format!(" ({})", self.s(label))).unwrap_or_default();
			let mark = match edge.mark {
				Mark::Kept => "kept",
				Mark::Added => "added",
				Mark::Removed => "removed",
			};
			let _ = writeln!(out, "- {} → {}{label} · {mark}", self.s(&name(&edge.from)), self.s(&name(&edge.to)));
		}
		out.push('\n');
		for (title, rows) in [("Brings", brings), ("Takes away", takes)] {
			if rows.is_empty() {
				continue;
			}
			let _ = writeln!(out, "### {title}\n");
			for row in rows {
				let anchor =
					row.anchor.as_ref().map(|anchor| format!(" · {}", self.anchor(anchor))).unwrap_or_default();
				let _ = writeln!(out, "- {}{anchor}", self.s(&row.text));
			}
			out.push('\n');
			for ran in rows.iter().filter_map(|row| row.ran.as_ref()) {
				self.ran(out, ran);
			}
		}
	}

	fn list(&self, out: &mut String, rows: &[ListRow]) {
		for row in rows {
			let note = row.note.as_deref().map(|note| format!(" · _{}_", self.s(note))).unwrap_or_default();
			let _ = writeln!(out, "- {}{note}", self.link(&row.text, row.url.as_ref()));
		}
		out.push('\n');
	}

	fn timeline(&self, out: &mut String, rows: &[TimelineRow]) {
		for row in rows {
			let _ = writeln!(out, "- {} · {}", when(row.at_ms), self.s(&row.text));
			for file in row.turn.iter().flat_map(|turn| &turn.files) {
				let _ = writeln!(out, "  - `{}`", self.inline(file));
			}
		}
		out.push('\n');
	}
}
