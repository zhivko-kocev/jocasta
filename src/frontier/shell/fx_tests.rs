//! Tests of the terminal motion's model (0732): what starts an effect, what doesn't, and how long it runs.

use super::*;

fn row(id: &str, state: &str, needs_you: bool) -> Watched {
	Watched {
		id: id.to_owned(),
		state: state.to_owned(),
		colour: Color::Rgb(255, 0, 0),
		needs_you,
		area: Rect { x: 1, y: 2, width: 20, height: 1 },
	}
}

fn box_at() -> Rect {
	Rect { x: 4, y: 4, width: 30, height: 6 }
}

/// Runs frames `step` apart from `start` until no effect runs or `limit` frames passed; the frames it took.
fn run(fx: &mut Fx, start: Instant, step: Duration, limit: u32) -> u32 {
	let mut buf = Buffer::empty(Rect { x: 0, y: 0, width: 40, height: 12 });
	for frame in 0..limit {
		fx.begin_frame(start + step * frame);
		fx.paint(&mut buf, Layer::Surface);
		fx.paint(&mut buf, Layer::Over);
		fx.end_frame();
		if !fx.active() {
			return frame + 1;
		}
	}
	limit
}

#[test]
fn the_first_look_at_a_surface_starts_nothing_and_an_unchanged_row_starts_nothing() {
	let mut fx = Fx::default();
	let rows = [row("underway:a", "working", false), row("needs:b", "Blocked", true)];
	fx.watch_dock(&rows);
	fx.watch_dock(&rows);
	assert!(!fx.active());
	fx.watch_sidebar(&[row("tab:a", "●", false)]);
	fx.watch_sidebar(&[row("tab:a", "●", false)]);
	assert!(!fx.active());
}

#[test]
fn a_row_whose_state_changed_fades_and_a_new_needs_you_row_sweeps_in_and_nothing_else_starts() {
	let mut fx = Fx::default();
	fx.watch_dock(&[row("underway:a", "working", false), row("needs:b", "Blocked", true)]);
	// A state change, in the dock and in the sidebar.
	fx.watch_dock(&[row("underway:a", "idle", false), row("needs:b", "Blocked", true)]);
	assert_eq!(fx.running.len(), 1);
	fx.watch_sidebar(&[row("tab:a", "●", false)]);
	fx.watch_sidebar(&[row("tab:a", "✓", false)]);
	assert_eq!(fx.running.len(), 2);
	// A new NEEDS YOU row sweeps in; a new underway row starts nothing.
	fx.watch_dock(&[row("underway:a", "idle", false), row("needs:b", "Blocked", true), row("needs:c", "Review", true)]);
	assert_eq!(fx.running.len(), 3);
	fx.watch_dock(&[
		row("underway:a", "idle", false),
		row("needs:b", "Blocked", true),
		row("needs:c", "Review", true),
		row("underway:d", "working", false),
	]);
	assert_eq!(fx.running.len(), 3);
	// A row that left starts nothing, and a look at no rows (a dock not loaded yet) forgets nothing.
	fx.watch_dock(&[]);
	fx.watch_dock(&[row("underway:a", "idle", false), row("needs:b", "Blocked", true)]);
	assert_eq!(fx.running.len(), 3);
}

#[test]
fn the_question_fades_in_once_when_it_appears_and_again_for_the_next_one() {
	let mut fx = Fx::default();
	fx.watch_question(None);
	assert!(!fx.active());
	fx.watch_question(Some(("q1", box_at())));
	fx.watch_question(Some(("q1", box_at())));
	assert_eq!(fx.running.len(), 1);
	assert_eq!(fx.running[0].layer, Layer::Over);
	fx.watch_question(None);
	fx.watch_question(Some(("q2", box_at())));
	assert_eq!(fx.running.len(), 2);
}

#[test]
fn a_newly_chosen_tab_fades_its_label_in_and_the_first_tab_and_the_same_tab_start_nothing() {
	let mut fx = Fx::default();
	let label = Rect { x: 3, y: 1, width: 20, height: 1 };
	fx.watch_tab("a", label, Color::Black);
	fx.watch_tab("a", label, Color::Black);
	assert!(!fx.active());
	fx.watch_tab("b", label, Color::Black);
	assert_eq!(fx.running.len(), 1);
	fx.watch_tab("b", label, Color::Black);
	assert_eq!(fx.running.len(), 1);
}

#[test]
fn reduced_motion_starts_none_of_the_four() {
	let mut fx = Fx { reduced: true, ..Fx::default() };
	fx.watch_dock(&[row("needs:b", "Blocked", true)]);
	fx.watch_dock(&[row("needs:b", "Review", true), row("needs:c", "Review", true)]);
	fx.watch_sidebar(&[row("tab:a", "●", false)]);
	fx.watch_sidebar(&[row("tab:a", "✓", false)]);
	fx.watch_question(Some(("q", box_at())));
	fx.watch_tab("a", box_at(), Color::Black);
	fx.watch_tab("b", box_at(), Color::Black);
	assert!(!fx.active());
	assert_eq!(fx.wait(Duration::from_secs(1), Duration::ZERO), Duration::from_secs(1));
}

#[test]
fn the_reduced_motion_switch_is_the_windows_own() {
	assert_eq!(Fx::new().reduced, motion_tokens::reduced());
}

#[test]
fn the_tick_is_16_ms_only_while_an_effect_runs() {
	let mut fx = Fx::default();
	let idle = Duration::from_secs(1);
	assert_eq!(FRAME, Duration::from_millis(16));
	assert_eq!(fx.wait(idle, Duration::ZERO), idle);
	assert!(!fx.due(Duration::from_secs(5)));
	fx.watch_question(Some(("q", box_at())));
	assert_eq!(fx.wait(idle, Duration::ZERO), FRAME);
	assert_eq!(fx.wait(idle, Duration::from_millis(10)), Duration::from_millis(6));
	assert_eq!(fx.wait(Duration::from_millis(5), Duration::ZERO), Duration::from_millis(5));
	assert!(!fx.due(Duration::from_millis(15)) && fx.due(FRAME));
	run(&mut fx, Instant::now(), FRAME, 100);
	assert_eq!(fx.wait(idle, Duration::ZERO), idle);
}

#[test]
fn the_fades_last_fast_and_the_sweep_lasts_base_from_the_shared_tokens() {
	let start = Instant::now();
	let ms = Duration::from_millis(1);
	for (name, begin) in [("a fade", 0), ("the sweep", 1)] {
		let mut fx = Fx::default();
		if begin == 0 {
			fx.watch_dock(&[row("underway:a", "working", false)]);
			fx.watch_dock(&[row("underway:a", "idle", false)]);
		} else {
			fx.watch_dock(&[row("needs:a", "Blocked", true)]);
			fx.watch_dock(&[row("needs:a", "Blocked", true), row("needs:b", "Blocked", true)]);
		}
		assert!(fx.active(), "{name}");
		let token = if begin == 0 { FAST } else { BASE };
		let mut buf = Buffer::empty(Rect { x: 0, y: 0, width: 40, height: 12 });
		// Frames 50 ms apart, up to 10 ms short of the token, then past it.
		let mut at = Duration::ZERO;
		while at + Duration::from_millis(50) < token - ms * 10 {
			fx.begin_frame(start + at);
			fx.paint(&mut buf, Layer::Surface);
			fx.end_frame();
			at += Duration::from_millis(50);
		}
		fx.begin_frame(start + token - ms * 10);
		fx.paint(&mut buf, Layer::Surface);
		fx.end_frame();
		assert!(fx.active(), "{name} still runs just before its token");
		fx.begin_frame(start + token + ms * 10);
		fx.paint(&mut buf, Layer::Surface);
		fx.end_frame();
		assert!(!fx.active(), "{name} has ended after its token");
	}
}

#[test]
fn a_fade_paints_the_states_colour_first_and_the_cells_own_after() {
	let mut fx = Fx::default();
	fx.watch_dock(&[row("underway:a", "working", false)]);
	fx.watch_dock(&[row("underway:a", "idle", false)]);
	let own = Color::Rgb(10, 200, 30);
	let start = Instant::now();
	// Each frame is drawn afresh, as the shell's are, before the effect paints over it.
	let frame = |fx: &mut Fx, at: Duration| {
		let mut buf = Buffer::empty(Rect { x: 0, y: 0, width: 40, height: 12 });
		buf.set_string(1, 2, "text", ratatui::style::Style::new().fg(own));
		fx.begin_frame(start + at);
		fx.paint(&mut buf, Layer::Surface);
		fx.end_frame();
		buf[(1, 2)].fg
	};
	assert_eq!(frame(&mut fx, Duration::ZERO), Color::Rgb(255, 0, 0));
	let mut last = Color::Reset;
	for step in 1..40 {
		last = frame(&mut fx, FRAME * step);
	}
	assert!(!fx.active());
	assert_eq!(last, own);
}

#[test]
fn a_frame_after_a_long_stall_advances_an_effect_by_at_most_100_ms() {
	let mut fx = Fx::default();
	fx.watch_question(Some(("q", box_at())));
	let start = Instant::now();
	let mut buf = Buffer::empty(Rect { x: 0, y: 0, width: 40, height: 12 });
	fx.begin_frame(start);
	fx.paint(&mut buf, Layer::Over);
	fx.begin_frame(start + Duration::from_secs(30));
	fx.paint(&mut buf, Layer::Over);
	fx.end_frame();
	assert!(fx.active());
}
