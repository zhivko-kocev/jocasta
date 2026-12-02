//! The freeze's decision (0743): a thread is frozen only with `threads.idle: freeze`, a live scope and swap.

use super::{Rest, rest_for};
use crate::shared::settings::ThreadIdle;

#[test]
fn a_thread_is_frozen_only_with_the_setting_a_live_scope_and_swap_and_sleeps_otherwise_0743() {
	let scope = || Some("/user.slice/jocasta-t1.scope".to_owned());
	assert_eq!(rest_for(ThreadIdle::Freeze, scope(), true), Rest::Freeze("/user.slice/jocasta-t1.scope".to_owned()));
	for (idle, group, swap) in [
		(ThreadIdle::Sleep, scope(), true),
		(ThreadIdle::Freeze, None, true),
		(ThreadIdle::Freeze, scope(), false),
		(ThreadIdle::Sleep, None, false),
	] {
		assert_eq!(rest_for(idle, group.clone(), swap), Rest::Sleep, "{idle:?} {group:?} swap {swap}");
	}
}
