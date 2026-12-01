//! What the second reading of the memory piece asked of the seam: a reader rule whose subject is not settled fits
//! no kind, Memory's one prefix, and the parts of a key.

use super::*;
use crate::form::{decode, encode};

/// The door: `SubjectAndOwner` compares the reader with the first stored id of the row's key, an id the PACK
/// chose. Until which id stands there is settled, a kind that declares the rule does not fit, so the place that
/// validates declarations refuses it. The rule itself still reads back from stored bytes.
#[test]
fn a_kind_that_declares_the_subject_and_owner_rule_fits_nowhere_until_the_subjects_id_is_settled() {
    let table_kind = |rule| KindDecl::new(Name::new("test.kind"), Name::new("test.thing"), Shape::Table).read_by(rule);
    assert!(!table_kind(ReaderRule::SubjectAndOwner).reader_rule_fits());
    for rule in [ReaderRule::Undeclared, ReaderRule::AnyoneInThePlace, ReaderRule::ReadersOfSources] {
        assert!(table_kind(rule).reader_rule_fits(), "{rule:?} fits a plain table");
    }
    let stored = encode(&table_kind(ReaderRule::SubjectAndOwner)).unwrap();
    assert_eq!(decode::<KindDecl>(&stored).unwrap().readers, ReaderRule::SubjectAndOwner);
}

/// The promise of the one constant: every table of Memory's is under it, and a pack's plain table is not.
#[test]
fn every_table_of_memorys_is_under_the_one_prefix_and_a_packs_table_is_not() {
    use crate::memory::{MEMORY, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
    assert!([TABLE_ENTITY, TABLE_RECORD, TABLE_CLAIM].iter().all(|table| table.is_under(&MEMORY)));
    assert!(!Name::new("memories.card").is_under(&MEMORY) && !Name::new("notes.card").is_under(&MEMORY));
}

/// The promise a pack builds its keys on: a key that starts with a stored id is whole stored ids, then nothing
/// or free parts that each begin with `KEY_PART`; a key that starts with no stored id is free. The byte of a
/// part begins no stored id, so where the ids of a key end is never in doubt.
#[test]
fn a_key_is_in_parts_when_whole_stored_ids_are_followed_by_nothing_or_by_parts() {
    use core_base::fingerprint::{Id, Purpose};
    let id = |of: &[u8]| Id::of(Purpose::new("test.rows.key_parts"), &[of]).to_stored();
    let (person, other) = (id(b"a person"), id(b"another"));
    let key = |parts: &[&[u8]]| parts.concat();
    for in_parts in [key(&[&person]), key(&[&person, &other]), key(&[&person, b"/print"]), key(&[&person, &other, b"/print/2"]), key(&[b"no stored id first"]), key(&[])] {
        assert!(key_in_parts(&in_parts), "{in_parts:?}");
    }
    for not_in_parts in [key(&[&person, b"print"]), key(&[&person, &other, b"1"]), key(&[&person, &other[..32]])] {
        assert!(!key_in_parts(&not_in_parts), "{not_in_parts:?}");
    }
    assert_eq!(KEY_PART, b'/');
    assert!(Id::from_stored(&[KEY_PART; 33]).is_none(), "the byte of a part begins no stored id");
}
