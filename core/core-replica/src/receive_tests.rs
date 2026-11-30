//! The arriving unit set aside (old quarantine): kept whole, and kept once.

use crate::receive::{Outcome, set_aside_rows};
use crate::Carriage;
use crate::path::{MemoryPort, Port};
use crate::tests::{Copy, Vault, mid, note_key, note_unit, world};
use crate::unit::Unit;
use core_rows::store::View;

/// Old FIX 2691: a unit that cannot be applied meets this copy at every pass. The first pass sets it
/// aside; a later one finds it standing and writes nothing (the row keeps its first stamp), so a
/// peer that keeps sending it grows nothing here.
#[test]
fn a_unit_set_aside_and_sent_again_is_kept_once_and_not_written_again() {
    let v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let Unit::Row(mut bad) = note_unit("a", 11, "n2", "y") else { unreachable!() };
    bad.row.body = postcard::to_allocvec(&"changed in transit".to_string()).unwrap();
    let bad = Unit::Row(bad);
    assert_eq!(b.take(&v, mid("a"), &bad).unwrap().0, Outcome::SetAside);
    let (key, _) = set_aside_rows(&b.view()).remove(0);
    let first = b.view().get(&key).expect("set aside").version();
    assert_eq!(b.take(&v, mid("a"), &bad).unwrap().0, Outcome::SetAside, "still set aside, never applied");
    assert_eq!(set_aside_rows(&b.view()).len(), 1);
    assert_eq!(b.view().get(&key).expect("still there").version(), first, "not written again");
    assert!(b.view().get(&note_key("n2")).is_none());
}

/// Old FIX 12789 and 5999 (the merge's documents; RP8, RP21): a unit is judged by the sender's
/// Grant as it stands when the unit arrives, however long it waited on the way; a narrowing that
/// landed first refuses what the Grant no longer admits, and nothing of it is written.
#[test]
fn a_unit_that_waited_on_the_way_is_judged_by_the_senders_grant_when_it_arrives() {
    let mut v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    let mut port = MemoryPort::new();
    let sent = note_unit("a", 11, "n1", "written while a's Grant reached w1");
    port.send(mid("a"), mid("b"), vec![crate::unit::encode(&sent)]).expect("on the way");
    v.carries.insert(mid("a"), Carriage::at(&[world("w2")]));
    let (from, bytes) = port.take(mid("b")).remove(0);
    let unit = crate::unit::decode(&bytes).expect("it arrives whole, after the narrowing");
    assert!(b.take(&v, from, &unit).is_err(), "refused by the Grant as it stands now");
    assert!(b.view().get(&note_key("n1")).is_none());
    v.carries.insert(mid("a"), Carriage::whole_vault());
    assert_eq!(b.take(&v, mid("a"), &unit).unwrap().0, Outcome::Applied, "the same unit, under a Grant that admits it");
}
