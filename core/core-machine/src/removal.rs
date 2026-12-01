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
use core_vault::{ActId, Ancestry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

/// Replica's proof, handed in (RP-8, card T26): the machines whose copy Replica proved full
/// (`Fullness::ProvedFull`, or full as of a compare with the home signed by both), judged at the
/// parents `at`. A residence level is not fullness: Machine reads no level as a copy. The default
/// hands in nothing, and then no machine counts as a surviving full copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProvedFullCopies {
    /// The parents the proof was judged at: a removal's parents, or the heads a local removal is signed on.
    pub at: BTreeSet<ActId>,
    /// The machines Replica proved full at `at`.
    pub machines: BTreeSet<MachineId>,
}

/// The ONE guard before a removal that can end with data that has no other copy, for the local
/// removal (the Gate asks it with the heads it signs the drafts of [`removal_plan`] or
/// [`job_end_drafts`] on) and for a signed removal that arrives (the fold asks it with the act's
/// parents and the values of [`crate::Handed`]): removing the home
/// ([`MachinePart::effective_home`]) or a machine Replica proved full, while no other machine that
/// is in is proved full at those parents, is refused with `machine.last_full_copy`, unless the
/// vault's risky Setting `machine.remove_last_full_copy` is on (`allowed`: Setting's value at those
/// parents, [`crate::settings::allows_removing_last_full_copy`]). A proof judged at other parents
/// counts for nothing.
pub fn removal_leaves_a_full_copy(part: &MachinePart, copies: &ProvedFullCopies, parents: &[ActId], allowed: bool, machine: &MachineId) -> Result<(), Refusal> {
    let judged_here = copies.at == parents.iter().copied().collect::<BTreeSet<_>>();
    let keeps = part.is_in(machine) && (part.effective_home() == Some(*machine) || judged_here && copies.machines.contains(machine));
    let another = judged_here && copies.machines.iter().any(|m| m != machine && part.is_in(m));
    if !keeps || another || allowed {
        return Ok(());
    }
    Err(Refusal::new(
        words::LAST_FULL_COPY,
        "no other machine that is in is proved to keep everything: give another machine the full copy and let Replica prove it, or switch on the Setting machine.remove_last_full_copy",
    ))
}

/// An end that removed a machine that was in, as Machine took it in: the machine, Replica's proof at
/// the end's parents (empty when the proof handed in was judged elsewhere) and Setting's switch there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndTaken {
    pub machine: MachineId,
    pub proved_full: BTreeSet<MachineId>,
    pub allowed: bool,
}

/// The ends of one moment in Vault's order: every end after the ends of the moment it saw
/// (`ancestry`), then by its position in Vault's fold order (`order`, handed in), the act's id only
/// as the tie-break. With no order handed, parents first, ties by id.
// TRIAL[machine-33]: until the Gate hands Vault's fold order (`Handed::order`), a moment's ends are ordered parents first by the ancestry, ties by id; Vault's own order can differ only where an act outside the moment decides it.
pub(crate) fn in_vaults_order(mut ends: BTreeMap<ActId, EndTaken>, order: Option<&[ActId]>, ancestry: &Ancestry) -> Vec<(ActId, EndTaken)> {
    let positions: BTreeMap<ActId, usize> = order.into_iter().flatten().enumerate().filter(|(_, a)| ends.contains_key(*a)).map(|(i, a)| (*a, i)).collect();
    let position = |e: &ActId| positions.get(e).copied().unwrap_or(usize::MAX);
    let mut out = Vec::with_capacity(ends.len());
    while let Some(first) = ends.keys().next().copied() {
        let next = ends
            .keys()
            .filter(|e| !ends.keys().any(|a| a != *e && ancestry.is_ancestor(a, e)))
            .min_by_key(|e| (position(e), **e))
            .copied()
            .unwrap_or(first);
        let taken = ends.remove(&next).expect("an end of the moment");
        out.push((next, taken));
    }
    out
}

/// The lead's rule for the ends of one moment, the same as Grant's for two Owners: when the ends of
/// a moment would leave no machine that is proved full, the end that comes later in Vault's order
/// counts for nothing with `machine.last_full_copy`. `before` is the part with the moment's ends
/// undone; `moment` is in Vault's order ([`in_vaults_order`]). In order, an end of a machine that
/// keeps everything (the home, or a machine a proof of the moment names full) counts for nothing
/// when another machine that is in keeps everything (the home, or one the moment's proofs name) and
/// every such machine is removed by an end before it that counts; its risky switch on at its parents lets it through. A second end of a
/// machine already removed at the moment counts: it ends nothing more. So a machine's removal stands
/// when one of its ends counts, and falls when every one of them counts for nothing. Gives each end
/// that counts for nothing with the end because of which (the end that removed the least of the
/// other full machines), the same in every order the ends are met in.
///
/// The home is among the full machines of the moment whether or not a proof of the moment names it:
/// the home keeps everything by its own rule (the lead's reading G7-HOME-IS-FULL).
///
/// A loser stays lost while the end it lost to stands (G7-LOSER-TAKEN-AGAIN): an end of the moment
/// that `before` holds as counting for nothing, and that this walk would let count, keeps that
/// verdict and the end because of which, as long as that end counts (decided earlier in this walk,
/// or, outside the walk, not held as counting for nothing in `before`). An act written after the winner sees it, so the winner is
/// outside the act's moment and its machine is already out in `before`; judged again in that
/// smaller moment the loser would find no full machine left to lose to and remove the last one.
/// An end is judged again only when the end it lost to itself counts for nothing.
pub(crate) fn ends_that_count_for_nothing(before: &MachinePart, moment: &[(ActId, EndTaken)]) -> BTreeMap<ActId, ActId> {
    let home = before.effective_home();
    let full: BTreeSet<MachineId> = moment.iter().flat_map(|(_, t)| t.proved_full.iter().copied()).chain(home).filter(|m| before.is_in(m)).collect();
    let mut gone: BTreeMap<MachineId, ActId> = BTreeMap::new();
    let mut lost = BTreeMap::new();
    let mut walked = BTreeSet::new();
    for (end, t) in moment {
        walked.insert(*end);
        if gone.contains_key(&t.machine) {
            continue;
        }
        let keeps = home == Some(t.machine) || full.contains(&t.machine);
        let others: Vec<&MachineId> = full.iter().filter(|m| **m != t.machine).collect();
        let because = others.iter().map(|m| gone.get(*m)).collect::<Option<Vec<_>>>().and_then(|ends| ends.first().copied().copied());
        let stands = |won: &ActId| if walked.contains(won) { !lost.contains_key(won) } else { before.end_counts_for_nothing_because(won).is_none() };
        let lost_to = because.filter(|_| keeps && !t.allowed).or_else(|| before.end_counts_for_nothing_because(end).filter(stands));
        match lost_to {
            Some(won) => {
                lost.insert(*end, won);
            }
            None => {
                gone.insert(t.machine, *end);
            }
        }
    }
    lost
}
