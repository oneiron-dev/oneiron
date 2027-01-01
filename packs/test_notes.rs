#![cfg(test)]
//! Entity-backed notes and candidates citing pinned text.

use core_gate::core_body::part_a::memory::{
    DocumentEdited, EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{
    EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_ENTITY,
};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, RowKey, Shape};
use core_pack_api::{Declaration, Version};
use forms_claim_extraction::{ByteSpan, Candidate, Cited, MadeFrom, SourceAt, Speaker, Subject};
use proofs_host::{Build, Vault};

pub const NOTE: Name = Name::new("notes.note");
pub const PRIVATE: Name = Name::new("notes.private_note");

/// The seal that hangs on a note: a pack that hears it asks that whoever is named `notes` declares it.
pub fn seal() -> KindDecl {
    let seal = Name::new("notes.seal");
    KindDecl::new(seal.clone(), seal, Shape::Table)
}

/// A kind of note somebody registered: heard, and so declared, like the seal.
pub fn registered() -> KindDecl {
    let kind = Name::new("notes.kind");
    KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::AnyoneInThePlace)
}

pub fn notes() -> Build {
    let mut d = Declaration::new(Name::new("notes"), Version::new(0, 1, 0));
    let document = |kind| {
        let shape = Shape::Entity {
            document: Some(DocumentForm::Text),
        };
        let mut row = KindDecl::new(kind, TABLE_ENTITY, shape);
        row.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
        row
    };
    d.kinds = vec![
        document(NOTE),
        document(PRIVATE).read_by(ReaderRule::Holders),
        seal(),
        registered(),
    ];
    Build::default().with_declaration(d)
}

pub fn put(
    v: &mut Vault,
    place: Place,
    kind: Name,
    origin: u64,
    label: &str,
    fields: &[(&str, &str)],
) -> RowKey {
    let mut note = crate::memory::entity(kind, origin.to_be_bytes(), label);
    note.fields.extend(
        fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    );
    let key: RowKey = v.owner_at(PUT_ENTITY, &note, place);
    assert_eq!(key.table, TABLE_ENTITY);
    key
}

pub fn edit(v: &mut Vault, place: Place, key: &RowKey, remove: usize, text: &str) {
    let change = EditDocumentInput {
        entity: EntityId(Id::from_stored(&key.key).unwrap()),
        offset: 0,
        remove,
        insert: text.into(),
        source: Source::UserStated,
        written_from: vec![],
    };
    let edited: DocumentEdited = v.owner_at(EDIT_DOCUMENT, &change, place);
    assert_eq!(edited.key, *key);
    assert_eq!(edited.bytes, Some(text.len() as u64));
}

pub fn from_saved_tags(
    place: Place,
    source: SourceAt,
    quote: ByteSpan,
    subject: Subject,
    predicate: &str,
    value: &str,
) -> Candidate {
    Candidate {
        source: source.clone(),
        place,
        text_row: source.key.clone(),
        passage: quote,
        quote,
        whitespace_folded: false,
        subject,
        predicate: predicate.into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: vec![],
        evidence: vec![Cited {
            text: source,
            quote,
            whitespace_folded: false,
        }],
        witnesses: vec![],
    }
}
