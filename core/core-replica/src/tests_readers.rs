//! A row's readers in what travels (the served floor, run 1): the unit's format 4, the digests, and the rows Replica
//! makes from a row it holds (a conflict copy, a set-aside row). Each fails without the field carried.

use crate::behind::holding_digest;
use crate::tests::{NOTE, id, note_key, row_by, world};
use crate::unit::{CarriedRow, CarriedUse, MarkUnit, RowBefore, RowForm, UNIT_FORMAT_NAMES_READERS, UNIT_FORMAT_USES_BYTES, UNIT_FORMAT_VERSION, Unit, decode, digest_of, encode};
use crate::{MergeRule, words};
use core_base::register::Name;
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
    let as_four = [&[UNIT_FORMAT_NAMES_READERS][..], &postcard::to_allocvec(&Unit::Row(match unit(note(None), Vec::new()) { Unit::Row(c) => c, _ => unreachable!() })).unwrap(), &[0]].concat();
    assert_ne!(plain, as_four);
    assert_eq!(decode(&as_four).unwrap_err().word, words::UNIT_FORMAT);
    let mut trailing = encode(&used);
    trailing.push(0);
    assert_eq!(decode(&trailing).unwrap_err().word, words::UNIT_FORMAT);
}

#[test]
fn servedfloor_both_digests_take_the_readers_in_and_keep_the_digest_of_a_row_that_names_none() {
    let (key, open, held, other) = (note_key("n1"), note(None), note(Some(Readers::named([]))), note(Some(Readers::named([id("ann")]))));
    // The digest of a build from before: the key and the row's four parts.
    let four = |r: &Row| postcard::to_allocvec(&RowBefore::of(r)).unwrap();
    assert_eq!(postcard::to_allocvec(&open).unwrap(), four(&open), "a row that names no readers is hashed as before");
    let digests: Vec<_> = [&open, &held, &other].iter().map(|r| digest_of(&[(&key, r)])).collect();
    assert_ne!(digests[0], digests[1], "absent and the empty named set");
    assert_ne!(digests[1], digests[2]);
    let holding: Vec<_> = [&open, &held, &other].iter().map(|r| holding_digest(&[unit((*r).clone(), Vec::new())])).collect();
    assert_ne!(holding[0], holding[1], "two machines whose rows differ only in their readers are not caught up");
    assert_ne!(holding[1], holding[2]);
}

#[test]
fn servedfloor_a_conflict_copy_and_a_set_aside_row_carry_the_readers_of_the_row() {
    let held = note(Some(three_terms()));
    assert_eq!(crate::behind::conflict_draft(&note_key("n1"), &held).readers, held.readers);
    assert_eq!(crate::receive::set_aside_draft(&note_key("n1"), &held, Name::new("replica.test")).readers, held.readers);
    assert_eq!(crate::behind::conflict_draft(&note_key("n1"), &note(None)).readers, None);
}
