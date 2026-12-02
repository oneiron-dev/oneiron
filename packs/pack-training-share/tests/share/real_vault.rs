//! What every pack owes (the guide, part 6), in a real, rooted vault opened by the base host.

use crate::harness::*;
use pack_training_share::declaration::defaults::LOOK_MS;
use pack_training_share::forms::Status;
use pack_training_share::{STATUS_LINE, verbs, words};

/// Installed with the core's own verb and one tick, with no step by hand, and used: its first job runs once and
/// assembles nothing while `share.on` is off; the status says it is off.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut vault = vault();
    let report = vault.tick_after(LOOK_MS);
    assert_eq!(job_words(&report).len(), 1, "the installed pack's job ran once: {report:?}");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let status: Status = vault.owner(verbs::STATUS, &(), home());
    assert_eq!(status, Status { on: false, line: None, member_may_leave: false, set_by: vec![] });
    assert_eq!(pack_rows(&mut vault), 0, "off, nothing is assembled");
}

/// Close, reopen and tick: the same result, once. With `share.on` on and no filter there, the tick before the close
/// and the tick after the reopen each run the job ONCE, and each receipt ends in `share.withheld_no_filter`; no row
/// of the pack is written by either.
#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = vault();
    owner_turns_it_on(&mut vault);
    let before = vault.tick_after(LOOK_MS);
    assert_eq!(pack_rows(&mut vault), 0);
    vault.close();
    vault.reopen();
    let after = vault.tick_after(LOOK_MS);
    for report in [&before, &after] {
        assert_eq!(job_words(report), vec![Some(words::WITHHELD_NO_FILTER)], "{report:?}");
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    let status: Status = vault.owner(verbs::STATUS, &(), home());
    assert_eq!((status.on, status.line.as_deref()), (true, Some(STATUS_LINE)));
    assert_eq!(pack_rows(&mut vault), 0, "no batch was made by the reopen or by a tick after it");
}
