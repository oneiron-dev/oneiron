//! The order of the queued proposals of one repository, and what a hold on symbols does to it. A hold orders and
//! refuses nobody.

use crate::forms::{HoldRow, ProposalRow};
use core_pack_api::base::fingerprint::Id;
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// The queued proposals in the order they are staged, and those that wait behind a hold.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Ordered {
    pub staged: Vec<ProposalRow>,
    pub waiting: Vec<Id>,
}

/// True when `hold` orders `proposal` behind its try's own changes: it still holds, it is another try's, it was
/// declared before the proposal entered, and they name one symbol at least.
// CHOICE[MQ-1], as the lead ruled it: a hold ends with its try (its declarer releases it) or at the moment its row
// names (`queue.hold.ends`); an ended hold keeps its symbols and orders nobody.
pub fn is_behind(proposal: &ProposalRow, hold: &HoldRow) -> bool {
    hold.held && proposal.made_by_try != Some(hold.held_by_try) && hold.declared_at <= proposal.entered_at && share_one(&proposal.symbols, &hold.symbols)
}

/// True when two lists name one item at least. Both are sorted and hold no item twice, as `queue.enter` and
/// `queue.hold.declare` store a change's and a hold's symbols: one walk over the two, at most as many comparisons
/// as both lists are long, never a search of one list for each item of the other.
pub fn share_one<T: Ord>(one: &[T], other: &[T]) -> bool {
    let (mut at_one, mut at_other) = (0, 0);
    while let (Some(left), Some(right)) = (one.get(at_one), other.get(at_other)) {
        match left.cmp(right) {
            Ordering::Less => at_one += 1,
            Ordering::Greater => at_other += 1,
            Ordering::Equal => return true,
        }
    }
    false
}

/// The tries whose hold `proposal` is behind, as `order` worked them out once.
fn held_by<'a>(behind: &'a BTreeMap<Id, Vec<Id>>, proposal: &ProposalRow) -> &'a [Id] {
    behind.get(&proposal.proposal).map_or(&[], Vec::as_slice)
}

/// The order of `queued`: by the moment each entered, then by id (the same rows give the same order), except that
/// a proposal behind a hold follows every queued change of the holding try. While that try has no change that can
/// be staged and none `in_front` (a change of its own that a batch already took: staged, landed or green), the
/// proposal waits; once a change of the holding try is in front, the hold has done its work for that change and
/// the proposal waits no longer. Where two tries wait on each other's holds, the change that entered first goes
/// first. Nobody is refused.
pub fn order(mut queued: Vec<ProposalRow>, holds: &[HoldRow], in_front: &[Id]) -> Ordered {
    queued.sort_by_key(|proposal| (proposal.entered_at, proposal.proposal));
    let mut ordered = Ordered::default();
    // Which holds each proposal is behind is worked out once, one walk of the symbols for each proposal and hold:
    // the two loops below read the answer and compare no symbol again.
    let behind: BTreeMap<Id, Vec<Id>> = queued.iter().map(|proposal| (proposal.proposal, holds.iter().filter(|hold| is_behind(proposal, hold)).map(|hold| hold.held_by_try).collect())).collect();
    // A proposal waits while a hold it is behind has no change of its try among those that can be staged.
    loop {
        let tries: Vec<Id> = queued.iter().filter_map(|proposal| proposal.made_by_try).collect();
        let (stay, wait): (Vec<ProposalRow>, Vec<ProposalRow>) = queued.into_iter().partition(|proposal| held_by(&behind, proposal).iter().all(|holder| tries.contains(holder) || in_front.contains(holder)));
        queued = stay;
        if wait.is_empty() {
            break;
        }
        ordered.waiting.extend(wait.into_iter().map(|proposal| proposal.proposal));
    }
    ordered.waiting.sort();
    // The first proposal, in the order of entry, that no change still to be placed must come before.
    while !queued.is_empty() {
        let free = queued.iter().position(|proposal| !held_by(&behind, proposal).iter().any(|holder| queued.iter().any(|other| other.made_by_try == Some(*holder))));
        ordered.staged.push(queued.remove(free.unwrap_or(0)));
    }
    ordered
}
