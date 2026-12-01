use super::*;

#[test]
fn the_curve_starts_fast_and_ends_at_its_ends() {
	assert_eq!((ease(-1.0), ease(0.0), ease(1.0), ease(2.0)), (0.0, 0.0, 1.0, 1.0));
	// A strong ease-out: well past half way at a quarter of the time, and never back.
	assert!(ease(0.25) > 0.6, "{}", ease(0.25));
	let mut last = 0.0;
	for step in 1..=100 {
		let now = ease(step as f32 / 100.0);
		assert!(now >= last, "the curve went back at {step}");
		last = now;
	}
}

#[test]
fn the_two_tokens_are_180_and_220_ms_within_decision_15s_300() {
	assert_eq!((FAST.as_millis(), BASE.as_millis()), (180, 220));
	assert_eq!(CURVE, (0.23, 1.0, 0.32, 1.0));
}
