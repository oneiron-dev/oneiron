//! What a stop left open: every hold, request and attempt is matched before anything new is admitted.

use crate::evidence::{Rent, TerminalEvidence, is_open, rents};
use crate::settle::{SettleDecision, Settled, settle};
use crate::{Prove, admit::give_back, cash::may_run, need};
use core_base::fingerprint::Id;
use core_gate::{Gate, types::CallId, types::Times};
use core_rows::scope::Place;
use forms_compute::{AttemptPhase, names::words};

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
    let Ok(rents) = rents(&gate.store_snapshot(), &place) else { return Default::default() };
    let (mut done, mut how) = (Recovered { whole: true, ..Recovered::default() }, Vec::new());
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
    let Some(read) = gate.read_metered(effect, times)? else {
        // A create is asked for under a hold alone: one that has no meter is a mismatch.
        let none = made.is_none() && permit.as_ref().is_none_or(|one| one.phase != AttemptPhase::Requested);
        return need(none, words::IN_DOUBT, "its meter is missing").map(|()| SettleDecision::Closed);
    };
    let sound = made.as_ref().filter(|made| made.bad_posting.is_none());
    let last = sound.and_then(|made| made.invoice).filter(|one| one.last);
    let last = last.map(|one| TerminalEvidence::Posted { evidence: one.evidence, amount: one.amount });
    let never = || Some(TerminalEvidence::NeverMade { evidence: sound?.no_send? });
    if let Some(word) = last.or_else(never) {
        return settle(gate, &read, &word, times);
    }
    // Nothing is paid in cash by itself: what a stop left of it is over too, unless an answer may still run it. So is
    // what is held for a yes whose attempt went on without it.
    let phase = permit.as_ref().map(|one| one.phase);
    let runs = || may_run(&gate.store_snapshot(), CallId(read.hold.held_for.id()));
    let idle = phase.is_none_or(|phase| phase == AttemptPhase::AwaitYes) && !runs();
    let over = made.is_none() && (phase == Some(AttemptPhase::Cancelled) || idle);
    let back = if over { give_back(gate, effect, times)? } else { None };
    let open = if is_open(&read) { SettleDecision::Keep } else { SettleDecision::Closed };
    Ok(back.map_or(open, SettleDecision::Close))
}
