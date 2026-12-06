//! The served floor, run 1's short mend, piece 4: the sealed legal copy carries each row's readers behind a format
//! byte, keeps the bytes of a build from before when no row names readers, and a build from before refuses the new one.

use super::tests::SealForTheOwner;
use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, Row, RowKey, Stamp};
use core_secret::{FileKey, SealPurpose};
use core_store::Store;

const P: Purpose = Purpose::new("test.replica_legal_readers");
const NOTE: Name = Name::new("test.note");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

/// The plain bytes of the Owner's legal copy of one note, the note written with `readers`.
fn opened_copy(readers: Option<Readers>) -> Vec<u8> {
    let place = Place::whole_world(id("world"));
    let (store, mut wh) = Store::open_in_memory();
    let stamp = Stamp { who: id("owner"), when: Moment(1), basis: id("act"), machine: id("machine") };
    let note = Draft::of(RowKey::new(NOTE, b"held".to_vec()), NOTE, place, &"under the order".to_string()).with_readers(readers);
    wh.apply(Change::from_batch(Batch::new().put(core_rows::store::storage_id_draft(id("source"), place)).put(note), &stamp)).expect("lands");
    let owner = FileKey::generate();
    let order = LegalOrder { order: id("order"), rows: [RowKey::new(NOTE, b"held".to_vec())].into_iter().collect(), places: vec![] };
    let (copy, _) = make_sealed_copy(&store.snapshot(), &order, &SealForTheOwner(&owner), Moment(2)).expect("made");
    owner.open_for(SealPurpose::Image, &copy.binding(), copy.sealed()).expect("the Owner opens it")
}

/// What a build from before read: the order and its rows through `Row`'s derive of four parts.
fn read_as_before(plain: &[u8]) -> Option<(Id, Vec<(RowKey, Row)>)> {
    postcard::from_bytes::<(Id, Vec<(RowKey, crate::unit::RowBefore)>)>(plain).ok().map(|(o, rows)| (o, rows.into_iter().map(|(k, r)| (k, crate::unit::RowForm::into_row(r))).collect()))
}

#[test]
fn servedfloor_a_legal_copy_of_open_rows_keeps_the_bytes_of_a_build_from_before() {
    let plain = opened_copy(None);
    let (order, rows) = read_legal_copy(&plain).expect("this build reads it");
    // A build from before wrote `(order, rows)` through `Row`'s own derive: the same bytes.
    assert_eq!(postcard::to_allocvec(&(order, rows.clone())).unwrap(), plain, "byte for byte the layout of a build from before");
    assert_eq!(read_as_before(&plain), Some((order, rows)));
}

#[test]
fn servedfloor_a_legal_copy_of_a_held_row_names_its_readers_behind_a_format_byte_an_old_build_refuses() {
    let readers = Readers::named([id("member-a")]).meet(&Readers::roster(id("a-thread")));
    let plain = opened_copy(Some(readers.clone()));
    assert_eq!(plain[0], LEGAL_COPY_FORMAT_NAMES_READERS);
    let (order, rows) = read_legal_copy(&plain).expect("this build reads it");
    assert_eq!((order, rows.iter().map(|(_, r)| r.readers.clone()).collect::<Vec<_>>()), (id("order"), vec![Some(readers)]));
    assert_eq!(read_as_before(&plain), None, "a build from before refuses it, never reads the row open");
    // The format byte on a copy whose rows name none is not this build's either.
    let mut forged = vec![LEGAL_COPY_FORMAT_NAMES_READERS];
    forged.extend_from_slice(&opened_copy(None));
    assert_eq!(read_legal_copy(&forged).unwrap_err().word, words::LEGAL_COPY_UNREADABLE);
}
