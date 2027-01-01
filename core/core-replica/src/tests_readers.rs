//! Reader restrictions must survive wire encoding and changes to the parent row.

use crate::tests::{NOTE, id, note_key, row_by, world};
use crate::unit::{CarriedRow, CarriedUse, MarkUnit, UNIT_FORMAT_NAMES_READERS, UNIT_FORMAT_USES_BYTES, UNIT_FORMAT_VERSION, Unit, decode, encode};
use crate::{MergeRule, words};
use core_rows::readers::Readers;
use core_rows::store::{BlobHash, Row, RowKey};

fn three_terms() -> Readers {
    Readers::named([id("ann")]).meet(&Readers::roster(id("thread"))).meet(&Readers::level(core_rows::scope::level::SENSITIVE))
}
fn note(readers: Option<Readers>) -> Row {
    row_by("a", 10, NOTE, world("w1"), "hello").with_readers(readers)
}
fn unit(row: Row, with: Vec<(RowKey, Row)>) -> Unit {
    Unit::Row(CarriedRow::new(note_key("n1"), row, MergeRule::LaterStamp, with))
}

#[test]
fn servedfloor_a_unit_whose_rows_name_no_readers_keeps_the_bytes_of_a_build_from_before() {
    let u = unit(note(None), vec![(note_key("beside"), note(None))]);
    // A build from before wrote the derive of the unit, whose row had four parts; the derive of `Row` writes the same
    // four parts when the field is absent.
    let before = [vec![UNIT_FORMAT_VERSION], postcard::to_allocvec(&u).unwrap()].concat();
    assert_eq!(encode(&u), before);
    assert_eq!(decode(&before), Ok(u.clone()));
    let Unit::Row(c) = u else { unreachable!() };
    let used = Unit::Row(c.using(vec![CarriedUse { hash: BlobHash::of(b"bytes"), len: 5 }]));
    assert_eq!(encode(&used)[0], UNIT_FORMAT_USES_BYTES, "a row that uses bytes and names no readers stays in format 3");
    assert_eq!(decode(&encode(&used)), Ok(used));
}

#[test]
fn servedfloor_a_row_naming_readers_travels_in_format_4_with_its_readers_and_reads_back() {
    for u in [
        unit(note(Some(three_terms())), Vec::new()),
        unit(note(None), vec![(note_key("beside"), note(Some(Readers::named([]))))]),
        Unit::DeleteMark(MarkUnit::new(note_key("m"), note(Some(Readers::named([]))))),
    ] {
        let bytes = encode(&u);
        assert_eq!(bytes[0], UNIT_FORMAT_NAMES_READERS);
        assert_eq!(decode(&bytes), Ok(u.clone()), "the readers come back unchanged, the empty named set as itself");
    }
    let Unit::Row(c) = unit(note(Some(three_terms())), Vec::new()) else { unreachable!() };
    let used = Unit::Row(c.using(vec![CarriedUse { hash: BlobHash::of(b"bytes"), len: 5 }]));
    assert_eq!(decode(&encode(&used)), Ok(used.clone()), "a held row that uses bytes keeps both");
    // One way of writing it: format 4 holding no readers, or with bytes after it, is refused by its word.
    let plain = encode(&unit(note(None), Vec::new()));
    let mut as_four = plain.clone();
    as_four[0] = UNIT_FORMAT_NAMES_READERS;
    as_four.push(0);
    assert_eq!(decode(&as_four).unwrap_err().word, words::UNIT_FORMAT);
    let mut trailing = encode(&used);
    trailing.push(0);
    assert_eq!(decode(&trailing).unwrap_err().word, words::UNIT_FORMAT);
}

#[test]
fn opened_row_clears_peer_lineage_readers_without_stripping_non_named_floors() {
    use crate::tests::{Copy, Vault, mid};
    use core_memory::{Lineage, SealCause, SourceMark, holders_key, lineage_key};
    use core_rows::memory::{Holders, KIND_HOLDERS, KIND_LINEAGE};
    use core_rows::scope::{Moment, level};
    use core_rows::store::{Batch, Draft, Stamp, View};
    use std::collections::{BTreeMap, BTreeSet};

    let v = Vault::of(&["a", "b"]);
    let place = world("w1");
    let source = note_key("src");
    let seen = SourceMark::Seen {
        place,
        written: Moment(5),
        level: level::PRIVATE,
    };
    let base = Lineage {
        written_from: BTreeSet::from([source.clone()]),
        sources: BTreeMap::from([(source, seen)]),
        ..Lineage::default()
    };
    let writer = id("alice");
    let named = Readers::named([writer]);
    let key = note_key("opened");
    let note = Draft::of(key.clone(), NOTE, place, &"hello");
    let lineage = |lin: &Lineage| Draft::of(lineage_key(&key), KIND_LINEAGE, place, lin);
    let holders = Draft::of(
        holders_key(&key),
        KIND_HOLDERS,
        place,
        &Holders::of_writer(writer),
    );
    let at = Stamp {
        who: writer,
        when: Moment(20),
        basis: id("open"),
        machine: mid("a").0,
    };
    let opened = Unit::Row(CarriedRow::new(
        key.clone(),
        note.clone().stamped(&at).1,
        MergeRule::LaterStamp,
        vec![lineage(&base).stamped(&at)],
    ));
    for floor in [
        None,
        Some(Readers::roster(id("room"))),
        Some(Readers::level(level::SENSITIVE)),
    ] {
        let readers = Some(
            floor
                .as_ref()
                .map_or_else(|| named.clone(), |r| named.meet(r)),
        );
        let expected = floor.and(readers.clone());
        for sealed in [None, Some(SealCause::SourceRedacted)] {
            for listed in [false, true] {
                let mut peer = Copy::new("b", true, true);
                let prior = Lineage {
                    sealed,
                    ..base.clone()
                };
                let mut batch = Batch::new()
                    .put(note.clone().with_readers(readers.clone()))
                    .put(lineage(&prior).with_readers(readers.clone()));
                if listed {
                    batch = batch.put(holders.clone().with_readers(readers.clone()));
                }
                peer.write(10, batch);
                peer.take(&v, mid("a"), &opened).unwrap();
                let view = peer.view();
                assert!(view.get(&holders.key).is_none());
                let after = view.get(&lineage_key(&key)).unwrap();
                assert_eq!(after.readers, expected);
                assert_eq!(after.read::<Lineage>().unwrap().sealed, sealed);
                if expected.is_none() {
                    assert!(view.get(&key).unwrap().readers.is_none());
                }
            }
        }
    }
}
