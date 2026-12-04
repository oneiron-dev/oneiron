//! The pure parts: the lease of a carried try, the page of a take from a cursor, the marks of an ack, and the
//! hand-over of a dispatcher's try to an attachment.

use crate::forms::{AttachmentRow, CarriedTry, EndedTry, HarnessEnd, SeatEnd, SeatEnded, SeatRun, StreamLeft};
use crate::{STREAM_OUTSIDE_TOOL, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeSet;

/// True when the harness made no ack or result for longer than `lease_ms` since `last_call`. A lease of 0 or below
/// reads as the default (`seatattach.lease_ms` has no range yet), never as "gone at once".
pub fn gone(last_call: Moment, at: Moment, lease_ms: i64) -> bool {
    let lease = if lease_ms > 0 { lease_ms as u64 } else { crate::declaration::LEASE_MS as u64 };
    at.0 > last_call.0.saturating_add(lease)
}

/// The wakes of the carried try from `cursor` on, at most `page`, and the cursor to read on from. `handed` counts the
/// wakes of the tries before: a cursor below it starts at the carried try's first wake, one past its end gives none.
/// A page of 0 or below reads as the default (`CHOICE[DISP-8]`: a page size refuses nothing).
pub fn page_from(handed: u64, wakes: &[Id], cursor: u64, page: i64) -> (Vec<Id>, u64) {
    let page = if page > 0 { page as usize } else { crate::declaration::WAKES_PAGE as usize };
    let start = cursor.saturating_sub(handed).min(wakes.len() as u64) as usize;
    let taken: Vec<Id> = wakes[start..].iter().take(page).copied().collect();
    let next = handed + (start + taken.len()) as u64;
    (taken, next)
}

/// Marks the acknowledged wakes that belong to the try and were not marked yet; answers how many it marked. An id
/// of no wake of the try, and one marked before, changes nothing. Sets: the ack's ids are the caller's, unbounded.
pub fn mark(taken: &mut BTreeSet<Id>, wakes: &[Id], acked: &[Id]) -> u32 {
    let of_the_try: BTreeSet<&Id> = wakes.iter().collect();
    acked.iter().filter(|id| of_the_try.contains(id) && taken.insert(**id)).count() as u32
}

/// The wakes of the try the harness did not acknowledge, in the try's order.
pub fn undone(wakes: &[Id], taken: &BTreeSet<Id>) -> Vec<Id> {
    wakes.iter().filter(|id| !taken.contains(id)).copied().collect()
}

/// The answer of `dispatch.seat.run` for `request`, and whether the row changed. A new try is carried and parked
/// for the lease; a later try of the same run answers the harness's end, "seat gone" once the lease lapsed or the
/// seat detached, or parks again. A repeat of a try this seat already answered with an end (the entry's commit
/// landed, the try's own was lost: the same id and `landed`) is answered the same and changes nothing: one carry,
/// one end (the names of `agent-dispatch`: an entry's effects are keyed on the run and the try).
pub fn hand_over(a: &mut AttachmentRow, request: SeatRun, at: Moment, lease_ms: i64) -> Result<(SeatEnded, bool), Refusal> {
    let parked = SeatEnded { end: SeatEnd::Parked { after_ms: lease_ms.max(1) as u64, left: Vec::new() }, undone: Vec::new(), streams: Vec::new() };
    if let Some(e) = a.ended.as_ref().filter(|e| e.id == request.id && e.landed == request.landed) {
        return Ok((e.answer.clone(), false));
    }
    match a.carried.take() {
        Some(c) if c.id == request.id => {
            let end = match &c.end {
                Some(HarnessEnd::Ended) => SeatEnd::Ended,
                Some(HarnessEnd::Failed { word }) => SeatEnd::Failed { word: word.clone() },
                None if !a.attached || gone(c.last_call, at, lease_ms) => SeatEnd::Failed { word: words::SEAT_GONE },
                None => {
                    a.carried = Some(c);
                    return Ok((parked, false));
                }
            };
            let streams = c.streams.iter().map(|s| StreamLeft { label: STREAM_OUTSIDE_TOOL, bytes: Vec::new(), used_a_secret: s.used_a_secret }).collect();
            let answer = SeatEnded { end, undone: undone(&c.wakes, &c.taken), streams };
            a.handed += c.wakes.len() as u64;
            a.ended = Some(EndedTry { id: request.id, landed: request.landed, answer: answer.clone() });
            Ok((answer, true))
        }
        carried if !a.attached => {
            a.carried = carried;
            Err(Refusal::new(words::AGENT_NOT_NAMED_HERE, "the harness of that agent was detached on this machine"))
        }
        Some(c) if c.end.is_none() && !gone(c.last_call, at, lease_ms) => {
            a.carried = Some(c);
            Err(Refusal::new(words::NOT_THIS_TRY, "the attachment carries another live try of that agent"))
        }
        old => {
            a.handed += old.map_or(0, |c| c.wakes.len() as u64);
            let wakes = request.wakes.iter().map(|w| w.wake).collect();
            a.carried = Some(CarriedTry { run: request.run, id: request.id, wakes, taken: BTreeSet::new(), last_call: at, end: None, streams: Vec::new() });
            Ok((parked, true))
        }
    }
}
