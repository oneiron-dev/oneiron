//! The ends of one moment and the last full copy (second reader's HIGH on run 3; the lead's rule,
//! the same as Grant's for two Owners): two removals that each prove the OTHER full copy survives
//! cannot both count, held or not, in whatever order they are met.

use crate::acts::*;
use crate::pairing::LinkAnswer;
use crate::tests::World;
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
use core_vault::{Ancestry, SignedAct};
use crate::removal::removal_leaves_a_full_copy;
use std::collections::BTreeSet;

/// Three machines in: the home and two paired with a Grant on the vault.
pub(crate) fn three_machines() -> (World, [MachineId; 3]) {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (one, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let (two, _, signed) = w.pair(2, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let home = w.home;
    (w, [home, one, two])
}

/// The Owner's removals of these machines, all signed on the same head: one moment.
pub(crate) fn removals_of_one_moment(w: &mut World, machines: &[MachineId]) -> Vec<SignedAct> {
    let key = w.owner_key.clone();
    machines.iter().map(|m| w.sign_next(&key, ActDraft::of(KIND_REMOVED, &Removal { machine: *m, reason: RemovalReason::ByOwner }))).collect()
}

/// Folds the ends in the order given, each with Replica's proof at its own parents; with `held`, the
/// Gate first holds every end as proved on its own branch (card T2). Gives the part and the ends
/// that counted.
fn fold_in_order(w: &World, ends: &[(SignedAct, BTreeSet<MachineId>)], order: &[usize], held: bool) -> (MachinePart, BTreeSet<ActId>) {
    let ancestry = Ancestry::of(w.acts.iter().chain(ends.iter().map(|(act, _)| act)));
    let mut part = w.part.clone();
    if held {
        ends.iter().for_each(|(act, _)| part.hold_end(ends_machine(act), act.id()));
    }
    for i in order {
        let (act, full) = &ends[*i];
        let copies = ProvedFullCopies { at: act.body.parents.iter().copied().collect(), machines: full.clone() };
        let handed = Handed { full_copies: Some(&copies), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
        if let Err(refusal) = fold_act(&mut part, act, &handed) {
            assert_eq!(refusal.word, words::LAST_FULL_COPY);
        }
    }
    let counted = ends.iter().map(|(act, _)| act).filter(|act| !part.is_in(&ends_machine(act))).map(SignedAct::id).collect();
    (part, counted)
}

pub(crate) fn ends_machine(act: &SignedAct) -> MachineId {
    ends(act).expect("a removal ends a machine's standing")
}

/// Every order of `n` things.
pub(crate) fn every_order(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let shorter = every_order(n - 1);
    (0..n).flat_map(|at| shorter.iter().map(move |o| [&o[..at], &[n - 1], &o[at..]].concat())).collect()
}

/// The same rule over three removals of one moment, each proving the two other machines full: in
/// every one of the six orders, held or not, the two first in Vault's order count and the last
/// counts for nothing, and the parts are equal.
#[test]
fn three_removals_of_one_moment_leave_the_last_in_vaults_order_in_every_order() {
    let (mut w, machines) = three_machines();
    let ends = removals_of_one_moment(&mut w, &machines);
    let proved: Vec<(SignedAct, BTreeSet<MachineId>)> =
        ends.iter().zip(machines).map(|(act, m)| (act.clone(), machines.iter().copied().filter(|x| *x != m).collect())).collect();
    let last = (0..3).max_by_key(|i| ends[*i].id()).unwrap();
    for held in [false, true] {
        let parts: Vec<_> = every_order(3).iter().map(|o| fold_in_order(&w, &proved, o, held)).collect();
        assert!(parts.iter().all(|p| *p == parts[0]), "held: {held}");
        let (part, counted) = &parts[0];
        assert_eq!(counted.len(), 2);
        assert!(!counted.contains(&ends[last].id()));
        assert!(part.is_in(&machines[last]));
    }
}
