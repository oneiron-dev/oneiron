//! The life of one version of a skill, as one table: three births (written, made from talk, taken from outside)
//! end in the same two states, and every later move is a row here. The old code kept it as two fields (a lifecycle
//! and an approval); here it is one state.

use crate::forms::{Origin, SkillState};

/// A move of the life. `Replace` and `ComeBack` are the other side of an admit and of a revert: no caller asks
/// for them by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Admit,
    Replace,
    Reject,
    Revert,
    ComeBack,
    Archive,
    MarkStale,
    Restore,
}

use Move as M;
use SkillState as S;

/// Every move the life admits: from, by, to. `Restore` is not here: it goes back to the state the row kept
/// ([`restored`]).
pub const LIFE: &[(SkillState, Move, SkillState)] = &[
    (S::Candidate, M::Admit, S::InUse),
    (S::InUse, M::Replace, S::Replaced),
    (S::Candidate, M::Reject, S::Rejected),
    (S::InUse, M::Revert, S::Candidate),
    (S::Replaced, M::ComeBack, S::InUse),
    (S::Candidate, M::Archive, S::Archived),
    (S::InUse, M::Archive, S::Archived),
    (S::Candidate, M::MarkStale, S::Stale),
    (S::InUse, M::MarkStale, S::Stale),
];

/// The state a move leads to from `from`; `None`: the life has no such move.
pub fn next(from: SkillState, by: Move) -> Option<SkillState> {
    LIFE.iter().find(|(state, mv, _)| *state == from && *mv == by).map(|(_, _, to)| *to)
}

/// The state `skills.restore` brings back: the one the version had before it was archived, rejected or marked
/// stale. A version that was in use comes back in use only while no other version of its name is in use; else it
/// is a candidate, since a name has one version in use at a place. `None`: nothing to restore from this state.
pub fn restored(from: SkillState, before: Option<SkillState>, another_in_use: bool) -> Option<SkillState> {
    if !matches!(from, S::Archived | S::Rejected | S::Stale) {
        return None;
    }
    Some(match before {
        Some(S::InUse) if !another_in_use => S::InUse,
        _ => S::Candidate,
    })
}

/// Whether a version is stale by its sources: more of them are gone than a person accepted when restoring it. A
/// source lost after that restore is a fresh episode (the old `skill_convert/stale.rs`: a fresh episode replaces
/// the note of the one the owner reversed).
pub fn stale_by_sources(gone: u32, accepted: u32) -> bool {
    gone > accepted
}

/// Whether `skills.restore` brings a STALE version back. A person's restore does, also while a source is still
/// gone: the old lifecycle's documented reversal `Stale -> Active` is the owner's, and an erased message does not
/// come back. Any other caller's restore does only once no source is gone beyond what a person accepted.
pub fn restores_stale(by_a_person: bool, a_source_is_still_gone: bool) -> bool {
    by_a_person || !a_source_is_still_gone
}

/// The state a save lands in. A person's save is in use after the fit step said ready; an agent's, a pack's own
/// and every save the fit step did not clear is a candidate.
// CHOICE[skills-2]: a person's direct save or fork is in use after the fit step (the old code made it a candidate
// its owner admits).
pub fn born(by_a_person: bool, fit_ready: bool) -> SkillState {
    if by_a_person && fit_ready { S::InUse } else { S::Candidate }
}

/// Whether a run may load a version: one in use; and one replaced since, for the run that loaded it while it was
/// in use (a run reads exactly the hash it named).
pub fn loads(state: SkillState, this_run_loaded_it: bool) -> bool {
    state == S::InUse || (state == S::Replaced && this_run_loaded_it)
}

/// Whether the optimizer's loop may take a version as its target (the old `skill_optimize/mod.rs`, lines 64 to
/// 91): never one marked protected; one marked standard; an unmarked one only when its birth shows it came by an
/// ordinary road (made from talk, taken from a hub). An unmarked version whose birth cannot say waits for a
/// person's mark: a missing mark is never read as "standard".
pub fn is_optimizer_target(protected: Option<bool>, origin: &Origin) -> bool {
    match protected {
        Some(protected) => !protected,
        None => matches!(origin, Origin::FromTalk | Origin::FromHub { .. }),
    }
}
