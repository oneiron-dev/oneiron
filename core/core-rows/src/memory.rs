//! What Memory keeps, as values: the entity, the record, the stored forms of a claim and of an edge, a read's filter
//! and a search's question and hits; and the calls a body may make of Memory ([`MemoryCalls`]).
//!
//! Owner: Memory (`core-memory`). The values are defined once, here. Every rule of Memory (what a writer may put,
//! what is indexed, what an erase takes, what a reader is shown) stays in `core-memory`; a pack's body reaches
//! those rules only through [`MemoryCalls`], which the Gate hands it and Memory implements.

use crate::document::{DocumentId, DocumentRead, TextChange, Version};
use crate::layout::{
    ContainerId, CutWritten, DocumentCut, DocumentEdits, LayoutChange, LayoutRead,
};
use crate::scope::{Moment, Place, Window};
use crate::shipped::{ShippedBranch, ShippedRef, ShippedText};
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

/// The entities by the ids their field `about` names, one id a line in its stored form as hex text (a note's `about`):
/// each entity row filed under the stored form of every such id (job oneiron-engine-perf-build-opus-20261229), kept
/// beside the rows by the store the Gate opens, so that a list of what is about one thing reads the entities that name
/// it and not every entity. A line that does not read as an id files nothing. No row, stored form or peer's copy
/// carries it.
pub const ENTITY_BY_ABOUT: crate::store::RowIndex =
    crate::store::RowIndex { name: Name::new("memory.entity_by_about"), table: TABLE_ENTITY, keys: filed_by_about };

/// The field of an entity body whose lines [`ENTITY_BY_ABOUT`] files the entity under.
pub const ABOUT_FIELD: &str = "about";

/// The bytes of a stored id.
const STORED_ID_BYTES: usize = 33;

fn filed_by_about(row: &Row) -> std::collections::BTreeSet<Vec<u8>> {
    let Some(body) = row.read::<EntityBody>() else {
        return std::collections::BTreeSet::new();
    };
    let lines = body.fields.get(ABOUT_FIELD).map(|text| text.lines().collect::<Vec<_>>()).unwrap_or_default();
    lines
        .into_iter()
        .filter_map(|line| Id::from_stored(&core_base::hex::decode::<STORED_ID_BYTES>(line)?))
        .map(|id| id.to_stored().to_vec())
        .collect()
}

/// Shared with Memory's word index: a Project's symbol is for display, not for finding it.
pub const KIND_PROJECT: Name = Name::new("project.project");
pub const FIELD_SYMBOL: &str = "symbol";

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
    /// The version of the document's text this row was put with: the text put whole that stands, told apart by it from
    /// another put apart on a second machine (`core_memory::text_ops`). Memory's put sets it, whatever a body hands
    /// it: the text it writes, else the one the row before names. `None`: no text was put, or the row is older than the field.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "text_if_named")]
    pub text_version: Option<Version>,
}

/// The reader of the last field of an entity's body: the version where one was written, else none (the body is
/// positional, so one written before the field ends where the field would begin).
fn text_if_named<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<Version>, D::Error> {
    Ok(Option::<Version>::deserialize(reader).unwrap_or_default())
}

impl EntityBody {
    pub fn new(kind: Name, label: impl Into<String>) -> EntityBody {
        EntityBody { kind, label: label.into(), fields: BTreeMap::new(), level: 0, text_version: None }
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

/// The id of an entity from its kind and its origin: the ONE rule Memory's puts use (need SLATE-CR-6), so a body
/// finds an entity by its origin before or without a put. A pure function of its two values: it reads no row and
/// tells nothing of whether the entity stands or whether the reader is shown it (read it with `read_row`).
pub fn entity_id(kind: &Name, origin: &[u8]) -> EntityId {
    EntityId::of(&[kind.as_str().as_bytes(), origin])
}

/// The subject a claim ABOUT A RECORD is stated under (need CHAN-R3: a reaction is a claim about a turn): the
/// claims about one record are the one prefix of `claim_key` this id starts. A pure function: no entity stands
/// under it, and it reaches no row; who reads such a claim is said by [`MemoryCalls::state_claim_about_record`].
/// Three parts, so it never meets an [`entity_id`] (two parts), whatever a kind is named.
pub fn record_subject(record: RecordId) -> EntityId {
    EntityId::of(&[TABLE_RECORD.as_str().as_bytes(), &record.0.to_stored(), b"subject"])
}

/// The subject a claim about the row at `key` is stated under ([`MemoryCalls::state_claim_about_record`]): a record's
/// is [`record_subject`]; a turn of a conversation and one later message of it each have their own, made as a record's
/// is from the row's table and its whole key. `None` for a row of any other table and for a key that is no record's.
/// A pure function: it reaches no row. Three parts with the table first, so no two rows share a subject, and none
/// meets an [`entity_id`].
pub fn claim_subject_of(key: &RowKey) -> Option<EntityId> {
    use crate::conversation::{TABLE_MESSAGE, TABLE_TURN};
    if key.table == TABLE_RECORD {
        return Id::from_stored(&key.key).map(|id| record_subject(RecordId(id)));
    }
    [TABLE_TURN, TABLE_MESSAGE].contains(&key.table).then(|| {
        EntityId::of(&[
            key.table.as_str().as_bytes(),
            key.key.as_slice(),
            b"subject".as_slice(),
        ])
    })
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

/// The side table of a held row's holders: one row per row whose kind declares
/// `ReaderRule::Holders`, keyed as the lineage of the row it is about, written by Memory's move only (never by a
/// body's put), carried and erased with its row.
pub const TABLE_HOLDERS: Name = Name::new("memory.holders");

/// The kind of a row of [`TABLE_HOLDERS`].
pub const KIND_HOLDERS: Name = Name::new("memory.holders");

/// One holder of a held row (`ReaderRule::Holders`): a person by their id, or every holder of a power at the row's
/// place. Memory's move names the writer at the write; no body names a holder.
// TRIAL[cw-c-personband-1]: a `Power` holder reads nothing until the run that judges powers (the design's run 3).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Holder {
    /// A person, by their id.
    Person(Id),
    /// Every holder of this power at the row's place.
    Power(Name),
}

/// The body of a row of [`TABLE_HOLDERS`]: who holds the row (`ReaderRule::Holders`; the vault's Owner reads it
/// beside them, by Scope's one judge of his access). The list is sorted and holds each holder once. It carries no
/// word on the Owner. It can NOT reach a row's words: it is judged by Scope (`core_scope::reader::held_row_readable`)
/// with the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holders {
    /// The holders, sorted, each once.
    pub named: Vec<Holder>,
}

impl Holders {
    /// A held row's first list: it names its writer (the vault's Owner reads the row beside its holders, and his
    /// access is logged: [`TABLE_OWNER_ACCESS`]).
    pub fn of_writer(writer: Id) -> Holders {
        Holders { named: vec![Holder::Person(writer)] }
    }
    /// True when `person` is a named person holder.
    pub fn names_person(&self, person: Id) -> bool {
        self.named.iter().any(|holder| *holder == Holder::Person(person))
    }
}

/// The Owner's access log (the owner's ruling PERSONBAND-OWNER-READ, its second half: "you can open and read but
/// access gets logged"): one row for each act whose reader is the vault's Owner and that was GIVEN a held row
/// (`ReaderRule::Holders`) the Owner does not hold himself, or WROTE one. Keyed by the row's key as its holders row
/// is keyed, then the act's call and its word, so one row's records are one prefix. The Gate writes it, in the act's
/// own commit, after the check of the act's batch; no body writes, rewrites or deletes one. It goes with its row at
/// an erase, as the holders row does. Its holders and the Owner read it (`memory.owner_access`); no one else is
/// told that a record, or its row, exists.
pub const TABLE_OWNER_ACCESS: Name = Name::new("memory.owner_access");

/// The kind of a row of [`TABLE_OWNER_ACCESS`].
pub const KIND_OWNER_ACCESS: Name = Name::new("memory.owner_access");

/// What the Owner did with a held row he does not hold, as his access record names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OwnerAct {
    /// He was given its words (a read, a hit of a search, a row of a list).
    Read,
    /// He changed its words or fields.
    Edit,
    /// He archived it, or brought it back.
    Archive,
    /// He sealed it.
    Seal,
    /// He changed its band.
    Level,
    /// He deleted it.
    Delete,
    /// He erased it.
    Erase,
    /// It left the vault in an export of his.
    Export,
}

/// One record of [`TABLE_OWNER_ACCESS`]: which row, what was done, when, and the act (its receipt names who acted).
/// It can NOT carry a word, a title or a field of the row, nor any person's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerAccess {
    /// The held row.
    pub row: RowKey,
    /// What was done with it.
    pub act: OwnerAct,
    /// When: the act's recording moment.
    pub at: Moment,
    /// The act's call, by id: its receipt says who acted and for whom.
    pub call: Id,
}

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
///
/// A record has two times. When what it tells of happened is its writer's to say (`occurred`); when the vault learned
/// it is the moment of its stamp, which the Gate writes and no writer names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordBody {
    pub text: String,
    pub fields: BTreeMap<String, String>,
    pub writer: Writer,
    pub source: Source,
    /// The sensitivity level (see `core_scope::Sight::floor`).
    pub level: u8,
    /// When what it tells of happened, as its writer said: one moment, its occurred clock ([`occurred_of`]). `None`:
    /// the writer said none, or the row is older than the field.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "moment_if_said")]
    pub occurred: Option<Moment>,
}

/// The reader of the last field of a record's body: the moment where one was written, else none (the body is
/// positional, so one written before the field ends where the field would begin).
fn moment_if_said<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<Moment>, D::Error> {
    Ok(Option::<Moment>::deserialize(reader).unwrap_or_default())
}

/// The key of a record.
pub fn record_key(id: RecordId) -> RowKey {
    RowKey::by_id(TABLE_RECORD, id.0)
}

/// The proved writer that the body of the row at `key` holds, as the Gate proved it at the write: a record, a claim and
/// an edge each hold theirs. `None` for any other row: only its stamp names its writer.
pub fn writer_held(key: &RowKey, row: &Row) -> Option<Writer> {
    match &key.table {
        table if *table == TABLE_RECORD => row.read::<RecordBody>().map(|body| body.writer),
        table if *table == TABLE_CLAIM => row.read::<ClaimBody>().map(|body| body.writer),
        table if *table == TABLE_EDGE => row.read::<EdgeBody>().map(|body| body.writer),
        _ => None,
    }
}

/// An edge to put between two entities.
#[derive(Clone, Debug, PartialEq)]
pub struct NewEdge {
    pub from: EntityId,
    pub to: EntityId,
    pub relation: Name,
    pub weight: f32,
    pub place: Place,
    pub level: u8,
    pub written_from: Vec<RowKey>,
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
    /// When what it tells of happened, where its writer knows. No field says when the vault learned it: the stamp of
    /// the write does.
    pub occurred: Option<Moment>,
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

/// Whether a claim is still believed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeliefState {
    Believed,
    Replaced,
    Withdrawn,
}

/// Whether a claim is approved. `Written` is the moment of birth, never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApprovalState {
    Written,
    Approved,
    /// Read for review and not built on.
    Proposed,
    Rejected,
}

/// The stored form of a claim: a belief about an entity, with two clocks. `holds` is when it is true in
/// the world; `believed` is when the vault believed it, closed in place when it is replaced or
/// withdrawn (ME-1 lets a close be written in place, nothing else).
///
/// A body decodes a claim row it was handed with `row.read::<ClaimBody>()`. The form reaches no row: a body
/// holds only the rows the view of its act gives. A claim is stated with [`MemoryCalls::state_claim`], which
/// keeps Memory's rules (who may state what, approval at birth, the sources, the index). A draft of this form
/// made by hand keeps none of them: do not write one.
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
    /// The time the claim says it holds, its occurred clock; `None` for a claim that names none ([`Window::ALWAYS`]).
    pub fn dated(&self) -> Option<Window> {
        (self.holds != Window::ALWAYS).then_some(self.holds)
    }
}

/// Need G45: the key of the row of the text operation `op` of `entity`'s document (an operation of any line of it),
/// to name a revision among the sources (`written_from`) of a row, a record or an edge: one that stands, or one this
/// act's edit, fork or import just put in the batch the row joins (`MemoryCalls::put_table_row_in_batch` and its
/// kin). The key Memory writes the operation under (`core_memory::text_ops::op_key`). It can NOT reach anything: a
/// key is a name, and a source the act's reader is not given refuses the move that names it.
pub fn document_op_key(entity: EntityId, op: crate::document::OpId) -> RowKey {
    let mut k = entity.0.to_stored().to_vec();
    k.extend_from_slice(&op.0.to_stored());
    RowKey::new(Name::new("memory.document"), k)
}

/// The key of a claim: its subject first, so the claims about an entity are one prefix.
pub fn claim_key(subject: EntityId, id: ClaimId) -> RowKey {
    let mut k = subject.0.to_stored().to_vec();
    k.extend_from_slice(&id.0.to_stored());
    RowKey::new(TABLE_CLAIM, k)
}

/// The subject and the id of the claim at `key`, the other way round from [`claim_key`]; `None` for a key
/// that is not a claim's. It reads the key alone: whether the claim is there is the view's to say.
pub fn claim_of_key(key: &RowKey) -> Option<(EntityId, ClaimId)> {
    if key.table != TABLE_CLAIM || key.key.len() != 66 {
        return None;
    }
    Some((EntityId(crate::store::subject_of_key(&key.key)?), ClaimId(Id::from_stored(&key.key[33..])?)))
}

/// One claim named by its subject and its id: the input of the core's verbs on a claim that stands
/// (`memory.withdraw_claim`), written as a body writes any input. It names a claim and reaches none: the verb is
/// judged by the Gate for its caller like any other call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRef {
    pub subject: EntityId,
    pub id: ClaimId,
}

impl ClaimRef {
    /// The claim at `key`; `None` for a key that is not a claim's ([`claim_of_key`]).
    pub fn of_key(key: &RowKey) -> Option<ClaimRef> {
        claim_of_key(key).map(|(subject, id)| ClaimRef { subject, id })
    }
}

/// What a body is told of the rows ITS OWN row names as its sources, as three counts and nothing else
/// ([`MemoryCalls::sources_seen`]): no key, no row, no place and no band of a source, and nothing of any row the
/// body's row does not itself name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourcesSeen {
    /// Sources this act's view gives.
    pub shown: usize,
    /// Sources that stand in the vault and that this act's view does not give: another place, a higher band, a
    /// moment outside the reader's window, or sealed.
    pub withheld: usize,
    /// Sources that do not stand on this machine: deleted, erased, or never held here.
    pub gone: usize,
}

/// The rows a row names as its sources, as far as an act's view gives each ([`MemoryCalls::sources_of`]): a source
/// the view gives is named by its key, one it does not give is counted and nothing more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourcesOf {
    /// The keys of the sources this act's view gives, in key order.
    pub shown: Vec<RowKey>,
    /// How many of the row's sources this act's view does not give: withheld from this act, or gone. Which of the
    /// two is not said here ([`MemoryCalls::sources_seen`] says it of a row of the pack's own kind).
    pub not_shown: usize,
}

/// The table edges between entities live in.
pub const TABLE_EDGE: Name = Name::new("memory.edge");

/// The stored form of an edge between two entities. Its weight is written in place (ME-1).
///
/// A body decodes an edge row it was handed with `row.read::<EdgeBody>()`. The form reaches nothing: a
/// body holds only the rows the view of its act gives, and no call of [`MemoryCalls`] puts an edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeBody {
    pub from: EntityId,
    pub to: EntityId,
    pub relation: Name,
    pub weight: f32,
    pub level: u8,
    pub writer: Writer,
}

/// The key of an edge: from, to, then the relation.
pub fn edge_key(from: EntityId, to: EntityId, relation: &Name) -> RowKey {
    let mut k = from.0.to_stored().to_vec();
    k.extend_from_slice(&to.0.to_stored());
    k.extend_from_slice(relation.as_str().as_bytes());
    RowKey::new(TABLE_EDGE, k)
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

/// What ONE save of a laid-out document is made on ([`MemoryCalls::edit_layout_in_batch`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutOn {
    /// An entity the save puts itself. What it is laid out as is all it says: it brings no text of its own
    /// ([`NewEntity::document`]).
    New(NewEntity),
    /// This line, at this version of its layout.
    Line(DocumentId, Version),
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

/// Where a read of the newest rows looks ([`MemoryCalls::newest`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newest {
    pub place: Place,
    pub facet: String,
    pub edited: bool,
}

/// One row of a page of [`MemoryCalls::newest_entries`]: the row as the view gives it, and its POSITION in the order of
/// the page's place: `(u64::MAX - moment)` big-endian and the encoded row key, the same bytes for one row in every
/// facet, so that the pages of several facets of one place merge into one order by comparing positions (the smaller
/// the newer; at one moment, by row key).
#[derive(Clone, Debug)]
pub struct NewestEntry {
    pub position: Vec<u8>,
    pub seen: Seen,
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

/// The occurred clock of a row of `table`: the time a claim says it holds ([`ClaimBody::dated`]), or the moment a record
/// says it occurred ([`RecordBody::occurred`]), as a stretch that ends where it starts. `None`: the row says neither, and
/// has the clock of its write alone, as every row of another table has.
pub fn occurred_of(table: &Name, row: &Row) -> Option<Window> {
    if *table == TABLE_CLAIM {
        return row.read::<ClaimBody>()?.dated();
    }
    if *table == TABLE_RECORD {
        let at = row.read::<RecordBody>()?.occurred;
        return at.map(|_| Window { from: at, until: at });
    }
    None
}

/// What a read by a row's two clocks asks beside its [`Filter`] ([`MemoryCalls::read_by_clocks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ByClocks {
    /// Only rows whose occurred clock ([`occurred_of`]) meets this window ([`Window::meets`]): claims that name a time
    /// they hold and records that say when they occurred. `None`: every row the filter selects.
    pub holds: Option<Window>,
    /// The rows written last come first, so that a cut leaves out the earliest; else key order.
    pub last_written_first: bool,
}

impl ByClocks {
    /// True when the row of `table` meets the window on the occurred clock, or none is asked.
    pub fn selects(&self, table: &Name, row: &Row) -> bool {
        let meets = |asked: Window| occurred_of(table, row).is_some_and(|held| held.meets(&asked));
        self.holds.is_none_or(meets)
    }
    /// What this read keeps of `rows` of `table`, given in key order and whole: at most `limit` (0: no cut).
    pub fn pick(&self, table: &Name, mut rows: Vec<Seen>, limit: usize) -> Vec<Seen> {
        rows.retain(|seen| self.selects(table, &seen.row));
        if self.last_written_first {
            rows.sort_by_key(|seen| std::cmp::Reverse(seen.row.stamp.when));
        }
        rows.truncate(if limit == 0 { usize::MAX } else { limit });
        rows
    }
}

/// A hit of the plain search, read back through the reader's scope.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub hit: Hit,
    pub row: Row,
}

/// Visibility-narrowed corpus document count and per-term document frequencies
/// ([`MemoryCalls::word_corpus_stats`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordCorpusStats {
    pub documents: u64,
    pub term_df: BTreeMap<String, u64>,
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
    /// Only rows that stand inside one of these places ([`Place::is_inside`]); empty means wherever the reader reads. It
    /// narrows what the reader is given and never widens it: a row outside adds nothing to any count, score or cut, as
    /// if the vault did not hold it, and a place the reader may not read answers as one that holds nothing.
    pub inside: Vec<Place>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub row: RowKey,
    pub score: f32,
}

/// A step on a document line. A batch accepts operations, never a caller-built overlay.
pub struct ImportStep {
    pub kind: KindDecl,
    pub into: DocumentId,
    pub action: ImportAction,
}

pub enum ImportAction {
    Join { from: DocumentId, at: DocumentCut },
    Edit {
        at: DocumentCut,
        edits: DocumentEdits,
        source: Source,
        written_from: Vec<RowKey>,
    },
    Restore { before: DocumentCut, after: DocumentCut, source: Source },
}

/// The actual cut after each step, and the final text of each destination.
#[derive(Default)]
pub struct Imported {
    pub cuts: Vec<DocumentCut>,
    pub text: BTreeMap<DocumentId, String>,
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
    /// Restores an ARCHIVED row of the calling pack's own kind (an entity or a record it put and archived): the
    /// archive mark goes and the row is shown again; its index entries are owed (needs ENTRES-N5, LENS-N5). One
    /// answer, `memory.not_shown`, where no archived row of the pack's kind stands at `key` that the act's reader
    /// would be given but for its archive. It can NOT reach: a row of another kind, a row its reader would not be
    /// given, a deleted or an erased row; a sealed row stays sealed, for the Owner to open. A Memory that restores
    /// nothing answers `memory.move_not_made`.
    fn restore(&self, _view: &dyn View, _cx: &WriteContext, _key: &RowKey) -> Result<Batch, Refusal> {
        move_not_made("restore")
    }
    /// One ARCHIVED row of the calling pack's own kind by its key, as [`MemoryCalls::read_row`] would give it were it
    /// not archived; `None` when it is not there, not archived, of another kind, or not a row the act's reader would
    /// be given (one answer). It can NOT reach what `read_row` does not reach but for the archive: no deleted or
    /// erased row, no side row, no row another pack's kind holds. A Memory that reads no archive answers `None`.
    fn read_archived_row(&self, _view: &dyn View, _key: &RowKey) -> Option<Row> {
        None
    }
    /// The whole text document of an ARCHIVED entity of the calling pack's own kind, as
    /// [`MemoryCalls::read_document`] gives it for an entity that is shown; `None` where
    /// [`MemoryCalls::read_archived_row`] gives no entity, and where an edit is not shown to the reader. It can NOT
    /// reach more than those two reads. A Memory that reads no archive answers `None`.
    fn read_archived_document(&self, _view: &dyn View, _entity: EntityId) -> Option<String> {
        None
    }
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
    /// Need CHAN-R3: states a claim of a kind whose shape is `Claim` about the RECORD at `record`: a record of
    /// Memory's, or a turn of a conversation or one later message of it (a reaction is a claim about either), as
    /// [`MemoryCalls::state_claim`] states one about an entity: `new.subject` is set to
    /// [`claim_subject_of`] the record, and the record is named among the claim's sources, so ONLY A READER OF THE
    /// RECORD reads the claim and an erase of the record takes it. One answer, `memory.not_shown`, where no record
    /// stands at `record` that the act's reader is shown. It can NOT reach: a record the reader is not shown (not
    /// there and not shown answer the same), a looser reading of the claim than of the record, a claim kind the
    /// calling pack did not declare (the Gate's to judge). A Memory that does not make it: `memory.move_not_made`.
    fn state_claim_about_record(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _record: &RowKey, _new: NewClaim) -> Result<(ClaimId, Batch), Refusal> {
        move_not_made("state_claim_about_record")
    }
    /// Puts one row of a plain table (a kind whose shape is `Table`, in a table that is not Memory's) that
    /// names its sources: the row and its lineage in one batch, so the reader rule and an erase of a source
    /// reach it. It reaches no row the reader is not shown: a source the reader may not read refuses the
    /// whole move. It writes into no table of Memory's and of no other kind than `kind`.
    fn put_table_row(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _row: Draft, _written_from: &[RowKey]) -> Result<Batch, Refusal> {
        move_not_made("put_table_row")
    }
    /// [`MemoryCalls::put_table_row`] for a row written in the SAME batch as a source it names, and for a source that
    /// is a row of the calling pack's own plain table. `batch` is what the act's body has so far, the source's put
    /// in it (an empty batch where every source already stands); the answer is the row and its lineage, to join to
    /// `batch`. The readers of the row are judged from each such source as `batch` writes it (its place, this act's
    /// moment, its band) and from that source's own sources, and an erase of a source takes the row, across one
    /// step or two. Refused: a source that `batch` does not put and the reader is not shown, a source `batch`
    /// deletes, a ring (the row and a source of one batch that name each other), all `memory.source_not_shown`; a
    /// source of a plain table that is not of the calling pack's own kind (`memory.source_not_memory`). It can NOT
    /// reach: a row the reader is not shown, a row of another pack's kind, a table of Memory's for the row itself,
    /// a looser reading of a source than `batch` writes. A Memory that does not make it: `memory.move_not_made`.
    fn put_table_row_in_batch(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _row: Draft, _written_from: &[RowKey], _batch: &Batch) -> Result<Batch, Refusal> {
        move_not_made("put_table_row_in_batch")
    }
    /// [`MemoryCalls::put_record`] for a record written FROM a row the SAME batch puts, or from a row of the calling
    /// pack's own plain table (need CAL-N4: an event's kept text as a Record, in the batch that puts the event). `batch`
    /// is what the act's body has so far; the answer is the record, its lineage and its index entries, to join to
    /// `batch`. Each source is read and refused as [`MemoryCalls::put_table_row_in_batch`] reads and refuses it. It
    /// can NOT reach: a row the reader is not shown, a row of another pack's kind, a looser reading of a source than
    /// `batch` writes. A Memory that does not make it: `memory.move_not_made`.
    fn put_record_in_batch(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewRecord, _batch: &Batch) -> Result<(RecordId, Batch), Refusal> {
        move_not_made("put_record_in_batch")
    }
    /// Row agent-saves-a-document-version: [`MemoryCalls::put_entity`] for an entity written FROM a row the SAME batch
    /// puts (what a save says beside the row that stands for that save), so an erase of that row takes it. `batch` is
    /// what the act's body has so far; the answer is the entity, its lineage and its index entries, to join to `batch`.
    /// Each source is read and refused as [`MemoryCalls::put_table_row_in_batch`] reads and refuses it. It can NOT
    /// reach: a row the reader is not shown, a row of another pack's kind, a looser reading of a source than `batch`
    /// writes. A Memory that does not make it: `memory.move_not_made`.
    fn put_entity_in_batch(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewEntity, _batch: &Batch) -> Result<(EntityId, Batch), Refusal> {
        move_not_made("put_entity_in_batch")
    }
    /// Need SI-EDGE: an edge of the calling pack's own kind (a kind in `memory.edge`) between two entities of the
    /// pack's own kinds that `batch` puts, or that stand and the reader is shown. `batch` is what the act's body has
    /// so far; the answer is the edge, its lineage and its index entries, to join to `batch`. The edge's lineage
    /// names both ends (and `new.written_from`), each read as [`MemoryCalls::put_table_row_in_batch`] reads a source,
    /// so ONLY A READER OF BOTH ENDS reads the edge, and an erase of either end takes it. Refused: an end that is no
    /// entity of the pack's own kinds, or that `batch` does not put and the reader is not shown
    /// (`memory.source_not_shown`); every other refusal is that of a source of `put_table_row_in_batch`. It can NOT
    /// reach: a row the reader is not shown, an entity of another pack's kind, a looser reading of an end than
    /// `batch` writes. A Memory that does not make it: `memory.move_not_made`.
    fn put_edge_in_batch(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewEdge, _batch: &Batch) -> Result<Batch, Refusal> {
        move_not_made("put_edge_in_batch")
    }
    /// Deletes the row at `key`, of a kind the calling pack declares, WHOEVER wrote it (the pack's job or a person's
    /// earlier act), with what the kinds in force declare as going with it: one batch the body joins to its own, so
    /// the delete lands in the act's own commit (needs SHARE-PIECE-PURGE, CAL-N3, CE1-N2). One answer,
    /// `memory.not_shown`, where no row of the pack's kinds that the act's reader is shown stands at `key`, or where
    /// the delete would take beside it a row of another kind or one the reader is not shown. It can NOT reach: a row
    /// of another pack's kind or of the core's, a row its reader is not shown, a row already deleted or erased. A
    /// Memory that does not make it: `memory.move_not_made`.
    fn delete_own_kind(&self, _view: &dyn View, _cx: &WriteContext, _key: &RowKey) -> Result<Batch, Refusal> {
        move_not_made("delete_own_kind")
    }
    /// The whole text document of an entity the act's view shows: its edits folded in order (`""` for an entity
    /// with no edit). `None` when the entity is not there, withheld or not shown, the same as a read of the
    /// entity, and when the document has an edit this reader is not shown. It reaches no entity and no edit
    /// beyond the view of the act, and gives the text only: no edit row, no writer, no source of an edit.
    /// Need G37: the text leaves out, WITHOUT SAYING SO, an operation that waits for a cause not here and one that
    /// could not be placed; a body that must know (before it writes the document whole again) asks
    /// [`MemoryCalls::read_at`] at `DocumentId::head(entity)`, whose `waiting` and `skipped` name them.
    /// A Memory that reads no document (a stand-in of a test) answers `None`.
    fn read_document(&self, _view: &dyn View, _entity: EntityId) -> Option<String> {
        None
    }
    /// Accepts the claim `id` about `subject`, of a kind whose shape is `Claim`, that waits for approval: it is
    /// believed from this act's moment and indexed, and the claim it replaces is closed. For the verb of a pack
    /// that a PERSON calls to approve: a writer who is not a person is refused (`memory.model_over_person`), since
    /// a claim is held so that a person looks at it. It reaches no claim the act's view does not give (one that is
    /// not there and one that is not shown answer the same, `memory.not_shown`), no claim of another kind than
    /// `kind`, and it changes no word of the claim. Whether `kind` is the pack's own is the Gate's to judge.
    fn accept_claim(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _subject: EntityId, _id: ClaimId) -> Result<Batch, Refusal> {
        move_not_made("accept_claim")
    }
    /// Withdraws the believed claim at `key` ([`claim_key`]): it is closed at this act's moment and stays as
    /// history; nothing is deleted. It reaches no claim the act's view does not give (`memory.not_shown`, the same
    /// for a key where nothing stands and for a key that is not a claim's), and through the Gate's door no claim
    /// of a kind the calling pack did not declare.
    fn withdraw_claim(&self, _view: &dyn View, _cx: &WriteContext, _key: &RowKey) -> Result<Batch, Refusal> {
        move_not_made("withdraw_claim")
    }
    /// The proved writer of the act this door was made for, as Memory's content trust reads it: the act's actor,
    /// with its class from the vault's own row of that person (a human, an agent; a machine or a pack under its
    /// own Grant writes as outside the vault's people). A body puts it into the [`WriteContext`] of its moves
    /// instead of choosing a class. It reads no input of the act and tells nothing of any other person. `None`
    /// from a Memory that was made for no act (a stand-in of a test).
    fn writer(&self) -> Option<Writer> {
        None
    }
    /// How this act's view stands to the rows that the row at `row` names as its sources (the keys it was written
    /// from, by `put_table_row`, `put_entity`, `state_claim` or `put_record`): how many the view gives, how many
    /// stand and are withheld from this act, how many are gone. So a body tells "its evidence is out of this
    /// reader's reach" from "its evidence is no more". `None` when no row of the calling pack's own kind stands at
    /// `row`, when that row sits where this act's reader does not reach (its own place, moment or band: only its
    /// sources may be what withholds it), when it names no source, and from a Memory that holds no view but the
    /// body's (a stand-in of a test). It can NOT reach: a source's key, row, place or band; a row of another
    /// pack's kind or of the core's; any row the row at `row` does not itself name; whether a row stands at a
    /// place the reader does not reach; how many rows of any kind the vault holds.
    fn sources_seen(&self, _view: &dyn View, _row: &RowKey) -> Option<SourcesSeen> {
        None
    }
    /// Whether an ERASE of the row at `key` is on record on this machine, for a row of another pack's plain table whose
    /// kind the calling pack hears: so a body whose own row names such a row tells "it was erased" from "it is not given
    /// to this reader". The record is the mark Memory leaves at the key of every row an erase reaches: it is kept for
    /// good and travels; a delete leaves another. `stood_at` is the place the row stood at, where the body's own row
    /// says it; `None`: the whole of its world, which is all a mark keeps. `false`, one answer, where no erase is on
    /// record (the row stands, was deleted, or never came to this machine), for a row of any other kind, in a run whose
    /// view is narrowed to places that do not hold `stood_at`, and from a Memory that keeps no marks (a stand-in of a
    /// test). A reader who may not read where the row stood is answered too: ask it only of a row that a row shown to the
    /// act names. It can NOT reach: what was erased, when, by whom or with what else; whether a row stands.
    fn erase_recorded(&self, _view: &dyn View, _key: &RowKey, _stood_at: Option<Place>) -> bool {
        false
    }
    /// The rows that the row at `row` names as its sources (the keys it was written from, by `put_table_row`,
    /// `put_entity`, `state_claim` or `put_record`): the key of each source this act's view gives, and how many it
    /// does not give. For a row of ANY kind that this act's view gives; a body reads each named source with
    /// [`MemoryCalls::read_row`]. `None` when the act's view does not give the row at `row` (not there, withheld
    /// and not shown are one answer), when the row names no source, and from a Memory that holds no view but the
    /// body's (a stand-in of a test). It can NOT reach: the key, row, place or band of a source the view does not
    /// give (it is counted, and whether it stands is not said); a source of a source (ask again with the source's
    /// key); the sources of a row the view does not give; an edit of a document; how the row's writer read a source.
    fn sources_of(&self, _view: &dyn View, _row: &RowKey) -> Option<SourcesOf> {
        None
    }
    /// The rows of the calling pack's OWN kinds that were written from `source`: the key of every row this act's
    /// view gives that names `source` among the rows it was written from, in key order (the other way round from
    /// [`MemoryCalls::sources_of`]). Empty when the act's view does not give `source`, when no such row is given,
    /// and from a Memory that holds no view but the body's (a stand-in of a test). It can NOT reach: a row of
    /// another pack's kind or of a kind of the core's; a row this act's view does not give (it is not counted
    /// either, so the answer never tells that one stands); a row that came from `source` only through another row
    /// (ask again with that row's key); any byte of a row (read each with [`MemoryCalls::read_row`]). It reads
    /// every lineage row of the vault once: ask it for the one source at hand, not in a loop over a table.
    fn rows_written_from(&self, _view: &dyn View, _source: &RowKey) -> Vec<RowKey> {
        Vec::new()
    }
    /// One row by its key, as the narrowed view gives it; `None` when it is not there, withheld or not shown.
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row>;
    /// The vector the vault keeps of the row at `key`, and the id of the space it was made in. `None`, one answer for all
    /// of these: the row is not there, withheld or not shown (it is read first, as [`MemoryCalls::read_row`] reads it);
    /// it has no vector (its kind keeps none, its words are blank, or the fill after its write has not come to it yet); a
    /// Memory that keeps no vectors. It can NOT reach: the vector of a row this view does not give, for it tells of the
    /// row's words; which rows have one; the words it was made from.
    fn stored_vector(&self, _view: &dyn View, _key: &RowKey) -> Option<(Vec<f32>, Id)> {
        None
    }
    /// The rows of a table the filter selects, in key order, cut at `limit` (0: no cut).
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen>;
    /// One page of [`MemoryCalls::read_rows`]: of the rows of `table` the filter selects, those whose key starts with
    /// `prefix` (empty: every key) and sorts after `after` (`None`: from the first), in key order, at most `limit`
    /// (0: no cut). A list goes on by handing the key of the last row it was given as `after`; one kind's rows are
    /// asked with `Filter::kinds`. The narrowing comes before the cut: a page is short only where the rows end, or
    /// where the act's deadline cut it (`View::past_deadline`). It
    /// can NOT reach a row `read_rows` does not give, and it tells nothing of a row before `after` or outside
    /// `prefix`. For Memory's own tables, as `read_rows` is: a claim's, an edge's and an edit's key starts with its
    /// entity's id, so that id is the prefix worth asking; a record's and an entity's key is a hash of its origin
    /// and has none. A pack's plain table is read through the view (`View::scan_range`, `View::scan`): a pack that
    /// looks rows up by a prefix of their origin keeps a row of its own plain table under that origin.
    /// The body given here reads the table whole through `read_rows` and cuts, so every Memory answers it; a Memory
    /// over a range read replaces it and reads no row past the page.
    fn read_rows_after(&self, view: &dyn View, table: &Name, filter: &Filter, prefix: &[u8], after: Option<&[u8]>, limit: usize) -> Vec<Seen> {
        let mut rows = self.read_rows(view, table, filter, 0);
        rows.retain(|seen| seen.key.key.starts_with(prefix) && after.is_none_or(|after| seen.key.key.as_slice() > after));
        rows.truncate(if limit == 0 { usize::MAX } else { limit });
        rows
    }
    /// Rows of `TABLE_ENTITY` whose `about` names `about` and that `filter` selects, cut at `limit` (0: no cut).
    /// `None` when the view keeps no `ENTITY_BY_ABOUT` index (caller falls back to `read_rows`).
    /// `filter.selects(row)` runs BEFORE visibility judgement and served-row recording, and every returned row passes
    /// the exact same `in_kept_bound`, `gives`, `PresenceState::Shown`, and `level_of` checks as `read_rows`.
    fn read_entities_about(
        &self,
        view: &dyn View,
        about: Id,
        filter: &Filter,
        limit: usize,
    ) -> Option<Vec<Seen>> {
        let _ = (view, about, filter, limit);
        None
    }
    /// Need G11: the rows of `table` the filter selects, read by their two clocks: claims by the time they say they
    /// hold and records by the moment they say they occurred, whenever they were written, and any table with the rows
    /// written last first ([`ByClocks`]); at most `limit`
    /// (0: no cut). The narrowing comes before the cut. It can NOT reach a row `read_rows` does not give, and a row
    /// outside the window or past the cut is not among those the act was served. For the rows written last first it
    /// reads the table to its end, but for entities written since a moment inside a place, which Memory keeps in that
    /// order. The body given here picks from `read_rows`, so every Memory answers it; the Gate's replaces it, so that
    /// no row it leaves out is handed to the body.
    fn read_by_clocks(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        by: &ByClocks,
        limit: usize,
    ) -> Vec<Seen> {
        by.pick(table, self.read_rows(view, table, filter, 0), limit)
    }
    /// Row hole-list-index: one page of the newest entity rows inside `at.place` (of the facet `at.facet`: "" for
    /// every row, else the entity's field `kind`), by first version or (`at.edited`) newest version, from the entry
    /// after `after` (a cursor a page gave), at most `limit`, each as the view gives it; with the cursor to go on
    /// from (`None`: none left). It reads the entries and rows of the page alone. `None`: this Memory keeps no
    /// such order, and the caller reads the table as `read_rows` does.
    fn newest(&self, _view: &dyn View, _at: &Newest, _after: Option<&[u8]>, _limit: usize) -> Option<(Vec<Seen>, Option<Vec<u8>>)> {
        None
    }
    /// [`MemoryCalls::newest`], each row with its position in the order ([`NewestEntry`]), and the entries whose
    /// place `place_admits` refuses passed over before their row is read (job oneiron-engine-perf-build-opus-20261229):
    /// the place is the one the entry was filed for, and a caller that keeps only rows at some places reads no other.
    /// It reads, narrows and gives each row as `newest` does. `None`: this Memory keeps no such order, or does not give
    /// the positions; the caller reads by `newest` or the table.
    fn newest_entries(
        &self,
        _view: &dyn View,
        _at: &Newest,
        _after: Option<&[u8]>,
        _limit: usize,
        _place_admits: &dyn Fn(&Place) -> bool,
    ) -> Option<(Vec<NewestEntry>, Option<Vec<u8>>)> {
        None
    }
    /// The one plain search over the index rows the view gives, each hit read back through the view.
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found>;
    /// Row hole-list-index: the hits of [`MemoryCalls::plain_search`], best first, each read back through the view
    /// only when it is its turn: `each` is handed every hit whose row the view gives, in turn, until it answers
    /// false. A caller that is decided after a few hits reads only those rows.
    fn search_each(&self, view: &dyn View, query: &Query, each: &mut dyn FnMut(Found) -> bool) {
        for found in self.plain_search(view, query) {
            if !each(found) {
                break;
            }
        }
    }
    /// Visibility-narrowed corpus document count and per-term document frequencies over `tables`
    /// (empty: every indexed table), narrowed further to `inside` when non-empty. Every count obeys
    /// the reader's view and lineage rules identically to [`MemoryCalls::plain_search`]: rows
    /// outside the view or `inside` contribute 0. `None` from a Memory that keeps no word index.
    fn word_corpus_stats(
        &self,
        _view: &dyn View,
        _tables: &[Name],
        _inside: &[Place],
        _terms: &[String],
    ) -> Option<WordCorpusStats> {
        None
    }
    /// Row recall-walks-the-graph-from-seeds: the walk with restart over the graph index (the edges of a kind whose
    /// `Indexed::graph` is set), from the entities `seeds`, at most `steps` links deep, each edge followed both ways:
    /// every entity it reached with its weight, the seeds among them, heaviest first, ties by id. An edge is crossed
    /// only where the view gives the edge's own row and the entity at its other end, and a seed the view does not give
    /// starts nothing: the weights are those of a vault that holds no withheld row. It can NOT reach: a row (read what
    /// hangs on an entity with [`MemoryCalls::read_row`] and [`MemoryCalls::read_rows_after`]); an edge of a kind that is
    /// not indexed for the graph; any sign that an edge or an entity is withheld. A Memory that keeps no graph index
    /// answers nothing.
    fn graph_walk(&self, _view: &dyn View, _seeds: &[Id], _steps: u32) -> Vec<(Id, f32)> {
        Vec::new()
    }
    /// [`MemoryCalls::graph_walk`] over the rows inside `inside` alone (empty: wherever the reader reads), as
    /// [`Query::inside`] narrows a search: an edge is crossed only where its own row and the entity at its other end
    /// stand inside one of the places, and a seed outside them starts nothing, so the weights are those of a vault that
    /// holds no row outside. A Memory that does not narrow its walk answers nothing for places named, never more than
    /// was asked.
    fn graph_walk_inside(
        &self,
        view: &dyn View,
        inside: &[Place],
        seeds: &[Id],
        steps: u32,
    ) -> Vec<(Id, f32)> {
        if inside.is_empty() {
            self.graph_walk(view, seeds, steps)
        } else {
            Vec::new()
        }
    }
    /// Need G37: the text document `document` at the version `at` (`None`: as it stands now), with the version read
    /// and the place of each character. `None`, one answer for all of these: the entity is not there, withheld or not
    /// shown; an operation of the version is not shown to the act's reader (one hidden operation withholds the read
    /// whole, as [`MemoryCalls::read_document`] does); an operation of the version is gone (erased, or never of this
    /// entity): an erased version is missing, never read without the operation. It can NOT reach: an operation of
    /// another entity, a word an erase emptied, the writer or the sources of an operation. A Memory that reads no
    /// document answers `None`.
    fn read_at(&self, _view: &dyn View, _document: DocumentId, _at: Option<&Version>) -> Option<DocumentRead> {
        None
    }
    /// The pin of a write: the version the head of `entity`'s document stands at once `batch` (what a move of this
    /// Memory answered) is written. It can NOT reach more than the ids of operations of a document the view gives
    /// and of those the batch puts. A Memory that reads no document answers `None`.
    fn version_written(&self, _view: &dyn View, _batch: &Batch, _entity: EntityId) -> Option<Version> {
        None
    }
    /// Row hole-list-by-edit: the moment the newest row of `entity`'s document was stamped (an edit of the old door, a
    /// text or a layout operation, of any line), by the recording clock: when its text last changed; and (row
    /// turn-names-plan) who that row's stamp names, the proved actor of that newest change. `None` where
    /// [`MemoryCalls::read_at`] gives no read of its head, and where the document has no row. It can NOT reach more
    /// than that read: one moment and one actor, never a row, a source or a word. A Memory that reads no document
    /// answers `None`.
    fn document_edited(&self, _view: &dyn View, _entity: EntityId) -> Option<(Moment, Id)> {
        None
    }
    /// Row m3-notes-reads-flat-in-old-vault (q111): ONE read of the head of `entity`'s document for a note a list
    /// gives: the version its head stands at, as [`MemoryCalls::read_at`] at `DocumentId::head(entity)` gives it,
    /// and the moment and the actor of its newest row, as [`MemoryCalls::document_edited`] gives them; so a listed
    /// note costs one read of its document, not two. It can NOT reach more than those two reads, and each half is
    /// `None` where its read is. The body given here asks the two; a Memory that reads a document's rows replaces it
    /// and reads them once.
    fn head_edited(&self, view: &dyn View, entity: EntityId) -> (Option<Version>, Option<(Moment, Id)>) {
        (self.read_at(view, DocumentId::head(entity), None).map(|read| read.version), self.document_edited(view, entity))
    }
    /// Need G37 (DOCED-CURSOR): the offset in the text of `document` at `at` (`None`: as it stands) where `cursor`
    /// stands: just after its character, or, where that character was deleted, where it stood among those that remain
    /// ([`DocumentRead::offset`] answers `None` for such a cursor). `None` where [`MemoryCalls::read_at`] gives no read,
    /// and where the character is none of the version's. It can NOT reach more than that read: an offset, never a
    /// deleted or erased word. A Memory that does not place cursors answers `None`.
    fn cursor_offset(&self, _view: &dyn View, _document: DocumentId, _at: Option<&Version>, _cursor: &crate::document::TextCursor) -> Option<usize> {
        None
    }
    /// Need G37: [`MemoryCalls::read_at`] for many documents through the ONE view of the act, so every answer is of
    /// the same moment (a pin of many files); one answer per pair, in order, `None` where that one is missing. It
    /// reaches nothing `read_at` does not reach.
    fn read_many_at(&self, view: &dyn View, at: &[(DocumentId, Option<Version>)]) -> Vec<Option<DocumentRead>> {
        at.iter().map(|(document, version)| self.read_at(view, *document, version.as_ref())).collect()
    }
    /// Need G37: one operation on `document` that makes `changes` (each between two cursors of a read at `at`) on the
    /// version `at`, written by `cx`'s writer with `source`: the operation's row, its lineage (its entity and
    /// `written_from`) and the entity's index entry, in one batch; the answer is the document's version after it.
    /// An edit at an older version than the line's newest lands beside the later operations and the ONE fold joins
    /// them. Refused: an entity the reader is not shown, a version or a cursor the reader is not given
    /// (`memory.not_shown`), a fork that is not open, a kind whose shape is not an entity with a text document. It
    /// can NOT reach: another entity's document, a word an erase emptied, a row of another kind than `kind` (the Gate
    /// judges the kind). A Memory that does not make it: `memory.move_not_made`.
    #[allow(clippy::too_many_arguments)]
    fn edit(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &Version, _changes: Vec<TextChange>, _source: Source, _written_from: &[RowKey]) -> Result<(Version, Batch), Refusal> {
        move_not_made("edit")
    }
    /// Need G37: opens a fork of `document`'s entity that starts at the version `at` of `document`: one operation that
    /// inserts and deletes nothing, on the new line. The head stays as it is. Refused as [`MemoryCalls::edit`] is, and
    /// where `at` is missing for the reader (an erased or hidden operation): a fork never brings back what a read at
    /// `at` would not give. It can NOT reach more than a read at `at`. Where the kind declares a layout, the fork takes
    /// `document`'s layout with it, exactly as it stands now ([`MemoryCalls::fork_at_cut`] names an older one).
    fn fork_at(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &Version) -> Result<(DocumentId, Batch), Refusal> {
        move_not_made("fork_at")
    }
    /// Need G37 (DOCED-FORK-TEXT): [`MemoryCalls::fork_at`] and a first [`MemoryCalls::edit`] of the new fork in ONE
    /// batch, made on the text at `at`: the answer names the fork and its version after the changes. A body cannot edit a
    /// fork its own batch opens otherwise (the fork's line is not in the view until the batch lands). Refused as
    /// `fork_at` and `edit` are; it can NOT reach more than a read at `at`, and the head is left as it is. The fork takes
    /// the layout with it as `fork_at`'s does.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_and_edit(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &Version, _changes: Vec<TextChange>, _source: Source, _written_from: &[RowKey]) -> Result<(DocumentId, Version, Batch), Refusal> {
        move_not_made("fork_at_and_edit")
    }
    /// Need G37: brings the version `at` of the line `from` into the line `into` of the SAME entity (an accept by
    /// merge): one operation on `into` whose cause names `into`'s version now and `at`; the ONE fold joins both. Checked
    /// on the source itself, never on who holds a handle: `at` must be a version of `from` that the reader is given
    /// whole, and `from` a line of `into`'s entity. Refused: another entity's line (`memory.not_shown`), a version
    /// with an operation that is erased or not shown. It can NOT reach: a word an erase emptied, a line of another
    /// entity, a row of another kind than `kind`. It brings the TEXT alone, whatever the kind declares:
    /// [`MemoryCalls::import_layout`] brings the layout with it.
    fn import(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _into: DocumentId, _from: DocumentId, _at: &Version) -> Result<(Version, Batch), Refusal> {
        move_not_made("import")
    }
    /// Ordered edits and imports (both bodies where declared), or their undo. Each step reads
    /// the previous steps' rows, including the index. The door admits the resulting batch whole.
    fn import_batch(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _steps: Vec<ImportStep>,
    ) -> Result<(Imported, Batch), Refusal> {
        move_not_made("import_batch")
    }
    /// Row document-fork-keeps-the-tree: [`MemoryCalls::import`] of BOTH bodies, for a kind that declares a layout: the
    /// text at `at.text` and the layout at `at.layout` (`None`: `from`'s as it stands; a fork opened before layouts were
    /// forked has none, and brings its text alone) come into `into` by one joining operation each, in ONE batch with one
    /// rewrite of the entity's index entry. Each names `into`'s version now and the one brought in as its cause, so both
    /// histories stay whole and every container keeps its id. The answer is `into`'s cut after it. Refused as `import`
    /// is, for either body, and: a kind that declares no layout (`memory.layout_not_declared`).
    fn import_layout(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _into: DocumentId, _from: DocumentId, _at: &DocumentCut) -> Result<(DocumentCut, Batch), Refusal> {
        move_not_made("import_layout")
    }
    /// Row document-fork-keeps-the-tree: the version `document`'s layout stands at now, to compare two cuts or to name
    /// one, without its containers. `None`: the kind declares no layout (asked of the declaration alone, no row is
    /// read), or the line is a fork opened before layouts were forked. Refused as [`MemoryCalls::read_layout`] is. A
    /// Memory that reads no layout answers `None`.
    fn layout_now(&self, _view: &dyn View, _kind: &KindDecl, _document: DocumentId) -> Result<Option<Version>, Refusal> {
        Ok(None)
    }
    /// Row document-fork-keeps-the-tree: opens a fork of `document` at the cut `at` of both its bodies and makes `edits`
    /// on it (none: the fork alone), in ONE batch: what [`MemoryCalls::fork_at`] and [`MemoryCalls::fork_at_and_edit`]
    /// do for the text, for the text and the layout together. The answer names the fork, its exact base and its cut
    /// after the edits. Refused as they and [`MemoryCalls::edit_layout`] are; it can NOT reach more than reads at `at`,
    /// and the line it was opened from is left as it is.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_cut(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &DocumentCut, _edits: DocumentEdits, _source: Source, _written_from: &[RowKey]) -> Result<(DocumentId, CutWritten, Batch), Refusal> {
        move_not_made("fork_at_cut")
    }
    /// Row document-fork-keeps-the-tree: ONE save of `document`: `edits` to its text and to its layout, made at the cut
    /// `at`, in one batch with one rewrite of the entity's index entry: both land or neither. Refused as
    /// [`MemoryCalls::edit`] and [`MemoryCalls::edit_layout`] are.
    #[allow(clippy::too_many_arguments)]
    fn edit_cut(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &DocumentCut, _edits: DocumentEdits, _source: Source, _written_from: &[RowKey]) -> Result<(CutWritten, Batch), Refusal> {
        move_not_made("edit_cut")
    }
    /// Row document-fork-keeps-the-tree: takes back what changed `document` between the cuts `before` and `after`, by
    /// new operations made on `after` that make it read as at `before`: no version is reset and nothing written since
    /// `after` is lost. What was taken out since `before` comes back under fresh ids (a removed id never does), written
    /// from the rows that wrote it, so an erase of one of those reaches the copy too. A cut that names no layout takes
    /// back the text alone. The answer is the line's cut after it. Refused as [`MemoryCalls::edit_cut`] is.
    #[allow(clippy::too_many_arguments)]
    fn take_back(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _before: &DocumentCut, _after: &DocumentCut, _source: Source) -> Result<(DocumentCut, Batch), Refusal> {
        move_not_made("take_back")
    }
    /// Row document-fork-keeps-the-tree: marks exactly the cut `at` of `document` as kept frozen, where the kind asks for
    /// it ([`KindDecl::frozen_versions`]; else `memory.freeze_not_declared`): [`LayoutRead::frozen`] says so at that cut
    /// and at no other. The answer is that cut, both halves named: the pin to read it at. It locks nothing: the line
    /// and its forks are edited as before, and an erase reaches a frozen version as it reaches every other.
    fn freeze_cut(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &DocumentCut) -> Result<(DocumentCut, Batch), Refusal> {
        move_not_made("freeze_cut")
    }
    /// Need G48: the layout of the line `document` (`crate::layout`), a head or a fork, at the layout version `at`
    /// (`None`: as the line stands, with what waits of it named), with the text of every block, and for a marked text
    /// the text at `text_at` (`None`: the line's as it stands) with the marks over it. Of every layout `at` and `text_at`
    /// name one cut together, and [`LayoutRead::frozen`] is said of exactly that one.
    /// `kind` is the entity's kind and declares its ONE layout. Refused: a kind that declares no layout fitting its
    /// shape (`memory.layout_not_declared`); an entity of another kind, a row written under another layout or under
    /// one this build does not read (`memory.layout_mismatch`: never read as a weaker form); one answer,
    /// `memory.not_shown`, for an entity not there or not shown, a document one of whose rows the reader is not given,
    /// a version that is not one of this line's (another line's, or written after the fork was opened), a fork opened
    /// before layouts were forked, and a version with an erased operation (missing, never read without it). It can NOT
    /// reach: another entity's document, a word an erase emptied, a child taken out (no move brings it back), the writer
    /// or the sources of an operation. A Memory that reads no layout: `memory.move_not_made`.
    fn read_layout(&self, _view: &dyn View, _kind: &KindDecl, _document: DocumentId, _at: Option<&Version>, _text_at: Option<&Version>) -> Result<LayoutRead, Refusal> {
        move_not_made("read_layout")
    }
    /// Need G48: `changes` to `document`'s layout made at the layout version `at`, each one operation caused by the one
    /// before, in ONE batch. A change at an older version lands beside the later ones and the ONE fold joins them; a
    /// cell's value is replaced whole (no merge of text inside a cell). Refused as [`MemoryCalls::read_layout`] is, and:
    /// a change the kind's layout does not hold (`memory.layout_mismatch`), a mark over a character the line's text
    /// does not give the reader, and a change of the text of a block that does not stand (`memory.not_shown`). A text
    /// change ([`LayoutChange::Text`]) is written as characters, with the layout's step that names them in the same
    /// batch. On a fork, `at` may name the fork's base: what is made there is of the fork alone. It can NOT reach:
    /// another entity's document, a row of another kind than `kind` (the Gate judges the kind), a word an erase emptied.
    /// A Memory that does not make it: `memory.move_not_made`.
    #[allow(clippy::too_many_arguments)]
    fn edit_layout(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _document: DocumentId, _at: &Version, _changes: Vec<LayoutChange>, _source: Source, _written_from: &[RowKey]) -> Result<(Version, Batch), Refusal> {
        move_not_made("edit_layout")
    }
    /// Row agent-saves-a-document-version: [`MemoryCalls::edit_layout`] written FROM a row the SAME batch puts (`batch`:
    /// what the act's body has so far), on a line that stands or on an entity the move puts itself ([`LayoutOn::New`]),
    /// in ONE batch with one index entry. Each source is read as [`MemoryCalls::put_table_row_in_batch`] reads one, so
    /// an erase of that row takes the operations written from it and no other. The answer: the line, the version of its
    /// layout, and the rows of this move alone, to join to `batch` (none of `batch` is among them). Refused as
    /// `edit_layout` is, a new entity as [`MemoryCalls::put_entity`] is, and: one that stands already
    /// (`memory.row_exists`), one that brings a text. It can NOT reach more than those moves reach.
    #[allow(clippy::too_many_arguments)]
    fn edit_layout_in_batch(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _on: LayoutOn, _changes: Vec<LayoutChange>, _source: Source, _written_from: &[RowKey], _batch: &Batch) -> Result<(DocumentId, Version, Batch), Refusal> {
        move_not_made("edit_layout_in_batch")
    }
    /// Puts a NEW entity as [`MemoryCalls::put_entity`] does and lays its document out as [`MemoryCalls::edit_layout`]
    /// does, in ONE batch, so that nobody reads the one without the other: `laid` is asked for the changes, given the
    /// layout's root, and names what they make by the stand-ins of one call ([`crate::layout::change_of_this_call`]).
    /// Answers the entity and the version of both bodies it stands at. Refused as the two moves are. It reaches
    /// nothing the two do not. A Memory that does not make it: `memory.move_not_made`.
    fn put_entity_laid_out(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewEntity, _laid: &dyn Fn(ContainerId) -> Vec<LayoutChange>) -> Result<(EntityId, DocumentCut, Batch), Refusal> {
        move_not_made("put_entity_laid_out")
    }
    /// Row shipped-text-behind-the-vault-fork: one text a pack ships, as this vault holds it: the file the pin in force
    /// declares, checked against that pin, and the branch the vault keeps of it. `None`: the pin in force declares no
    /// text there, or the entity keeps none (every other document). Refused: a pack not in force; a text whose branches
    /// this act is not shown (never answered as the file). A Memory that knows of none answers `None`.
    fn shipped_text(&self, _which: ShippedRef<'_>) -> Result<Option<ShippedText>, Refusal> {
        Ok(None)
    }
    /// Row shipped-text-behind-the-vault-fork: opens a branch of the text `pack` ships at `path`, with `changes` made on
    /// it (handed the words it starts with), in ONE batch. The first branch of a text puts the pinned file's words on the
    /// head of the entity that keeps its branches, starts from them and is in force from then on. Where a branch is in
    /// force the new one starts from it and waits beside it. A branch of an Owner-only text that another opens is in
    /// force only when an Owner chooses it. The core puts the entity and the file's words itself: the caller hands in a
    /// name and a path, and can NOT say what the pinned words are, where they stand or whether it may choose.
    fn fork_shipped(
        &self,
        _cx: &WriteContext,
        _which: ShippedRef<'_>,
        _changes: &dyn Fn(&DocumentRead) -> Result<Vec<TextChange>, Refusal>,
        _source: Source,
        _written_from: &[RowKey],
    ) -> Result<(ShippedBranch, Batch), Refusal> {
        move_not_made("fork_shipped")
    }
    /// Row shipped-text-behind-the-vault-fork: puts the words of `branch`, a line of the entity `entity` that keeps a
    /// shipped text's branches, in force (`None`: the pinned file's again). It writes no word of either. Refused: a text
    /// kept for the Owners, to every other actor.
    fn select_shipped(&self, _cx: &WriteContext, _entity: EntityId, _branch: Option<DocumentId>) -> Result<Batch, Refusal> {
        move_not_made("select_shipped")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The body bytes of a claim and of an edge as `core-memory` wrote them on 2 Dec 2026, before the two forms
    /// became values of this crate, and the bytes of their keys.
    const CLAIM_BEFORE: &str = "21017826ad97fffc4a367d7ad535264610fbe09b57cd2392e990e5b00bdd94fe24eb0a746573742e6c696b657303746561018088d6b9ad3300018188d6b9ad33018988d6b9ad332101c1e532b34746fd75def0830159ff8417f57b1008d52d5ec0c9e472ff9efc39b20000020101012101925f9720da70e469b4d51e4a91e8a3bf8f52080ec33af9339962ca697887ebb601210131fbbedf9c83c147754dbf5233b3ab72f1907e62161ba8019d2e553da4b9fc17";
    const EDGE_BEFORE: &str = "21017826ad97fffc4a367d7ad535264610fbe09b57cd2392e990e5b00bdd94fe24eb2101e890eb5b03f65fe2018ac944f34a177befc5da378431578d9e37ec7394fa92d70a746573742e6b6e6f77730000403f012101c1e532b34746fd75def0830159ff8417f57b1008d52d5ec0c9e472ff9efc39b201";
    const CLAIM_KEY_BEFORE: &str = "017826ad97fffc4a367d7ad535264610fbe09b57cd2392e990e5b00bdd94fe24eb01925f9720da70e469b4d51e4a91e8a3bf8f52080ec33af9339962ca697887ebb6";
    const EDGE_KEY_BEFORE: &str = "017826ad97fffc4a367d7ad535264610fbe09b57cd2392e990e5b00bdd94fe24eb01e890eb5b03f65fe2018ac944f34a177befc5da378431578d9e37ec7394fa92d7746573742e6b6e6f7773";

    #[test]
    fn a_claim_and_an_edge_written_before_their_forms_moved_here_read_and_keep_their_bytes() {
        let who = Id::of(core_base::fingerprint::Purpose::new("test.rows.memory"), &[b"ann"]);
        let (ann, bo, older) = (EntityId::of(&[b"ann"]), EntityId::of(&[b"bo"]), ClaimId::of(&[b"older"]));
        let claim = ClaimBody {
            subject: ann,
            predicate: Name::new("test.likes"),
            value: "tea".into(),
            holds: Window { from: Some(Moment(1_764_547_200_000)), until: None },
            believed: Window { from: Some(Moment(1_764_547_200_001)), until: Some(Moment(1_764_547_200_009)) },
            writer: Writer { id: who, class: WriterClass::Human },
            source: Source::UserStated,
            level: 2,
            belief: BeliefState::Replaced,
            approval: ApprovalState::Approved,
            supersedes: Some(older),
            replaced_by: Some(ClaimId::of(&[b"newer"])),
        };
        let edge = EdgeBody { from: ann, to: bo, relation: Name::new("test.knows"), weight: 0.75, level: 1, writer: Writer { id: who, class: WriterClass::Agent } };
        let row_of = |frozen: &str| {
            let stamp = crate::store::Stamp { who, when: Moment(1), basis: who, machine: who };
            Row::new(Name::new("test.kind"), Place::whole_world(who), stamp, core_base::hex::decode_vec(frozen).unwrap())
        };
        assert_eq!(row_of(CLAIM_BEFORE).read::<ClaimBody>(), Some(claim.clone()), "a claim written before the move reads as the same claim");
        assert_eq!(row_of(EDGE_BEFORE).read::<EdgeBody>(), Some(edge.clone()), "an edge written before the move reads as the same edge");
        let written = |draft: Draft| core_base::hex::encode(&draft.body);
        assert_eq!(written(Draft::of(claim_key(ann, older), Name::new("test.kind"), Place::whole_world(who), &claim)), CLAIM_BEFORE, "and is written again in the same bytes");
        assert_eq!(written(Draft::of(edge_key(ann, bo, &Name::new("test.knows")), Name::new("test.kind"), Place::whole_world(who), &edge)), EDGE_BEFORE);
        assert_eq!(core_base::hex::encode(&claim_key(ann, older).key), CLAIM_KEY_BEFORE, "a claim's key is the key it had");
        assert_eq!(core_base::hex::encode(&edge_key(ann, bo, &Name::new("test.knows")).key), EDGE_KEY_BEFORE, "an edge's key is the key it had");
        assert_eq!(claim_of_key(&claim_key(ann, older)), Some((ann, older)), "a claim's key reads back as its subject and its id");
        assert_eq!(claim_of_key(&edge_key(ann, bo, &Name::new("test.knows"))), None, "an edge's key is no claim's");
        assert!(claim.believed_at(Moment(1_764_547_200_001)) && !claim.believed_at(Moment(1_764_547_200_009)), "believed from its first moment until its close");
    }

    /// The body bytes of a record as `core-memory` wrote them until 23 Dec 2026, when a record could not yet say when
    /// what it tells of happened.
    const RECORD_BEFORE: &str = concat!(
        "10746865206b6574746c65206973206f6e0104726f6f6d076b69746368656e",
        "2101c1e532b34746fd75def0830159ff8417f57b1008d52d5ec0c9e472ff9efc39b2000102",
    );

    fn record_of(occurred: Option<Moment>) -> RecordBody {
        let ann = Id::of(core_base::fingerprint::Purpose::new("test.rows.memory"), &[b"ann"]);
        RecordBody {
            text: "the kettle is on".into(),
            fields: [("room".into(), "kitchen".into())].into(),
            writer: Writer { id: ann, class: WriterClass::Human },
            source: Source::Observed,
            level: 2,
            occurred,
        }
    }

    fn row_written(body: Vec<u8>, when: Moment) -> Row {
        let who = record_of(None).writer.id;
        let stamp = crate::store::Stamp { who, when, basis: who, machine: who };
        Row::new(Name::new("test.kind"), Place::whole_world(who), stamp, body)
    }

    #[test]
    fn a_record_written_before_it_could_say_when_it_occurred_reads_as_one_that_says_none_and_keeps_its_bytes() {
        let said = format!("{RECORD_BEFORE}0180f8d6b5802d");
        let in_2019 = Some(Moment(1_546_300_800_000));
        for (bytes, occurred) in [(RECORD_BEFORE, None), (said.as_str(), in_2019)] {
            let row = row_written(core_base::hex::decode_vec(bytes).unwrap(), Moment(1));
            assert_eq!(row.read::<RecordBody>(), Some(record_of(occurred)));
            let key = record_key(RecordId::of(&[b"kettle"]));
            let again = Draft::of(key, row.kind, row.place, &record_of(occurred));
            let again = core_base::hex::encode(&again.body);
            assert_eq!(again, bytes, "it is written again in the same bytes");
        }
    }

    proptest::proptest! {
        /// A window on the occurred clock takes a record by the moment it says and by nothing else of it: whenever it
        /// was written, and one that says none in no window.
        #[test]
        fn a_window_on_the_occurred_clock_takes_a_record_by_the_moment_it_says_alone(
            ends in proptest::array::uniform2(proptest::option::of(0u64..6)),
            occurred in proptest::option::of(0u64..6),
            written in 0u64..6,
        ) {
            let [from, until] = ends.map(|end| end.map(Moment));
            let window = Window { from, until };
            let occurred = occurred.map(Moment);
            let body = postcard::to_allocvec(&record_of(occurred)).unwrap();
            let asked = ByClocks { holds: Some(window), ..ByClocks::default() };
            let taken = asked.selects(&TABLE_RECORD, &row_written(body, Moment(written)));
            proptest::prop_assert_eq!(taken, occurred.is_some_and(|at| window.contains(at)));
        }
    }
}

/// What a delete or an erase of an entity with children does with them (need TASK-DEL). One definition, named by
/// `core-memory` and `core-pack-api` alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChildPick {
    /// The whole subtree goes with it, in the same commit: each row below is in the statement, judged as its own.
    Cascade,
    /// Each child's parent becomes the deleted one's parent, or none: the children are written again, not taken.
    /// Only a parent of the same kind that stands and that the caller is shown is handed them.
    Promote,
}
