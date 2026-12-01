//! The one set of motion tokens (0713, 0732): the curve and the two durations every moving thing uses, in the iced
//! windows and in the terminal surfaces alike, and the one switch that reduces motion. Nothing else in the frontier
//! names a duration of motion.

use std::time::Duration;

#[cfg(test)]
#[path = "motion_tokens_tests.rs"]
mod tests;

/// `fast`, the first token (0713): what appears in place, a node's fade and rise, a disclosure opening, a terminal row
/// changing state, the question box and a chosen tab's label.
pub const FAST: Duration = Duration::from_millis(180);
/// `base`, the second token (0713): what travels or swaps, an edge drawing itself, the Before / After switch and a new
/// NEEDS YOU row sweeping in.
pub const BASE: Duration = Duration::from_millis(220);

/// The curve's control points, `cubic-bezier(0.23, 1, 0.32, 1)`: `(x1, y1, x2, y2)`.
pub const CURVE: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);

/// One point of a cubic Bézier through (0,0), `(p1, ·)`, `(p2, ·)` and (1,1) on one axis.
fn bezier(p1: f32, p2: f32, t: f32) -> f32 {
	let u = 1.0 - t;
	3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
}

/// The one curve: progress `x` in 0..=1 to eased progress.
pub fn ease(x: f32) -> f32 {
	if x <= 0.0 {
		return 0.0;
	}
	if x >= 1.0 {
		return 1.0;
	}
	let (x1, y1, x2, y2) = CURVE;
	// The curve's x is monotonic in t: bisection finds the t whose x is `x`.
	let (mut low, mut high) = (0.0_f32, 1.0_f32);
	for _ in 0..24 {
		let mid = f32::midpoint(low, high);
		if bezier(x1, x2, mid) < x {
			low = mid;
		} else {
			high = mid;
		}
	}
	bezier(y1, y2, f32::midpoint(low, high))
}

/// Whether he asked for less motion: `JOCASTA_REDUCED_MOTION=1` (iced and a terminal expose no desktop setting for it).
/// The windows keep the fade and drop what travels; the terminal drops all four effects.
pub fn reduced() -> bool {
	crate::shared::env::var("JOCASTA_REDUCED_MOTION").is_some_and(|value| value.trim() == "1")
}
