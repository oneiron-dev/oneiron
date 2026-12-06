//! The served floor, run 1's short mend, piece 3: a holders list Replica writes from another row (beside a conflict
//! copy) keeps the readers of its sources, and the holding digest takes a list's readers in.

use crate::behind::holding_digest;
use crate::tests::{NOTE, id, note_key, row_by, world};
use crate::unit::{CarriedRow, Unit};
use crate::MergeRule;
use core_memory::holders_key;
use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
use core_rows::readers::Readers;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Row, Stamp, Want};

fn list(readers: Option<Readers>) -> Row {
    let body = Holders { named: vec![Holder::Person(id("member-a"))] };
    Row::new(KIND_HOLDERS, world("w1"), Stamp { who: id("a"), when: Moment(10), basis: id("act"), machine: id("a") }, postcard::to_allocvec(&body).unwrap()).with_readers(readers)
}

#[test]
fn servedfloor_the_holding_digest_takes_a_lists_readers_in_and_keeps_the_digest_of_a_list_that_names_none() {
    let row = row_by("a", 10, NOTE, world("w1"), "hello");
    let with = |l: Row| Unit::Row(CarriedRow::new(note_key("n1"), row.clone(), MergeRule::LaterStamp, vec![(holders_key(&note_key("n1")), l)]));
    let open = list(None);
    // A build from before hashed the row and the list's body.
    let before = {
        let k = postcard::to_allocvec(&note_key("n1")).unwrap();
        let v = postcard::to_allocvec(&(&row, &open.body)).unwrap();
        core_base::fingerprint::Id::of(crate::PURPOSE_HOLDING_DIGEST, &[k.as_slice(), v.as_slice()])
    };
    assert_eq!(holding_digest(&[with(open)]), before, "a list that names no readers is hashed as before");
    let held = holding_digest(&[with(list(Some(Readers::named([id("member-a")]))))]);
    assert_ne!(held, before, "two machines whose lists differ only in their readers are not caught up");
    assert_ne!(held, holding_digest(&[with(list(Some(Readers::named([]))))]));
}

#[test]
fn servedfloor_the_list_written_beside_a_conflict_copy_keeps_the_readers_of_the_list_and_the_row() {
    let (store, mut w) = core_store::Store::open_in_memory();
    let key = note_key("n1");
    let list_readers = Readers::named([id("member-a"), id("member-b")]);
    let row_readers = Readers::named([id("member-a")]);
    let standing = list(Some(list_readers.clone()));
    let draft = core_rows::store::Draft::new(holders_key(&key), KIND_HOLDERS, standing.place, standing.body.clone()).with_readers(standing.readers.clone());
    let stamp = Stamp { who: id("a"), when: Moment(10), basis: id("act"), machine: id("a") };
    w.apply(Change::from_batch(Batch::new().put(draft), &stamp)).expect("the list lands");
    let gave_way = row_by("a", 11, NOTE, world("w1"), "hello").with_readers(Some(row_readers.clone()));
    let batch = crate::behind::keep_conflict(Batch::new(), &store.snapshot(), &key, &gave_way);
    let lists: Vec<_> = batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) if d.kind == KIND_HOLDERS => Some(d.readers.clone()),
        _ => None,
    }).collect();
    assert_eq!(lists, vec![Some(list_readers.meet(&row_readers))], "the meet of the list's readers and the row's");
}
