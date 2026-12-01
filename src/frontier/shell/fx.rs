//! Terminal motion (0732): four effects on `tachyonfx`, on the tokens of `motion_tokens.rs` and no others. A row (the
//! dock's or the sidebar's) whose state changed fades its foreground from the state's colour over `FAST`; the
//! question box fades in over `FAST`; a new NEEDS YOU row sweeps in from the left over `BASE`; a newly chosen tab's
//! label fades in over `FAST`. Every one runs on `Interpolation::QuintOut`.
//!
//! The model only watches what each frame shows: what it saw first starts nothing (the shell opening is not a
//! change), and `JOCASTA_REDUCED_MOTION=1` starts nothing at all. The event loop ticks every [`FRAME`] only while an
//! effect runs, so an idle shell costs what it did.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use tachyonfx::{Effect, EffectTimer, Interpolation, Motion, fx};

use crate::frontier::motion_tokens::{self, BASE, FAST};
use crate::frontier::tui::palette;

/// The tick while an effect runs: about 60 frames a second.
pub const FRAME: Duration = Duration::from_millis(16);
/// How wide the sweep's soft edge is, in columns.
const SWEEP_EDGE: u16 = 8;
/// The longest step one frame hands an effect, so a stalled loop doesn't jump an effect to its end unseen.
const MAX_STEP_MS: u128 = 100;

/// A row the motion watches: which row it is, its state, that state's colour and where it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Watched {
	pub id: String,
	pub state: String,
	pub colour: Color,
	/// A NEEDS YOU row: a new one sweeps in.
	pub needs_you: bool,
	pub area: Rect,
}

/// What a surface's rows did since the frame before.
#[derive(Default)]
struct Watch {
	known: HashMap<String, String>,
	primed: bool,
}

impl Watch {
	/// The rows of `rows` whose state differs from the last look, and the NEEDS YOU rows that weren't there. The first
	/// look at a surface only learns. A look at no rows keeps what was known: an unloaded surface isn't one that emptied.
	fn look<'a>(&mut self, rows: &'a [Watched]) -> (Vec<&'a Watched>, Vec<&'a Watched>) {
		if rows.is_empty() {
			return (Vec::new(), Vec::new());
		}
		let (mut changed, mut added) = (Vec::new(), Vec::new());
		if self.primed {
			for row in rows {
				match self.known.get(&row.id) {
					Some(state) if *state != row.state => changed.push(row),
					Some(_) => {}
					None if row.needs_you => added.push(row),
					None => {}
				}
			}
		}
		self.known = rows.iter().map(|row| (row.id.clone(), row.state.clone())).collect();
		self.primed = true;
		(changed, added)
	}
}

/// Which layer of the frame an effect paints on: the surfaces, or what is laid over them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
	Surface,
	Over,
}

struct Running {
	effect: Effect,
	layer: Layer,
}

/// The shell's motion: what it watched and the effects running.
#[derive(Default)]
pub struct Fx {
	reduced: bool,
	sidebar: Watch,
	dock: Watch,
	question: Option<String>,
	tab: Option<String>,
	running: Vec<Running>,
	last: Option<Instant>,
	step: Duration,
}

/// `length` on the one curve family's strong ease-out.
fn timer(length: Duration) -> EffectTimer {
	EffectTimer::from_ms(u32::try_from(length.as_millis()).unwrap_or(u32::MAX), Interpolation::QuintOut)
}

impl Fx {
	/// Motion as he set it: none at all under `JOCASTA_REDUCED_MOTION=1`.
	pub fn new() -> Self {
		Self { reduced: motion_tokens::reduced(), ..Self::default() }
	}

	fn start(&mut self, mut effect: Effect, area: Rect, layer: Layer) {
		if self.reduced || area.is_empty() {
			return;
		}
		effect.set_area(area);
		self.running.push(Running { effect, layer });
	}

	/// A surface's rows this frame: a changed state fades, a new NEEDS YOU row sweeps in.
	pub fn watch_dock(&mut self, rows: &[Watched]) {
		let (changed, added) = self.dock.look(rows);
		self.begin(&changed, &added);
	}

	/// The sidebar's rows this frame: a changed state fades.
	pub fn watch_sidebar(&mut self, rows: &[Watched]) {
		let (changed, added) = self.sidebar.look(rows);
		self.begin(&changed, &added);
	}

	fn begin(&mut self, changed: &[&Watched], added: &[&Watched]) {
		for row in changed {
			self.start(fx::fade_from_fg(row.colour, timer(FAST)), row.area, Layer::Surface);
		}
		for row in added {
			self.start(
				fx::sweep_in(Motion::LeftToRight, SWEEP_EDGE, 0, palette().bg0, timer(BASE)),
				row.area,
				Layer::Surface,
			);
		}
	}

	/// The question on screen this frame (its code and box), if any: one that wasn't there fades in.
	pub fn watch_question(&mut self, question: Option<(&str, Rect)>) {
		let Some((code, area)) = question else {
			self.question = None;
			return;
		};
		if self.question.as_deref() != Some(code) {
			self.question = Some(code.to_owned());
			let ground = palette().bg0;
			self.start(fx::fade_from(ground, ground, timer(FAST)), area, Layer::Over);
		}
	}

	/// The front tab this frame, with its label's box: a tab other than the one before fades its label in. The first
	/// look only learns it.
	pub fn watch_tab(&mut self, pane_id: &str, label: Rect, ground: Color) {
		match self.tab.as_deref() {
			Some(seen) if seen == pane_id => {}
			Some(_) => self.start(fx::fade_from_fg(ground, timer(FAST)), label, Layer::Surface),
			None => {}
		}
		self.tab = Some(pane_id.to_owned());
	}

	/// Starts a frame at `now`: how long the effects advance.
	pub fn begin_frame(&mut self, now: Instant) {
		let since = self.last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
		self.step = Duration::from_millis(u64::try_from(since.as_millis().min(MAX_STEP_MS)).unwrap_or(0));
		self.last = Some(now);
	}

	/// Paints the effects of `layer` into `buf`, each advanced by the frame's step.
	pub fn paint(&mut self, buf: &mut Buffer, layer: Layer) {
		let step = tachyonfx::Duration::from_millis(u32::try_from(self.step.as_millis()).unwrap_or(0));
		let area = buf.area;
		for running in self.running.iter_mut().filter(|running| running.layer == layer) {
			running.effect.process(step, buf, area);
		}
	}

	/// Ends the frame: finished effects go, and with none left the next one starts from a zero step.
	pub fn end_frame(&mut self) {
		self.running.retain(|running| running.effect.running());
		if self.running.is_empty() {
			self.last = None;
		}
	}

	/// Whether an effect is running: the loop then ticks every [`FRAME`].
	pub fn active(&self) -> bool {
		!self.running.is_empty()
	}

	/// How long the loop waits when it would otherwise wait `idle`, `since_frame` after the last frame: the rest of a
	/// frame while an effect runs, `idle` otherwise.
	pub fn wait(&self, idle: Duration, since_frame: Duration) -> Duration {
		if self.active() { idle.min(FRAME.saturating_sub(since_frame)) } else { idle }
	}

	/// Whether the next frame of the running effects is due, `since_frame` after the last.
	pub fn due(&self, since_frame: Duration) -> bool {
		self.active() && since_frame >= FRAME
	}
}

#[cfg(test)]
#[path = "fx_tests.rs"]
mod tests;
