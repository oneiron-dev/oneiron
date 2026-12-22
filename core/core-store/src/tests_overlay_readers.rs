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
