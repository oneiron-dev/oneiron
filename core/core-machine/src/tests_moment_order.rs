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

/// The seam's sentence (`FoldRule::fold_act`: "A refusal leaves the part as it was"): with an end
/// taken in and another held, a removal of the home refused with `machine.last_full_copy` and a
/// removal signed by a key that is no Owner's leave the part equal byte for byte, by both doors.
/// What it pins: the fold works on a copy and keeps it only on `Ok`. The removal of the home here
/// saw the end of the first machine, so it is refused by the lone guard, not as an end of the
/// same moment; the moment's own case (a held end that loses is let go) is pinned by the tests
/// below.
#[test]
fn a_refusal_leaves_the_part_as_it_was_byte_for_byte() {
    let (mut w, [home, one, two]) = three_machines();
    let end_of_one = removals_of_one_moment(&mut w, &[one]).remove(0);
    w.fold_with_full_copy(&end_of_one, home).unwrap();
    w.part.hold_end(two, end_of_one.id());
    let before = bytes(&w.part);

    let end_of_home = removals_of_one_moment(&mut w, &[home]).remove(0);
    let ancestry = w.ancestry_with(&end_of_home);
    let handed = Handed::new(w.rooting, &w.people, &w.grants, &ancestry);
    let mut part = w.part.clone();
    assert_eq!(fold_act(&mut part, &end_of_home, &handed).unwrap_err().word, words::LAST_FULL_COPY);
    assert_eq!(bytes(&part), before);

    let b = &end_of_home.body;
    let parts = ActParts {
        id: end_of_home.id().0,
        vault: b.vault.map(|v| VaultRef(v.0)),
        kind: b.kind.clone(),
        signer: b.signer.id(),
        seq: b.seq,
        parents: b.parents.iter().map(|p| ParentRef(p.0)).collect(),
        at: b.at,
        payload: b.payload.clone(),
    };
    let seam = Handed { signer_key: Some(end_of_home.body.signer), ..handed };
    assert_eq!(MachineFold.fold_act(&mut part, &parts, &seam).unwrap_err().word, words::LAST_FULL_COPY);
    assert_eq!(bytes(&part), before);

    let stranger = w.ks.generate();
    let by_a_stranger = w.sign_next(&stranger, ActDraft::of(KIND_REMOVED, &Removal { machine: home, reason: RemovalReason::ByOwner }));
    let ancestry = w.ancestry_with(&by_a_stranger);
    let handed = Handed::new(w.rooting, &w.people, &w.grants, &ancestry);
    assert!(fold_act(&mut part, &by_a_stranger, &handed).is_err());
    assert_eq!(bytes(&part), before);
}

/// MED on `removal.rs:152`: "later in Vault's order" is the order Vault hands, not the acts' ids.
/// Two removals of one moment, each proving the other full, with Vault's order handed the reverse
/// of their ids: the end first in Vault's order counts, the other counts for nothing because of it,
/// in both orders of meeting, held or not, and the parts are equal.
#[test]
fn the_end_later_in_the_order_vault_hands_counts_for_nothing_whatever_the_ids() {
    let (mut w, [home, one, _]) = three_machines();
    let ends = removals_of_one_moment(&mut w, &[home, one]);
    let proved = [(ends[0].clone(), [one].into()), (ends[1].clone(), [home].into())];
    let (lesser, greater) = if ends[0].id() < ends[1].id() { (0, 1) } else { (1, 0) };
    let vault_order = [ends[greater].id(), ends[lesser].id()];
    for held in [false, true] {
        let parts: Vec<_> = every_order(2).iter().map(|o| fold_in_order(&w, &proved, o, held, Some(&vault_order))).collect();
        assert_eq!(parts[0], parts[1], "held: {held}");
        let part = &parts[0];
        assert!(!part.is_in(&ends_machine(&ends[greater])), "the end first in Vault's order counts");
        assert!(part.is_in(&ends_machine(&ends[lesser])));
        assert_eq!(part.end_counts_for_nothing_because(&ends[lesser].id()), Some(ends[greater].id()));
        assert_eq!(part.ends_held(&ends_machine(&ends[lesser])).count(), 0);
    }
}

/// Vault's order of a moment's ends: an end after an end of the moment it saw, whatever the ids;
/// with Vault's fold order handed, exactly that order.
#[test]
fn the_ends_of_a_moment_are_walked_parents_first_and_in_the_order_vault_hands() {
    let (mut w, [home, one, two]) = three_machines();
    let ends = removals_of_one_moment(&mut w, &[home, one]);
    let key = w.owner_key.clone();
    let child = w.sign(&key, ActDraft::of(KIND_REMOVED, &Removal { machine: two, reason: RemovalReason::ByOwner }), vec![ends[0].id()], 11);
    let all = [ends[0].clone(), ends[1].clone(), child.clone()];
    let ancestry = Ancestry::of(w.acts.iter().chain(all.iter()));
    let taken = |act: &SignedAct| EndTaken { machine: ends_machine(act), proved_full: BTreeSet::new(), allowed: false };
    let moment: BTreeMap<ActId, EndTaken> = all.iter().map(|a| (a.id(), taken(a))).collect();
    let walked: Vec<ActId> = in_vaults_order(moment.clone(), None, &ancestry).into_iter().map(|(e, _)| e).collect();
    let at = |id: ActId| walked.iter().position(|e| *e == id).unwrap();
    assert!(at(ends[0].id()) < at(child.id()), "an end goes after the end it saw");
    let vault: Vec<ActId> = ancestry.order(&BTreeSet::new()).acts.into_iter().filter(|a| moment.contains_key(a)).collect();
    let mut reversed_ties = vault.clone();
    reversed_ties.reverse();
    let handed: Vec<ActId> = in_vaults_order(moment.clone(), Some(&vault), &ancestry).into_iter().map(|(e, _)| e).collect();
    assert_eq!(handed, vault);
    let walked_again: Vec<ActId> = in_vaults_order(moment, Some(&reversed_ties), &ancestry).into_iter().map(|(e, _)| e).collect();
    let again = |id: ActId| walked_again.iter().position(|e| *e == id).unwrap();
    assert!(again(ends[0].id()) < again(child.id()), "a handed order never puts an end before the end it saw");
}

/// MED on `lib.rs:529-540`: the rule for a second end of a machine at one moment. Every end of a
/// machine is kept and judged; a machine's removal stands when one of its ends counts, and an end
/// of a machine already removed at the moment counts (it ends nothing more). Two removals of the
/// home and one of the first machine, each proving the other machine full: in all six orders, held
/// or not, one part; the machine of the end first in Vault's order is removed, and the other's
/// ends count for nothing and are not held.
#[test]
fn two_ends_of_one_machine_and_an_end_of_another_at_one_moment_leave_one_part_in_every_order() {
    let (mut w, [home, one, _]) = three_machines();
    let ends = removals_of_one_moment(&mut w, &[home, home, one]);
    let proved: Vec<(SignedAct, BTreeSet<MachineId>)> =
        ends.iter().map(|a| (a.clone(), if ends_machine(a) == home { [one].into() } else { [home].into() })).collect();
    let first = ends.iter().min_by_key(|a| a.id()).unwrap();
    let (gone, stays) = if ends_machine(first) == home { (home, one) } else { (one, home) };
    for held in [false, true] {
        let parts: Vec<_> = every_order(3).iter().map(|o| fold_in_order(&w, &proved, o, held, None)).collect();
        assert!(parts.iter().all(|p| *p == parts[0]), "held: {held}");
        let part = &parts[0];
        assert!(!part.is_in(&gone) && part.is_in(&stays));
        assert_eq!(part.ends_held(&stays).count(), 0, "the ends that count for nothing are not held");
        for end in ends.iter().filter(|a| ends_machine(a) == stays) {
            assert!(part.end_counts_for_nothing_because(&end.id()).is_some());
        }
        for end in ends.iter().filter(|a| ends_machine(a) == gone) {
            assert_eq!(part.end_counts_for_nothing_because(&end.id()), None);
        }
    }
}

/// The lone guard is asked of every end whose machine is in with the moment undone, not only of the
/// end that arrives first. Two removals of the home at one moment, one with Replica's proof of
/// another full copy at its parents and one with none: the one with none is refused with
/// `machine.last_full_copy` in both orders of meeting, and the parts are equal.
#[test]
fn an_end_with_no_proof_is_refused_also_after_an_end_of_its_moment_removed_its_machine() {
    let (mut w, [home, one, _]) = three_machines();
    let ends = removals_of_one_moment(&mut w, &[home, home]);
    let ancestry = Ancestry::of(w.acts.iter().chain(ends.iter()));
    let proofs: [BTreeSet<MachineId>; 2] = [[one].into(), BTreeSet::new()];
    let fold = |meet: &Vec<usize>| {
        let mut part = w.part.clone();
        for i in meet {
            let act = &ends[*i];
            let copies = ProvedFullCopies { at: act.body.parents.iter().copied().collect(), machines: proofs[*i].clone() };
            let handed = Handed { full_copies: Some(&copies), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
            let folded = fold_act(&mut part, act, &handed);
            match i {
                0 => folded.expect("the end with a proof counts"),
                _ => assert_eq!(folded.expect_err("no proof at its parents").word, crate::words::LAST_FULL_COPY, "met in the order {meet:?}"),
            }
        }
        part
    };
    let parts: Vec<MachinePart> = every_order(2).iter().map(fold).collect();
    assert_eq!(parts[0], parts[1]);
    assert!(!parts[0].is_in(&home));
    assert_eq!(parts[0].ends_held(&home).copied().collect::<Vec<_>>(), vec![ends[0].id()]);
}
