//! The line by which a kind declares its rows personal, in the stored form of its declaration (the
//! mail pack's request R3): a kind that says nothing keeps the bytes it had before the field
//! existed, and a declared line reads back.

use super::kinds::{FromOwnArchive, Indexed, OverLive, Travel};
use super::*;
use crate::form::{decode, encode};

/// The declaration as it was before the field `personal_export_setting`.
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
}

#[test]
fn a_kind_that_declares_nothing_personal_keeps_its_stored_bytes_and_a_declared_setting_reads_back() {
    let plain = KindDecl::new(Name::new("test.kind"), Name::new("test.thing"), Shape::Table).read_by(ReaderRule::SubjectAndOwner);
    assert_eq!(plain.personal_export_setting, None, "a kind's rows are personal to nobody unless it says so");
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
    };
    let old_bytes = encode(&before).unwrap();
    assert_eq!(encode(&plain).unwrap(), old_bytes, "no stored byte of a kind that declares nothing personal changes");
    assert_eq!(decode::<KindDecl>(&old_bytes).unwrap(), plain, "bytes written before the field read as personal to nobody");

    let key = Name::new("test.export.members_things");
    let personal = plain.clone().personal_rows_exported_under(key.clone());
    let stored = encode(&personal).unwrap();
    assert_ne!(stored, old_bytes);
    assert_eq!(decode::<KindDecl>(&stored).unwrap(), personal);
    // With no reader rule declared beside it, the line still reads back as itself.
    let alone = KindDecl::new(Name::new("test.kind"), Name::new("test.thing"), Shape::Record).personal_rows_exported_under(key.clone());
    assert_eq!(decode::<KindDecl>(&encode(&alone).unwrap()).unwrap().personal_export_setting, Some(key));
}
