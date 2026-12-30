//! Notion 15: **Replica** (DESIGN.md 3.13; step 2, 5.1 row 15 and seams 2, 8, 11; step 3, 1.13).
//!
//! The one decision it hides: what a copy of the vault holds, and what it takes in from another
//! copy.
//!
//! Two builders: `src/copies/` (every way a copy is taken out and comes back: the saved image,
//! the vault archive, the sealed copy for a legal order, the join of a restored copy, the
//! hand-over of the home machine) has its own builder; everything else here (what arrives from a
//! live peer, what each machine holds, a copy that is behind, carrying an erase on) has another.
//!
//! The live part, by module:
//! - [`unit`]: what travels between two copies, as one enum with a versioned encoding: a row with
//!   its key and stamp, a signed act, a delete mark, an erase mark, a catalogue row, each with its
//!   signature or its proof by digest. A row of a kind this machine does not know is carried
//!   untouched (DESIGN.md 4.1);
//! - [`receive`]: the pure function the Gate's `receive` calls for each arriving unit: step 2's
//!   table of 4.4, "what arrives / what it makes this machine do / the check it passes first";
//! - [`merge`]: how two copies agree on a row changed on both, one small explicit rule per shape;
//! - [`holding`]: which machine holds what, who else holds some bytes before an erase, and
//!   carrying an erase on to every machine that held them;
//! - [`behind`]: a copy that is behind (step 3's table), what a peer may be sent (RP-6, decided by
//!   the machine that sends), and the fresh state for a machine behind an erase (RP-4);
//! - [`path`]: the port between machines, its driver in memory, a retry as a due row of the
//!   Schedule, and the prediction of the fifth level of the dial by Memory's graph walk;
//! - [`life`]: step 3's two tables of the live part as `Life` statics, and [`INVARIANTS`].
//!
//! Second pass (one builder, both halves; `NOTES.md`, "Second pass"):
//! - [`notion`]: the ONE list of each sort for the whole crate (kinds, words, purposes, markers of
//!   owed work, jobs, act kinds, RP-1 to RP-16), joined from the halves' own lists;
//! - [`residence`]: the ONE table of the residence dial ([`RESIDENCE_LEVELS`]), read by both halves;
//! - `reach` (inside the crate): what a mark that comes in does on THIS machine, and what keeps a
//!   row out by every way in; the removal of rows in one batch under one index upkeep.
//!
//! Third pass (one builder; `NOTES.md`, "Third pass"): an arriving erase and delete are Memory's
//! moves; one power for holding (`machine.hold`); the jobs declare "may be taken again"; a
//! machine's own word of what it follows ([`Follows`]), read by `units_for_peer`; the protected
//! tables ([`protected_tables`]); RP-13's cut as an ancestry verdict ([`receive_with_cuts`]); the
//! one switch of replica-19 ([`DELETED_SINCE_THE_COPY`]); the archive's fullness, files and
//! secrets (`copies::export_fullness`, `copies::attached_files`, `BroughtIn::custody`).
//!
//! Second core wave: [`bytes`], large bytes that travel with the row that uses them (need G3): the
//! sender names the uses in the row's unit, the receiver gathers what it lacks piece by piece and
//! lands the row with its bytes in one commit ([`receive_with_bytes`]).
//!
//! Nothing here reads a clock, starts work or holds a write handle: every move answers with what
//! the Gate commits (step 2, 4.1).
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`CopyState`]; and,
//! since the Gate is built against them, every public name of both halves.

use core_base::fingerprint::Purpose;
use core_base::register::Name;
use core_rows::store::{KindDecl, OverLive, Shape};

pub mod behind;
pub mod bytes;
pub mod copies;
pub mod holding;
pub mod life;
pub mod merge;
pub mod notion;
pub mod path;
mod reach;
pub mod receive;
pub mod residence;
pub mod thin_index;
pub mod unit;
pub mod versions_beside;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_golden;
#[cfg(test)]
mod tests_second_pass;
#[cfg(test)]
mod tests_third_pass;
#[cfg(test)]
mod tests_readers;
#[cfg(test)]
mod receive_tests;
#[cfg(test)]
mod receive_refusal_tests;
#[cfg(test)]
mod receive_door_tests;
#[cfg(test)]
mod receive_beside_tests;
#[cfg(test)]
mod receive_redaction_tests;
#[cfg(test)]
mod receive_vector_tests;
#[cfg(test)]
mod layout_ops_tests;
#[cfg(test)]
mod delete_marks_tests;
#[cfg(test)]
mod delete_order_tests;
#[cfg(test)]
mod delete_carriage_tests;
#[cfg(test)]
mod delete_reach_tests;
#[cfg(test)]
mod first_stamp_tests;
#[cfg(test)]
mod mark_kind_tests;
#[cfg(test)]
mod bytes_tests;
#[cfg(test)]
mod merge_ring_tests;
#[cfg(test)]
mod opened_one_row_tests;
#[cfg(test)]
mod lineage_of_two_writes_tests;
#[cfg(test)]
mod lineage_follows_its_row_tests;
#[cfg(test)]
mod a_row_that_left_without_its_lineage_tests;
#[cfg(test)]
mod sends_changes_tests;
#[cfg(test)]
mod versions_beside_hold_tests;

pub use residence::{RESIDENCE_LEVELS, ResidenceLevelRow, level_row, residence_level};

pub use behind::{
    Level, PeerWants, caught_up, eviction, exchanged, fresh_state_for, holding_digest, is_content, row_unit_for_peer, row_unit_if_admitted, take_replacement, take_replacement_with, units_for_peer, units_for_peer_counted, units_for_rows, wants_mark,
};
#[allow(deprecated)]
pub use holding::erase_progress;
pub use holding::{
    Carriage, CarryProgress, Follows, HolderAnswer, Holding, LastCopy, WhoHolds, carry_erase, carry_progress, confirm_here, follows_of,
    holder_facts, machine_writer, next_memory_confirmation, record_holding, say_follows, say_opened, who_else_holds,
};
pub use life::{ARRIVAL_LIFE, ArrivalMove, ArrivalState, BEHIND_LIFE, BehindMove, BehindState, INVARIANTS};
pub use merge::{DeleteMark, MergeRule, Merged, deletes_that_travel, mark_delete, merge_rows, rule_for, stamp_from};
pub use path::{MemoryPort, Port, jobs, predict, retry_exchange};
pub use reach::{DELETED_SINCE_THE_COPY, DeletedSinceTheCopy};
pub use bytes::{
    BytesBound, BytesHere, Gathered, Gathering, PIECE_FORMAT_VERSION, Piece, PieceAsk, Received, Step, decode_ask, decode_piece, encode_ask, encode_piece,
    name_all_uses, name_uses, piece_to_serve,
};
pub use receive::{
    Handed, Outcome, RemovalCut, Taken, Then, drop_set_aside, receive, receive_with_all_bytes,
    receive_with_bytes, receive_with_cuts, relink, retry_held,
};
pub use thin_index::{ThinIndexEntry, target_of_thin_index_key, thin_index_key};
pub use unit::{CarriedRow, CarriedUse, CatalogueUnit, MarkUnit, Unit, decode, encode};
pub use versions_beside::{
    KIND_VERSION_BESIDE, KIND_VERSIONS_SEEN, SettleVersionsArgs, TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, VersionBeside, VersionId, VersionsSeen,
};

// What Run and the Gate must know of this copy (seam 11) is a plain value of `core-rows`; named here for the crates
// that hold Replica's rules.
pub use core_rows::replica::CopyState;

// ---------------------------------------------------------------------------------------------
// Replica's own tables and kinds
// ---------------------------------------------------------------------------------------------

/// Per machine, what it holds: its level, the places its Grant admits, when it last compared.
pub const TABLE_HOLDING: Name = Name::new("replica.holding");
pub const KIND_HOLDING: Name = Name::new("replica.holding");
/// One row per erase and per machine that confirmed the erase of the bytes it held.
pub const TABLE_ERASE_CONFIRMATION: Name = Name::new("replica.erase_confirmation");
pub const KIND_ERASE_CONFIRMATION: Name = Name::new("replica.erase_confirmation");
/// The carrier's own record of an erase it carries on: whom it waits for.
pub const TABLE_ERASE_CARRY: Name = Name::new("replica.erase_carry");
pub const KIND_ERASE_CARRY: Name = Name::new("replica.erase_carry");
/// The delete mark of a row outside Memory's tables (Memory keeps the marks of its own rows).
pub const TABLE_DELETE_MARK: Name = Name::new("replica.delete_mark");
pub const KIND_DELETE_MARK: Name = Name::new("replica.delete_mark");
/// Units set aside here, for a person to re-link or drop (step 3, 1.13, "set aside").
pub const TABLE_SET_ASIDE: Name = Name::new("replica.set_aside");
pub const KIND_SET_ASIDE: Name = Name::new("replica.set_aside");
/// Writes of this machine that gave way when a part was replaced, kept for their writer (RP-14).
pub const TABLE_CONFLICT: Name = Name::new("replica.conflict");
pub const KIND_CONFLICT: Name = Name::new("replica.conflict");
/// Per peer, the state of this machine's copy against it (the table "a copy that is behind").
pub const TABLE_PEER: Name = Name::new("replica.peer");
pub const KIND_PEER: Name = Name::new("replica.peer");
/// Per machine, what it says it follows: its worlds, its window, what it opened (third pass).
pub const TABLE_FOLLOWS: Name = Name::new("replica.follows");
pub const KIND_FOLLOWS: Name = Name::new("replica.follows");
/// Thin index entries for shallow machines: what exists, titles and times without bodies.
pub const TABLE_THIN_INDEX: Name = Name::new("replica.thin_index");
pub const KIND_THIN_INDEX: Name = Name::new("replica.thin_index");

/// The work owed when an arriving row of a kind that is indexed lands: Memory's index entries
/// are made from it at `tick` (step 2, 4.4: "markers for the indexes").
pub const WORK_INDEX_ARRIVAL: Name = Name::new("replica.index_arrival");

/// The ONE power a machine's Grant names for the places it may hold: Machine's `machine.hold`,
/// which pairing gives (Machine's `PAIRING_GIVES`) and Machine's residence ceiling judges. Read by
/// [`Carriage::of`] since the third pass (gate-j3-1, gate-g7r-8; replica-9 closed).
pub const POWER_HOLD: Name = core_machine::powers::HOLD;

/// The power the first pass named for "a machine may carry this place" before Machine gave one.
/// Declared and no longer read: nothing gives it and no rule judges it. It stays so that the name
/// keeps its spelling, should a Grant row written with it be stored anywhere.
pub const POWER_CARRY: Name = Name::new("replica.carry");

/// A table of rows the engine protects: a delete mark from a peer for one of its rows is refused
/// and kept aside as evidence, and the row stays (RP-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtectedTable {
    pub table: Name,
    pub why: &'static str,
}

/// RP-3 (step 3, 1.13): "The exception is a row the engine protects (the authority log, receipts, a
/// project's signed revisions and their kin): a delete mark for it is refused." No declaration
/// can say it: `KindDecl` has no field for it (replica-2, gate-g7r-9), so the list is here, by the
/// stored names (a crate above Replica owns two of the tables, and Replica may not name its
/// constants).
// TRIAL[replica-26]: "and their kin" is open: the engine also protects its policy manifest, its skill-content anchor and its identity-topology events, none of which is a table of this core; and Grant's and Setting's rows (views of the fold) are not protected here.
pub const PROTECTED_TABLES: &[ProtectedTable] = &[
    ProtectedTable {
        table: core_vault::log::TABLE_ACT,
        why: "the authority log: every signed act of the vault; RP-3 names it first, and Vault's frame is the only way an act comes or goes",
    },
    ProtectedTable {
        table: Name::new("gate.receipt"),
        why: "the receipts: the record of what each act did, the Gate's (`gate::kinds::TABLE_RECEIPT`); RP-3 names receipts",
    },
    ProtectedTable {
        table: Name::new("project.revision"),
        why: "a project's signed revisions (`core_project::TABLE_REVISION`): RP-3, and PJ-7 \"a delete mark from another machine for a project's revisions is refused\"",
    },
];

/// The tables of [`PROTECTED_TABLES`], for `Handed::protected` (the Gate named the last two by
/// hand, gate-g7r-9; the authority log is checked by `receive` in any case).
pub fn protected_tables() -> Vec<Name> {
    PROTECTED_TABLES.iter().map(|p| p.table.clone()).collect()
}

/// The purpose of the digest a unit carries as its proof of form.
pub const PURPOSE_UNIT_DIGEST: Purpose = Purpose::new("replica.unit_digest");
/// The purpose of the digest of what a machine holds of a part, compared before "caught up".
pub const PURPOSE_HOLDING_DIGEST: Purpose = Purpose::new("replica.holding_digest");
/// The purpose of the mark of what a sender judges one peer by (`behind::wants_mark`).
pub const PURPOSE_WANTS_MARK: Purpose = Purpose::new("replica.wants_mark");

/// Every purpose Replica's live part declares (the whole crate's: [`notion::purposes`]).
pub fn purposes() -> Vec<Purpose> {
    vec![
        PURPOSE_UNIT_DIGEST,
        PURPOSE_HOLDING_DIGEST,
        PURPOSE_WANTS_MARK,
        path::PURPOSE_PEER_PROOF,
        path::PURPOSE_TRANSPORT_BINDING,
        path::PURPOSE_TRANSPORT_SECRET,
    ]
}

/// The live part's kinds of row (the whole crate's: [`notion::kinds`]). Most stay on one machine:
/// each judges for itself what it sets aside, whom it waits for and how far it is behind. What
/// another machine must read to make the statement before an erase, or to finish one, travels.
pub fn kinds() -> Vec<KindDecl> {
    let local = |kind: Name, table: Name, reason: &str| {
        let mut k = KindDecl::new(kind, table, Shape::Table).stays_on_one_machine(reason);
        k.over_live = OverLive::NotImaged;
        k
    };
    let mut delete_mark = KindDecl::new(KIND_DELETE_MARK, TABLE_DELETE_MARK, Shape::Table);
    // RP-3: the mark is kept for good; a restore over a live vault never lifts it.
    delete_mark.over_live = OverLive::Live;
    let mut confirmation = KindDecl::new(KIND_ERASE_CONFIRMATION, TABLE_ERASE_CONFIRMATION, Shape::Record);
    confirmation.over_live = OverLive::Live;
    vec![
        KindDecl::new(KIND_HOLDING, TABLE_HOLDING, Shape::Table),
        confirmation,
        delete_mark,
        local(KIND_ERASE_CARRY, TABLE_ERASE_CARRY, "the machine that carries an erase on keeps whom it still waits for"),
        local(KIND_SET_ASIDE, TABLE_SET_ASIDE, "each machine checks what arrives for itself; what it set aside waits for a person here"),
        local(KIND_CONFLICT, TABLE_CONFLICT, "a write that gave way is kept on the machine that made it, for its writer (RP-14)"),
        // PORTED FROM crates/oneiron/src/sync/window_rows.rs and origin_positions.rs @ fc850abbb26 (no FIX notes): a copy's position with each peer is Replica's own state, a row that stays here, moved by `behind::exchanged` and `behind::move_copy`. The windows' rows and the positions of another vault fall away: no windows (ARCH-0093) and no door between vaults. carrier.rs and carrier_parts.rs (FIX 8880, 4748, 12442, 11111, 22217, 3374: memory before assembling a carrier, credentials only on a protected route) are the host driver's (RP18, RP29).
        local(KIND_PEER, TABLE_PEER, "how far this copy is behind a peer is this copy's own state"),
        // Third pass: a machine's word about what it follows travels, so every sender reads it.
        KindDecl::new(KIND_FOLLOWS, TABLE_FOLLOWS, Shape::Table),
        // Thin index entries travel to shallow/partial peers.
        KindDecl::new(KIND_THIN_INDEX, TABLE_THIN_INDEX, Shape::Table),
        // Concurrent versions of BothStand kinds travel beside their row (or delete mark).
        KindDecl::new(KIND_VERSIONS_SEEN, TABLE_VERSIONS_SEEN, Shape::Table),
        KindDecl::new(KIND_VERSION_BESIDE, TABLE_VERSION_BESIDE, Shape::Table),
    ]
}

/// The words a refusal of Replica's live part can end in.
pub mod words {
    use core_base::register::Name;
    /// The unit's encoding is of a format this build does not read.
    pub const UNIT_FORMAT: Name = Name::new("replica.unit_format");
    /// The unit's bytes do not decode.
    pub const UNIT_UNREADABLE: Name = Name::new("replica.unit_unreadable");
    /// The unit's digest is not the digest of what it carries.
    pub const DIGEST_MISMATCH: Name = Name::new("replica.digest_mismatch");
    /// The row's table is not the table its declared kind lives in.
    pub const WRONG_TABLE: Name = Name::new("replica.wrong_table");
    /// This machine's Grant does not admit the row's place now (RP-6, from the receiving side).
    pub const NOT_CARRIED_HERE: Name = Name::new("replica.not_carried_here");
    /// The sending machine's Grant does not admit the row's place.
    pub const SENDER_MAY_NOT_CARRY: Name = Name::new("replica.sender_may_not_carry");
    /// The sending machine was removed: it is believed only up to the point the remover saw (RP-13).
    pub const SENDER_REMOVED: Name = Name::new("replica.sender_removed");
    /// The row was written by a removed machine after the point its remover saw (RP-13).
    pub const WRITTEN_AFTER_REMOVAL: Name = Name::new("replica.written_after_removal");
    /// A row of local authority (its kind stays on one machine) is never replaced or removed by a peer (#7793).
    pub const LOCAL_AUTHORITY: Name = Name::new("replica.local_authority");
    /// A secret's custody row is not revoked by a peer's marker alone; it takes a signed act.
    pub const CUSTODY_NEEDS_ACT: Name = Name::new("replica.custody_needs_act");
    /// A replayed purge is refused while the engine holds the row under a hold of its own.
    pub const PURGE_UNDER_HOLD: Name = Name::new("replica.purge_under_hold");
    /// A catalogue row's declaration is not the one its digest pins.
    pub const CATALOGUE_DIGEST: Name = Name::new("replica.catalogue_digest");
    /// A catalogue unit's key is not in the catalogue's table: a row of another table never lands as one.
    pub const NOT_IN_THE_CATALOGUE: Name = Name::new("replica.not_in_the_catalogue");
    /// A mark unit whose mark row is not a mark, or does not name the row it marks.
    pub const NOT_A_MARK: Name = Name::new("replica.not_a_mark");
    /// Only the home machine sends a replacement of a part (ARCH-0023b).
    pub const NOT_HOME: Name = Name::new("replica.not_home");
    /// "Caught up" only after both sides compared what they hold (RP-11).
    pub const NOT_COMPARED: Name = Name::new("replica.not_compared");
    /// No unit is set aside under this key.
    pub const NOTHING_SET_ASIDE: Name = Name::new("replica.nothing_set_aside");
    /// The peer cannot be reached through the port now.
    pub const PEER_UNREACHABLE: Name = Name::new("replica.peer_unreachable");
    /// The key of an erase's marker does not name a row.
    pub const NOT_AN_ERASE: Name = Name::new("replica.not_an_erase");
    /// Why a delete mark was kept aside as evidence: the row it names is one the engine protects (RP-3).
    pub const ROW_PROTECTED: Name = Name::new("replica.row_protected");
    /// Why a row was set aside: two payloads under one identity of an immutable kind (RP-10).
    pub const TWO_PAYLOADS_ONE_IDENTITY: Name = Name::new("replica.two_payloads_one_identity");
    /// Why a row was set aside: a person re-linked another copy over it.
    pub const RELINKED_OVER: Name = Name::new("replica.relinked_over");
    /// A machine says only what it follows itself; a row of another machine's word is refused.
    pub const NOT_OWN_FOLLOWS: Name = Name::new("replica.not_own_follows");
    /// An ask for large bytes names a row the asking machine is not sent, or bytes the row does not use.
    pub const NO_SUCH_LARGE_BYTES: Name = Name::new("replica.no_such_large_bytes");
    /// A piece of large bytes is not the piece asked for, or the whole is not the bytes its hash names.
    pub const PIECE_REFUSED: Name = Name::new("replica.piece_refused");
    /// A row uses large bytes longer than this machine's bound for one staging.
    pub const LARGE_BYTES_OVER_THE_BOUND: Name = Name::new("replica.large_bytes_over_the_bound");
    /// A batch puts another content over a record that stands, by a plain put or by a delete and a
    /// put: a record's content does not change (a new record, or a plain row for content that changes).
    pub const RECORD_CONTENT_CHANGED: Name = Name::new("replica.record_content_changed");
    /// A batch puts a row under a key whose delete mark for good stands here (a deleted record's key
    /// is not used again: a new key, or a plain row for content that is deleted and written again).
    pub const KEY_DELETED_FOR_GOOD: Name = Name::new("replica.key_deleted_for_good");
    /// A row that rides beside a unit's own row is not that row's lineage at that row's place (nothing
    /// else lands beside a row), or a lineage came as a unit's own row (it lands only beside its row).
    pub const NOT_ITS_LINEAGE: Name = Name::new("replica.not_its_lineage");
    /// A holders list came as a unit's own row: it lands only beside its row, in that row's unit (the row only
    /// named holders read).
    pub const NOT_ITS_HOLDERS: Name = Name::new("replica.not_its_holders");
    /// A holders list rode beside a row as Memory's move never makes it: beside a row of a kind that is not held, at
    /// another place than its row's, naming another than its writer, or differing from the list held here by more
    /// than a person erased here.
    pub const HOLDERS_NOT_AS_MEMORY_MADE: Name = Name::new("replica.holders_not_as_memory_made");
    /// A `replica.versions_seen` or `replica.version_beside` row arrived as a unit's own row, or beside a row it
    /// does not belong to: they ride in their row's unit (or its delete mark), never alone.
    pub const NOT_ITS_VERSION_BESIDE: Name = Name::new("replica.not_its_version_beside");
}

/// Every word of [`words`] (the whole crate's: [`notion::words`]).
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        UNIT_FORMAT,
        UNIT_UNREADABLE,
        DIGEST_MISMATCH,
        WRONG_TABLE,
        NOT_CARRIED_HERE,
        SENDER_MAY_NOT_CARRY,
        SENDER_REMOVED,
        WRITTEN_AFTER_REMOVAL,
        LOCAL_AUTHORITY,
        CUSTODY_NEEDS_ACT,
        PURGE_UNDER_HOLD,
        CATALOGUE_DIGEST,
        NOT_IN_THE_CATALOGUE,
        NOT_A_MARK,
        NOT_HOME,
        NOT_COMPARED,
        NOTHING_SET_ASIDE,
        PEER_UNREACHABLE,
        NOT_AN_ERASE,
        ROW_PROTECTED,
        TWO_PAYLOADS_ONE_IDENTITY,
        RELINKED_OVER,
        NOT_OWN_FOLLOWS,
        NO_SUCH_LARGE_BYTES,
        PIECE_REFUSED,
        LARGE_BYTES_OVER_THE_BOUND,
        RECORD_CONTENT_CHANGED,
        KEY_DELETED_FOR_GOOD,
        NOT_ITS_LINEAGE,
        NOT_ITS_HOLDERS,
        HOLDERS_NOT_AS_MEMORY_MADE,
        NOT_ITS_VERSION_BESIDE,
    ]
}

/// The live part's work owed, as marker names (the whole crate's: [`notion::work`]).
pub fn work() -> Vec<Name> {
    vec![WORK_INDEX_ARRIVAL]
}

/// A row of one of Replica's own kinds, its body in the stored form (`core_rows::form`: fields by
/// name, version 1), read back with `Row::read_in_form`, the one reader of each kind. No vault
/// holds a row of Replica's in the older positional form, so there is no second reader.
pub(crate) fn draft_in_form<T: serde::Serialize>(key: core_rows::store::RowKey, kind: core_base::register::Name, place: core_rows::scope::Place, body: &T) -> core_rows::store::Draft {
    core_rows::store::Draft::in_form(key, kind, place, body).expect("a body of Replica's own kinds encodes in the stored form")
}
