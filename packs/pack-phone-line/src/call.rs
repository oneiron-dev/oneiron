// PORTED FROM crates/oneiron/src/phone_line/mod.rs and crates/oneiron/src/surface_event/handoff/phone_line.rs @ fc850abbb26
//! The rules of one call, pure: values in, values out. PORT of old `phone_line/mod.rs` (`arrival_key`,
//! `input_digest`, `replay_in_txn`, `keep_arrival_in_txn`) and `surface_event/handoff/phone_line.rs`: a call is kept
//! once by the line and the bridge's id; the same report again answers the first result; the same call with other
//! content is refused; with the line off the call is `missed` and still listed (PHONE-I1, PHONE-I3). An erased call
//! stays erased on a replay: Memory keeps an erased key shut, so the put of a replay is refused by the core.

use crate::forms::{CallRow, CallState, Report, Reported};
use crate::{purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;

/// The ceiling in code of the bridge's id of a call and of the caller's number: it keeps the process alive, it is no
/// policy (the five rules, 5). The old code had no bound but "not blank".
pub const TEXT_AT_MOST: usize = 4_096;

/// The report's text is read before anything else (old `enqueue_phone_line_arrival_as`: a blank id is refused).
pub fn check(report: &Report) -> Result<(), Refusal> {
    let caller_len = report.caller.as_ref().map_or(0, String::len);
    if report.call.trim().is_empty() {
        return Err(Refusal::new(words::UNREADABLE, "the bridge's id of the call is blank"));
    }
    if report.call.len() > TEXT_AT_MOST || caller_len > TEXT_AT_MOST {
        return Err(Refusal::new(words::UNREADABLE, format!("the call's id or the caller's number is over {TEXT_AT_MOST} bytes (the ceiling in code)")));
    }
    Ok(())
}

/// The digest a later report of the same call is compared by (old `input_digest`: the whole arrival, `call_id` and
/// `caller`), with the line it was rung on. `what` is not in it: an end is a report of the same call.
pub fn digest(report: &Report) -> Id {
    let caller = report.caller.as_deref().map(str::as_bytes);
    let present: &[u8] = if caller.is_some() { &[1] } else { &[0] };
    let call_len = (report.call.len() as u64).to_be_bytes();
    Id::of(purposes::REPORT_DIGEST, &[report.line.as_bytes(), &call_len, report.call.as_bytes(), present, caller.unwrap_or_default()])
}

/// What a report does to the call's row: `write` false is a replay (nothing is written, the first result answers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub row: CallRow,
    pub write: bool,
    pub receipt: Name,
}

fn receipt_of(state: CallState) -> Name {
    match state {
        CallState::Rang => words::RANG,
        CallState::Answered => words::ANSWERED,
        CallState::Missed => words::MISSED,
        CallState::Ended => words::ENDED,
    }
}

/// The step a report makes on the row kept under its key (`kept`: none, or the row this reader is shown).
pub fn on_report(kept: Option<&CallRow>, report: &Report, agent: Id, bridge: Name, line_on: bool, at: Moment) -> Result<Step, Refusal> {
    let offered = digest(report);
    let same = |row: &CallRow| -> Result<(), Refusal> {
        if row.rang_digest == offered { Ok(()) } else { Err(Refusal::new(words::ARRIVAL_DIFFERS, "a call under this id was reported with other content")) }
    };
    match (kept, report.what) {
        (None, Reported::Rang) => {
            let (state, why) = if line_on { (CallState::Rang, None) } else { (CallState::Missed, Some(words::LINE_OFF)) };
            let row = CallRow {
                line: report.line,
                agent,
                bridge: Some(bridge),
                rang_digest: offered,
                caller: report.caller.clone(),
                state,
                why,
                reviewed: false,
                rang_at: at,
                changed_at: at,
                reach_at_answer: None,
                picked_documents_at_answer: Vec::new(),
            };
            Ok(Step { receipt: receipt_of(state), row, write: true })
        }
        (None, Reported::Ended) => Err(Refusal::new(words::NO_SUCH_CALL, "an end was reported of a call that never rang here")),
        (Some(row), Reported::Rang) => {
            same(row)?;
            Ok(Step { row: row.clone(), write: false, receipt: receipt_of(row.state) })
        }
        (Some(row), Reported::Ended) => {
            same(row)?;
            // Nobody answered a call that rang and ended: it was missed (no word: the line was on). An answered call
            // ends. A missed or ended call is as it was: the same end twice is one end.
            let state = match row.state {
                CallState::Rang => CallState::Missed,
                CallState::Answered => CallState::Ended,
                kept => kept,
            };
            let write = state != row.state;
            let changed_at = if write { at } else { row.changed_at };
            Ok(Step { row: CallRow { state, changed_at, ..row.clone() }, write, receipt: receipt_of(state) })
        }
    }
}

/// The answer's step: only a call that rings, on a line that is on, is answered; the reach at the answer is kept.
pub fn on_answer(row: &CallRow, line_on: bool, reach: Name, at: Moment) -> Result<CallRow, Refusal> {
    if row.state != CallState::Rang {
        return Err(Refusal::new(words::NOT_RINGING, "the call is not ringing: it was answered, missed or ended"));
    }
    if !line_on {
        return Err(Refusal::new(words::LINE_OFF, "the line is off: `phone.line.on` lets a call be answered"));
    }
    Ok(CallRow {
        state: CallState::Answered,
        changed_at: at,
        reach_at_answer: Some(reach),
        picked_documents_at_answer: Vec::new(),
        ..row.clone()
    })
}
