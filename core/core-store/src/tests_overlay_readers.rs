//! The served floor, run 1's short mend, piece 2: a turn kept off the record that names its readers is saved with them,
//! and a turn that landed with other readers (or none) is not taken as saved.

use crate::tests::{K, commit, key, place, put, stamp};
use crate::{Overlay, Store};
use core_base::fingerprint::{Id, Purpose};
use core_rows::readers::Readers;
use core_rows::store::{Change, Row, View, Want};

fn held_turn(text: &str) -> Row {
    let readers = Readers::named([Id::of(Purpose::new("test.store.overlay"), &[b"member-a"])]);
    Row::new(K, place(), stamp(), postcard::to_allocvec(&text.to_string()).unwrap()).with_readers(Some(readers))
}

#[test]
fn servedfloor_a_saved_stretch_keeps_each_turns_readers_and_a_turn_landed_open_stays_unsaved() {
    let (store, mut w) = Store::open_in_memory();
    commit(&mut w, put("a", "1"));
    let mut overlay = Overlay::go_off_the_record(store.snapshot()).unwrap();
    let turn = held_turn("held talk");
    overlay.write(key("t1"), turn.clone()).unwrap();
    let saved = overlay.save_stretch(&[key("t1")]).unwrap();
    let readers: Vec<_> = saved.batch.wants.iter().map(|w| match w {
        Want::Put(d) => d.readers.clone(),
        _ => panic!("a saved stretch only puts"),
    }).collect();
    assert_eq!(readers, vec![turn.readers.clone()], "the saved draft carries the turn's readers");

    // The same words landed OPEN: the overlay does not take the turn as saved.
    let mut open = saved.batch.clone();
    open.wants = open.wants.into_iter().map(|w| match w {
        Want::Put(d) => Want::Put(d.with_readers(None)),
        other => other,
    }).collect();
    w.apply(Change::from_batch(open, &stamp())).unwrap();
    assert_eq!(overlay.confirm_saved(&saved, &store.snapshot()).unwrap(), 0, "a turn that landed without its readers is not saved");
    // Landed with its readers: saved.
    w.apply(Change::from_batch(saved.batch.clone(), &stamp())).unwrap();
    assert_eq!(store.snapshot().get(&key("t1")).map(|r| r.readers), Some(turn.readers.clone()));
    assert_eq!(overlay.confirm_saved(&saved, &store.snapshot()).unwrap(), 1);
}
