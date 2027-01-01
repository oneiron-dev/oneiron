//! An approved archive keeps the writer's stamp, so even a delete still in transit beats the restore.

use crate::copies::{BringIn, approve_retained, bring_in};
use crate::delete_order_tests::{act, delete, put, text};
use crate::tests::{Copy, Owner, Vault, exchange, id, note_key};
use core_rows::scope::Moment;
use core_rows::store::View;
use std::collections::BTreeSet;

#[test]
fn a_backup_that_predates_a_delete_approved_on_a_third_machine_is_gone_on_both_when_the_row_arrives_first() {
    let v = Vault::of(&["a", "c"]);
    let mut a = Copy::new("a", true, false);
    act(&mut a, 10, put("a note"));
    let (archive, _) = Owner::new("someone").export(&a, &a.declared_kinds(), 12);
    let gone = delete(&a, &note_key("n1"));
    act(&mut a, 20, gone);
    assert!(text(&a).is_none());

    let mut c = Copy::new("c", true, false);
    let ckinds = c.declared_kinds();
    let brought = bring_in(&c.view(), &archive, &BringIn { kinds: &ckinds, owner_keys: &BTreeSet::new(), now: Moment(30), by: id("owner") })
        .expect("someone else's archive is retained");
    c.write(30, brought.batch());
    let approved = approve_retained(&c.view(), brought.report.brought_back, &ckinds).expect("the owner approves");
    c.handle.apply(approved.into_change(&c.stamp(31))).expect("the approval applies");
    let held = c.view().get(&note_key("n1")).expect("the note comes into force on C");
    assert_eq!(held.stamp.when, Moment(10), "it keeps the stamp it had in the archive, the one it was judged by");
    exchange(&v, &c, &mut a);
    assert!(text(&a).is_none(), "A refuses the old row: its mark keeps it out by its stamp");
    exchange(&v, &a, &mut c);
    exchange(&v, &c, &mut a);
    assert_eq!((text(&a), text(&c)), (None, None), "gone on both, and no exchange brings it back");
}
