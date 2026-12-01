//! What Memory keeps, as values: the entity, the record, a read's filter and a search's question and hits; and the
//! calls a body may make of Memory ([`MemoryCalls`]).
//!
//! Owner: Memory (`core-memory`). The values are defined once, here. Every rule of Memory (what a writer may put,
//! what is indexed, what an erase takes, what a reader is shown) stays in `core-memory`; a pack's body reaches
//! those rules only through [`MemoryCalls`], which the Gate hands it and Memory implements.

use crate::scope::{Moment, Place, Window};
use crate::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

core_base::typed_id!(
    /// The id of an entity: durable identity.
    pub EntityId, "memory.entity"
);

/// The prefix of every table of Memory's: a pack's plain table is never under it. The one constant for it.
pub const MEMORY: Name = Name::new("memory");

/// The table entities live in.
pub const TABLE_ENTITY: Name = Name::new("memory.entity");

/// The body of an entity row. Make one with [`EntityBody::new`] and set fields after; do not
/// write a struct literal outside this crate (fields may be added).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityBody {
    /// The declared kind of entity (`people.person`, `project.project`, a pack's own).
    pub kind: Name,
    /// The name shown to people.
    pub label: String,
    /// Small named facts of the entity itself.
    pub fields: BTreeMap<String, String>,
    /// The sensitivity level (see `core_scope::Sight::floor`).
    pub level: u8,
}

impl EntityBody {
    pub fn new(kind: Name, label: impl Into<String>) -> EntityBody {
        EntityBody { kind, label: label.into(), fields: BTreeMap::new(), level: 0 }
    }
    pub fn with(mut self, field: &str, value: impl Into<String>) -> EntityBody {
        self.fields.insert(field.to_string(), value.into());
        self
    }
}

/// The draft of an entity row, for a body's batch.
pub fn entity_draft(id: EntityId, place: Place, body: &EntityBody) -> Draft {
    Draft::of(RowKey::by_id(TABLE_ENTITY, id.0), body.kind.clone(), place, body)
}

/// Reads an entity by id. Narrowing to what a reader may see is done by the view the Gate gives.
pub fn read_entity(view: &dyn View, id: &EntityId) -> Option<(Row, EntityBody)> {
    let row = view.get(&RowKey::by_id(TABLE_ENTITY, id.0))?;
    let body = row.read::<EntityBody>()?;
    Some((row, body))
}

core_base::typed_id!(
    /// The id of a record: immutable evidence.
    pub RecordId, "memory.record"
);

/// The table records live in, whichever kind declared them.
pub const TABLE_RECORD: Name = Name::new("memory.record");

/// The table claims live in, keyed by their subject first.
pub const TABLE_CLAIM: Name = Name::new("memory.claim");

pub const KIND_LINEAGE: Name = Name::new("memory.lineage");

pub const KIND_ARCHIVE_MARK: Name = Name::new("memory.archive_mark");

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

/// The key of a record.
pub fn record_key(id: RecordId) -> RowKey {
    RowKey::by_id(TABLE_RECORD, id.0)
}

/// A record to put: immutable evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRecord {
    pub place: Place,
    pub text: String,
    pub fields: BTreeMap<String, String>,
    pub source: Source,
    pub level: u8,
    /// The rows its words came from; empty for ground truth.
    pub written_from: Vec<RowKey>,
    /// What makes this record one of its own (see `core_memory::record_id`).
    pub origin: Vec<u8>,
}

core_base::typed_id!(
    /// The id of a claim: one belief. A change of belief is a newer claim with an id of its own.
    pub ClaimId, "memory.claim"
);

/// How much hangs on a claim (ARCH-0040, axis G3). Which claims are critical is the kind's or
/// the Setting's to say; it is handed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stake {
    Ordinary,
    Critical,
}

/// A claim to state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewClaim {
    pub subject: EntityId,
    pub predicate: Name,
    pub value: String,
    /// When it holds in the world.
    pub holds: Window,
    pub place: Place,
    pub source: Source,
    pub stake: Stake,
    pub level: u8,
    /// The rows its words came from (its sources); empty for ground truth.
    pub written_from: Vec<RowKey>,
    /// What makes this claim one of its own (see `core_memory::claim_id`).
    pub origin: Vec<u8>,
}

/// An entity to put, with its document when its kind declares a text document (need: a body
/// writes an Entity with a document).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEntity {
    /// What makes this entity one of its own (see `core_memory::entity_id`): never its label or a field.
    pub origin: Vec<u8>,
    pub place: Place,
    /// The name shown to people.
    pub label: String,
    /// Small named facts of the entity itself.
    pub fields: BTreeMap<String, String>,
    pub level: u8,
    /// The whole text of its document after this write; `None` leaves the document as it is.
    pub document: Option<String>,
    /// Where the document's words came from.
    pub source: Source,
    /// The rows its words came from (its sources); empty for ground truth.
    pub written_from: Vec<RowKey>,
}

/// The word of a refusal by a [`MemoryCalls`] that does not make the move asked (a stand-in of a test).
pub const MOVE_NOT_MADE: Name = Name::new("memory.move_not_made");

fn move_not_made<T>(what: &str) -> Result<T, Refusal> {
    Err(Refusal::new(MOVE_NOT_MADE, format!("this Memory does not make the move {what}")))
}

/// A row the reader may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub key: RowKey,
    pub row: Row,
}

/// What a read by kind, place and time selects. Every part is optional; an empty filter selects
/// every row of the table.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Filter {
    /// Only rows of these kinds; empty means every kind.
    pub kinds: Vec<Name>,
    /// Only rows that sit inside this place.
    pub inside: Option<Place>,
    /// Only rows written in this window (the recording clock).
    pub written: Window,
}

impl Filter {
    /// True when the row is of a kind, at a place and written at a moment this filter selects.
    pub fn selects(&self, row: &Row) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&row.kind))
            && self.inside.is_none_or(|p| row.place.is_inside(&p))
            && self.written.contains(row.stamp.when)
    }
}

/// A hit of the plain search, read back through the reader's scope.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub hit: Hit,
    pub row: Row,
}

/// A plain search.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Query {
    pub words: Option<String>,
    pub vector: Option<Vec<f32>>,
    /// The embedding space `vector` was made in (the id the host's embedder names for its resolved model). A row's
    /// vector is scored only against a query of its own space; `None` is the space of an embedder that names none.
    pub vector_space: Option<Id>,
    /// Only rows of these kinds' tables; empty means every table.
    pub tables: Vec<Name>,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub row: RowKey,
    pub score: f32,
}

/// What a pack's body may ask of Memory while it runs, through a view the Gate narrowed. The body is handed this
/// by the core (`CoreCalls::memory` of the pack contract); it never names Memory's crate.
///
/// A put and an archive answer with the batch Memory's rules make (the row, its index entries, its marks and
/// lineage); the body puts that batch in its answer and the Gate applies it. The reads trust the view to have
/// dropped what the reader may not see.
pub trait MemoryCalls {
    /// Puts a record of a kind whose shape is `Record`.
    fn put_record(&self, view: &dyn View, kind: &KindDecl, cx: &WriteContext, new: NewRecord) -> Result<(RecordId, Batch), Refusal>;
    /// Archives the row at `key`: a mark of this machine.
    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal>;
    /// Puts an entity of a kind whose shape is `Entity`, or rewrites its small facts in place, and with
    /// `new.document` writes its text document, in ONE batch (the entity, the edit, their lineage and index
    /// entries). It reaches no row the reader is not shown: a source named in `new.written_from` that the
    /// reader may not read refuses the whole move, the same as a source that is not there. It writes no kind
    /// but `kind` and Memory's own side rows; whether `kind` is the pack's own is the Gate's to judge.
    fn put_entity(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewEntity) -> Result<(EntityId, Batch), Refusal> {
        move_not_made("put_entity")
    }
    /// Puts an entity as [`MemoryCalls::put_entity`] does and states claims ABOUT IT in the same batch, so the two
    /// land in one commit: each claim's `subject` is set to the entity put (a body does not know the id before the
    /// put). It reaches nothing the two moves it joins do not: a source of the entity or of a claim that the reader
    /// is not shown refuses the whole move.
    fn put_entity_with_claims(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewEntity, _claims: Vec<(&KindDecl, NewClaim)>) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
        move_not_made("put_entity_with_claims")
    }
    /// States a claim of a kind whose shape is `Claim` about an entity the reader is shown, with its sources
    /// named. Approved at birth or held for approval by Memory's own rule. It reaches no row the reader is not
    /// shown: a source or a subject the reader may not read refuses the whole move, the same as one that is
    /// not there; nothing of such a row is copied in.
    fn state_claim(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewClaim) -> Result<(ClaimId, Batch), Refusal> {
        move_not_made("state_claim")
    }
    /// Puts one row of a plain table (a kind whose shape is `Table`, in a table that is not Memory's) that
    /// names its sources: the row and its lineage in one batch, so the reader rule and an erase of a source
    /// reach it. It reaches no row the reader is not shown: a source the reader may not read refuses the
    /// whole move. It writes into no table of Memory's and of no other kind than `kind`.
    fn put_table_row(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _row: Draft, _written_from: &[RowKey]) -> Result<Batch, Refusal> {
        move_not_made("put_table_row")
    }
    /// One row by its key, as the narrowed view gives it; `None` when it is not there, withheld or not shown.
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row>;
    /// The rows of a table the filter selects, in key order, cut at `limit` (0: no cut).
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen>;
    /// The one plain search over the index rows the view gives, each hit read back through the view.
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_names_the_embedding_space_of_its_vector_and_names_none_unless_told() {
        let plain = Query { words: Some("heron".into()), ..Query::default() };
        assert_eq!(plain.vector_space, None, "a query written before the space had a name names none");
        let space = Id::of(core_base::fingerprint::Purpose::new("test.rows.space"), &[b"model at a resolved commit"]);
        let asked = Query { vector: Some(vec![1.0, 0.0]), vector_space: Some(space), ..plain.clone() };
        assert_ne!(asked, Query { vector_space: None, ..asked.clone() }, "two queries of one vector in two spaces are two questions");
    }
}
