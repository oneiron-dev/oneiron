//! cdt-6: a machine that carries only part of a world. A body's delete of a row in that part travels to it: the
//! delete mark sits at the whole world of its row, and it is sent to (`behind`, `Carriage::admits_world`) and taken
//! by (`receive::may_carry`) any machine whose carriage holds a place in that world. The row is gone on both machines,
//! and the machine that carries the part sends nothing back that the deleter refuses.

use crate::behind::units_for_peer;
use crate::delete_order_tests::{act, delete, exchange, text};
use crate::holding::Carriage;
use crate::receive::Outcome;
use crate::tests::{Copy, NOTE, Vault, id, mid, note_key, world};
use core_rows::scope::{Axis, Place};
use core_rows::store::{Batch, Draft};

#[test]
fn a_delete_reaches_a_machine_that_carries_only_the_rows_part_of_its_world_and_no_copy_comes_back() {
    let part = Place { facet: Axis::One(id("work")), ..world("w1") };
    let mut v = Vault::of(&["a", "c"]);
    v.carries.insert(mid("c"), Carriage::at(&[part]));
    let (mut a, mut c) = (Copy::new("a", true, false), Copy::new("c", true, false));
    act(&mut a, 10, Batch::new().put(Draft::of(note_key("n1"), NOTE, part, &"a note in one facet".to_string())));
    exchange(&v, &a, &mut c);
    assert_eq!(text(&c).as_deref(), Some("a note in one facet"), "the machine that carries the facet holds the note");
    let gone = delete(&a, &note_key("n1"));
    act(&mut a, 20, gone);
    exchange(&v, &a, &mut c);
    assert_eq!((text(&a), text(&c)), (None, None), "the mark at the whole world reached the machine that carries a part of it");
    for unit in units_for_peer(&c.view(), &v.machines, &v.full(a.me), None) {
        let taken = a.take(&v, c.me, &unit).map(|(outcome, _)| outcome);
        assert!(matches!(taken, Ok(Outcome::Applied | Outcome::Unchanged)), "the deleter refuses nothing the other machine sends: {taken:?}");
    }
    assert_eq!(text(&a), None);
}
