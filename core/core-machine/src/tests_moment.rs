//! Concurrent removals must leave a full copy even when each proves another one.

use crate::acts::*;
use crate::pairing::LinkAnswer;
use crate::tests::World;
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
use core_vault::{Ancestry, SignedAct};
use core_secret::KeyHandle;
use std::collections::BTreeSet;

pub(crate) fn three_machines() -> (World, [MachineId; 3], [KeyHandle; 2]) {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (one, first, _) = w.pair(1, Reach::Vault, yours, None);
    let (two, second, _) = w.pair(2, Reach::Vault, yours, None);
    let home = w.home;
    (w, [home, one, two], [first, second])
}

pub(crate) fn removals_of_one_moment(w: &mut World, machines: &[MachineId]) -> Vec<SignedAct> {
    let key = w.owner_key.clone();
    machines.iter().map(|m| w.sign_next(&key, ActDraft::of(KIND_REMOVED, &Removal { machine: *m, reason: RemovalReason::ByOwner }))).collect()
}

/// With held ends, the Gate proves each branch before folding the log (T2).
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

#[test]
fn three_removals_of_one_moment_leave_the_last_in_vaults_order_in_every_order() {
    let (mut w, machines, _) = three_machines();
    let ends = removals_of_one_moment(&mut w, &machines);
    let proved: Vec<(SignedAct, BTreeSet<MachineId>)> =
        ends.iter().zip(machines).map(|(act, m)| (act.clone(), machines.iter().copied().filter(|x| *x != m).collect())).collect();
    let last = (0..3).max_by_key(|i| ends[*i].id()).unwrap();
    for held in [false, true] {
        let orders = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
        let parts = orders.map(|order| fold_in_order(&w, &proved, &order, held));
        assert!(parts.iter().all(|p| *p == parts[0]), "held: {held}");
        let (part, counted) = &parts[0];
        assert_eq!(counted.len(), 2);
        assert!(!counted.contains(&ends[last].id()));
        assert!(part.is_in(&machines[last]));
    }
}
