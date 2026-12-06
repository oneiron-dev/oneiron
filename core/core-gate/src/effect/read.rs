//! A read outside (card T12, "What a port call answers"): it changes nothing on the far side, so it is sent
//! inside the act, through the broker like every request that leaves (the route's check, the kept login admitted
//! and placed, the answer stripped), and its answer goes back to the body. No intent. That it leaves is committed
//! first, in a short commit of its own ([`ReadLeft`]): the port, the operation and the request's key, no content.

use super::broker::{self, Leaving};
use super::rows::{Carried, IntentKey, ReadLeft, reads_left_of};
use super::{SendOutcome, words};
use crate::Gate;
use crate::commit;
use crate::types::{ActHeader, CommitPlan, ReceiptEnd, Times};
use core_base::register::Refusal;
use core_pack_api::PortCall;
use core_rows::store::{Batch, Expected, View};

opened! {
/// Sends one read outside of the act `header` names and answers with what the far side said, stripped of every
/// secret value. `number` is the read's own within its act. A read the route or the login refuses did not leave
/// and leaves no record. A `marked` operation (`Declaration::never_sent_again`) leaves once: no renewal resends it.
pub fn read_outside(gate: &mut Gate, header: &ActHeader, carried: Option<&Carried>, call: &PortCall, number: u16, request: &[u8], marked: bool, times: Times) -> Result<Vec<u8>, Refusal> {
    let Some(port) = gate.ports.outside.get(&call.port).cloned() else {
        return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("no port {} through which a read leaves is filled on this machine", call.port)));
    };
    // The Grants the act runs under still stand, asked again at this door, also for a read that is repeated: a
    // Grant taken back since the judgement (by a call this body made itself) ends the running act before it reads.
    commit::power_still_stands(&gate.folded, &header.under)?;
    broker::sorted_as_a_read(gate, &header.verb, request)?;
    let mut left = ReadLeft { key: IntentKey { call: header.call, number }, verb: header.verb.clone(), port: call.port.clone(), operation: call.operation.clone(), written: times.recording, request: Some(super::rows::request_digest(&call.port, request)) };
    let view = gate.store.snapshot();
    // A marked read is known by what it is (its port, operation and request), not by its number in the run: an act
    // run again whose body reads once more or once less before it neither sends it twice nor refuses one never sent.
    if marked {
        let before = reads_left_of(&view, &header.call);
        if before.iter().any(|read| read.is_the_same_read(&left)) {
            return Err(Refusal::new(words::SEND_NOT_CONFIRMED, "the read is declared never sent again (need BROWSER-N6) and left once for this act: run again, it is not sent again"));
        }
        // Its number taken by another read of an earlier run, it is recorded (and sent) at the first free one, so
        // that this guard finds it in every later run.
        let taken = |n: &u16| before.iter().any(|read| read.key.number == *n);
        left.key.number = (number..=u16::MAX).chain(0..number).find(|n| !taken(n)).ok_or_else(|| Refusal::new(words::SEND_NOT_CONFIRMED, "every number of a read in this act is taken: the marked read cannot be recorded, so it does not leave"))?;
    }
    let leaving = Leaving { verb: &header.verb, hold: None, carried, request, sent_under: left.sent_under(), number: left.key.number, may_repeat: Some(!marked), is_look_up: false, called_by: None, within_ms: None };
    broker::preflight(gate, &view, &leaving)?;
    // Recorded before it leaves. An act that is run again (after a stale refusal) finds its record and reads again:
    // a read is safe to repeat, and one record says that it left.
    // TRIAL[gate-T12-recording-off]: "with recording switched off there is no such record": no Setting of that name exists yet, so the record is always written.
    // TRIAL[gate-T12-paid-read]: for a paid read this commit is the act's hold on the line, asked of the line's issuer; a read carries no hold here.
    if view.get(&left.row_key()).is_none() {
        let batch = Batch::new().expect(left.row_key(), Expected::Absent).put(left.draft(header.place));
        let plan = CommitPlan { header: header.clone(), end: ReceiptEnd::ReadLeft, word: None, batch, arrived: Vec::new(), acts: Vec::new(), clear: Vec::new(), keep_answer: None };
        commit::commit_at(gate, plan, times)?;
    }
    drop(view);
    let view = gate.store.snapshot();
    let sent = broker::send(gate, &view, &leaving, port.as_ref());
    // A login the issuer ended at this read's renewal is ended in custody now: the read's own refusal stands.
    let settled = super::renewal::settle(gate, times);
    let sent = sent?;
    settled?;
    // An answer Secret withheld is this read's refusal: no byte of it reaches the body.
    if let Some(withheld) = sent.withheld {
        return Err(withheld);
    }
    match sent.outcome {
        // A read's answer goes to the body whatever its status; bytes that are not the contract's form are no answer.
        SendOutcome::Sent { answer } if core_pack_api::FarAnswer::read(&answer).is_some() => Ok(answer),
        SendOutcome::Sent { .. } => Err(Refusal::new(words::READ_OUTCOME_UNKNOWN, "the read left and the port's answer is not in the contract's form (`FarAnswer`): nobody can tell what the far side answered")),
        SendOutcome::Failed { why } => Err(Refusal::new(words::SEND_FAILED, why)),
        SendOutcome::Unknown => Err(Refusal::new(words::READ_OUTCOME_UNKNOWN, "the read left and nobody can tell what the far side answered")),
    }
}
}
