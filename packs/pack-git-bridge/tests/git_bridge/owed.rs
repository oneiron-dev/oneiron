//! What every pack owes (the guide, part 6) beyond the gate's sentences: installed and used with no step by hand is
//! every test's set-up; the second reader is sentence 5's test. Here: close, reopen and tick; and the erase.

use crate::*;

/// No ref can stand in this build (G3, G32): the origin and the empty refs read the same after a close and ticks.
#[test]
fn close_reopen_and_tick_give_the_same_origin_and_refs_once() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let before = seen(&mut vault, repository);
    assert!(before.origin.is_some());
    vault.reopen();
    vault.ticks(2);
    assert_eq!(seen(&mut vault, repository), before);
}
