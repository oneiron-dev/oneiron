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

/// Replica's proof judged at other parents counts for nothing, either way (second reader, MED on
/// run 3): it does not make a machine that is not the home a full copy whose removal is refused.
#[test]
fn a_proof_judged_at_other_parents_does_not_make_the_removed_machine_a_full_copy() {
    let (w, [_, one, _]) = three_machines();
    let heads = vec![w.head.unwrap()];
    let elsewhere = ProvedFullCopies { at: [w.acts[0].id()].into(), machines: [one].into() };
    removal_leaves_a_full_copy(&w.part, &elsewhere, &heads, false, &one).unwrap();
    let here = ProvedFullCopies { at: heads.iter().copied().collect(), machines: [one].into() };
    assert_eq!(removal_leaves_a_full_copy(&w.part, &here, &heads, false, &one).unwrap_err().word, words::LAST_FULL_COPY);
}

/// Card T2 with the lead's rule: when the ends of one moment would leave no machine that is proved
/// full, the end later in Vault's order (the acts' ids) folds `Ok` as an
/// end that counts for nothing ([`MachinePart::end_counts_for_nothing_because`]), and its hold is let go; the part is the same in every order, held or
/// not. Over three machines: the home's removal proves the first machine full and the first
/// machine's removal proves the home full; with the second machine proved full by both, both count.
#[test]
fn two_removals_of_one_moment_that_each_prove_the_other_full_copy_leave_one_in_both_orders() {
    let (mut w, [home, one, two]) = three_machines();
    let ends = removals_of_one_moment(&mut w, &[home, one]);
    let later = if ends[0].id() > ends[1].id() { 0 } else { 1 };
    for held in [false, true] {
        let only_the_other = [(ends[0].clone(), [one].into()), (ends[1].clone(), [home].into())];
        let parts: Vec<_> = every_order(2).iter().map(|o| fold_in_order(&w, &only_the_other, o, held)).collect();
        assert_eq!(parts[0], parts[1], "held: {held}");
        let (part, counted) = &parts[0];
        assert_eq!(counted, &BTreeSet::from([ends[1 - later].id()]));
        assert!(part.is_in(&[home, one][later]) && !part.is_in(&[home, one][1 - later]));
        assert_eq!(part.ends_held(&[home, one][later]).count(), 0, "the end that counts for nothing is not held");

        let with_the_third = [(ends[0].clone(), [one, two].into()), (ends[1].clone(), [home, two].into())];
        let parts: Vec<_> = every_order(2).iter().map(|o| fold_in_order(&w, &with_the_third, o, held)).collect();
        assert_eq!(parts[0], parts[1]);
        assert_eq!(parts[0].1.len(), 2, "the second machine keeps the full copy: both count");
        assert!(parts[0].0.is_in(&two));
    }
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
