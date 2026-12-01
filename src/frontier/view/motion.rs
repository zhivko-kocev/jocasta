//! The brief windows' motion (0713, 0721): one curve and two durations for everything that moves, the first-open
//! entrance of a flow, and a system's Before / After switch (0710). The entrance is a pure function of the time since
//! the window opened, so a press never replays it; the switch and the disclosures move only when he presses them.

use std::time::Duration;

use crate::frontier::brief::model::Mark;
use crate::frontier::motion_tokens::{self, BASE, FAST, ease};

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;

/// `base` in milliseconds.
pub const BASE_MS: f32 = BASE.as_millis() as f32;
/// `fast` in milliseconds.
pub const REVEAL_MS: f32 = FAST.as_millis() as f32;
/// How much later each layer's nodes start.
pub const STAGGER_MS: f32 = 25.0;
/// Layers past this one start with it.
pub const STAGGER_LAYERS: usize = 5;
/// When the edges start drawing.
pub const EDGE_DELAY_MS: f32 = 80.0;
/// How far a node rises while it fades in.
pub const RISE_PX: f32 = 4.0;
/// When everything of the entrance has settled: the last staggered node's end (125 + 180 ms).
pub const SETTLED_MS: f32 = STAGGER_MS * STAGGER_LAYERS as f32 + REVEAL_MS;

/// How long a flow's Play shows each step before the next (a pace, not a motion: the highlight moves at once).
pub const STEP: Duration = Duration::from_millis(700);

/// The scale an added part grows from as it appears.
pub const APPEAR_SCALE: f32 = 0.96;

/// How present a system part marked `mark` is at `after` (0 Before shown, 1 After, between while switching): its
/// opacity and scale. An added part fades and grows in from 0.96, a removed one fades out, a kept one stays; reduced
/// motion keeps the fade only.
pub fn presence(mark: Mark, after: f32, motion: Motion) -> (f32, f32) {
	let grow = |shown: f32| match motion {
		Motion::Full => APPEAR_SCALE + (1.0 - APPEAR_SCALE) * shown,
		Motion::Reduced => 1.0,
	};
	match mark {
		Mark::Kept => (1.0, 1.0),
		Mark::Added => (after, grow(after)),
		Mark::Removed => (1.0 - after, 1.0),
	}
}

/// Eased progress of a step that starts at `start` ms and lasts `length` ms, `elapsed` ms after the window opened.
fn progress(elapsed: f32, start: f32, length: f32) -> f32 {
	ease(((elapsed - start) / length).clamp(0.0, 1.0))
}

/// How much the windows may move: all of it, or opacity only (he asked for less).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
	Full,
	Reduced,
}

/// How a node of `layer` looks `elapsed` ms after the first open: its opacity and how far below its place it still is.
/// Reduced motion keeps the fade and drops the rise.
pub fn node_at(elapsed: f32, layer: usize, motion: Motion) -> (f32, f32) {
	let start = STAGGER_MS * layer.min(STAGGER_LAYERS) as f32;
	let shown = progress(elapsed, start, REVEAL_MS);
	match motion {
		Motion::Full => (shown, RISE_PX * (1.0 - shown)),
		Motion::Reduced => (shown, 0.0),
	}
}

/// How the edges look `elapsed` ms after the first open: their opacity and the drawn share of their length. Reduced
/// motion fades them in whole instead of drawing them.
pub fn edges_at(elapsed: f32, motion: Motion) -> (f32, f32) {
	let shown = progress(elapsed, EDGE_DELAY_MS, BASE_MS);
	match motion {
		Motion::Full => (1.0, shown),
		Motion::Reduced => (shown, 1.0),
	}
}

/// Whether the entrance has settled `elapsed` ms after the first open.
pub fn settled(elapsed: f32) -> bool {
	elapsed >= SETTLED_MS.max(EDGE_DELAY_MS + BASE_MS)
}

/// How much he lets the windows move: `JOCASTA_REDUCED_MOTION=1` reduces it (iced exposes no desktop setting for it).
pub fn motion() -> Motion {
	if motion_tokens::reduced() { Motion::Reduced } else { Motion::Full }
}
