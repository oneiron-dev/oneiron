//! What every pack owes (the guide, part 6), in a real, rooted vault opened by the base host.

use crate::harness::*;
use pack_training_share::declaration::defaults::EVERY_MS;
use pack_training_share::forms::Status;
use pack_training_share::{STATUS_LINE, verbs};

/// Installed with the core's own verb and one tick, with no step by hand, and used: its first job runs and
/// assembles nothing while `share.on` is off; the status says it is off.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut vault = vault();
    vault.tick_after(EVERY_MS);
    let status: Status = vault.owner(verbs::STATUS, &(), home());
    assert_eq!(status, Status { on: false, line: None, member_may_leave: false });
    assert_eq!(pack_rows(&mut vault), 0, "off, nothing is assembled");
}

/// Close, reopen and tick: the same result, once. With `share.on` on and no filter there, a tick assembles
/// nothing before the close and nothing after the reopen.
#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = vault();
    owner_turns_it_on(&mut vault);
    vault.tick_after(EVERY_MS);
    assert_eq!(pack_rows(&mut vault), 0);
    vault.close();
    vault.reopen();
    vault.tick_after(EVERY_MS);
    let status: Status = vault.owner(verbs::STATUS, &(), home());
    assert_eq!((status.on, status.line.as_deref()), (true, Some(STATUS_LINE)));
    assert_eq!(pack_rows(&mut vault), 0, "no batch was made by the reopen or by a tick after it");
}

/// A second reader who must not see does not see: a member in the same place holds `share.status` and not the
/// preview; in another place he is given nothing of the pack.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    use pack_training_share::forms::BatchRef;
    let mut vault = vault();
    let mia = vault.let_in("Mia", Some(home()));
    let batch = BatchRef { batch: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("share.gate_test"), &[b"a batch"]) };
    assert_eq!(refused(vault.call_as(&mia.key, verbs::PREVIEW, &batch, home())).word, core_grant::words::MISSING_POWER);
    assert_eq!(refused(vault.call_as(&mia.key, verbs::STATUS, &(), elsewhere())).word, core_grant::words::MISSING_POWER, "another place: not his");
    let status: Status = decode(&done(vault.call_as(&mia.key, verbs::STATUS, &(), home()), &verbs::STATUS).0);
    assert!(!status.on);
}
