//! The jump box (0737): `Alt+G` (and `Ctrl+B g`) opens one filtered list drawn like the question box. It holds, in this
//! order, the agents goto matched before (by what their label has), the threads of `today` with their state, the
//! projects, today's briefs, the actions behind `Ctrl+B` and every key with what it does. Typed words match word
//! starts; Enter goes there or runs it, Esc closes. Everything in it is what the shell already holds: the sidebar's rows
//! and the service's `today`; nothing is asked of the service to fill it.

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, Clear, Widget};

use super::tabs::Row;
use crate::frontier::protocol::{PluginAction, ThreadState, Today};
use crate::frontier::tui::palette;

/// The box's title.
const TITLE: &str = " Jump to ";
/// The line under the box's last row.
const HINT: &str = "↑↓ pick · Enter goes · Esc closes";

/// What Enter does on an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
	/// Goes to a pane.
	Pane(String),
	/// Opens a link (a brief's `jocasta:brief/<id>`).
	Link(String),
	/// Gives the keys to the `today` dock, when the window shows it.
	Today,
	/// Does what the `Ctrl+B` chord does.
	Action(PluginAction),
	/// A key's entry: it only tells what the key does.
	Nothing,
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
	/// `agent`, `thread`, `project`, `brief`, `action` or `key`.
	pub group: &'static str,
	pub text: String,
	pub detail: String,
	pub target: Target,
}

/// What a key in the box did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
	/// The box stays; it redraws.
	Stay,
	/// Esc, or Enter on nothing.
	Close,
	/// Enter on an item: the box closes and the target is done.
	Go(Target),
}

/// The box's own state: the typed words and the picked line of the filtered list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Jump {
	pub typed: String,
	pub picked: usize,
}

/// The actions behind `Ctrl+B`, each with its chord.
const ACTIONS: [(&str, &str, Target); 7] = [
	("Alt+T", "Open today (the dock)", Target::Today),
	("Alt+F", "Finish the front thread", Target::Action(PluginAction::Finish)),
	("Alt+S", "Stop the front thread", Target::Action(PluginAction::Stop)),
	("Alt+R", "Review the front thread", Target::Action(PluginAction::Review)),
	("Alt+N", "Start a new thread", Target::Action(PluginAction::NewThread)),
	("Alt+W", "Pause or resume the front thread", Target::Action(PluginAction::Wheel)),
	("Alt+Q", "Quit Jocasta", Target::Action(PluginAction::Quit)),
];

/// Every key, with what it does: the window's, the prefix's and the dock's.
const KEYS: [(&str, &str); 25] = [
	("Alt+1-9", "Go to agent 1 to 9"),
	("Alt+]", "Go to the next agent"),
	("Alt+[", "Go to the previous agent"),
	("Alt+G", "Open the jump box"),
	("Ctrl+B", "Prefix: the next key is a shell key"),
	("Ctrl+B Ctrl+B", "Send a Ctrl+B to the pane"),
	("Ctrl+B g", "Open the jump box"),
	("Ctrl+B Shift+1-9", "Go to agent 1 to 9"),
	("Ctrl+B Alt+T", "Give the keys to the dock"),
	("Ctrl+B Alt+F", "Finish the front thread"),
	("Ctrl+B Alt+S", "Stop the front thread"),
	("Ctrl+B Alt+R", "Review the front thread"),
	("Ctrl+B Alt+N", "Start a new thread"),
	("Ctrl+B Alt+W", "Pause or resume the front thread: edit its worktree by hand"),
	("Ctrl+B Alt+Q", "Quit Jocasta"),
	("Dock: Up Down j k", "Pick a row"),
	("Dock: Enter", "Go to the picked thread or open the picked link"),
	("Dock: f", "Finish the picked thread"),
	("Dock: s", "Stop the picked thread"),
	("Dock: r", "Review the picked thread"),
	("Dock: n", "Start a new thread"),
	("Dock: x X", "Remove a picked leftover worktree; stop every running turn"),
	("Dock: R F", "Review a picked review request; fix a picked red pipeline"),
	("Dock: b w", "Build the morning brief; open the board"),
	("Dock: Esc", "Give the keys back to the pane"),
];

fn state_text(state: Option<ThreadState>) -> Option<&'static str> {
	state.map(|state| match state {
		ThreadState::Working => "working",
		ThreadState::Blocked => "awaiting you",
		ThreadState::Done => "done",
		ThreadState::Idle => "idle",
	})
}

/// Every item, unfiltered, in the box's order: `rows` are the sidebar's agents, `today` the service's view.
pub fn items(rows: &[Row], today: Option<&Today>) -> Vec<Item> {
	let mut out: Vec<Item> = rows
		.iter()
		.map(|row| Item {
			group: "agent",
			text: row.label.clone(),
			detail: row.text.clone(),
			target: Target::Pane(row.pane_id.clone()),
		})
		.collect();
	if let Some(today) = today {
		let mut projects: Vec<(String, usize, String)> = Vec::new();
		let mut note = |project: Option<&String>, pane_id: &str| {
			let Some(project) = project.filter(|project| !project.is_empty()) else { return };
			match projects.iter_mut().find(|(name, _, _)| name == project) {
				Some((_, count, _)) => *count += 1,
				None => projects.push((project.clone(), 1, pane_id.to_owned())),
			}
		};
		let mut seen: Vec<&str> = Vec::new();
		for item in &today.underway {
			if item.pane_id.is_empty() || seen.contains(&item.pane_id.as_str()) {
				continue;
			}
			seen.push(&item.pane_id);
			let state = state_text(item.state).unwrap_or(item.line.as_str());
			let detail = match item.project.as_deref().filter(|project| !project.is_empty()) {
				Some(project) => format!("{project} · {state}"),
				None => state.to_owned(),
			};
			out.push(Item {
				group: "thread",
				text: item.title.clone(),
				detail,
				target: Target::Pane(item.pane_id.clone()),
			});
			note(item.project.as_ref(), &item.pane_id);
		}
		for need in &today.needs_you {
			let Some(pane_id) = need.pane_id.as_deref().filter(|id| !id.is_empty() && !seen.contains(id)) else {
				continue;
			};
			seen.push(pane_id);
			let detail = need.project.clone().unwrap_or_default();
			out.push(Item {
				group: "thread",
				text: need.text.clone(),
				detail,
				target: Target::Pane(pane_id.to_owned()),
			});
			note(need.project.as_ref(), pane_id);
		}
		for (name, count, pane_id) in projects {
			let detail = format!("{count} open thread{}", if count == 1 { "" } else { "s" });
			out.push(Item { group: "project", text: name, detail, target: Target::Pane(pane_id) });
		}
		for brief in &today.briefs {
			out.push(Item {
				group: "brief",
				text: brief.label.clone(),
				detail: "today's brief".to_owned(),
				target: Target::Link(brief.url.clone()),
			});
		}
	}
	for (chord, text, target) in ACTIONS {
		out.push(Item { group: "action", text: text.to_owned(), detail: format!("Ctrl+B {chord}"), target });
	}
	for (chord, text) in KEYS {
		out.push(Item { group: "key", text: chord.to_owned(), detail: text.to_owned(), target: Target::Nothing });
	}
	out
}

/// The words of `text`: runs of letters and digits, lowercased.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
	text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase)
}

/// Whether every word typed starts some word of the item's text or detail. No typed word matches everything.
pub fn word_starts(typed: &str, item: &Item) -> bool {
	let have: Vec<String> = words(&item.text).chain(words(&item.detail)).collect();
	words(typed).all(|wanted| have.iter().any(|word| word.starts_with(&wanted)))
}

/// The items the typed words leave, in order. An agent matches as goto matched it before: its label has the text.
/// A thread of an agent already listed isn't listed twice.
pub fn filtered(all: Vec<Item>, typed: &str) -> Vec<Item> {
	let wanted = typed.trim().to_lowercase();
	let mut listed: Vec<Target> = Vec::new();
	let mut out = Vec::new();
	for item in all {
		let hit =
			if item.group == "agent" { item.text.to_lowercase().contains(&wanted) } else { word_starts(typed, &item) };
		if !hit {
			continue;
		}
		if item.group == "thread" && listed.contains(&item.target) {
			continue;
		}
		if matches!(item.group, "agent" | "thread") {
			listed.push(item.target.clone());
		}
		out.push(item);
	}
	out
}

impl Jump {
	/// A key while the box is open; `shown` is the list as drawn.
	pub fn key(&mut self, key: &KeyEvent, shown: &[Item]) -> Outcome {
		match key.code {
			KeyCode::Esc => Outcome::Close,
			KeyCode::Enter => match shown.get(self.picked) {
				Some(item) if item.target != Target::Nothing => Outcome::Go(item.target.clone()),
				_ => Outcome::Close,
			},
			KeyCode::Up => {
				self.picked = self.picked.saturating_sub(1);
				Outcome::Stay
			}
			KeyCode::Down => {
				self.picked = (self.picked + 1).min(shown.len().saturating_sub(1));
				Outcome::Stay
			}
			KeyCode::Backspace => {
				self.typed.pop();
				self.picked = 0;
				Outcome::Stay
			}
			KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
				self.typed.push(c);
				self.picked = 0;
				Outcome::Stay
			}
			_ => Outcome::Stay,
		}
	}

	/// Draws the box in the question box's place and look (`box_rect`), the list around the picked line.
	pub fn draw(&self, buffer: &mut Buffer, area: Rect, shown: &[Item]) {
		let outer = super::box_rect(area);
		Clear.render(outer, buffer);
		Block::default()
			.borders(Borders::ALL)
			.border_style(Style::new().fg(palette().blue))
			.title(TITLE)
			.style(Style::new().bg(palette().bg0))
			.render(outer, buffer);
		let inner = Rect {
			x: outer.x + 2,
			y: outer.y + 1,
			width: outer.width.saturating_sub(4),
			height: outer.height.saturating_sub(2),
		};
		if inner.height < 3 {
			return;
		}
		let width = usize::from(inner.width);
		let plain = Style::new().fg(palette().fg).bg(palette().bg0);
		buffer.set_stringn(inner.x, inner.y, format!("› {}▏", self.typed), width, plain.add_modifier(Modifier::BOLD));
		let rows = usize::from(inner.height) - 2;
		let first = if self.picked >= rows { self.picked + 1 - rows } else { 0 };
		if shown.is_empty() {
			let dim = Style::new().fg(palette().comment).bg(palette().bg0);
			buffer.set_stringn(inner.x, inner.y + 2, "Nothing matches.", width, dim);
		}
		for (offset, item) in shown.iter().enumerate().skip(first).take(rows) {
			let y = inner.y + 2 + u16::try_from(offset - first).unwrap_or(0);
			let on = offset == self.picked;
			let bg = if on { palette().bg3 } else { palette().bg0 };
			buffer.set_style(Rect { y, height: 1, ..inner }, Style::new().bg(bg));
			let mark = if on { "› " } else { "  " };
			buffer.set_stringn(inner.x, y, mark, 2, Style::new().fg(palette().blue).bg(bg));
			let (after, _) = buffer.set_stringn(
				inner.x + 2,
				y,
				&item.text,
				width.saturating_sub(2),
				Style::new().fg(palette().fg).bg(bg),
			);
			let tag = item.group;
			let tag_x = inner.x + inner.width.saturating_sub(u16::try_from(tag.len()).unwrap_or(0));
			if !item.detail.is_empty() && after + 3 < tag_x {
				let room = usize::from(tag_x - after - 3);
				buffer.set_stringn(after, y, "  ·", 4, Style::new().fg(palette().comment).bg(bg));
				buffer.set_stringn(
					after + 3,
					y,
					format!(" {}", item.detail),
					room,
					Style::new().fg(palette().fg3).bg(bg),
				);
			}
			buffer.set_stringn(tag_x, y, tag, usize::from(inner.width), Style::new().fg(palette().comment).bg(bg));
		}
		buffer.set_stringn(
			inner.x,
			inner.y + inner.height - 1,
			HINT,
			width,
			Style::new().fg(palette().fg3).bg(palette().bg0),
		);
	}
}

#[cfg(test)]
#[path = "jump_tests.rs"]
mod tests;
