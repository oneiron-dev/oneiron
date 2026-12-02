//! The line by which a kind declares the kinds its rows go with, in the stored form of its declaration (the
//! fan-out's need SLATE-CR-2): a kind that declares none keeps the bytes it had before the field existed, and a
//! declared line reads back.

use super::kinds::{FromOwnArchive, Indexed, OverLive, Travel};
use super::*;
use crate::form::{decode, encode};

/// The declaration as it was before the field `goes_with`.
#[derive(Serialize, Deserialize)]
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
    readers: ReaderRule,
    personal_export_setting: Option<Name>,
}

#[test]
fn a_kind_whose_rows_go_with_no_other_keeps_its_stored_bytes_and_a_declared_line_reads_back() {
    let plain = KindDecl::new(Name::new("test.kind"), Name::new("test.thing"), Shape::Table).read_by(ReaderRule::AnyoneInThePlace).personal_rows_exported_under(Name::new("test.export.things"));
    assert!(plain.goes_with.is_empty(), "a kind's rows go with no other kind's unless it says so");
    let before = KindDeclBefore {
        name: plain.name.clone(),
        table: plain.table.clone(),
        shape: plain.shape,
        travel: plain.travel.clone(),
        over_live: plain.over_live,
        from_own_archive: plain.from_own_archive,
        erased_with: Vec::new(),
        open_form: plain.open_form.clone(),
        indexed: Indexed::default(),
        readers: plain.readers,
        personal_export_setting: plain.personal_export_setting.clone(),
    };
    let old_bytes = encode(&before).unwrap();
    assert_eq!(encode(&plain).unwrap(), old_bytes, "no stored byte of a kind that declares no such line changes");
    assert_eq!(decode::<KindDecl>(&old_bytes).unwrap(), plain, "bytes written before the field read as going with nothing");
    let bare = KindDecl::new(Name::new("test.kind"), Name::new("test.thing"), Shape::Table);
    assert_eq!(decode::<KindDecl>(&encode(&bare).unwrap()).unwrap(), bare, "and so does a kind that declares none of the later lines");

    let person = Name::new("people.person");
    let declared = bare.clone().goes_with(std::slice::from_ref(&person));
    let stored = encode(&declared).unwrap();
    assert_ne!(stored, encode(&bare).unwrap());
    assert_eq!(decode::<KindDecl>(&stored).unwrap().goes_with, [person]);
}
