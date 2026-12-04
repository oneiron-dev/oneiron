// PORTED FROM crates/oneiron/src/note/lifecycle.rs @ fc850abbb26
//! The one seal (FIX 2401, FIX 3520): Active, Sealed, Archived, Tombstoned concern reach, not
//! mutability. A seal freezes the head and its version once; sealing a sealed note keeps the first
//! seal; a later change of the text lands on a new fork and the sealed head reads as before. Also
//! ported from `crates/oneiron/src/note/write_gate.rs` (`check_doc_plane_note_commit_in_txn`): the
//! rule the hook `notes.sealed_head` answers by.
// CHOICE[NOTE-4] a note is edited with `documents.edit`; this pack adds two hooks and no `notes.edit`.

/// Where a note stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteStatus {
    Active,
    Sealed,
    Archived,
    Tombstoned,
}

/// A note's status from its marks, in the old order of precedence: archived first, then
/// tombstoned, then sealed; anything else is active.
pub fn note_status(archived: bool, tombstoned: bool, sealed: bool) -> NoteStatus {
    match (archived, tombstoned, sealed) {
        (true, _, _) => NoteStatus::Archived,
        (false, true, _) => NoteStatus::Tombstoned,
        (false, false, true) => NoteStatus::Sealed,
        (false, false, false) => NoteStatus::Active,
    }
}

/// What the hook `notes.sealed_head` answers for an edit of a note's document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealedHeadAnswer {
    Continue,
    /// The same edit, on a new fork: the sealed head does not move.
    OnNewFork,
}

/// The sealed head is frozen: an edit that moves the document of a sealed note goes to a new fork;
/// one that moves nothing, or any edit of an unsealed note, continues. No length refuses an edit
/// (FIX 10345).
pub fn sealed_head_answer(sealed: bool, moves_document: bool) -> SealedHeadAnswer {
    if sealed && moves_document { SealedHeadAnswer::OnNewFork } else { SealedHeadAnswer::Continue }
}

/// The seal that stands after a seal is asked for: the first one, if there is one; else the new.
pub fn seal_once<S>(existing: Option<S>, new: S) -> S {
    existing.unwrap_or(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_2401_a_seal_is_set_once_and_a_later_edit_forks() {
        assert_eq!(seal_once(Some(("head-1", 7)), ("head-2", 9)), ("head-1", 7));
        assert_eq!(seal_once(None, ("head-2", 9)), ("head-2", 9));
        assert_eq!(sealed_head_answer(true, true), SealedHeadAnswer::OnNewFork);
        assert_eq!(sealed_head_answer(true, false), SealedHeadAnswer::Continue);
        assert_eq!(sealed_head_answer(false, true), SealedHeadAnswer::Continue);
    }

    #[test]
    fn archived_stands_before_tombstoned_before_sealed() {
        assert_eq!(note_status(true, true, true), NoteStatus::Archived);
        assert_eq!(note_status(false, true, true), NoteStatus::Tombstoned);
        assert_eq!(note_status(false, false, true), NoteStatus::Sealed);
        assert_eq!(note_status(false, false, false), NoteStatus::Active);
    }
}
