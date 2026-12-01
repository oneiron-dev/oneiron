//! A loser stays lost while the end it lost to stands (the fold's builder's trace, G7-LOSER-TAKEN-AGAIN):
//! an end that counts for nothing at its moment is taken in again only when the end because of
//! which itself counts for nothing, never because a later act saw that end and so judges a
//! smaller moment.

use crate::acts::*;
use crate::pairing::LinkAnswer;
use crate::tests::World;
use core_secret::KeyHandle;
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
use core_vault::{Ancestry, SignedAct};
use std::collections::BTreeSet;

fn removal(machine: MachineId, reason: RemovalReason) -> ActDraft {
    ActDraft::of(KIND_REMOVED, &Removal { machine, reason })
}

/// The home and two machines in, each paired with a Grant on the vault, with their keys.
fn three_machines_with_keys() -> (World, [MachineId; 3], [KeyHandle; 2]) {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (one, one_key, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let (two, two_key, signed) = w.pair(2, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let home = w.home;
    (w, [home, one, two], [one_key, two_key])
}

/// An end with Replica's proof at its own parents and the risky Setting's value there.
struct End {
    act: SignedAct,
    full: BTreeSet<MachineId>,
    allowed: bool,
}

/// Folds the ends in the order of arrival given, with Vault's fold order handed in.
fn fold_arrivals(w: &World, ends: &[End], arrival: &[usize], vault_order: &[ActId]) -> MachinePart {
    let ancestry = Ancestry::of(w.acts.iter().chain(ends.iter().map(|e| &e.act)));
    let mut part = w.part.clone();
    for i in arrival {
        let e = &ends[*i];
        let copies = ProvedFullCopies { at: e.act.body.parents.iter().copied().collect(), machines: e.full.clone() };
        let handed = Handed { full_copies: Some(&copies), order: Some(vault_order), last_copy_allowed: e.allowed, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
        fold_act(&mut part, &e.act, &handed).expect("an end of the moment folds Ok, counted or not");
    }
    part
}

/// The chain as traced: E1 (machine one gives itself up) and E2 (the Owner removes the home, Replica's
/// proof names machine one) at one moment, Vault's order E1, E2, so E2 counts for nothing because
/// of E1. X (machine two gives itself up) is written after E1 only. In every order of arrival the
/// parents allow, E2 stays lost because of E1 and the home stays in.
#[test]
fn an_end_lost_to_an_end_that_stands_is_not_taken_again_by_an_act_that_saw_the_winner() {
    let (mut w, [home, one, two], [one_key, two_key]) = three_machines_with_keys();
    let base = w.head.unwrap();
    let e1 = w.sign(&one_key, removal(one, RemovalReason::GaveUp), vec![base], 20);
    let e2 = w.sign(&w.owner_key.clone(), removal(home, RemovalReason::ByOwner), vec![base], 20);
    let x = w.sign(&two_key, removal(two, RemovalReason::GaveUp), vec![e1.id()], 21);
    let vault_order = [e1.id(), e2.id(), x.id()];
    let ends = [
        End { act: e1.clone(), full: [home].into(), allowed: false },
        End { act: e2.clone(), full: [one].into(), allowed: false },
        End { act: x.clone(), full: [home].into(), allowed: false },
    ];
    for arrival in [[0, 1, 2], [1, 0, 2], [0, 2, 1]] {
        let part = fold_arrivals(&w, &ends, &arrival, &vault_order);
        assert!(part.is_in(&home), "the home is the last full copy, arrival {arrival:?}");
        assert!(!part.is_in(&one) && !part.is_in(&two), "arrival {arrival:?}");
        assert_eq!(part.end_counts_for_nothing_because(&e2.id()), Some(e1.id()), "arrival {arrival:?}");
        assert_eq!(part.ends_held(&home).count(), 0, "arrival {arrival:?}");
    }
}
