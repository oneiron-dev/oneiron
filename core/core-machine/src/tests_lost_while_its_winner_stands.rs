//! A later removal that saw a winner cannot revive the end it defeated.

use crate::acts::*;
use crate::tests_moment::three_machines;
use crate::*;
use core_people::ActDraft;
use core_vault::Ancestry;

fn removal(machine: MachineId, reason: RemovalReason) -> ActDraft {
    ActDraft::of(KIND_REMOVED, &Removal { machine, reason })
}

/// The chain as traced: E1 (machine one gives itself up) and E2 (the Owner removes the home, Replica's
/// proof names machine one) at one moment, Vault's order E1, E2, so E2 counts for nothing because
/// of E1. X (machine two gives itself up) is written after E1 only. In every order of arrival the
/// parents allow, E2 stays lost because of E1 and the home stays in.
#[test]
fn an_end_lost_to_an_end_that_stands_is_not_taken_again_by_an_act_that_saw_the_winner() {
    let (mut w, [home, one, two], [one_key, two_key]) = three_machines();
    let base = w.head();
    let e1 = w.sign(&one_key, removal(one, RemovalReason::GaveUp), vec![base], 20);
    let e2 = w.sign(&w.owner_key.clone(), removal(home, RemovalReason::ByOwner), vec![base], 20);
    let x = w.sign(&two_key, removal(two, RemovalReason::GaveUp), vec![e1.id()], 21);
    let vault_order = [e1.id(), e2.id(), x.id()];
    let ends = [(&e1, home), (&e2, one), (&x, home)];
    let ancestry = Ancestry::of(w.acts.iter().chain([&e1, &e2, &x]));
    for arrival in [[0, 1, 2], [1, 0, 2], [0, 2, 1]] {
        let mut part = w.part.clone();
        for i in arrival {
            let (act, full) = ends[i];
            let copies = ProvedFullCopies {
                at: act.body.parents.iter().copied().collect(),
                machines: [full].into(),
            };
            let handed = Handed {
                full_copies: Some(&copies),
                order: Some(&vault_order),
                ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry)
            };
            fold_act(&mut part, act, &handed).unwrap();
        }
        assert!(part.is_in(&home), "the home is the last full copy, arrival {arrival:?}");
        assert!(!part.is_in(&one) && !part.is_in(&two), "arrival {arrival:?}");
        assert_eq!(part.end_counts_for_nothing_because(&e2.id()), Some(e1.id()), "arrival {arrival:?}");
        assert_eq!(part.ends_held(&home).count(), 0, "arrival {arrival:?}");
    }
}
