//! The words a refusal of Memory can end in, and the work a move of Memory can leave owed.

use core_base::register::Name;

/// Need G48: the kind declares no document layout that fits its shape, so no layout is read or written for it.
pub const LAYOUT_NOT_DECLARED: Name = Name::new("memory.layout_not_declared");
/// Need G48: a layout row of a layout this build does not read, or of another layout than the kind's, or a change the
/// kind's layout does not hold: refused, never read as a weaker form.
pub const LAYOUT_MISMATCH: Name = Name::new("memory.layout_mismatch");
/// Row document-fork-keeps-the-tree: the kind asks for no frozen versions of its documents
/// (`KindDecl::frozen_versions`), so none is marked as kept.
pub const FREEZE_NOT_DECLARED: Name = Name::new("memory.freeze_not_declared");
/// The kind handed to a move is not of the shape that move writes, or not in Memory's table for it.
pub const WRONG_SHAPE: Name = Name::new("memory.wrong_shape");
/// A row with this id is already there; a record is immutable evidence and is never put twice.
pub const ROW_EXISTS: Name = Name::new("memory.row_exists");
/// The row the move names is not there, or this reader may not see it (the two are one answer).
pub const NO_SUCH_ROW: Name = Name::new("memory.no_such_row");
/// The row is not shown (archived, deleted, erased or sealed), so this move cannot be made on it.
pub const NOT_SHOWN: Name = Name::new("memory.not_shown");
/// A source of a settlement item has moved since it was pinned.
pub const SOURCE_MOVED: Name = Name::new("memory.source_moved");
/// The head or round is no longer in the state required by the move.
pub const CHANGED_SINCE: Name = Name::new("memory.changed_since");
/// The claims or sources of a settlement item do not fit the act's place.
pub const NOT_ONE_PLACE: Name = Name::new("memory.not_one_place");
/// A settlement plan or item cannot be read.
pub const INPUT_UNREADABLE: Name = Name::new("memory.input_unreadable");
/// The checked archive cannot establish that the claim is quiet and nothing waits on it.
pub const NOT_ARCHIVABLE: Name = Name::new("memory.not_archivable");
/// A policy setting needed for settlement cannot be read.
pub const SETTING_UNREADABLE: Name = Name::new("memory.setting_unreadable");
/// A deleted row is not made again by something that arrives later (ME-4; RP-3).
pub const ROW_DELETED: Name = Name::new("memory.row_deleted");
/// An erased row is never made again, by an arrival or by a backup (ME-4, ME-9).
pub const ROW_ERASED: Name = Name::new("memory.row_erased");
/// A source of a derived row must be a row of Memory's shapes (step 2, 4.1: "Memory's sources of a row are Memory's own rows").
pub const SOURCE_NOT_MEMORY: Name = Name::new("memory.source_not_memory");
/// A proposed or rejected claim is read for review and not built on (ARCH-0003 `#lifecycle`).
pub const SOURCE_NOT_APPROVED: Name = Name::new("memory.source_not_approved");
/// The source label does not fit the writer: only a human states (`user_stated`), only an agent generates (ARCH-0040 `#source-follows-writer`).
pub const SOURCE_NOT_THE_WRITERS: Name = Name::new("memory.source_not_the_writers");
/// A model's output never replaces what a person stated (ME-2).
pub const MODEL_OVER_PERSON: Name = Name::new("memory.model_over_person");
/// A claim replaces only a claim of the same subject and predicate.
pub const NOT_THE_SAME_BELIEF: Name = Name::new("memory.not_the_same_belief");
/// The erase of this row has already begun; the purge owed finishes it (ME-12).
pub const ERASE_BEGUN: Name = Name::new("memory.erase_begun");
/// No erase was begun for this row.
pub const NO_SUCH_ERASE: Name = Name::new("memory.no_such_erase");
/// A machine that held the bytes has neither confirmed nor been removed (ME-6).
pub const HOLDERS_UNCONFIRMED: Name = Name::new("memory.holders_unconfirmed");
/// Only the words of a record or of a claim can be redacted here.
pub const NOT_REDACTABLE: Name = Name::new("memory.not_redactable");
/// An edge's weight is a finite number.
pub const WEIGHT_NOT_FINITE: Name = Name::new("memory.weight_not_finite");
/// An id is made from an origin outside the row's content, never from the content or a hash of
/// it: the erase mark keeps the id for good (`crate::shapes`, the rule of ids).
pub const ID_FROM_CONTENT: Name = Name::new("memory.id_from_content");
/// The core's own upkeep writes no content (third pass; `crate::belief::writes_content`).
pub const WRITES_NO_CONTENT: Name = Name::new("memory.writes_no_content");
/// A machine never states a belief (third pass; `crate::belief::states_beliefs`).
pub const STATES_NO_BELIEF: Name = Name::new("memory.states_no_belief");
/// The row handed in as a mark that arrived is not a mark of Memory's of the kind the move takes
/// (third pass; `crate::erase_arrived`, `crate::delete_arrived`).
pub const NOT_A_MARK: Name = Name::new("memory.not_a_mark");

/// A source or a subject a body named is not a row its reader is shown: not there, withheld or
/// not shown are one answer, and nothing of the row is copied in (`crate::body_moves`).
pub const SOURCE_NOT_SHOWN: Name = Name::new("memory.source_not_shown");
/// A row of a kind read by the readers of its sources (`ReaderRule::ReadersOfSources`) names none.
pub const NO_SOURCE_NAMED: Name = Name::new("memory.no_source_named");
/// The id a body's move would write at is taken by a row the act's view does not give (archived, withheld, not
/// shown): the move drafts nothing, so the body may choose another id or none. It tells nothing of that row: no
/// kind, value, writer or moment (needs TAKEN-ID-NOT-GIVEN, P2-ENTITY-WITHHELD; `crate::body_moves`).
pub const ID_TAKEN: Name = Name::new("memory.id_taken");
pub use core_rows::memory::MOVE_NOT_MADE;

/// Work owed: the purge of an erase that has begun. Its key is the encoded [`core_rows::store::RowKey`] of
/// the row the erase was asked for (`crate::keys::erase_marker_key`). Written in the first commit,
/// so a purge owed is never lost (ME-12). Drained by `crate::purge_step`.
pub const WORK_ERASE_PURGE: Name = Name::new("memory.erase.purge");
/// Work owed: the sweep of old carriers, committed with the purge (ME-5). Drained by
/// `crate::sweep_step`.
pub const WORK_ERASE_SWEEP: Name = Name::new("memory.erase.sweep");
/// Work owed: Replica carries the erase to the other copies (step 2, 3.8). Drained by
/// `crate::carry_step` with Replica's facts.
pub const WORK_ERASE_CARRY: Name = Name::new("memory.erase.carry");
/// Work owed: the sweep of the old carriers on a machine an erase ARRIVED at (third pass), written
/// by `crate::erase_arrived` where it took bytes out. Its key is that of the other three. Drained
/// by `crate::sweep_step`; it moves no stage of the erase's mark, which travels.
pub const WORK_ERASE_SWEEP_ARRIVED: Name = Name::new("memory.erase.sweep_arrived");

/// A move that must read what the body's view does not give (a plain row's mark and lineage, every edit of a
/// document) was asked through a door of the Gate's that cannot: one handed no side rows, or one that trusts the view.
pub const SIDE_ROWS_NOT_HANDED: Name = Name::new("memory.side_rows_not_handed");

/// A delete or erase of an entity with children, asked with no pick (need TASK-DEL): the word names the two picks.
pub const CHILDREN_NEED_A_PICK: Name = Name::new("memory.children_need_a_pick");

/// Every word above, for the Gate's list of words a receipt can end in. The index kernels refuse
/// nothing (a search narrows, a fill says `NoAnswer`), so these are all of the crate's.
pub fn words() -> Vec<Name> {
    vec![
        LAYOUT_NOT_DECLARED,
        LAYOUT_MISMATCH,
        FREEZE_NOT_DECLARED,
        WRONG_SHAPE,
        ROW_EXISTS,
        NO_SUCH_ROW,
        NOT_SHOWN,
        SOURCE_MOVED,
        CHANGED_SINCE,
        NOT_ONE_PLACE,
        INPUT_UNREADABLE,
        NOT_ARCHIVABLE,
        SETTING_UNREADABLE,
        ROW_DELETED,
        ROW_ERASED,
        SOURCE_NOT_MEMORY,
        SOURCE_NOT_APPROVED,
        SOURCE_NOT_THE_WRITERS,
        MODEL_OVER_PERSON,
        NOT_THE_SAME_BELIEF,
        ERASE_BEGUN,
        NO_SUCH_ERASE,
        HOLDERS_UNCONFIRMED,
        NOT_REDACTABLE,
        WEIGHT_NOT_FINITE,
        ID_FROM_CONTENT,
        WRITES_NO_CONTENT,
        STATES_NO_BELIEF,
        NOT_A_MARK,
        SOURCE_NOT_SHOWN,
        NO_SOURCE_NAMED,
        ID_TAKEN,
        MOVE_NOT_MADE,
        SIDE_ROWS_NOT_HANDED,
        CHILDREN_NEED_A_PICK,
    ]
}

/// The kinds of work owed that Memory's moves write as markers, the index's included.
pub fn work() -> Vec<Name> {
    vec![
        WORK_ERASE_PURGE,
        WORK_ERASE_SWEEP,
        WORK_ERASE_CARRY,
        crate::index::WORK_VECTOR,
        crate::index::WORK_INDEX_OWED,
        WORK_ERASE_SWEEP_ARRIVED,
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn words_contains_all_declared_memory_refusal_constants_without_duplicates() {
        let expected = [
            LAYOUT_NOT_DECLARED,
            LAYOUT_MISMATCH,
            FREEZE_NOT_DECLARED,
            WRONG_SHAPE,
            ROW_EXISTS,
            NO_SUCH_ROW,
            NOT_SHOWN,
            SOURCE_MOVED,
            CHANGED_SINCE,
            NOT_ONE_PLACE,
            INPUT_UNREADABLE,
            NOT_ARCHIVABLE,
            SETTING_UNREADABLE,
            ROW_DELETED,
            ROW_ERASED,
            SOURCE_NOT_MEMORY,
            SOURCE_NOT_APPROVED,
            SOURCE_NOT_THE_WRITERS,
            MODEL_OVER_PERSON,
            NOT_THE_SAME_BELIEF,
            ERASE_BEGUN,
            NO_SUCH_ERASE,
            HOLDERS_UNCONFIRMED,
            NOT_REDACTABLE,
            WEIGHT_NOT_FINITE,
            ID_FROM_CONTENT,
            WRITES_NO_CONTENT,
            STATES_NO_BELIEF,
            NOT_A_MARK,
            SOURCE_NOT_SHOWN,
            NO_SOURCE_NAMED,
            ID_TAKEN,
            MOVE_NOT_MADE,
            SIDE_ROWS_NOT_HANDED,
            CHILDREN_NEED_A_PICK,
        ];
        let listed = words();
        let unique: BTreeSet<&Name> = listed.iter().collect();
        assert_eq!(
            unique.len(),
            listed.len(),
            "words() must not contain duplicates"
        );
        for word in &expected {
            assert!(
                unique.contains(word),
                "missing memory refusal word from words(): {word}"
            );
        }
        assert_eq!(
            listed.len(),
            expected.len(),
            "words() must match the declared refusal words"
        );
    }
}
