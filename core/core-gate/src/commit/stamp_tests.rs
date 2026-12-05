//! The stamp of EVERY commit is raised in the one commit function (need ART-N5, `core_replica::stamp_from`): a row a
//! tick or an open writes again under a key whose delete mark is ordered by stamps is stamped past the mark, so the
//! mark does not take it away on any machine, whatever the clock of the machine that writes it says.

use super::tests::{gate, note, plan, times};
use super::*;
use core_decls::grant::Holder;
use core_rows::scope::Moment;
use core_rows::store::{Batch, RowKey, View, Want};

/// A note written at 10 and deleted by a body at 50 through the commit door's `deletes_that_travel`: gives the key of
/// the note and the key of its delete mark, which is ordered by stamps.
fn deleted_at_50(g: &mut Gate) -> (RowKey, RowKey) {
    let first = note("a", "first");
    let key = first.key.clone();
    commit_at(g, plan("c1", ReceiptEnd::Applied, Batch::new().put(first)), times(10)).expect("the note lands");
    let gone = core_replica::deletes_that_travel(&g.store.snapshot(), &g.tables.kinds, Batch::new().delete(key.clone()), Moment(50)).expect("a plain delete passes");
    let mark = gone
        .wants
        .iter()
        .find_map(|w| match w {
            Want::Put(d) if d.key.table == core_replica::TABLE_DELETE_MARK => Some(d.key.clone()),
            _ => None,
        })
        .expect("the delete gets Replica's mark");
    commit_at(g, plan("c2", ReceiptEnd::Applied, gone), times(50)).expect("the delete lands");
    assert!(g.store.snapshot().get(&key).is_none(), "the note is gone here");
    (key, mark)
}

/// The note at `key` stands, stamped past the mark at `mark`, which no longer keeps it out.
fn stands_past_the_mark(g: &Gate, key: &RowKey, mark: &RowKey) {
    let view = g.store.snapshot();
    let row = view.get(key).expect("the note written again stands");
    let mark: core_replica::DeleteMark = view.get(mark).expect("the mark stays").read_in_form().expect("a delete mark reads");
    assert!(mark.by_stamp && mark.at == Moment(50), "the mark is ordered by stamps: {mark:?}");
    assert!(row.stamp.when > mark.at, "stamped past the mark, not at the clock's {:?}", row.stamp.when);
    assert!(!mark.keeps_out(&row.stamp), "the mark keeps the note written again out on no machine");
}

#[test]
fn a_ticks_commit_under_a_key_deleted_by_stamp_is_stamped_past_the_mark_with_a_clock_behind() {
    let mut g = gate();
    let (key, mark) = deleted_at_50(&mut g);
    // The core's own work writes the note again, its clock behind the moment of the delete (tick.rs, `land`).
    let again = crate::tick::CoreCommit::new(&g, Name::new("gate.trial_job"), b"again").batch(Batch::new().put(note("a", "again")));
    let done = crate::tick::land(&mut g, again, times(40)).expect("the tick's commit lands");
    stands_past_the_mark(&g, &key, &mark);
    assert_eq!(done.receipt.at, Moment(51), "the receipt says the moment the rows were stamped with");
}

#[test]
fn an_opens_commit_under_a_key_deleted_by_stamp_is_stamped_past_the_mark_in_the_same_millisecond() {
    let mut g = gate();
    let (key, mark) = deleted_at_50(&mut g);
    // The open's plan (open.rs, `plan_of`), committed in the very millisecond of the delete.
    let call = crate::types::CallId(Id::of(core_base::fingerprint::Purpose::new("test.g5"), &[b"open again"]));
    let open = crate::open::plan_of(call, Name::new("gate.open"), Holder::machine(g.machine), Origin::Host, ReceiptEnd::Applied, Batch::new().put(note("a", "again")));
    commit_at(&mut g, open, times(50)).expect("the open's commit lands");
    stands_past_the_mark(&g, &key, &mark);
}
