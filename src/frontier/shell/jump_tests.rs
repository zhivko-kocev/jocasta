//! Tests of the jump box (0737).

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;

use super::*;
use crate::frontier::server::surface::AgentState;

fn row(pane_id: &str, label: &str, text: &str) -> Row {
	Row {
		pane_id: pane_id.to_owned(),
		label: label.to_owned(),
		state: AgentState::Idle,
		text: text.to_owned(),
		model: None,
		cost: None,
		running: None,
		pinned: false,
		front: false,
	}
}

fn today() -> Today {
	serde_json::from_value(json!({
		"date": "2026-12-01", "calendar": [], "needsYou": [], "landed": [], "next": [],
		"underway": [
			{"paneId": "p2", "title": "Fix login", "project": "acme-api", "line": "editing"},
			{"paneId": "p3", "title": "Add export", "project": "acme-api", "line": "idle", "state": "working"},
		],
		"briefs": [{"label": "morning brief", "url": "jocasta:brief/morning-2026-12-01"}],
	}))
	.expect("a today")
}

fn all() -> Vec<Item> {
	items(&[row("p1", "Jocasta", "idle"), row("p2", "acme-api · login", "working")], Some(&today()))
}

fn texts(shown: &[Item]) -> Vec<&str> {
	shown.iter().map(|item| item.text.as_str()).collect()
}

fn key(code: KeyCode) -> KeyEvent {
	KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn the_list_runs_agents_then_threads_projects_briefs_actions_and_keys_0737() {
	let groups: Vec<&str> = all().iter().map(|item| item.group).fold(Vec::new(), |mut seen, group| {
		if seen.last() != Some(&group) {
			seen.push(group);
		}
		seen
	});
	assert_eq!(groups, ["agent", "thread", "project", "brief", "action", "key"]);
	let actions: Vec<_> = all().into_iter().filter(|item| item.group == "action").map(|item| item.detail).collect();
	assert_eq!(
		actions,
		[
			"Ctrl+B Alt+T",
			"Ctrl+B Alt+F",
			"Ctrl+B Alt+S",
			"Ctrl+B Alt+R",
			"Ctrl+B Alt+N",
			"Ctrl+B Alt+W",
			"Ctrl+B Alt+Q"
		]
	);
}

#[test]
fn an_empty_box_lists_everything_and_a_thread_of_a_listed_agent_is_not_listed_twice_0737() {
	let shown = filtered(all(), "");
	let threads: Vec<_> = shown.iter().filter(|item| item.group == "thread").collect();
	// p2 is an agent already; only p3 is a thread of its own.
	assert_eq!(texts(&threads.iter().map(|item| (*item).clone()).collect::<Vec<_>>()), ["Add export"]);
	assert_eq!(shown.iter().filter(|item| item.group == "project").count(), 1, "a project goes to its first thread");
}

#[test]
fn typed_words_match_word_starts_of_the_item_not_the_middle_of_a_word_0737() {
	let item = Item {
		group: "thread",
		text: "Fix login".to_owned(),
		detail: "acme-api · working".to_owned(),
		target: Target::Nothing,
	};
	assert!(word_starts("log", &item));
	assert!(word_starts("ac wor", &item), "each word may start a different word");
	assert!(word_starts("api fix", &item), "in any order");
	assert!(!word_starts("ogin", &item), "the middle of a word is not a start");
	assert!(!word_starts("log nope", &item), "every word must match");
}

#[test]
fn an_agent_matches_by_what_its_label_has_as_goto_did_and_comes_first_0737() {
	let shown = filtered(all(), "ogin");
	assert_eq!(texts(&shown), ["acme-api · login"]);
	let shown = filtered(all(), "acme");
	assert_eq!(shown[0].group, "agent");
	assert!(shown.iter().any(|item| item.group == "thread" && item.text == "Add export"));
	assert!(shown.iter().any(|item| item.group == "project" && !item.detail.is_empty()));
}

#[test]
fn a_project_goes_to_its_first_thread_and_a_brief_opens_its_link_0737() {
	let project = filtered(all(), "acme").into_iter().find(|item| item.group == "project").expect("a project");
	assert_eq!(project.detail, "2 open threads");
	assert_eq!(project.target, Target::Pane("p2".to_owned()));
	let brief = filtered(all(), "morning").into_iter().find(|item| item.group == "brief").expect("a brief");
	assert_eq!(brief.target, Target::Link("jocasta:brief/morning-2026-12-01".to_owned()));
}

#[test]
fn the_actions_are_found_by_their_chord_and_every_key_is_listed_0737() {
	let shown = filtered(all(), "alt f");
	let action = shown.iter().find(|item| item.group == "action").expect("an action");
	assert_eq!(action.target, Target::Action(PluginAction::Finish));
	assert!(shown.iter().any(|item| item.group == "key" && item.text == "Ctrl+B Alt+F"));
	assert!(filtered(all(), "").iter().filter(|item| item.group == "key").count() >= 20);
}

#[test]
fn enter_goes_to_the_picked_item_up_and_down_move_and_typing_starts_at_the_top_0737() {
	let mut jump = Jump::default();
	let shown = filtered(all(), "");
	assert_eq!(jump.key(&key(KeyCode::Down), &shown), Outcome::Stay);
	assert_eq!(jump.picked, 1);
	assert_eq!(jump.key(&key(KeyCode::Enter), &shown), Outcome::Go(Target::Pane("p2".to_owned())));
	assert_eq!(jump.key(&key(KeyCode::Up), &shown), Outcome::Stay);
	assert_eq!(jump.key(&key(KeyCode::Up), &shown), Outcome::Stay);
	assert_eq!(jump.picked, 0);
	jump.picked = 3;
	assert_eq!(jump.key(&key(KeyCode::Char('a')), &shown), Outcome::Stay);
	assert_eq!((jump.typed.as_str(), jump.picked), ("a", 0));
	assert_eq!(jump.key(&key(KeyCode::Backspace), &shown), Outcome::Stay);
	assert_eq!(jump.typed, "");
}

#[test]
fn down_stops_at_the_last_line_and_enter_on_a_key_or_nothing_just_closes_0737() {
	let mut jump = Jump::default();
	let shown = filtered(all(), "Dock: Esc");
	for _ in 0..5 {
		jump.key(&key(KeyCode::Down), &shown);
	}
	assert_eq!(jump.picked, shown.len() - 1);
	assert_eq!(shown[jump.picked].group, "key");
	assert_eq!(jump.key(&key(KeyCode::Enter), &shown), Outcome::Close);
	assert_eq!(Jump::default().key(&key(KeyCode::Enter), &[]), Outcome::Close);
}

#[test]
fn esc_closes_and_a_chord_with_alt_or_ctrl_is_not_typed_0737() {
	let mut jump = Jump::default();
	assert_eq!(jump.key(&key(KeyCode::Esc), &[]), Outcome::Close);
	let alt = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT);
	assert_eq!(jump.key(&alt, &[]), Outcome::Stay);
	assert_eq!(jump.typed, "");
}

#[test]
fn the_box_draws_the_typed_words_the_picked_line_and_its_hint_in_the_question_boxs_place_0737() {
	let area = Rect { x: 0, y: 0, width: 100, height: 40 };
	let jump = Jump { typed: "login".to_owned(), ..Jump::default() };
	let shown = filtered(all(), &jump.typed);
	let mut buffer = Buffer::empty(area);
	jump.draw(&mut buffer, area, &shown);
	let text: String = (0..area.height)
		.map(|y| (0..area.width).map(|x| buffer[(x, y)].symbol().to_owned()).collect::<String>() + "\n")
		.collect();
	assert!(text.contains(" Jump to "), "{text}");
	assert!(text.contains("› login▏"), "{text}");
	assert!(text.contains("› acme-api · login"), "{text}");
	assert!(text.contains("↑↓ pick · Enter goes · Esc closes"), "{text}");
	let none = Jump { typed: "zzzz".to_owned(), picked: 0 };
	let mut buffer = Buffer::empty(area);
	none.draw(&mut buffer, area, &[]);
	let text: String = (0..area.height)
		.flat_map(|y| (0..area.width).map(move |x| (x, y)))
		.map(|(x, y)| buffer[(x, y)].symbol().to_owned())
		.collect();
	assert!(text.contains("Nothing matches."));
}
