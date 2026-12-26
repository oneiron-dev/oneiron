// PORTED FROM crates/oneiron/src/note/lifecycle.rs @ fc850abbb26
//! The one seal (FIX 2401, FIX 3520): Active, Sealed, Archived, Tombstoned concern reach, not
//! mutability. A seal freezes the head and its version once; sealing a sealed note keeps the first
//! seal; a later change of the text lands on a new fork and the sealed head reads as before. Also
//! ported from `crates/oneiron/src/note/write_gate.rs` (`check_doc_plane_note_commit_in_txn`): the
//! rule the hook `notes.sealed_head` answers by.
// CHOICE[NOTE-4] `notes.edit` keeps this rule itself; the hook keeps it before `documents.edit`.

use crate::note_kinds::Seal;
use core_pack_api::rows::scope::Place;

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

/// The sealed head is frozen: every edit of a sealed note's head goes to a new fork, and any edit of an
/// unsealed note continues. No length refuses an edit (FIX 10345). The old rule let an edit that moves
/// nothing through; the hook reads no edit (PORTED.md says why), so it is stopped too.
pub fn sealed_head_answer(sealed: bool) -> SealedHeadAnswer {
    if sealed { SealedHeadAnswer::OnNewFork } else { SealedHeadAnswer::Continue }
}

/// The seal that stands after a seal is asked for: the first one, if there is one; else the new.
pub fn seal_once<S>(existing: Option<S>, new: S) -> S {
    existing.unwrap_or(new)
}

/// What `notes.edit` does on a live note: edits a draft in place, opens a new draft fork of an
/// approved note without moving its sealed head, or refuses a writer-sealed note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditAction {
    InPlace,
    ForkDraft,
    RefuseSealed,
}

/// The edit rule for one live note.
pub fn edit_action(sealed: bool, approved: bool) -> EditAction {
    match (sealed, approved) {
        (false, _) => EditAction::InPlace,
        (true, true) => EditAction::ForkDraft,
        (true, false) => EditAction::RefuseSealed,
    }
}

/// Whether `notes.seal` may seal a note whose kind has `kind_seal` in force.
/// A `Granted` kind requires `notes.approve`.
pub fn seal_allowed(kind_seal: Seal) -> bool {
    kind_seal == Seal::Writer
}

/// Whether `notes.archive` or `notes.restore` passes on a note: a draft or writer-sealed note
/// passes as today; an approved note passes only for a caller who may approve at its place.
pub fn archive_or_restore_allowed(approved: bool, can_approve: bool) -> bool {
    !approved || can_approve
}

/// True when a note at `note_place` sits at, inside, or above `call_place`, either along the four
/// axes of `Place` (such as a Project above its room, or the whole world) or along `call_place`'s
/// project ancestry (`ancestor_projects` from `project.read_parent_chain`).
pub fn place_at_or_above(
    call_place: &Place,
    note_place: &Place,
    ancestor_projects: &[Place],
) -> bool {
    if note_place.is_inside(call_place) || call_place.is_inside(note_place) {
        return true;
    }
    ancestor_projects.iter().any(|anc| {
        anc.project != call_place.project
            && anc.world == call_place.world
            && Place { project: anc.project, ..*call_place }.is_inside(note_place)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_2401_a_seal_is_set_once_and_a_later_edit_forks() {
        assert_eq!(seal_once(Some(("head-1", 7)), ("head-2", 9)), ("head-1", 7));
        assert_eq!(seal_once(None, ("head-2", 9)), ("head-2", 9));
        assert_eq!(sealed_head_answer(true), SealedHeadAnswer::OnNewFork);
        assert_eq!(sealed_head_answer(false), SealedHeadAnswer::Continue);
    }

    #[test]
    fn archived_stands_before_tombstoned_before_sealed() {
        assert_eq!(note_status(true, true, true), NoteStatus::Archived);
        assert_eq!(note_status(false, true, true), NoteStatus::Tombstoned);
        assert_eq!(note_status(false, false, true), NoteStatus::Sealed);
        assert_eq!(note_status(false, false, false), NoteStatus::Active);
    }

    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Axis;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("notes.lifecycle_prop");

    fn pid(tag: u8) -> Id {
        Id::of(P, &[&[tag]])
    }

    fn world(w: u8) -> Place {
        Place::whole_world(pid(w))
    }

    fn project(w: u8, proj: u8) -> Place {
        Place { project: Axis::One(pid(proj)), ..world(w) }
    }

    fn room_of(base: Place, room: u8) -> Place {
        Place { relationship: Axis::One(pid(room)), ..base }
    }

    /// Reference state machine of one granted-kind note lineage: verifies that at most one live
    /// approved text ever exists for a lineage across arbitrary edits, forks, approvals, archives,
    /// and restores.
    #[derive(Clone, Debug)]
    struct NoteRec {
        text: String,
        fork_of: Option<usize>,
        approved: bool,
        archived: bool,
        superseded_by: Option<usize>,
    }

    #[derive(Clone, Debug)]
    enum Step {
        Edit { target: usize, text: u8, approver: bool },
        Approve { target: usize, approver: bool },
        Archive { target: usize, approver: bool },
        Restore { target: usize, approver: bool },
    }

    fn step_strategy() -> impl Strategy<Value = Step> {
        prop_oneof![
            (0usize..8, any::<u8>(), any::<bool>())
                .prop_map(|(target, text, approver)| Step::Edit { target, text, approver }),
            (0usize..8, any::<bool>())
                .prop_map(|(target, approver)| Step::Approve { target, approver }),
            (0usize..8, any::<bool>())
                .prop_map(|(target, approver)| Step::Archive { target, approver }),
            (0usize..8, any::<bool>())
                .prop_map(|(target, approver)| Step::Restore { target, approver }),
        ]
    }

    proptest! {
        #[test]
        fn one_lineage_never_has_two_approved_texts(
            steps in prop::collection::vec(step_strategy(), 1..40),
        ) {
            let mut notes = vec![NoteRec {
                text: "v0".into(),
                fork_of: None,
                approved: false,
                archived: false,
                superseded_by: None,
            }];
            for step in steps {
                let len = notes.len();
                match step {
                    Step::Edit { target, text, .. } => {
                        let idx = target % len;
                        if notes[idx].archived {
                            continue;
                        }
                        let new_text = format!("v{text}");
                        match edit_action(notes[idx].approved, notes[idx].approved) {
                            EditAction::InPlace => notes[idx].text = new_text,
                            EditAction::ForkDraft => {
                                let before = notes[idx].text.clone();
                                if new_text != before {
                                    notes.push(NoteRec {
                                        text: new_text,
                                        fork_of: Some(idx),
                                        approved: false,
                                        archived: false,
                                        superseded_by: None,
                                    });
                                }
                                prop_assert_eq!(
                                    &notes[idx].text,
                                    &before,
                                    "approved text never moves"
                                );
                            }
                            EditAction::RefuseSealed => {}
                        }
                    }
                    Step::Approve { target, approver } => {
                        if !approver {
                            continue;
                        }
                        let idx = target % len;
                        let already = notes[idx].approved && notes[idx].superseded_by.is_none();
                        if notes[idx].archived || already {
                            continue;
                        }
                        notes[idx].approved = true;
                        notes[idx].superseded_by = None;
                        if let Some(mut cur) = notes[idx].fork_of {
                            let mut hops = 0;
                            while let Some(next) = notes[cur].superseded_by {
                                if next == idx || hops > len {
                                    break;
                                }
                                cur = next;
                                hops += 1;
                            }
                            if cur != idx {
                                notes[cur].superseded_by = Some(idx);
                                notes[cur].archived = true;
                            }
                        }
                    }
                    Step::Archive { target, approver } => {
                        let idx = target % len;
                        if notes[idx].archived {
                            continue;
                        }
                        let is_approved = notes[idx].approved && notes[idx].superseded_by.is_none();
                        if archive_or_restore_allowed(is_approved, approver) {
                            notes[idx].archived = true;
                        }
                    }
                    Step::Restore { target, approver } => {
                        let idx = target % len;
                        if !notes[idx].archived || notes[idx].superseded_by.is_some() {
                            continue;
                        }
                        if archive_or_restore_allowed(notes[idx].approved, approver) {
                            notes[idx].archived = false;
                        }
                    }
                }
                let live_approved = notes
                    .iter()
                    .filter(|n| !n.archived && n.approved && n.superseded_by.is_none())
                    .count();
                prop_assert!(
                    live_approved <= 1,
                    "at most one live approved text per lineage: {notes:?}"
                );
            }
        }

        #[test]
        fn place_at_or_above_reaches_room_parent_and_not_sibling_or_other_world(
            w in 1u8..4,
            other_w in 4u8..7,
            p in 10u8..15,
            child in 20u8..25,
            sibling in 30u8..35,
            r1 in 40u8..45,
            r2 in 45u8..50,
        ) {
            let proj_p = project(w, p);
            let proj_c = project(w, child);
            let proj_s = project(w, sibling);
            let room_p = room_of(proj_p, r1);
            let room_p2 = room_of(proj_p, r2);
            let room_c = room_of(proj_c, r1);
            let chain_c = [proj_c, proj_p];
            let chain_s = [proj_s];
            prop_assert!(place_at_or_above(&proj_p, &proj_p, &[]));
            prop_assert!(place_at_or_above(&room_p, &proj_p, &[proj_p]));
            prop_assert!(place_at_or_above(&proj_c, &proj_p, &chain_c));
            prop_assert!(place_at_or_above(&room_c, &proj_p, &chain_c));
            prop_assert!(!place_at_or_above(&proj_s, &proj_p, &chain_s));
            prop_assert!(!place_at_or_above(&room_p2, &room_p, &[proj_p]));
            prop_assert!(!place_at_or_above(&proj_c, &room_p, &chain_c));
            prop_assert!(!place_at_or_above(&proj_c, &project(other_w, p), &chain_c));
            prop_assert!(seal_allowed(Seal::Writer) && !seal_allowed(Seal::Granted));
        }
    }
}
