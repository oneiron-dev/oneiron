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

pub use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft, read_entity};

pub mod arrived;
pub mod belief;
pub mod body_moves;
pub mod children;
pub mod contact;
pub mod erase_steps;
pub mod goes_with;
pub mod holders;
pub mod index;
pub mod indexing;
pub mod kept_readers;
pub mod keys;
mod kinds;
pub mod layout_ops;
pub mod life;
pub mod lineage;
pub mod marks;
pub mod moves;
pub mod narrowed;
pub mod read;
pub mod shapes;
mod source_in_batch;
pub mod stored;
pub mod text_ops;
pub mod word_band;
pub mod words;

#[cfg(test)]
mod tests_holders_readers;
#[cfg(test)]
mod tests_kept_readers;
#[cfg(test)]
mod tests_marks_by_key;
#[cfg(test)]
mod tests_second_pass;

pub use arrived::{
    Arrived, MarkLanding, delete_arrived, delete_arrived_with, erase_arrived, erase_arrived_with,
    redaction_arrived,
};
pub use belief::{
    KEY_HOLD_OUTSIDE_CLAIMS, approval_at_birth, approval_at_birth_admitted, approval_at_birth_with,
    may_replace, source_fits_writer, states_beliefs, writes_content,
};
pub use body_moves::{
    SideRows, accept_claim_shown, closed_by_a_mark, closed_by_a_mark_for, could_see_erased,
    delete_of_own_kind, delete_of_own_kind_with_children, delete_of_table_row, kept_out_by_a_mark,
    put_entity_with_claims, put_entity_with_claims_admitted, put_entity_with_claims_over,
    put_entity_with_document, put_table_row, put_table_row_for, rows_written_from, sources_of,
    sources_seen, state_claim_about_record, state_claim_about_record_holding_outside,
    state_claim_from_shown, state_claim_from_shown_admitted, state_claim_from_shown_for,
    state_claim_from_shown_for_holding_outside, supersede_claim_shown,
    supersede_claim_shown_holding_outside, withdraw_claim_shown,
};
pub use children::{ChildPick, children_of, delete_with_children, erase_with_children};
pub use contact::{
    KIND_CONTACT, NewContact, PREDICATE_ADDRESS, add_contact, contact_id, contacts_for_address,
};
pub use erase_steps::{
    EraseProgress, EraseStep, Erased, HolderFacts, Needs, carry_step, erase_progress, purge_step,
    sweep_step, sweep_step_scrubbed,
};
pub use goes_with::{KIND_GOES_WITH, TABLE_GOES_WITH, bind_goes_with, goes_with_erase_of};
pub use holders::{
    birth_source_of, has_other_held_dependency, has_other_held_dependency_outside, held_from,
    held_rows_carried_by, holders_key, holders_of, holders_without, is_held, may_open_held,
    owner_access_key, owner_access_of, owner_access_step, owner_act_of_step, readers_only_named,
    row_named_by, row_of_holders_key, rows_with_holders, shown_ignoring_archive,
};
pub use indexing::{
    RECORD_INDEXED_FIELDS, enters_shared_index, index_arrived, index_arrived_many, record_words,
};
pub use keys::{
    document_key_parts, entities_of_part, entity_of_document_key, erase_marker_key,
    row_of_archive_key, row_of_erase_marker, row_of_lineage_key, row_of_mark_key, row_of_side_key,
};
pub use kinds::kinds;
pub use life::{
    APPROVAL_LIFE, ApprovalMove, ApprovalState, BELIEF_LIFE, BeliefMove, BeliefState, INVARIANTS,
    PRESENCE_LIFE, PresenceMove, PresenceState,
};
pub use lineage::{
    DERIVED_ON_ERASE, DerivedOnErase, EraseStatement, ErasedWith, Held, LINEAGE_BY_SOURCE, Lineage,
    Reach, Reached, SealCause, SourceMark, Walk, admits, band_and_sources, derived_from,
    erase_statement, erased_with, lineage_draft, lineage_for, lineage_held, lineage_key,
    lineage_of, parts_of, plain_row_shown_to, plain_row_shown_to_acting_for_its_holder,
    plain_row_shown_to_with_packs, seal_arrival,
};
pub use marks::{
    EraseCase, Mark, SweptHere, archive_key_of, case_kept, erase_case, erase_marks_by_key,
    is_archived, mark_key_of, mark_of, presence, swept_here, swept_record,
};
pub use moves::{
    AdmitsImport, DeleteCause, DocumentChange, NewClaim, NewEdge, NewEntity, NewRecord, WayIn,
    accept_claim, admit_way_in, archive, close_erase_case, confirm_erase, delete, delete_with,
    document_rows, document_text, drop_by_retention, edit_document, edit_text, erase_begin,
    erase_taken, erase_taken_with, fork_and_edit, fork_document, import_document, purge, put_edge,
    put_entity, put_record, redact, reject_claim, restore, set_edge_weight, state_claim,
    state_claim_holding_outside, supersede_claim, supersede_claim_holding_outside, sweep_done,
    withdraw_claim,
};
pub use narrowed::{ReaderScope, ScopeSeal};
pub use read::{
    ChainEnd, Cursor, Filter, Found, Seen, WordCorpusStats, believed_about, claims_about,
    count_rows, document_given_to_one_reader, erase_target, narrow_hits, plain_search,
    read_by_kind, read_by_place, read_by_time, read_claim, read_document,
    read_document_acting_for_its_holder, read_document_at, read_document_by_one_reader,
    read_document_for_its_caller, read_entity_seen, read_named_text_by_each_reader, read_page,
    read_record, read_row, read_row_acting_for_its_holder, read_row_by_one_reader,
    read_row_for_its_caller, read_row_ignoring_archive, read_rows, readers_field_admits,
    readers_field_admits_acting_for_its_holder, readers_field_admits_as, succession,
    word_corpus_stats, write_target,
};
pub use shapes::{
    ClaimBody, ClaimId, DocumentEdit, EdgeBody, RecordBody, RecordId, Source, Stake, WriteContext,
    Writer, WriterClass, claim_id, claim_key, document_key, edge_key, entity_id, entity_key,
    level_of, record_id, record_key,
};
pub use source_in_batch::{
    SeesReading, put_edge_in_batch, put_entity_in_batch, put_entity_with_claims_from_own_rows,
    put_entity_with_claims_from_own_rows_holding_outside, put_record_in_batch,
    put_table_row_in_batch, put_table_row_in_batch_for, put_table_row_in_batch_judged,
    sources_read_as_the_batch_writes,
};
pub use stored::Body;
pub use word_band::seal_word_band;
pub use words::words;

/// Every purpose Memory declares, the index kernels' included, for
/// `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<Purpose> {
    [
        EntityId::PURPOSE,
        RecordId::PURPOSE,
        ClaimId::PURPOSE,
        marks::PURPOSE_ERASED_KEY,
        word_band::PURPOSE_WORD_BAND,
    ]
    .into_iter()
    .chain(index::INDEX_PURPOSES.iter().copied())
    .collect()
}
