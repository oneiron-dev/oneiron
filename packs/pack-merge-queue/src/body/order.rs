//! The order of the queued proposals of one repository, and what a hold on symbols does to it. A hold orders and
//! refuses nobody.

use crate::forms::{HoldRow, ProposalRow};
use core_pack_api::base::fingerprint::Id;

/// The queued proposals in the order they are staged, and those that wait behind a hold.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Ordered {
    pub staged: Vec<ProposalRow>,
    pub waiting: Vec<Id>,
}

/// True when `hold` orders `proposal` behind its try's own changes: it is another try's, it was declared before
/// the proposal entered, and they name one symbol at least.
// CHOICE[MQ-1]: a hold has no clock of its own and ends with its try.
pub fn is_behind(proposal: &ProposalRow, hold: &HoldRow) -> bool {
    proposal.made_by_try != Some(hold.held_by_try) && hold.declared_at <= proposal.entered_at && proposal.symbols.iter().any(|symbol| hold.symbols.contains(symbol))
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
    // A proposal waits while a hold it is behind has no change of its try among those that can be staged.
    loop {
        let tries: Vec<Id> = queued.iter().filter_map(|proposal| proposal.made_by_try).collect();
        let (stay, wait): (Vec<ProposalRow>, Vec<ProposalRow>) = queued.into_iter().partition(|proposal| holds.iter().filter(|hold| is_behind(proposal, hold)).all(|hold| tries.contains(&hold.held_by_try) || in_front.contains(&hold.held_by_try)));
        queued = stay;
        if wait.is_empty() {
            break;
        }
        ordered.waiting.extend(wait.into_iter().map(|proposal| proposal.proposal));
    }
    ordered.waiting.sort();
    // The first proposal, in the order of entry, that no change still to be placed must come before.
    while !queued.is_empty() {
        let free = queued.iter().position(|proposal| !holds.iter().filter(|hold| is_behind(proposal, hold)).any(|hold| queued.iter().any(|other| other.made_by_try == Some(hold.held_by_try))));
        ordered.staged.push(queued.remove(free.unwrap_or(0)));
    }
    ordered
}
