//! The reader rule of a plain kind in the stored form of its declaration (need G95): a kind that
//! declares no rule keeps the bytes it had before the field existed, and a declared rule reads back.

use super::kinds::{FromOwnArchive, Indexed, OverLive, Travel};
use super::*;
use crate::form::{decode, encode};

/// The declaration as it was before the field `readers`.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct KindDeclBefore {
    name: Name,
    table: Name,
    shape: Shape,
    travel: Travel,
    over_live: OverLive,
    from_own_archive: FromOwnArchive,
    erased_with: Vec<Name>,
    open_form: Name,
    indexed: Indexed,
}

#[test]
fn a_kind_with_no_reader_rule_keeps_its_stored_bytes_and_a_declared_rule_reads_back() {
    let (name, table) = (Name::new("test.kind"), Name::new("test.thing"));
    let now = KindDecl::new(name.clone(), table.clone(), Shape::Table);
    assert_eq!(now.readers, ReaderRule::Undeclared, "a kind declares no rule unless it says one");
    let before = KindDeclBefore {
        name: name.clone(),
        table: table.clone(),
        shape: now.shape,
        travel: now.travel.clone(),
        over_live: now.over_live,
        from_own_archive: now.from_own_archive,
        erased_with: Vec::new(),
        open_form: now.open_form.clone(),
        indexed: Indexed::default(),
    };
    let old_bytes = encode(&before).unwrap();
    assert_eq!(encode(&now).unwrap(), old_bytes, "no stored byte of an undeclared kind changes");
    assert_eq!(decode::<KindDecl>(&old_bytes).unwrap(), now, "bytes written before the field read as no rule");

    for rule in [ReaderRule::AnyoneInThePlace, ReaderRule::SubjectAndOwner, ReaderRule::ReadersOfSources] {
        let declared = KindDecl::new(name.clone(), table.clone(), Shape::Table).read_by(rule);
        let stored = encode(&declared).unwrap();
        assert_ne!(stored, old_bytes);
        assert_eq!(decode::<KindDecl>(&stored).unwrap().readers, rule);
    }
    // Only a plain table declares a rule.
    let record = KindDecl::new(name.clone(), table.clone(), Shape::Record);
    assert!(record.reader_rule_fits() && !record.read_by(ReaderRule::AnyoneInThePlace).reader_rule_fits());
    assert!(KindDecl::new(name.clone(), table.clone(), Shape::Table).read_by(ReaderRule::AnyoneInThePlace).reader_rule_fits());
    // The subject a plain row names is the first stored id of its key, and nothing shorter is one.
    let subject = Id::of(Purpose::new("test.rows.reader_rule"), &[b"a person"]);
    let key = [subject.to_stored().as_slice(), b"/more"].concat();
    assert_eq!(subject_of_key(&key), Some(subject));
    assert_eq!(subject_of_key(&key[..32]), None);
}
