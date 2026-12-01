//! The last full copy over two moments (G7-LOSER-TAKEN-AGAIN, the property of the sixth run): chains
//! of three and four removals, the first moment signed on one head and the second written after one
//! end of the first, met in every order of arrival the parents allow, with Vault's fold order handed
//! in. After the fold at least one machine that was a full copy before is still in, unless the
//! vault's risky Setting `machine.remove_last_full_copy` allowed a removal.

use crate::acts::*;
use crate::tests_moment::three_machines;
use crate::*;
use core_people::ActDraft;
use core_vault::{Ancestry, SignedAct};
use std::collections::BTreeSet;

/// A small fixed sequence of numbers, so the sweep picks the same configurations in every run.
struct Picks(u64);

impl Picks {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Every order of `0..n` in which each end comes after its parent end (`parent[i]`).
fn arrivals(n: usize, parent: &[Option<usize>]) -> Vec<Vec<usize>> {
    fn grow(n: usize, parent: &[Option<usize>], at: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if at.len() == n {
            out.push(at.clone());
            return;
        }
        for i in 0..n {
            if !at.contains(&i) && parent[i].is_none_or(|p| at.contains(&p)) {
                at.push(i);
                grow(n, parent, at, out);
                at.pop();
            }
        }
    }
    let mut out = Vec::new();
    grow(n, parent, &mut Vec::new(), &mut out);
    out
}

#[test]
fn a_machine_that_was_a_full_copy_stays_in_over_two_moments_in_every_order_of_arrival() {
    let (mut w, machines) = three_machines();
    let [home, ..] = machines;
    let base = w.head.unwrap();
    let key = w.owner_key.clone();
    let mut picks = Picks(0x9e37_79b9_7f4a_7c15);
    let mut checked = 0;
    for case in 0..240 {
        let n = 3 + case % 2;
        // The full copies at the base: the home, and any of the two others.
        let full: BTreeSet<MachineId> = machines.iter().copied().enumerate().filter(|(i, _)| *i == 0 || picks.below(2) == 0).map(|(_, m)| m).collect();
        let removes: Vec<MachineId> = (0..n).map(|_| machines[picks.below(3)]).collect();
        // End 0 is of the first moment; each other end is of the first moment or written after one end of it.
        let mut parent: Vec<Option<usize>> = vec![None; n];
        for i in 1..n {
            if picks.below(2) == 0 {
                let firsts: Vec<usize> = (0..i).filter(|j| parent[*j].is_none()).collect();
                parent[i] = Some(firsts[picks.below(firsts.len())]);
            }
        }
        if parent.iter().all(Option::is_none) {
            parent[n - 1] = Some(0);
        }
        let allowed: Vec<bool> = (0..n).map(|_| picks.below(8) == 0).collect();
        let mut acts: Vec<SignedAct> = Vec::with_capacity(n);
        for i in 0..n {
            let parents = match parent[i] {
                None => vec![base],
                Some(p) => vec![acts[p].id()],
            };
            let draft = ActDraft::of(KIND_REMOVED, &Removal { machine: removes[i], reason: RemovalReason::ByOwner });
            acts.push(w.sign(&key, draft, parents, 20 + case as u64));
        }
        // Replica's proof at each end's parents: the full copies still in there.
        let proof = |i: usize| -> BTreeSet<MachineId> {
            let gone = parent[i].map(|p| removes[p]);
            full.iter().copied().filter(|m| Some(*m) != gone).collect()
        };
        let ancestry = Ancestry::of(w.acts.iter().chain(acts.iter()));
        let ids: BTreeSet<ActId> = acts.iter().map(SignedAct::id).collect();
        let vault_order: Vec<ActId> = ancestry.order(&BTreeSet::new()).acts.into_iter().filter(|a| ids.contains(a)).collect();
        for arrival in arrivals(n, &parent) {
            let mut part = w.part.clone();
            for i in &arrival {
                let copies = ProvedFullCopies { at: acts[*i].body.parents.iter().copied().collect(), machines: proof(*i) };
                let handed = Handed {
                    full_copies: Some(&copies),
                    order: Some(&vault_order),
                    last_copy_allowed: allowed[*i],
                    ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry)
                };
                if let Err(refusal) = fold_act(&mut part, &acts[*i], &handed) {
                    assert_eq!(refusal.word, words::LAST_FULL_COPY, "case {case}, arrival {arrival:?}");
                }
            }
            let any_allowed = allowed.iter().any(|a| *a);
            assert!(
                any_allowed || full.iter().any(|m| part.is_in(m)),
                "case {case}: no full copy left; removes {:?} (home {home:?}), parents {parent:?}, full {full:?}, arrival {arrival:?}",
                removes
            );
            checked += 1;
        }
    }
    assert!(checked > 240, "every case met in more than one order");
}
