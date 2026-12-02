// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_regen.rs @ fc850abbb26
//! The decision over two checked versions of a lens (PORT of the old `genui_regen.rs`, `regenerate_lens` and
//! `LensBehaviorDiff::between`): the same reads and another layout, reads added or taken away, or could not be
//! compared. The fingerprints and their parts are what `lens.check` answers; this module computes no id.

use crate::forms::{Checked, Comparison, ReadDecl, RegenPhase};
use std::collections::BTreeSet;

/// How `to` differs from `from` in what it reads. Two versions of another kit or contract could not be compared
/// (the old `LensBehaviorDiff::between` refused them): `Err(BehaviorDiff)`. One fingerprint over two other sets of
/// reads is no comparison either: lens' fingerprint is over the reads alone, so the two must agree.
pub fn compare(from: &Checked, to: &Checked) -> Result<Comparison, RegenPhase> {
    if from.kit_version != to.kit_version || from.apps_contract_version != to.apps_contract_version {
        return Err(RegenPhase::BehaviorDiff);
    }
    let (old, new): (BTreeSet<&ReadDecl>, BTreeSet<&ReadDecl>) = (from.reads.iter().collect(), to.reads.iter().collect());
    let same_reads = old == new && from.referenced == to.referenced;
    if (from.fingerprint == to.fingerprint) != same_reads {
        return Err(RegenPhase::BehaviorDiff);
    }
    if !same_reads {
        let added = new.difference(&old).map(|read| (*read).clone()).collect();
        let removed = old.difference(&new).map(|read| (*read).clone()).collect();
        return Ok(Comparison::ReadsChanged { added, removed });
    }
    Ok(if from.structure == to.structure { Comparison::Same } else { Comparison::LayoutOnly })
}

/// The decision of a regeneration against the last good version (`None`: the slot has none, so every read is new).
/// The candidate must be of the kit AND the apps contract the request targeted (the old "regenerated lens version
/// does not match requested target": a roll back at `Validate`, before any comparison).
pub fn decide(last_good: Option<&Checked>, candidate: &Checked, target: Option<(u16, u16)>) -> Result<Comparison, RegenPhase> {
    if target.is_some_and(|pair| pair != (candidate.kit_version, candidate.apps_contract_version)) {
        return Err(RegenPhase::Validate);
    }
    match last_good {
        Some(last_good) => compare(last_good, candidate),
        None => Ok(Comparison::ReadsChanged { added: candidate.reads.clone(), removed: Vec::new() }),
    }
}
