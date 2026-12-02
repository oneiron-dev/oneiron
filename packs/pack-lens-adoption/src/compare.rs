// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_regen.rs @ fc850abbb26
//! The decision over two checked versions of a lens (PORT of the old `genui_regen.rs`, `regenerate_lens` and
//! `LensBehaviorDiff::between`): the same reads and another layout, reads added or taken away, or could not be
//! compared. The fingerprints and their parts are what `lens.check` answers; this module computes no id.

use crate::forms::{ActionDecl, Checked, Comparison, ReadDecl, RegenPhase};
use std::collections::BTreeSet;

/// A version as it is compared: its actions (from its file) and what `lens.check` answers of it.
pub type Version<'a> = (&'a [ActionDecl], &'a Checked);

/// How `to` differs from `from` in what it reads and does. Two versions of another kit or contract could not be
/// compared (the old `LensBehaviorDiff::between` refused them): `Err(BehaviorDiff)`. lens' fingerprint is over the
/// reads, the handles pointed at AND the actions, so it must be one exactly when all three are the same: one
/// fingerprint over two other sets, or two over the same, is no comparison either.
pub fn compare((from_actions, from): Version, (to_actions, to): Version) -> Result<Comparison, RegenPhase> {
    if from.kit_version != to.kit_version || from.apps_contract_version != to.apps_contract_version {
        return Err(RegenPhase::BehaviorDiff);
    }
    let (old, new): (BTreeSet<&ReadDecl>, BTreeSet<&ReadDecl>) = (from.reads.iter().collect(), to.reads.iter().collect());
    let (old_actions, new_actions): (BTreeSet<&ActionDecl>, BTreeSet<&ActionDecl>) = (from_actions.iter().collect(), to_actions.iter().collect());
    let (same_reads, same_actions) = (old == new && from.referenced == to.referenced, old_actions == new_actions);
    if (from.fingerprint == to.fingerprint) != (same_reads && same_actions) {
        return Err(RegenPhase::BehaviorDiff);
    }
    if !same_reads {
        let added = new.difference(&old).map(|read| (*read).clone()).collect();
        let removed = old.difference(&new).map(|read| (*read).clone()).collect();
        return Ok(Comparison::ReadsChanged { added, removed });
    }
    // The same reads behind other controls: an outcome of its own, never "layout only" and never a changed read.
    if !same_actions {
        let added = new_actions.difference(&old_actions).map(|action| (*action).clone()).collect();
        let removed = old_actions.difference(&new_actions).map(|action| (*action).clone()).collect();
        return Ok(Comparison::ActionsChanged { added, removed });
    }
    Ok(if from.structure == to.structure { Comparison::Same } else { Comparison::LayoutOnly })
}

/// The decision of a regeneration against the last good version (`None`: the slot has none, so every read is new).
/// The candidate must be of the kit AND the apps contract the request targeted (the old "regenerated lens version
/// does not match requested target": a roll back at `Validate`, before any comparison).
pub fn decide(last_good: Option<Version>, candidate: Version, target: Option<(u16, u16)>) -> Result<Comparison, RegenPhase> {
    if target.is_some_and(|pair| pair != (candidate.1.kit_version, candidate.1.apps_contract_version)) {
        return Err(RegenPhase::Validate);
    }
    match last_good {
        Some(last_good) => compare(last_good, candidate),
        None => Ok(Comparison::ReadsChanged { added: candidate.1.reads.clone(), removed: Vec::new() }),
    }
}
