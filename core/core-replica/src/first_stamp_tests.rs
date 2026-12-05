//! A row a copy brings back keeps the stamp it had in the copy (need ART-N5): an owner's approval of retained rows
//! lands each row under the stamp it was judged by (`Approved::into_change`), so a backup that predates a body's
//! delete, brought back on a machine the delete's mark has not reached, does not outlive the mark: whichever of the
//! two arrives first, the row is gone on every machine.

use crate::copies::{BringIn, Fullness, NoOpenForms, TakeOut, approve_retained, bring_in, take_out};
use crate::delete_order_tests::{act, delete, exchange, put, text};
use crate::tests::{Copy, Vault, id, note_key};
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, View};
use core_secret::Keystore;
use std::collections::BTreeSet;

fn kinds_of(c: &Copy) -> Vec<KindDecl> {
    c.kinds.iter().map(|d| d.what.clone()).collect()
}

/// A writes the note at 10 and someone takes an archive of A at 12; A's body deletes the note at 20. C, a third
/// machine that never held the note and has not met the delete, brings the archive in (retained: someone else's)
/// and its owner approves it at 31. Gives the three machines' vault, A and C.
fn a_backup_older_than_the_delete_approved_on_a_third_machine() -> (Vault, Copy, Copy) {
    let v = Vault::of(&["a", "c"]);
    let mut a = Copy::new("a", true, false);
    act(&mut a, 10, put("a note"));
    let mut ks = Keystore::in_memory();
    let someone = ks.generate();
    let kinds = kinds_of(&a);
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(12),
        by: id("someone"),
    };
    let (archive, _) = take_out(&a.view(), &out, &ks, &someone).expect("an export");
    let gone = delete(&a, &note_key("n1"));
    act(&mut a, 20, gone);
    assert!(text(&a).is_none());

    let mut c = Copy::new("c", true, false);
    let ckinds = kinds_of(&c);
    let brought = bring_in(&c.view(), &archive, &BringIn { kinds: &ckinds, owner_keys: &BTreeSet::new(), now: Moment(30), by: id("owner") })
        .expect("someone else's archive is retained");
    c.write(30, brought.batch());
    let approved = approve_retained(&c.view(), brought.report.brought_back, &ckinds).expect("the owner approves");
    c.handle.apply(approved.into_change(&c.stamp(31))).expect("the approval applies");
    let held = c.view().get(&note_key("n1")).expect("the note comes into force on C");
    assert_eq!(held.stamp.when, Moment(10), "it keeps the stamp it had in the archive, the one it was judged by");
    (v, a, c)
}

#[test]
fn a_backup_that_predates_a_delete_approved_on_a_third_machine_is_gone_on_both_when_the_mark_arrives_first() {
    let (v, a, mut c) = a_backup_older_than_the_delete_approved_on_a_third_machine();
    let mut a = a;
    exchange(&v, &a, &mut c);
    exchange(&v, &c, &mut a);
    assert_eq!((text(&a), text(&c)), (None, None), "the delete's mark takes the approved row on C, and A takes nothing back");
}

#[test]
fn a_backup_that_predates_a_delete_approved_on_a_third_machine_is_gone_on_both_when_the_row_arrives_first() {
    let (v, mut a, mut c) = a_backup_older_than_the_delete_approved_on_a_third_machine();
    exchange(&v, &c, &mut a);
    assert!(text(&a).is_none(), "A refuses the old row: its mark keeps it out by its stamp");
    exchange(&v, &a, &mut c);
    exchange(&v, &c, &mut a);
    assert_eq!((text(&a), text(&c)), (None, None), "gone on both, and no exchange brings it back");
}
