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
