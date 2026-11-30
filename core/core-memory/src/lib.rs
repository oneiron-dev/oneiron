//! Notion 7: **Memory** (DESIGN.md 3.5; step 2, 5.1 row 7 and seams 4, 7, 8; step 3, 1.5).
//!
//! The one decision it hides: the shape of a remembered row, its lineage and its indexes.
//!
//! What the rows part holds (the index kernels are the module `index`, by their own builder):
//! - the three shapes, record, entity (with a text document of stamped edits) and claim
//!   (bitemporal; a change of belief is a newer claim beside the old one), and the edges between
//!   entities ([`shapes`]); the contact, a party outside the vault ([`contact`]);
//! - lineage: a derived row names its sources, and from that alone follow who may read it and
//!   what an erase, a redaction and a retention drop must reach ([`lineage`]);
//! - the life of a row, step 3's table 1.5, with its invariants ME-1 to ME-13 ([`life`]), and the
//!   moves that answer with a batch ([`moves`]); the marks a row leaves behind ([`marks`]);
//! - the scoped read and the plain search, handed the reader's scope value and narrowing before
//!   any cut or count ([`read`]);
//! - how far content is believed ([`belief`]); Memory's own kinds ([`kinds`]);
//! - the join of the rows and the index kernels ([`indexing`], second pass): what each shape's
//!   index entry is told, and [`index_arrived`] (and, third pass, [`index_arrived_many`]) for rows
//!   already stored.
//! - third pass, for the notions above Memory: the marks that arrive from another machine
//!   ([`arrived`]: [`erase_arrived`], [`delete_arrived`]); the erase's life to its end at `tick`,
//!   one step per marker, and its report ([`erase_steps`]); the keys of the side rows and markers
//!   both ways ([`keys`]) and a public [`level_of`]; the read door for a body behind a view the
//!   Gate narrowed ([`narrowed`]); the writer classes of the core's upkeep and of a machine.
//!
//! One list per sort for the Gate: [`kinds`], [`words`], [`purposes`], [`words::work`], and
//! [`INVARIANTS`]; each holds the index kernels' part too.
//!
//! A row's four scope keys are its `Place`, four fields with no default, so a write that omits one
//! cannot be expressed:
//!
//! ```compile_fail
//! let w = core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("doc.world"), &[]);
//! let place = core_rows::scope::Place { world: w, facet: core_rows::scope::Axis::Whole, relationship: core_rows::scope::Axis::Whole };
//! ```
//!
//! With all four keys written out, it is a place:
//!
//! ```
//! use core_rows::scope::Axis::Whole;
//! let w = core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("doc.world"), &[]);
//! let place = core_rows::scope::Place { world: w, facet: Whole, relationship: Whole, project: Whole };
//! assert_eq!(place, core_rows::scope::Place::whole_world(w));
//! ```
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`EntityId`],
//! [`TABLE_ENTITY`], [`EntityBody`] with `new`, [`entity_draft`], [`read_entity`]; and the module
//! `index` (written by its own builder) behind the interface this file's builder and the index
//! builder share (see `ARCHITECTURE.md`, "Memory in two parts"). The two halves are joined since
//! the second pass (`NOTES.md`, "Second pass").

use core_base::fingerprint::Purpose;
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::{Draft, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod arrived;
pub mod belief;
pub mod contact;
pub mod erase_steps;
pub mod index;
pub mod indexing;
pub mod keys;
mod kinds;
pub mod life;
pub mod lineage;
pub mod marks;
pub mod moves;
pub mod narrowed;
pub mod read;
pub mod shapes;
pub mod words;

#[cfg(test)]
mod tests_second_pass;

pub use arrived::{Arrived, MarkLanding, delete_arrived, erase_arrived, redaction_arrived};
pub use belief::{approval_at_birth, may_replace, source_fits_writer, states_beliefs, writes_content};
pub use contact::{KIND_CONTACT, NewContact, PREDICATE_ADDRESS, add_contact, contact_id, contacts_for_address};
pub use erase_steps::{EraseProgress, EraseStep, HolderFacts, Needs, carry_step, erase_progress, purge_step, sweep_step};
pub use indexing::{index_arrived, index_arrived_many};
pub use keys::{
    document_key_parts, entities_of_part, entity_of_document_key, erase_marker_key, row_of_archive_key, row_of_erase_marker,
    row_of_lineage_key, row_of_mark_key, row_of_side_key,
};
pub use kinds::kinds;
pub use life::{
    APPROVAL_LIFE, ApprovalMove, ApprovalState, BELIEF_LIFE, BeliefMove, BeliefState, INVARIANTS, PRESENCE_LIFE,
    PresenceMove, PresenceState,
};
pub use lineage::{
    DERIVED_ON_ERASE, DerivedOnErase, EraseStatement, Lineage, Reach, Reached, SealCause, SourceMark, admits, derived_from,
    erase_statement, lineage_for, lineage_key, lineage_of, parts_of, seal_arrival, sources_admit,
};
pub use marks::{EraseCase, Mark, SweptHere, archive_key_of, case_kept, erase_case, is_archived, mark_key_of, mark_of, presence, swept_here};
pub use moves::{
    DeleteCause, DocumentChange, NewClaim, NewEdge, NewRecord, WayIn, accept_claim, admit_way_in, archive,
    close_erase_case, confirm_erase, delete, document_text, drop_by_retention, edit_document, erase_begin, purge,
    put_edge, put_entity, put_record, redact, reject_claim, restore, set_edge_weight, state_claim, supersede_claim,
    sweep_done, withdraw_claim,
};
pub use read::{
    Filter, Found, Seen, claims_about, count_rows, narrow_hits, plain_search, read_by_kind, read_by_place, read_by_time,
    read_claim, read_document, read_entity_seen, read_record, read_row, read_rows,
};
pub use shapes::{
    ClaimBody, ClaimId, DocumentEdit, EdgeBody, RecordBody, RecordId, Source, Stake, WriteContext, Writer, WriterClass,
    claim_id, claim_key, document_key, edge_key, entity_id, entity_key, level_of, record_id, record_key,
};
pub use words::words;

/// Every purpose Memory declares, the index kernels' included, for
/// `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<Purpose> {
    [EntityId::PURPOSE, RecordId::PURPOSE, ClaimId::PURPOSE].into_iter().chain(index::INDEX_PURPOSES.iter().copied()).collect()
}

core_base::typed_id!(
    /// The id of an entity: durable identity.
    pub EntityId, "memory.entity"
);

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
