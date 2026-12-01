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

/// The order of `queued`: by the moment each entered, then by id (the same rows give the same order). A proposal
/// behind a hold follows every queued change of the holding try; while that try has queued none, it waits. Nobody
/// is refused.
pub fn order(mut queued: Vec<ProposalRow>, holds: &[HoldRow]) -> Ordered {
    queued.sort_by_key(|proposal| (proposal.entered_at, proposal.proposal));
    let holders_queued: Vec<Id> = queued.iter().filter_map(|proposal| proposal.made_by_try).collect();
    let mut ordered = Ordered::default();
    let mut behind = Vec::new();
    for proposal in queued {
        let over: Vec<&HoldRow> = holds.iter().filter(|hold| is_behind(&proposal, hold)).collect();
        if over.is_empty() {
            ordered.staged.push(proposal);
        } else if over.iter().all(|hold| holders_queued.contains(&hold.held_by_try)) {
            behind.push(proposal);
        } else {
            ordered.waiting.push(proposal.proposal);
        }
    }
    // A proposal behind a hold whose holder waits itself waits too: it never passes the holder's change.
    let (follows, waits): (Vec<ProposalRow>, Vec<ProposalRow>) = behind.into_iter().partition(|proposal| {
        holds.iter().filter(|hold| is_behind(proposal, hold)).all(|hold| ordered.staged.iter().any(|staged| staged.made_by_try == Some(hold.held_by_try)))
    });
    ordered.staged.extend(follows);
    ordered.waiting.extend(waits.into_iter().map(|proposal| proposal.proposal));
    ordered
}
