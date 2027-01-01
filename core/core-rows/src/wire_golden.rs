//! Literal v1 records; adding an optional field must not repin an older value.

use crate::conversation::{ConversationBody, Within};
use crate::form::{self, FormError};
use crate::readers::{Readers, Term};
use crate::scope::Moment;
use crate::store::{BlobHash, KindDecl, ReaderRule, RowKey, Shape};
use core_base::{Id, register::Name};

#[test]
fn row_key_is_binary_and_canonical_in_storage() {
    let key = RowKey::new(Name::new("tab"), [0, 255]);
    let stored = b"\x01\x82\xa3key\xc4\x02\x00\xff\xa5table\xa3tab";
    assert_eq!(form::encode(&key).unwrap(), stored.as_slice());
    assert_eq!(form::decode::<RowKey>(stored).unwrap(), key);
    let reversed = b"\x01\x82\xa5table\xa3tab\xa3key\xc4\x02\x00\xff";
    assert_eq!(form::decode::<RowKey>(reversed), Err(FormError::NotCanonical));

    let positional = b"\x03tab\x02\x00\xff";
    assert_eq!(postcard::to_allocvec(&key).unwrap(), positional.as_slice());
    assert_eq!(postcard::from_bytes::<RowKey>(positional).unwrap(), key);
}

#[test]
fn ids_hashes_and_row_keys_are_binary_in_both_encodings() {
    type Fields = (Id, BlobHash, RowKey);
    let fields = (Id::from_stored(&[1; 33]).unwrap(), BlobHash([0xfe; 32]), RowKey::new(Name::new("tab"), [0xff; 40]));
    let stored = [
        &b"\x01\x93\xc4\x21"[..], &[1; 33], b"\xc4\x20", &[0xfe; 32],
        b"\x82\xa3key\xc4\x28", &[0xff; 40], b"\xa5table\xa3tab",
    ].concat();
    let positional = [&[33][..], &[1; 33], &[32], &[0xfe; 32], b"\x03tab\x28", &[0xff; 40]].concat();
    assert_eq!(form::encode(&fields).unwrap(), stored);
    assert_eq!(form::decode::<Fields>(&stored).unwrap(), fields);
    assert_eq!(postcard::to_allocvec(&fields).unwrap(), positional);
    assert_eq!(postcard::from_bytes::<Fields>(&positional).unwrap(), fields);
}

#[test]
fn kind_declaration_omits_default_readers_and_merge_policy() {
    let plain = KindDecl::new(Name::new("note"), Name::new("tab"), Shape::Table);
    let fields = b"\xa4name\xa4note\xa5shape\xa5Table\xa5table\xa3tab\xa6travel\xa7Travels\
                   \xa7indexed\x83\xa5graph\xc2\xa5words\xc2\xa6vector\xc2";
    let policy = b"\xa9open_form\xa4json\xa9over_live\xa7Content\xaberased_with\x90";
    let archive = b"\xb0from_own_archive\xa9LiveAgain";
    let old = [&[1, 0x89][..], fields, policy, archive].concat();
    assert_eq!(form::encode(&plain).unwrap(), old);
    assert_eq!(form::decode::<KindDecl>(&old).unwrap(), plain);

    let shared = plain.read_by(ReaderRule::AnyoneInThePlace).both_stand();
    let bytes = [
        &[1, 0x8b][..],
        fields,
        b"\xa7readers\xb0AnyoneInThePlace",
        policy,
        b"\xadwritten_apart\xa9BothStand",
        archive,
    ]
    .concat();
    assert_eq!(form::encode(&shared).unwrap(), bytes);
    assert_eq!(form::decode::<KindDecl>(&bytes).unwrap(), shared);
}

#[test]
fn conversation_additions_leave_older_bodies_unchanged() {
    let person = Id::from_stored(&[1; 33]).unwrap();
    let mut body = ConversationBody { person, at: Moment(256), level: 2, within: None, kept: vec![] };
    let at = b"\xa2at\xcd\x01\x00";
    let identity = b"\xa5level\x02\xa6person\xc4\x21";
    let old = [&[1, 0x83][..], at, identity, &[1; 33]].concat();
    assert_eq!(form::encode(&body).unwrap(), old);
    assert_eq!(form::decode::<ConversationBody>(&old).unwrap(), body);

    let thread = Id::from_stored(&[&[1][..], &[2; 32]].concat()).unwrap();
    body.within = Some(Within::Thread(thread));
    body.kept = vec![0, 255]; // A list of numbers here, not a bin like RowKey.key.
    let bytes = [
        &[1, 0x85][..],
        at,
        b"\xa4kept\x92\x00\xcc\xff",
        identity,
        &[1; 33],
        b"\xa6within\x81\xa6Thread\xc4\x21\x01",
        &[2; 32],
    ]
    .concat();
    assert_eq!(form::encode(&body).unwrap(), bytes);
    assert_eq!(form::decode::<ConversationBody>(&bytes).unwrap(), body);
}

#[test]
fn readers_keep_numbered_terms_and_opaque_future_bytes() {
    let roster = Id::from_stored(&[1; 33]).unwrap();
    let readers = Readers::level(3).meet(&Readers::roster(roster)).meet(&Readers::named([]));
    let bytes = [&[3, 1, 0, 2, 33][..], &[1; 33], &[3, 1, 3]].concat();
    assert_eq!(readers.to_bytes(), bytes);
    assert_eq!(postcard::from_bytes::<Readers>(&bytes).unwrap(), readers);

    let future = [1, 0x80, 1, 2, 0, 255];
    let decoded: Readers = postcard::from_bytes(&future).unwrap();
    assert_eq!(decoded.terms(), &[Term::Later { number: 128, bytes: vec![0, 255] }]);
    assert_eq!(decoded.to_bytes(), future);
}
