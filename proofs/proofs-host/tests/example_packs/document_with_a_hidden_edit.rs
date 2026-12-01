//! `MemoryCalls::read_document` at the Gate's door for an Entity that IS shown while one edit of its document is
//! not (the second reading of the second fan-out run, its second LOW line): the body is answered `None`, never the
//! part of the text its caller is shown.

use super::library::{PageArgs, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use super::sealed_edit_then_erase::owner;
use super::home;
use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityId, RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;

/// The promise "a document is read whole or not at all": a member reads a leaflet's text while every edit is shown
/// to them; after one edit is written from a page they are not shown, the same read answers `None`, and the Owner,
/// who is shown the page, reads the whole text.
#[test]
fn a_document_one_of_whose_edits_is_not_shown_reads_as_none_to_that_reader_and_whole_to_the_owner() {
    let mut vault = vault();
    let hidden_page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page the member is not shown".into() }, elsewhere());
    let put = PutEntityInput { kind: kinds::LEAFLET, origin: b"leaflet/heron".to_vec(), label: "field notes".into(), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let leaflet: RowKey = owner(&mut vault, PUT_ENTITY, &put);
    let id = Id::from_stored(&leaflet.key).expect("an entity's key is its id");
    let edit = |offset: usize, insert: &str, written_from: Vec<RowKey>| EditDocumentInput { entity: EntityId(id), offset, remove: 0, insert: insert.into(), source: Source::UserStated, written_from };
    let _: RowKey = owner(&mut vault, EDIT_DOCUMENT, &edit(0, "the heron stands", Vec::new()));
    let bob = vault.let_in("Bob", Some(home()));
    let read: Option<String> = vault.done_by(Some(bob.key), verbs::READ_TOPIC, &id, home());
    assert_eq!(read.as_deref(), Some("the heron stands"), "the member is shown the leaflet and its one edit");

    let _: RowKey = owner(&mut vault, EDIT_DOCUMENT, &edit(16, " by the hide", vec![record_key(RecordId(hidden_page))]));
    let read: Option<String> = vault.done_by(Some(bob.key), verbs::READ_TOPIC, &id, home());
    assert_eq!(read, None, "one edit came from a page the member is not shown: no part of the text is answered");
    let owners: Option<String> = vault.owner(verbs::READ_TOPIC, &id, home());
    assert_eq!(owners.as_deref(), Some("the heron stands by the hide"), "the Owner reads the document whole");
}
