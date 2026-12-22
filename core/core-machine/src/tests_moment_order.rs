//! The ends of one moment, fifth run (second reader on run 4): a refusal leaves the part as it was
//! (the seam's `FoldRule::fold_act`), the end that counts for nothing folds `Ok` into a state that
//! names the end because of which, the moment is walked in Vault's order, and two ends of one
//! machine stand or fall together.

use crate::acts::*;
use crate::removal::{EndTaken, in_vaults_order};
use crate::tests_moment::{ends_machine, every_order, removals_of_one_moment, three_machines};
use crate::*;
use core_people::ActDraft;
use core_rows::act::{ActParts, FoldRule, ParentRef, VaultRef};
use core_vault::{Ancestry, SignedAct};
use std::collections::{BTreeMap, BTreeSet};

/// Folds the ends in the order given, each with Replica's proof at its own parents and Vault's
/// order handed in (`order`); with `held`, the Gate first holds every end. No end is refused.
fn fold_in_order(w: &tests::World, ends: &[(SignedAct, BTreeSet<MachineId>)], meet: &[usize], held: bool, order: Option<&[ActId]>) -> MachinePart {
    let ancestry = Ancestry::of(w.acts.iter().chain(ends.iter().map(|(act, _)| act)));
    let mut part = w.part.clone();
    if held {
        ends.iter().for_each(|(act, _)| part.hold_end(ends_machine(act), act.id()));
    }
    for i in meet {
        let (act, full) = &ends[*i];
        let copies = ProvedFullCopies { at: act.body.parents.iter().copied().collect(), machines: full.clone() };
        let handed = Handed { full_copies: Some(&copies), order, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
        fold_act(&mut part, act, &handed).expect("an end of the moment folds Ok, counted or not");
    }
    part
}

fn bytes(part: &MachinePart) -> Vec<u8> {
    postcard::to_allocvec(part).expect("the part writes")
}
