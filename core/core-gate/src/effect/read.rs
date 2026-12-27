//! A read outside (card T12, "What a port call answers"): it changes nothing on the far side, so it is sent
//! inside the act, through the broker like every request that leaves (the route's check, the kept login admitted
//! and placed, the answer stripped), and its answer goes back to the body. No intent. That it leaves is committed
//! first, in a short commit of its own ([`ReadLeft`]): the port, the operation and the request's key, no content.
//! A PAID read (need WEB-N2: its pack's table sorts the request as `Pay`) goes the same way and leaves ONCE for its
//! act: that same commit writes the act's one row of it, and the act run again is handed its first answer (`paid`).
//!
//! A plain read leaves under the pack's row of any host and its floor (G26, [`plain_read`]). An
//! operation declared in `plain_reads` stays under that floor even at the URL of a paid GET.

use super::broker::{self, Leaving};
use super::paid::{self, PaidRead};
use super::plain_read;
use super::rows::{Carried, IntentKey, ReadLeft, reads_left_of};
use super::{SendOutcome, words};
use crate::Gate;
use crate::commit;
use crate::types::{ActHeader, CommitPlan, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_pack_api::PortCall;
use core_rows::store::{Expected, RowKey, View};

/// What the act whose body asks for a read outside hands the read beside its request.
#[derive(Clone, Copy, Default)]
pub(crate) struct OfItsAct<'a> {
    /// The route the act was judged on, and the rows its view served.
    pub carried: Option<&'a Carried>,
    /// The act's own hold on a line: it goes with a paid read, and with no other.
    pub hold: Option<core_line::HoldId>,
    /// The rows the request may have been made from, each at the version it was served.
    pub read: &'a [(RowKey, Id)],
    /// The digest of the act's request (`Flight::request`), binding the pending paid-read row to its act.
    pub act_request: Option<Id>,
    /// Pricing Setting snapshot in force at the original send, retained across crash/retry recovery.
    pub pricing: Option<&'a (core_base::register::Name, core_decls::setting::Value)>,
}

/// What a read outside answered its body, and whether the read was a paid one.
pub(crate) struct ReadAnswer {
    pub answer: Vec<u8>,
    pub paid: bool,
}

opened! {
/// Sends one read outside of the act `header` names and answers with what the far side said, stripped of every
/// secret value. `number` is the read's own within its act. A read the route or the login refuses did not leave
/// and leaves no record. A `marked` operation (`Declaration::never_sent_again`) leaves once: no renewal resends it.
pub fn read_outside(gate: &mut Gate, header: &ActHeader, carried: Option<&Carried>, call: &PortCall, number: u16, request: &[u8], marked: bool, times: Times) -> Result<Vec<u8>, Refusal> {
    read_outside_of_act(gate, header, OfItsAct { carried, ..OfItsAct::default() }, call, number, request, marked, times).map(|read| read.answer)
}
}

/// [`read_outside`], with what the act hands a paid read: the hold it goes on, and the rows it was made from.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_outside_of_act(
    gate: &mut Gate,
    header: &ActHeader,
    act: OfItsAct<'_>,
    call: &PortCall,
    number: u16,
    request: &[u8],
    marked: bool,
    times: Times,
) -> Result<ReadAnswer, Refusal> {
    let Some(port) = gate.ports.outside.get(&call.port).cloned() else {
        return Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            format!(
                "no port {} through which a read leaves is filled on this machine",
                call.port
            ),
        ));
    };
    // The Grants the act runs under still stand, asked again at this door, also for a read that is repeated: a
    // Grant taken back since the judgement (by a call this body made itself) ends the running act before it reads.
    commit::power_still_stands(&gate.folded, &header.under)?;
    let plain = plain_read::at_the_door(gate, &header.verb, call, request)?;
    // A plain read never becomes a paid one, even at the same URL.
    let is_paid = plain.is_none() && broker::sorted_at_the_read_door(gate, &header.verb, request)?;
    let digest = super::rows::request_digest(&call.port, request);
    let mut left = ReadLeft {
        key: IntentKey {
            call: header.call,
            number,
        },
        verb: header.verb.clone(),
        port: call.port.clone(),
        operation: call.operation.clone(),
        written: times.recording,
        request: Some(digest),
    };
    let view = gate.store.snapshot();
    // A paid read is known by its act alone, not by its number in the run: an act run again pays nothing twice.
    let now = times.recording;
    let paid = is_paid.then(|| {
        PaidRead::of(
            header,
            call,
            digest,
            act.hold,
            act.read,
            act.act_request,
            act.pricing.cloned(),
            now,
        )
    });
    let mut recovery = false;
    if let Some(asked) = &paid {
        match paid::first_answer(&view, asked) {
            Ok(Some(answer)) => return Ok(ReadAnswer { answer, paid: true }),
            Ok(None) => {}
            Err(r)
                if r.word == words::SEND_NOT_CONFIRMED
                    && paid::paid_read_of(&view, &header.call)
                        .is_some_and(|p| p.answer.is_none()) =>
            {
                // Use the number from the committed marker, not this run's order.
                left = reads_left_of(&view, &header.call)
                    .into_iter()
                    .find(|prior| prior.is_the_same_read(&left))
                    .ok_or(r)?;
                recovery = true;
            }
            Err(r) => return Err(r),
        }
    }
    // A marked read is known by what it is (its port, operation and request), not by its number in the run: an act
    // run again whose body reads once more or once less before it neither sends it twice nor refuses one never sent.
    if !recovery && (marked || view.get(&left.row_key()).is_some()) {
        let before = reads_left_of(&view, &header.call);
        if marked && before.iter().any(|read| read.is_the_same_read(&left)) {
            return Err(Refusal::new(
                words::SEND_NOT_CONFIRMED,
                "the read is declared never sent again (need BROWSER-N6) and left once for this act: run again, it is not sent again",
            ));
        }
        // Its number taken by another read of an earlier run, it is recorded (and sent) at the first free one, so
        // that this guard finds it in every later run.
        let taken = |n: &u16| before.iter().any(|read| read.key.number == *n);
        if !before
            .iter()
            .any(|r| r.key == left.key && r.is_the_same_read(&left))
        {
            left.key.number = (number..=u16::MAX)
                .chain(0..number)
                .find(|n| !taken(n))
                .ok_or_else(|| Refusal::new(words::SEND_NOT_CONFIRMED, "no free read number"))?;
        }
    }
    let leaving = Leaving {
        verb: &header.verb,
        hold: act.hold.filter(|_| is_paid),
        carried: act.carried,
        request,
        sent_under: left.sent_under(),
        number: left.key.number,
        may_repeat: Some(!marked && !is_paid),
        is_look_up: false,
        called_by: None,
        within_ms: None,
        paid_read: is_paid,
        plain: plain.as_ref(),
        leaves_at: is_paid.then_some(times.authority),
    };
    broker::preflight(gate, &view, &leaving)?;
    let account = super::RequestFrame::read(request)
        .and_then(|f| f.login.map(|l| l.account))
        .unwrap_or(header.for_whom.id);
    let sender = super::account_sender(&view, account)?;
    if sender.machine.is_some_and(|m| m != gate.machine) {
        return Err(super::not_sender());
    }
    // Recorded before it leaves. An act that is run again (after a stale refusal) finds its record and reads again:
    // a read is safe to repeat, and one record says that it left.
    // TRIAL[gate-T12-recording-off]: "with recording switched off there is no such record": no Setting of that name exists yet, so the record is always written.
    // A paid read's row stands in this same commit: from here on no run of the act sends it a second time.
    let mut batch = paid
        .as_ref()
        .filter(|_| !recovery)
        .map(PaidRead::leaves)
        .unwrap_or_default();
    if view.get(&left.row_key()).is_none() {
        batch = batch
            .expect(left.row_key(), Expected::Absent)
            .put(left.draft(header.place));
    }
    if !batch.is_empty() {
        let plan = CommitPlan {
            header: header.clone(),
            end: ReceiptEnd::ReadLeft,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(gate, plan, times)?;
    }
    drop(view);
    let view = gate.store.snapshot();
    let (permit, mut sent) = match gate.send_permit(
        left.sent_under(),
        1,
        digest,
        sender.epoch,
        times,
        None,
        None,
    ) {
        Ok(permit) => {
            let dispatched = permit.dispatch(|| {
                if !recovery {
                    return broker::send(gate, &view, &leaving, port.as_ref());
                }
                let found = broker::look_up(gate, &view, &leaving, port.as_ref())?;
                let outcome = match found.found {
                    super::LookUp::Sent { answer } => SendOutcome::Sent { answer },
                    _ => SendOutcome::Unknown,
                };
                Ok(broker::Sent {
                    outcome,
                    used: found.used,
                    withheld: found.withheld,
                })
            });
            match dispatched {
                Ok(sent) => (Some(permit), sent),
                Err(refusal) => {
                    permit.finish(if recovery {
                        super::ReservationEnd::StartedUnknown
                    } else {
                        super::ReservationEnd::ProvedBeforeSend
                    });
                    (None, Err(refusal))
                }
            }
        }
        Err(refusal) => (None, Err(refusal)),
    };
    if let Some(permit) = permit {
        if !permit.in_flight_valid() || (recovery && sent.is_err()) {
            sent = Ok(broker::Sent {
                outcome: SendOutcome::Unknown,
                used: None,
                withheld: None,
            });
        }
        broker::result(&permit, sent.as_ref());
    } else if recovery && sent.is_err() {
        sent = Ok(broker::Sent {
            outcome: SendOutcome::Unknown,
            used: None,
            withheld: None,
        });
    }
    if is_paid
        && let Ok(ref mut ok) = sent
        && ok.withheld.is_none()
        && let SendOutcome::Sent { ref mut answer } = ok.outcome
    {
        let allowed = crate::call::pattern_scan_allows(&gate.read_state(times));
        let raw = std::mem::take(answer);
        *answer = paid::scrub_paid_read_answer(raw, allowed.as_ref());
    }
    // An answer that was paid for goes to the body also when this commit does not land: the row that stands since
    // before the send then says "its answer is not at hand", and no run of the act sends the read again.
    if is_paid {
        let _ = paid::came_back(gate, header, &sent, recovery, times);
    }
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
        SendOutcome::Sent { answer } if core_pack_api::FarAnswer::read(&answer).is_some() => {
            Ok(ReadAnswer {
                answer,
                paid: is_paid,
            })
        }
        SendOutcome::Sent { .. } => Err(Refusal::new(
            words::READ_OUTCOME_UNKNOWN,
            "the read left and the port's answer is not in the contract's form (`FarAnswer`): nobody can tell what the far side answered",
        )),
        SendOutcome::Failed { why } => Err(Refusal::new(words::SEND_FAILED, why)),
        SendOutcome::Unknown => Err(Refusal::new(
            words::READ_OUTCOME_UNKNOWN,
            "the read left and nobody can tell what the far side answered",
        )),
    }
}
