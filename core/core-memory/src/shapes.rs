//! The three shapes of a remembered row, their ids and their keys (DESIGN.md 3.5; ARCH-0035
//! `#primitives-title`: "Record is immutable evidence; Entity is durable identity; Claim is a
//! bitemporal belief over evidence"), the text document of an entity, and the edges between entities.
//!
//! Every row carries who wrote it, when, where it sits and what it came from. Who and when are the
//! Gate's [`core_rows::store::Stamp`]; where is the row's [`Place`], whose four keys are four fields with
//! no default, so a write that omits one cannot be expressed; what it came from is the row's
//! [`crate::Lineage`], kept beside the row (ARCH-0099 1.3: "In the side table, not in the row's body").

use crate::life::{ApprovalState, BeliefState};
use crate::words;
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Window};
use core_rows::store::{KindDecl, Row, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

core_base::typed_id!(
    /// The id of a record: immutable evidence.
    pub RecordId, "memory.record"
);
core_base::typed_id!(
    /// The id of a claim: one belief. A change of belief is a newer claim with an id of its own.
    pub ClaimId, "memory.claim"
);

/// The table records live in, whichever kind declared them.
pub const TABLE_RECORD: Name = Name::new("memory.record");
/// The table claims live in, keyed by their subject first.
pub const TABLE_CLAIM: Name = Name::new("memory.claim");
/// The table of an entity's text document: one row per stamped edit.
pub const TABLE_DOCUMENT: Name = Name::new("memory.document");
/// The table of edges between entities.
pub const TABLE_EDGE: Name = Name::new("memory.edge");
/// The table of lineage: one row per derived row, keyed by the derived row's key.
pub const TABLE_LINEAGE: Name = Name::new("memory.lineage");
/// The table of marks that keep a row from coming back (delete, erase) or say it was redacted.
pub const TABLE_MARK: Name = Name::new("memory.mark");
/// The table of archive marks: local to one machine.
pub const TABLE_ARCHIVED: Name = Name::new("memory.archived");
/// The table of the sweeps of an erase done on this machine: one row per erase, keyed by the row
/// the erase was asked for. Local to one machine (third pass; `crate::erase_steps`).
pub const TABLE_ERASE_SWEPT: Name = Name::new("memory.erase_swept");

pub const KIND_RECORD: Name = Name::new("memory.record");
pub const KIND_CLAIM: Name = Name::new("memory.claim");
pub const KIND_DOCUMENT_EDIT: Name = Name::new("memory.document_edit");
pub const KIND_EDGE: Name = Name::new("memory.edge");
pub const KIND_LINEAGE: Name = Name::new("memory.lineage");
pub const KIND_REDACTION_MARK: Name = Name::new("memory.redaction_mark");
pub const KIND_DELETE_MARK: Name = Name::new("memory.delete_mark");
pub const KIND_ERASE_MARK: Name = Name::new("memory.erase_mark");
pub const KIND_ARCHIVE_MARK: Name = Name::new("memory.archive_mark");
pub const KIND_ERASE_SWEPT: Name = Name::new("memory.erase_swept");

/// Who wrote a row, as far as content trust needs it (DESIGN.md 3.5: "who wrote it"). The Gate
/// makes it from the proved caller; a body never hands one in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WriterClass {
    /// A human of the vault.
    Human,
    /// An agent of the vault: what it writes is a model's output.
    Agent,
    /// A writer outside the vault's people: a connector, a foreign agent, a contact.
    Outside,
    // Added in the third pass, at the end, so the stored form of the three above stays.
    // TRIAL[memory-22]: the design names no writer class for the core's upkeep or a machine; built: the core writes no content, a machine no claim and only a tool's output or an import.
    /// The core's own upkeep on this machine, for no person: a purge tried again, a sweep, a
    /// confirmation folded, an index made again (gate-g7-tick-5). It writes no content: every
    /// move that writes words, a label, a field or an edge refuses it
    /// (`crate::belief::writes_content`).
    Core,
    /// A machine of the vault acting as itself, for no person: the confirmation it sends, a row it
    /// brings in as a connector (gate-g7r-5, verbs-a-2). A machine never states a belief: it
    /// writes no claim (`crate::belief::states_beliefs`), and its content is a tool's output or
    /// an import.
    Machine,
}

/// The proved writer of a row: its id (the same as the stamp's `who`) and its class.
// TRIAL[memory-1]: the Stamp holds only an id, so the writer's class and the source label are in the body; the Gate must check `writer.id == stamp.who`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writer {
    pub id: Id,
    pub class: WriterClass,
}

/// Where the content came from: the seven labels of ARCH-0040 (`Claim.source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    /// A person's own statement.
    UserStated,
    /// Witnessed behaviour or conversation.
    Observed,
    /// Reasoned from evidence already in the vault.
    Inferred,
    /// A model's own derivation.
    Generated,
    /// Written by a peer agent of the vault about another resident.
    PeerStated,
    /// Brought in by a bulk import.
    Imported,
    /// The answer of something outside: the web, a connector, a tool.
    ToolOutput,
}

/// How much hangs on a claim (ARCH-0040, axis G3). Which claims are critical is the kind's or
/// the Setting's to say; it is handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stake {
    Ordinary,
    Critical,
}

/// What the Gate hands every write of Memory: the proved writer and the moment of the write, which
/// is the recording clock the stamp will carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteContext {
    pub writer: Writer,
    pub at: Moment,
}

/// The body of a record: immutable evidence. Its words change only by a redaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordBody {
    pub text: String,
    pub fields: BTreeMap<String, String>,
    pub writer: Writer,
    pub source: Source,
    /// The sensitivity level (see `core_scope::Sight::floor`).
    pub level: u8,
}

/// The body of a claim: a belief about an entity, with two clocks. `holds` is when it is true in
/// the world; `believed` is when the vault believed it, closed in place when it is replaced or
/// withdrawn (ME-1 lets a close be written in place, nothing else).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimBody {
    pub subject: EntityId,
    pub predicate: Name,
    pub value: String,
    pub holds: Window,
    pub believed: Window,
    pub writer: Writer,
    pub source: Source,
    pub level: u8,
    pub belief: BeliefState,
    pub approval: ApprovalState,
    /// The claim this one replaces: the link from new to old.
    pub supersedes: Option<ClaimId>,
    /// The claim that replaced this one, written with the close.
    pub replaced_by: Option<ClaimId>,
}

impl ClaimBody {
    /// True when the vault believed this claim at `at` (belief time).
    pub fn believed_at(&self, at: Moment) -> bool {
        self.approval == ApprovalState::Approved && self.believed.contains(at)
    }
    /// True when the claim says it holds at `at` (valid time).
    pub fn holds_at(&self, at: Moment) -> bool {
        self.holds.contains(at)
    }
}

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
}

/// An edge between two entities. Its weight is written in place (ME-1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeBody {
    pub from: EntityId,
    pub to: EntityId,
    pub relation: Name,
    pub weight: f32,
    pub level: u8,
    pub writer: Writer,
}

/// The key of a record.
pub fn record_key(id: RecordId) -> RowKey {
    RowKey::by_id(TABLE_RECORD, id.0)
}

/// The key of an entity (the same key [`crate::entity_draft`] writes).
pub fn entity_key(id: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id.0)
}

/// The key of a claim: its subject first, so the claims about an entity are one prefix.
pub fn claim_key(subject: EntityId, id: ClaimId) -> RowKey {
    let mut k = subject.0.to_stored().to_vec();
    k.extend_from_slice(&id.0.to_stored());
    RowKey::new(TABLE_CLAIM, k)
}

/// The key of an edge: from, to, then the relation.
pub fn edge_key(from: EntityId, to: EntityId, relation: &Name) -> RowKey {
    let mut k = from.0.to_stored().to_vec();
    k.extend_from_slice(&to.0.to_stored());
    k.extend_from_slice(relation.as_str().as_bytes());
    RowKey::new(TABLE_EDGE, k)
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

/// The id of an entity from its kind and its origin (the rule above). Never from its label or its
/// fields. `crate::contact_id` is this for the contact's kind.
pub fn entity_id(kind: &Name, origin: &[u8]) -> EntityId {
    EntityId::of(&[kind.as_str().as_bytes(), origin])
}

/// The least length of content that is looked for inside an origin. Shorter content (a claim's
/// value "yes") is refused only when the origin is exactly that content.
pub const CONTENT_IN_ORIGIN_MIN: usize = 8;

/// True when rows of a kind can be erased, so that the rule of ids binds them.
// TRIAL[memory-15]: KindDecl has no field that declares a kind erasable; every kind of Memory's three shapes is taken as erasable (table 1.5: erase from any state).
pub(crate) fn erasable(kind: &KindDecl) -> bool {
    matches!(kind.shape, Shape::Record | Shape::Claim | Shape::Entity { .. })
}

fn hex(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().flat_map(|b| format!("{b:02x}").into_bytes()).collect()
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
            || holds(origin, &hex(&hash));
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

/// The stored form of a row key, used as the key of the row's lineage and of its marks.
pub(crate) fn key_bytes(key: &RowKey) -> Vec<u8> {
    postcard::to_allocvec(key).expect("a row key always encodes")
}

pub(crate) fn key_from_bytes(bytes: &[u8]) -> Option<RowKey> {
    postcard::from_bytes(bytes).ok()
}

/// The tables whose rows are remembered content: what a source and a reader may name.
pub(crate) fn is_content_table(table: &Name) -> bool {
    [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM, TABLE_EDGE, TABLE_DOCUMENT].contains(table)
}

/// The sensitivity level of a row of any of Memory's tables (third pass, gate-g3-3: the Gate had
/// to copy this). A content row's level is in its body, and an edit of a document has its
/// entity's. A side row (lineage, a mark, an archive mark, the record of a sweep) has the level of
/// the row it is about, while this machine holds that row. An index entry carries the level of the
/// row it indexes, and a shared count the level of its partition.
///
/// `None` when the body does not decode (an emptied body of an erase that has begun), when the
/// row a side row is about is not held here, and for a row of a table that is not Memory's.
pub fn level_of(view: &dyn View, key: &RowKey, row: &Row) -> Option<u8> {
    let t = &key.table;
    if let Some(about) = crate::keys::row_of_side_key(key) {
        let about_row = view.get(&about)?;
        return is_content_table(&about.table).then(|| level_of(view, &about, &about_row)).flatten();
    }
    if t.is_under(&crate::index::INDEX_PREFIX) {
        return crate::index::level_of_entry(key, row);
    }
    if *t == TABLE_ENTITY {
        row.read::<EntityBody>().map(|b| b.level)
    } else if *t == TABLE_RECORD {
        row.read::<RecordBody>().map(|b| b.level)
    } else if *t == TABLE_CLAIM {
        row.read::<ClaimBody>().map(|b| b.level)
    } else if *t == TABLE_EDGE {
        row.read::<EdgeBody>().map(|b| b.level)
    } else if *t == TABLE_DOCUMENT {
        // An edit has the level of its entity.
        let edit = row.read::<DocumentEdit>()?;
        let entity = view.get(&entity_key(edit.entity))?;
        entity.read::<EntityBody>().map(|b| b.level)
    } else {
        None
    }
}
