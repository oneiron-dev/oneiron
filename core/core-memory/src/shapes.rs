//! The three shapes of a remembered row, their ids and their keys (DESIGN.md 3.5; ARCH-0035
//! `#primitives-title`: "Record is immutable evidence; Entity is durable identity; Claim is a
//! bitemporal belief over evidence"), the text document of an entity, and the edges between entities.
//!
//! Every row carries who wrote it, when, where it sits and what it came from. Who and when are the
//! Gate's [`core_rows::store::Stamp`]; where is the row's [`Place`], whose four keys are four fields with
//! no default, so a write that omits one cannot be expressed; what it came from is the row's
//! [`crate::Lineage`], kept beside the row (ARCH-0099 1.3: "In the side table, not in the row's body").

use crate::words;
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::store::{KindDecl, Row, RowKey, Shape, View};
use serde::{Deserialize, Serialize};

pub use core_rows::memory::{
    ClaimBody, ClaimId, EdgeBody, KIND_ARCHIVE_MARK, KIND_LINEAGE, MEMORY, RecordBody, RecordId, Source, Stake, TABLE_CLAIM, TABLE_EDGE, TABLE_RECORD,
    WriteContext, Writer, WriterClass, claim_key, edge_key, record_key,
};

/// The table of an entity's text document: one row per stamped edit.
pub const TABLE_DOCUMENT: Name = Name::new("memory.document");
/// The table of lineage: one row per derived row, keyed by the derived row's key.
pub const TABLE_LINEAGE: Name = core_rows::words::TABLE_LINEAGE;
/// The table of marks that keep a row from coming back (delete, erase) or say it was redacted.
pub const TABLE_MARK: Name = Name::new("memory.mark");
/// The table of archive marks: local to one machine.
pub const TABLE_ARCHIVED: Name = Name::new("memory.archived");
/// The table of the sweeps of an erase done on this machine: one row per erase, keyed by the row
/// the erase was asked for. Local to one machine (third pass; `crate::erase_steps`).
pub const TABLE_ERASE_SWEPT: Name = Name::new("memory.erase_swept");
/// The table of the rows that stand beside the erase marks, one per mark, keyed by the digest of the erased row's
/// BARE key (`crate::marks::erase_marks_at`), and of the one row that says they are all there. Local to one machine.
pub const TABLE_ERASED_BY_KEY: Name = Name::new("memory.erased_by_key");

pub const KIND_RECORD: Name = Name::new("memory.record");
pub const KIND_CLAIM: Name = Name::new("memory.claim");
pub const KIND_DOCUMENT_EDIT: Name = Name::new("memory.document_edit");
pub const KIND_EDGE: Name = Name::new("memory.edge");
pub const KIND_REDACTION_MARK: Name = Name::new("memory.redaction_mark");
pub const KIND_DELETE_MARK: Name = Name::new("memory.delete_mark");
pub const KIND_ERASE_MARK: Name = Name::new("memory.erase_mark");
pub const KIND_ERASED_BY_KEY: Name = Name::new("memory.erased_by_key");
pub const KIND_ERASE_SWEPT: Name = Name::new("memory.erase_swept");

/// One stamped edit of an entity's text document: a splice, in characters. The document is the
/// edits folded in key order (DESIGN.md 3.5: "a correction of wording edits the entity's text
/// document").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentEdit {
    pub entity: EntityId,
    pub offset: usize,
    pub remove: usize,
    pub insert: String,
    pub writer: Writer,
    pub source: Source,
    /// The number of the key of its writer's edit before it that the machine which wrote it held (need G37, the
    /// fourth reading's MED): the cause of its link in the head's line, so one writer's late edit from a second machine
    /// joins no version read before it. `None` for the writer's first edit and for an edit written before the field.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "number_if_kept")]
    pub follows: Option<u64>,
}

/// The reader of the last field of an edit, and of an operation's row: the number where one was written, else none.
// TRIAL[cw-c-layout-1]: a body of Memory is positional, so an edit written before the field ENDS where the field would begin; as `crate::marks`' kind_if_kept, this reads the end of the bytes as "none". When Memory's bodies are stored forms with names, `default` alone does it.
pub(crate) fn number_if_kept<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<u64>, D::Error> {
    Ok(Option::<u64>::deserialize(reader).unwrap_or_default())
}

/// The key of an entity (the same key [`crate::entity_draft`] writes).
pub fn entity_key(id: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id.0)
}

/// The key of one edit of an entity's document: the entity, the edit's number, its writer.
pub fn document_key(entity: EntityId, number: u64, writer: Id) -> RowKey {
    let mut k = entity.0.to_stored().to_vec();
    k.extend_from_slice(&number.to_be_bytes());
    k.extend_from_slice(&writer.to_stored());
    RowKey::new(TABLE_DOCUMENT, k)
}

// What an id may be made from: ONE rule for every id and key of Memory's rows.
//
// An id is made from what kind of row it is (for a claim, its subject and predicate) and an
// ORIGIN: what makes the row one of its own, taken from outside its content. An origin is the id
// of the act that writes the row and a number inside that act, or the outside thing's own id (a
// mail's message id; for a contact, the vault person and the counterparty's first address). It is
// never the row's content (a record's text or fields, a claim's value, an entity's label or
// fields), a part of it, or a hash of it. Edges are keyed by their two entities and the relation;
// a document's edits by the entity, a number and the writer. No other key holds content.
//
// Why: the erase mark is kept for good under the row's key (RP-3) and holds the key, so the key
// outlives the content. A key made from content would make the mark a fingerprint of the erased
// content: whoever can read the marks and knows the content could confirm that the vault held it,
// and the same content could never be written again (a birth over the mark is refused, ME-4).
// Made from an origin, the mark tells only someone who already knows the origin that the vault
// held a row from it.

/// The id of a record from its kind and its origin (the rule above). Never from its content.
pub fn record_id(kind: &Name, origin: &[u8]) -> RecordId {
    RecordId::of(&[kind.as_str().as_bytes(), origin])
}

/// The id of a claim from its subject, its predicate and its origin (the rule above). Never from
/// its value.
pub fn claim_id(subject: EntityId, predicate: &Name, origin: &[u8]) -> ClaimId {
    ClaimId::of(&[&subject.0.to_stored(), predicate.as_str().as_bytes(), origin])
}

/// The id of an entity from its kind and its origin (the rule above), never from its label or its fields: the
/// contract's one function (`core_rows::memory::entity_id`, need SLATE-CR-6). `crate::contact_id` is this for the
/// contact's kind.
pub use core_rows::memory::entity_id;

/// The least length of content that is looked for inside an origin. Shorter content (a claim's
/// value "yes") is refused only when the origin is exactly that content.
pub const CONTENT_IN_ORIGIN_MIN: usize = 8;

/// True when rows of a kind can be erased, so that the rule of ids binds them.
// TRIAL[seam-2]: KindDecl has no field "can be erased" yet (card T11); until the Pack's builder adds it, every kind of Memory's three shapes is taken as erasable (table 1.5: erase from any state).
pub(crate) fn erasable(kind: &KindDecl) -> bool {
    matches!(kind.shape, Shape::Record | Shape::Claim | Shape::Entity { .. })
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn from_content() -> Refusal {
    Refusal::new(words::ID_FROM_CONTENT, "an id is made from an origin outside the row's content, never from the content or a hash of it")
}

/// Refuses an origin made from the row's own content, for a kind that is erasable: an origin that
/// is the content, holds it whole (content of at least [`CONTENT_IN_ORIGIN_MIN`] bytes), or holds
/// its BLAKE3 hash (`core_base::fingerprint::file_hash`, as bytes or as hex). A hash by another function
/// passes: the check catches the plain cases; the rule binds the rest.
pub(crate) fn check_origin(kind: &KindDecl, origin: &[u8], content: &[&str]) -> Result<(), Refusal> {
    if !erasable(kind) {
        return Ok(());
    }
    for c in content.iter().map(|c| c.as_bytes()).filter(|c| !c.is_empty()) {
        let hash = core_base::fingerprint::file_hash(c);
        let made_from = origin == c
            || (c.len() >= CONTENT_IN_ORIGIN_MIN && holds(origin, c))
            || holds(origin, &hash)
            || holds(origin, core_base::hex::encode(&hash).as_bytes());
        if made_from {
            return Err(from_content());
        }
    }
    Ok(())
}

/// Refuses an entity id that the rule's own functions would make from the entity's content: its
/// label or a field's value taken as the origin ([`entity_id`]), or as the only part
/// (`EntityId::of`). An id handed in cannot show how else it was made.
pub(crate) fn check_entity_id(kind: &KindDecl, id: EntityId, body: &EntityBody) -> Result<(), Refusal> {
    if !erasable(kind) {
        return Ok(());
    }
    let content = std::iter::once(body.label.as_str()).chain(body.fields.values().map(String::as_str));
    for c in content.filter(|c| !c.is_empty()) {
        if id == entity_id(&kind.name, c.as_bytes()) || id == EntityId::of(&[c.as_bytes()]) {
            return Err(from_content());
        }
    }
    Ok(())
}

#[inline]
fn push_varint(out: &mut Vec<u8>, mut value: usize) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// The stored form of a row key, used as the key of the row's lineage and of its marks.
pub(crate) fn key_bytes(key: &RowKey) -> Vec<u8> {
    let table = key.table.as_str().as_bytes();
    let klen = key.key.len();
    // Matches `postcard::to_allocvec(key)`: varint-prefixed table name (always <= 96 bytes), then varint-prefixed key bytes.
    let extra = if klen < 0x80 { 2 } else { 11 };
    let mut out = Vec::with_capacity(table.len() + klen + extra);
    if table.len() < 0x80 {
        out.push(table.len() as u8);
    } else {
        push_varint(&mut out, table.len());
    }
    out.extend_from_slice(table);
    if klen < 0x80 {
        out.push(klen as u8);
    } else {
        push_varint(&mut out, klen);
    }
    out.extend_from_slice(&key.key);
    out
}

pub(crate) fn key_from_bytes(bytes: &[u8]) -> Option<RowKey> {
    postcard::from_bytes(bytes).ok()
}

/// The tables whose rows are remembered content: what a source and a reader may name. The four tables of a
/// conversation (need G50, `core_rows::conversation::KEPT_TABLES`) are content too: a row written from turns names
/// them as its sources at their bands, a read judges them as it judges a record, and they go with an erase. Being
/// content lets no pack write one: the Gate admits only their keeper's birth of a row (`core_gate` commit check).
pub fn is_content_table(table: &Name) -> bool {
    matches!(
        table.as_str(),
        "memory.record"
            | "memory.entity"
            | "memory.claim"
            | "memory.edge"
            | "memory.document"
            | "memory.conversation"
            | "memory.session"
            | "memory.turn"
            | "memory.message"
    )
}

/// The tables of Memory's that hold no content: lineage, marks, archive marks, the records of a sweep, the index.
/// A row of one goes with the row it is about and is never asked for, marked or declared by its own key.
pub(crate) fn is_side_table(table: &Name) -> bool {
    table.is_under(&MEMORY) && !is_content_table(table)
}

/// The tables whose rows Memory takes out by their own key, when a delete or an erase is asked and when a mark
/// arrives: not a side table of Memory's, and not a table of another notion of the core (a Grant, a Setting, a head
/// of the vault: `core_rows::store::core_only_table`), whose rows that notion's own moves take out.
pub(crate) fn is_taken_by_key(table: &Name) -> bool {
    !is_side_table(table) && core_rows::store::core_only_table(table).is_none()
}

fn name_is_valid(b: &[u8]) -> bool {
    if b.is_empty() || b.len() > 96 {
        return false;
    }
    let mut segment_len = 0usize;
    for &c in b {
        if c == b'.' {
            if segment_len == 0 {
                return false;
            }
            segment_len = 0;
        } else if c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-' {
            segment_len += 1;
        } else {
            return false;
        }
    }
    segment_len > 0
}

struct ValidName;

impl<'de> Deserialize<'de> for ValidName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <&'de str>::deserialize(deserializer)?;
        if name_is_valid(s.as_bytes()) {
            Ok(ValidName)
        } else {
            Err(serde::de::Error::custom("not a name"))
        }
    }
}

struct ValidStr;

impl<'de> Deserialize<'de> for ValidStr {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let _ = <&'de str>::deserialize(deserializer)?;
        Ok(ValidStr)
    }
}

struct ValidStrMap;

impl<'de> Deserialize<'de> for ValidStrMap {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor;
        impl<'de> serde::de::Visitor<'de> for MapVisitor {
            type Value = ValidStrMap;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map of strings")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<&'de str, &'de str>()?.is_some() {}
                Ok(ValidStrMap)
            }
        }
        deserializer.deserialize_map(MapVisitor)
    }
}

fn text_if_named<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<core_rows::document::Version>, D::Error> {
    Ok(Option::<core_rows::document::Version>::deserialize(reader).unwrap_or_default())
}

fn moment_if_said<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<core_rows::scope::Moment>, D::Error> {
    Ok(Option::<core_rows::scope::Moment>::deserialize(reader).unwrap_or_default())
}

#[derive(Deserialize)]
struct EntityLevel {
    _kind: ValidName,
    _label: ValidStr,
    _fields: ValidStrMap,
    level: u8,
    #[serde(default, deserialize_with = "text_if_named")]
    _text_version: Option<core_rows::document::Version>,
}

#[derive(Deserialize)]
struct RecordLevel {
    _text: ValidStr,
    _fields: ValidStrMap,
    _writer: Writer,
    _source: Source,
    level: u8,
    #[serde(default, deserialize_with = "moment_if_said")]
    _occurred: Option<core_rows::scope::Moment>,
}

#[derive(Deserialize)]
struct ClaimLevel {
    _subject: EntityId,
    _predicate: ValidName,
    _value: ValidStr,
    _holds: core_rows::scope::Window,
    _believed: core_rows::scope::Window,
    _writer: Writer,
    _source: Source,
    level: u8,
    _belief: core_rows::memory::BeliefState,
    _approval: core_rows::memory::ApprovalState,
    _supersedes: Option<ClaimId>,
    _replaced_by: Option<ClaimId>,
}

#[derive(Deserialize)]
struct EdgeLevel {
    _from: EntityId,
    _to: EntityId,
    _relation: ValidName,
    _weight: f32,
    level: u8,
    _writer: Writer,
}

/// Validates a content body identically to `Row::read::<T>()` and returns its `level` without heap allocations.
pub(crate) fn content_body_level(table: &Name, body: &[u8]) -> Option<u8> {
    match table.as_str() {
        "memory.claim" => postcard::from_bytes::<ClaimLevel>(body).ok().map(|b| b.level),
        "memory.record" => postcard::from_bytes::<RecordLevel>(body).ok().map(|b| b.level),
        "memory.entity" => postcard::from_bytes::<EntityLevel>(body).ok().map(|b| b.level),
        "memory.edge" => postcard::from_bytes::<EdgeLevel>(body).ok().map(|b| b.level),
        _ => None,
    }
}

/// The sensitivity level of a row of any of Memory's tables (third pass, gate-g3-3: the Gate had
/// to copy this). A content row's level is in its body, and an edit of a document has its
/// entity's. A side row (lineage, a mark, an archive mark, the record of a sweep) has the level of
/// the row it is about, while this machine holds that row. An index entry carries the level of the
/// row it indexes, and a shared count the level of its partition. An edit of a document and a text
/// operation take their entity from their KEY, not from their body (need G37).
///
/// `None` when the body does not decode (an emptied body of an erase that has begun), when the
/// row a side row is about is not held here, for a row of `memory.document` under a key that is no
/// document key, and for a row of a table that is not Memory's.
pub fn level_of(view: &dyn View, key: &RowKey, row: &Row) -> Option<u8> {
    let t = &key.table;
    match t.as_str() {
        "memory.claim" | "memory.record" | "memory.entity" | "memory.edge" => {
            return content_body_level(t, &row.body);
        }
        "memory.document" => {
            // An edit, a text operation (need G37) and a layout operation (need G48) have the level of their entity.
            let entity = view.get(&entity_key(crate::keys::entity_of_document_row(key, row)?))?;
            return content_body_level(&TABLE_ENTITY, &entity.body);
        }
        _ => {}
    }
    if let Some(about) = crate::keys::row_of_side_key(key) {
        let about_row = view.get(&about)?;
        return is_content_table(&about.table).then(|| level_of(view, &about, &about_row)).flatten();
    }
    if t.is_under(&crate::index::INDEX_PREFIX) {
        return crate::index::level_of_entry(key, row);
    }
    core_rows::conversation::stamped_level(t, &row.body)
}
