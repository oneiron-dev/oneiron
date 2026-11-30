//! The order of the fold, and the ancestry of the log (step 2, 3.3: "the order in which acts are
//! folded" is Vault's; #9052, how the log's ancestry is held, is Vault's).
//!
//! The order is a pure function of a set of acts: parents before children, ties broken by act id.
//! Every machine that holds the same acts computes the same order (VA-9). An act that arrives
//! late, and every act that depends on it, never changes the relative order of the acts that do
//! not depend on it: an act becomes ready only through its own parents, so a newcomer that no
//! older act descends from cannot make an older act ready sooner or later.

use crate::{ActId, SignedAct};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_secret::PublicKey;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Node {
    parents: Vec<ActId>,
    kind: Name,
    signer: PublicKey,
}

/// The ancestry of the acts this machine holds: for each act its parents, its kind and its
/// signer. A value the Gate builds from the log and hands to every rule that must ask "is this
/// act among the ancestors of that one" (VA-11). It knows no rule of any kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ancestry {
    acts: BTreeMap<ActId, Node>,
}

impl Ancestry {
    pub fn new() -> Ancestry {
        Ancestry::default()
    }

    /// The ancestry of these acts.
    pub fn of<'a>(acts: impl IntoIterator<Item = &'a SignedAct>) -> Ancestry {
        let mut a = Ancestry::new();
        for act in acts {
            a.add(act);
        }
        a
    }

    pub fn add(&mut self, act: &SignedAct) {
        self.acts.insert(
            act.id(),
            Node { parents: act.body.parents.clone(), kind: act.body.kind.clone(), signer: act.body.signer },
        );
    }

    pub fn contains(&self, id: &ActId) -> bool {
        self.acts.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.acts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.acts.is_empty()
    }

    pub fn parents(&self, id: &ActId) -> Option<&[ActId]> {
        self.acts.get(id).map(|n| n.parents.as_slice())
    }

    /// Every act `of` builds on, through its parents, that this ancestry holds. `of` itself is
    /// not among them.
    pub fn ancestors(&self, of: &ActId) -> BTreeSet<ActId> {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<ActId> = self.parents(of).map(|p| p.to_vec()).unwrap_or_default();
        while let Some(id) = todo.pop() {
            if seen.insert(id) {
                if let Some(ps) = self.parents(&id) {
                    todo.extend_from_slice(ps);
                }
            }
        }
        seen
    }

    /// True when `ancestor` is among the ancestors of `of` (strictly: an act is not its own).
    pub fn is_ancestor(&self, ancestor: &ActId, of: &ActId) -> bool {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<ActId> = self.parents(of).map(|p| p.to_vec()).unwrap_or_default();
        while let Some(id) = todo.pop() {
            if &id == ancestor {
                return true;
            }
            if seen.insert(id) {
                if let Some(ps) = self.parents(&id) {
                    todo.extend_from_slice(ps);
                }
            }
        }
        false
    }

    /// Neither act is among the other's ancestors.
    pub fn concurrent(&self, a: &ActId, b: &ActId) -> bool {
        a != b && !self.is_ancestor(a, b) && !self.is_ancestor(b, a)
    }

    /// The acts of one kind signed by one key (by the key's id), in id order.
    pub fn acts_of(&self, kind: &Name, signer: &Id) -> Vec<ActId> {
        self.acts.iter().filter(|(_, n)| &n.kind == kind && n.signer.id() == *signer).map(|(id, _)| *id).collect()
    }

    /// Card T2: an end of standing reaches `act` when it had not seen it: `act` is not among the end's
    /// ancestors (it is of the same moment, or written after the end). An end never reaches itself.
    /// VA-11, with T2's "proved": a power is live for an act only when every proved end of it held
    /// here does NOT reach the act.
    pub fn reaches(&self, end: &ActId, act: &ActId) -> bool {
        end != act && !self.is_ancestor(act, end)
    }

    /// Card T2: the acts held here that `end` reaches, in id order: the acts whose verdict the Gate
    /// judges again when a proved end arrives that had not seen them (step 3, table 1.4).
    pub fn reached_by(&self, end: &ActId) -> Vec<ActId> {
        let seen = self.ancestors(end);
        self.acts.keys().filter(|a| *a != end && !seen.contains(a)).copied().collect()
    }

    /// Card T2: the branch an end is proved on: the end's own ancestors and nothing else. The Gate
    /// folds `branch_of(end).order(covered)` and judges the end's signer against that fold alone.
    pub fn branch_of(&self, end: &ActId) -> Ancestry {
        let seen = self.ancestors(end);
        Ancestry { acts: self.acts.iter().filter(|(id, _)| seen.contains(id)).map(|(id, n)| (*id, n.clone())).collect() }
    }

    /// VA10 (card T4): true when the acts a checkpoint covers are the first acts of Vault's order over everything this
    /// ancestry holds. Then the fold that goes on from the checkpoint places the other acts exactly as a full replay
    /// does; when an act that arrived later sorts before a covered one, it is false and the Gate folds again from the
    /// log. The covered acts must be in this ancestry.
    pub fn covers_a_prefix(&self, covered: &BTreeSet<ActId>) -> bool {
        let full = self.order(&BTreeSet::new()).acts;
        full.len() >= covered.len() && full[..covered.len()].iter().all(|a| covered.contains(a))
    }

    /// The fold order of the acts this ancestry holds (see [`fold_order`]).
    pub fn order(&self, covered: &BTreeSet<ActId>) -> Order {
        order_of(self.acts.iter().map(|(id, n)| (*id, n.parents.as_slice())), covered)
    }
}

/// The order of a fold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Order {
    /// The acts in the order they are folded.
    pub acts: Vec<ActId>,
    /// Acts that cannot be placed: an act they build on is neither in the set nor covered by a
    /// checkpoint. They are not folded (they are held aside, step 2, 4.5 item 4).
    pub unresolved: Vec<ActId>,
}

// PORTED FROM crates/oneiron/src/authority/fold_schedule.rs @ fc850abbb26 (next ready act by id; a waiting act woken when its parents land).
// CHOICE[T2]: the order stays parents first, ties by act id. An end of standing goes first by no order rule: the Gate proves it on
// its own branch (`Ancestry::branch_of`) and judges every other act against every proved end (`Ancestry::reaches`). The old
// revoke-first pick (`fold_schedule.rs:35-47`) is not brought.
/// The one total order of a fold over `acts`: every act after its parents, ties broken by act id
/// (the smallest ready act goes first). `covered` is the set a checkpoint covers: a parent there
/// counts as already folded and is not placed again. The same act given twice counts once.
pub fn fold_order<'a>(acts: impl IntoIterator<Item = &'a SignedAct>, covered: &BTreeSet<ActId>) -> Order {
    let by_id: BTreeMap<ActId, Vec<ActId>> =
        acts.into_iter().map(|a| (a.id(), a.body.parents.clone())).collect();
    order_of(by_id.iter().map(|(id, ps)| (*id, ps.as_slice())), covered)
}

fn order_of<'a>(acts: impl Iterator<Item = (ActId, &'a [ActId])>, covered: &BTreeSet<ActId>) -> Order {
    let mut waiting_on: BTreeMap<ActId, usize> = BTreeMap::new();
    let mut children: BTreeMap<ActId, Vec<ActId>> = BTreeMap::new();
    let mut in_set: BTreeSet<ActId> = BTreeSet::new();
    let pending: Vec<(ActId, Vec<ActId>)> = acts
        .filter(|(id, _)| !covered.contains(id))
        .map(|(id, ps)| (id, ps.to_vec()))
        .collect();
    for (id, _) in &pending {
        in_set.insert(*id);
    }
    let mut ready = BTreeSet::new();
    for (id, parents) in &pending {
        let mut count = 0;
        for p in parents {
            if covered.contains(p) {
                continue;
            }
            // A parent that is neither here nor covered is never placed: the count never reaches 0.
            count += 1;
            if in_set.contains(p) {
                children.entry(*p).or_default().push(*id);
            }
        }
        if count == 0 {
            ready.insert(*id);
        } else {
            waiting_on.insert(*id, count);
        }
    }
    let mut out = Vec::with_capacity(pending.len());
    while let Some(id) = ready.pop_first() {
        out.push(id);
        for child in children.get(&id).into_iter().flatten() {
            let left = waiting_on.get_mut(child).expect("a child with a parent in the set is counted");
            *left -= 1;
            if *left == 0 {
                waiting_on.remove(child);
                ready.insert(*child);
            }
        }
    }
    Order { acts: out, unresolved: waiting_on.into_keys().collect() }
}

/// The first place where two orders differ: the Gate folds again from there, because an act that
/// arrived late may sit before acts it already folded (VA-9). Equal orders give their length.
pub fn refold_from(before: &[ActId], after: &[ActId]) -> usize {
    before.iter().zip(after).position(|(a, b)| a != b).unwrap_or(before.len().min(after.len()))
}
