//! What a stop left open: every hold, request and attempt is matched before anything new is admitted.

use crate::evidence::{Rent, TerminalEvidence, is_open, rents};
use crate::settle::{SettleDecision, Settled, settle};
use crate::{Prove, admit::give_back, cash::asks_of};
use core_base::fingerprint::Id;
use core_gate::{Gate, types::CallId, types::Times};
use core_rows::scope::Place;
use forms_compute::AttemptPhase;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Everything that was open was matched. Until then nothing new is admitted.
    pub whole: bool,
    pub closed: Vec<Id>,
    /// What nobody can tell yet: the hold stays.
    pub in_doubt: Vec<Id>,
}

/// Matches every effect of the place with the money held for it, and closes what there is a last word on. No call is
/// made for it, so nothing is proved.
pub fn recover(gate: &mut Gate, place: Place, times: Times, _prove: Prove) -> Recovered {
    sweep(gate, place, times).0
}

/// The same, with how each hold it closed was closed.
pub(crate) fn sweep(gate: &mut Gate, place: Place, times: Times) -> (Recovered, Vec<(Id, SettleDecision)>) {
    let (mut done, mut how) = (Recovered::default(), Vec::new());
    let Ok(rents) = rents(&gate.store_snapshot(), &place) else { return (done, how) };
    done.whole = true;
    for (effect, rent) in rents {
        match matched(gate, effect, &rent, times) {
            Ok(SettleDecision::Closed) => {}
            Ok(SettleDecision::Keep) => done.in_doubt.push(effect),
            Ok(decision) => how.push((effect, decision)),
            // A hold that cannot be read, or that the Gate does not close on a last word, is matched by nobody.
            Err(_) => (done.whole, _) = (false, done.in_doubt.push(effect)),
        }
    }
    done.closed = how.iter().map(|(effect, _)| *effect).collect();
    (done, how)
}

/// Closes the hold of one effect where its last word is known, or where it is over and nothing was ever sent.
fn matched(gate: &mut Gate, effect: Id, (permit, made): &Rent, times: Times) -> Settled {
    let Some(read) = gate.read_metered(effect, times)? else { return Ok(SettleDecision::Closed) };
    if let Some(made) = made.as_ref().filter(|made| made.bad_posting.is_none()) {
        let last = made.invoice.filter(|one| one.last);
        let last = last.map(|one| TerminalEvidence::Posted { evidence: one.evidence, amount: one.amount });
        let word = last.or_else(|| made.no_send.map(|evidence| TerminalEvidence::NeverMade { evidence }));
        if let Some(word) = word {
            return settle(gate, &read, &word, times);
        }
    }
    // Nothing is paid in cash by itself: what a stop left of it is over too, unless the Owner is being asked.
    let asked = || !asks_of(&gate.store_snapshot(), CallId(read.hold.held_for.id())).is_empty();
    let phase = permit.as_ref().filter(|_| made.is_none()).map(|one| one.phase);
    let over = phase == Some(AttemptPhase::Cancelled) || phase == Some(AttemptPhase::AwaitYes) && !asked();
    let back = if over { give_back(gate, effect, times)? } else { None };
    let open = if is_open(&read) { SettleDecision::Keep } else { SettleDecision::Closed };
    Ok(back.map_or(open, SettleDecision::Close))
}
