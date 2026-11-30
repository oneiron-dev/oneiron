//! A machine leaves (step 3, 1.9 "remove"; MA-2 "Removal is final"): an Owner removes it, the
//! machine gives itself up, or a temporary machine's job has ended (DESIGN.md 3.4 "A temporary
//! machine"). Each move gives the ordered drafts of one commit; the Gate signs and folds them.
//!
//! Which rule ends a removed machine's Grants. Step 2, 4.4 ("the revocation of a key, the removal
//! of a machine: standing ends from that act on"), DESIGN.md 3.4 ("Pairing gives the machine a
//! Grant, so a machine's standing is not a second system") and MA-2 (the removal "holds whichever
//! branch of the log wins", so it cannot wait on a second act) say the removal alone ends them:
//! the design's rule is the fold's, [`grants_ended_by_removal`]. The take-backs an Owner signs in
//! the same commit are what the split of the log costs (Grant cannot see Machine, grant-1): they
//! make Grant's part agree with the standing, and only a person can sign them.

use crate::acts::{JobEnded, KIND_JOB_ENDED, KIND_REMOVED, Removal, RemovalReason, live_machine};
use crate::{MACHINE_LIFE, MachineId, MachineMove, MachinePart, MachineState, words};
use core_base::fingerprint::Id;
use core_grant::fold::{TakeBack, act_kinds as grant_kinds};
use core_decls::grant::{Holder, HolderKind};
use core_grant::{GrantId, GrantPart, GrantState};
use core_people::ActDraft;
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_setting::SettingPart;

/// The standing Grants whose holder is a machine that was removed: ended by the removal, though
/// Grant's part still lists them as standing until take-backs count. Every reader of a machine's
/// Grants leaves these out (the Gate's judgement through `holder_stands`, and what a machine is
/// sent). The Gate's `removed_machine_grants` is this list.
// CHOICE[T3]: "a removed machine's Grants end with it" spans Machine and Grant; Machine gives the list and the Gate's fold holds the rule.
// TRIAL[machine-15]: Grant cannot see Machine (grant-1), so Grant's part keeps a removed machine's Grants standing until an Owner signs their take-backs; a machine that gives itself up cannot sign them, so every reader of a machine's Grants must leave this list out.
pub fn grants_ended_by_removal(part: &MachinePart, grants: &GrantPart) -> Vec<GrantId> {
    grants
        .all()
        .filter(|(g, s)| *s == GrantState::Standing && g.holder.kind == HolderKind::Machine)
        .filter(|(g, _)| part.state(&MachineId(g.holder.id)) == MachineState::Removed)
        .map(|(g, _)| g.id)
        .collect()
}

/// One take-back per standing Grant the machine holds, read from Grant's part, in id order.
pub(crate) fn take_backs(grants: &GrantPart, machine: MachineId) -> Vec<ActDraft> {
    grants
        .standing_of(&Holder::machine(machine.0))
        .into_iter()
        .map(|g| ActDraft::of(grant_kinds::TAKE_BACK, &TakeBack { grant: g.id }))
        .collect()
}

fn may_be_removed(part: &MachinePart, machine: MachineId) -> Result<(), Refusal> {
    live_machine(part, &machine)?;
    MACHINE_LIFE.go(part.state(&machine), MachineMove::Remove, MachineState::Removed).map(|_| ())
}

/// The ordered drafts of a removal, for one commit.
/// - `ByOwner`: the removal, then one take-back per standing Grant the machine holds, all signed by
///   the removing Owner ([`crate::pairing::removal_drafts`]).
/// - `GaveUp`: the removal alone, signed by the machine itself (table 1.9 names an Owner; a
///   removal is a restriction, NOTES.md machine-4). A machine's key is no person's, so it cannot
///   sign Grant's take-backs; its Grants end by the design's rule ([`grants_ended_by_removal`]).
pub fn removal_plan(part: &MachinePart, grants: &GrantPart, machine: MachineId, reason: RemovalReason) -> Result<Vec<ActDraft>, Refusal> {
    may_be_removed(part, machine)?;
    Ok(match reason {
        RemovalReason::ByOwner => crate::pairing::removal_drafts(grants, machine, reason),
        RemovalReason::GaveUp => vec![ActDraft::of(KIND_REMOVED, &Removal { machine, reason })],
    })
}

/// The drafts that end a temporary machine when its job's try closes: `machine.job_ended` naming
/// the job and the try (so "ends with its job" is a fact of the log, not an end date), then, when
/// an Owner signs (`ByOwner`), the take-backs of its Grants. Signed by the machine itself
/// (`GaveUp`), it is the end alone. Refused for a machine that was not paired for a job, or for
/// another job than its own.
pub fn job_end_drafts(
    part: &MachinePart,
    grants: &GrantPart,
    machine: MachineId,
    job: Id,
    closed_try: Id,
    reason: RemovalReason,
) -> Result<Vec<ActDraft>, Refusal> {
    may_be_removed(part, machine)?;
    let temporary = part
        .temporary_use(&machine)
        .ok_or_else(|| Refusal::new(words::NOT_TEMPORARY, "the machine was not paired for one job"))?;
    if temporary.job != job {
        return Err(Refusal::new(words::NOT_ITS_JOB, "the job named is not the job the machine was paired for"));
    }
    let mut out = vec![ActDraft::of(KIND_JOB_ENDED, &JobEnded { machine, job, closed_try })];
    if reason == RemovalReason::ByOwner {
        out.extend(take_backs(grants, machine));
    }
    Ok(out)
}

/// True when `machine` keeps everything as far as Machine knows: it is the picked home, or with no
/// pick that is in the machine that made the vault (card T26: "at first the machine that made the
/// vault"), or its level in force is the full copy. Whether such a copy is proved full is
/// Replica's (RP-8).
fn keeps_everything(part: &MachinePart, grants: &GrantPart, machine: &MachineId, now: Moment) -> bool {
    let home = part.home_pick().map(|(home, _)| home).filter(|home| part.is_in(home)).or_else(|| part.first_machine());
    (home == Some(*machine) && part.is_in(machine)) || part.level_in_force(machine, grants, now) == Some(crate::ResidenceLevel::FullCopy)
}

/// The guard before a removal that can end with data that has no other copy: removing a machine
/// that keeps everything while no other machine that is in does. Refused with
/// `machine.last_full_copy` unless the risky Setting `machine.remove_last_full_copy` is on
/// ([`crate::settings::allows_removing_last_full_copy`]). The Gate asks it before it signs the
/// drafts of [`removal_plan`] or of `pairing::removal_drafts`.
pub fn removal_leaves_a_full_copy(part: &MachinePart, grants: &GrantPart, setting: &SettingPart, machine: &MachineId, now: Moment) -> Result<(), Refusal> {
    let another = || part.everyone_in().iter().any(|m| m != machine && keeps_everything(part, grants, m, now));
    if !keeps_everything(part, grants, machine, now) || another() || crate::settings::allows_removing_last_full_copy(setting) {
        return Ok(());
    }
    Err(Refusal::new(
        words::LAST_FULL_COPY,
        "no other machine that is in keeps everything: give another machine the full copy first, or switch on the Setting machine.remove_last_full_copy",
    ))
}
